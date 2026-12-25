//! 加载项加载诊断：
//! - 记录 WPS 对 addon 静态资源（/ribbon.xml、/taskpane.html、/editor/* 等）的请求（日志 + 内存状态）；
//! - 枚举本机 wps.exe 进程（PID、启动时间、是否有可见窗口），识别无窗口残留实例；
//! - 判定「WPS 已运行但 15s 内没有收到 ribbon.xml 请求」等未加载状态，给出可操作提示；
//! - 后台巡检时写 service.log，并在判定未加载时尝试弹系统气泡通知（PowerShell NotifyIcon，尽力而为）；
//! - 为 /diag、/update/status 提供诊断字段。
//! 纯 std + serde_json，Win32 调用用 raw FFI（不新增 crate 依赖）。

use std::collections::VecDeque;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};

pub const ADDON_TIMEOUT_SECS: i64 = 15;
pub const RESIDUAL_GAP_SECS: i64 = 60;
/// 无窗口且无可见 WPS 时，只有启动超过该秒数的 wps.exe 才允许被「清理残留」结束（避免杀掉正在启动的 WPS）
pub const CLEANUP_MIN_AGE_SECS: i64 = 30;
const NOTIFY_COOLDOWN_SECS: i64 = 300;
const RECENT_MAX: usize = 30;

static BASE: OnceLock<PathBuf> = OnceLock::new();
static SVC_START: AtomicI64 = AtomicI64::new(0);
static LAST_RIBBON: AtomicI64 = AtomicI64::new(0);
static LAST_ADDON: AtomicI64 = AtomicI64::new(0);
static ADDON_COUNT: AtomicU64 = AtomicU64::new(0);
static INITED: AtomicBool = AtomicBool::new(false);
static RECENT: OnceLock<Mutex<VecDeque<Value>>> = OnceLock::new();

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn base() -> PathBuf {
    BASE.get().cloned().unwrap_or_else(|| PathBuf::from("."))
}

fn log_diag(base: &Path, msg: &str) {
    let p = base.join("service.log");
    let now = now_secs();
    if let Ok(meta) = fs::metadata(&p) {
        if meta.len() > 128 * 1024 {
            let _ = fs::remove_file(&p);
        }
    }
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(&p) {
        let _ = writeln!(f, "[{}] [diag] {}", now, msg);
    }
}

/// 供其他模块写一条 [diag] 日志
pub fn log_diag_line(msg: &str) {
    log_diag(&base(), msg);
}

#[derive(Clone, Debug)]
pub struct ProcInfo {
    pub pid: u32,
    pub started_at: i64,
    pub has_window: bool,
}

#[cfg(windows)]
mod win {
    use super::ProcInfo;
    use std::collections::HashSet;

    type Handle = isize;
    const TH32CS_SNAPPROCESS: u32 = 0x0000_0002;
    const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;

    #[repr(C)]
    struct FileTime {
        lo: u32,
        hi: u32,
    }
    #[repr(C)]
    struct ProcessEntry32W {
        dw_size: u32,
        cnt_usage: u32,
        th32_process_id: u32,
        th32_default_heap_id: usize,
        th32_module_id: u32,
        cnt_threads: u32,
        th32_parent_process_id: u32,
        pc_pri_class_base: i32,
        dw_flags: u32,
        sz_exe_file: [u16; 260],
    }
    type EnumWindowsProc = Option<unsafe extern "system" fn(Handle, isize) -> i32>;

    extern "system" {
        fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> Handle;
        fn Process32FirstW(snap: Handle, pe: *mut ProcessEntry32W) -> i32;
        fn Process32NextW(snap: Handle, pe: *mut ProcessEntry32W) -> i32;
        fn CloseHandle(h: Handle) -> i32;
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> Handle;
        fn GetProcessTimes(h: Handle, creation: *mut FileTime, exit: *mut FileTime, kernel: *mut FileTime, user: *mut FileTime) -> i32;
        fn EnumWindows(cb: EnumWindowsProc, lparam: isize) -> i32;
        fn GetWindowThreadProcessId(hwnd: Handle, pid: *mut u32) -> u32;
        fn IsWindowVisible(hwnd: Handle) -> i32;
        fn GetWindowTextLengthW(hwnd: Handle) -> i32;
        fn TerminateProcess(h: Handle, code: u32) -> i32;
    }

    const PROCESS_TERMINATE: u32 = 0x0001;

    /// 结束指定 pid 的进程（仅用于已判定的无窗口 wps.exe 残留；失败返回 false，不重试）
    pub fn terminate_process(pid: u32) -> bool {
        unsafe {
            let h = OpenProcess(PROCESS_TERMINATE, 0, pid);
            if h == 0 {
                return false;
            }
            let ok = TerminateProcess(h, 1);
            CloseHandle(h);
            ok != 0
        }
    }

    unsafe extern "system" fn enum_windows_cb(hwnd: Handle, lparam: isize) -> i32 {
        if IsWindowVisible(hwnd) != 0 && GetWindowTextLengthW(hwnd) > 0 {
            let mut pid: u32 = 0;
            GetWindowThreadProcessId(hwnd, &mut pid);
            if pid != 0 {
                let set = &mut *(lparam as *mut HashSet<u32>);
                set.insert(pid);
            }
        }
        1
    }

    unsafe fn visible_pids() -> HashSet<u32> {
        let mut set: HashSet<u32> = HashSet::new();
        let ptr = &mut set as *mut HashSet<u32> as isize;
        EnumWindows(Some(enum_windows_cb), ptr);
        set
    }

    fn filetime_to_unix(lo: u32, hi: u32) -> i64 {
        let v = ((hi as u64) << 32) | (lo as u64);
        // 1601-01-01 到 1970-01-01 的 100ns 间隔 = 11644473600 秒
        (v / 10_000_000) as i64 - 11_644_473_600
    }

    unsafe fn creation_time(pid: u32) -> i64 {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h == 0 {
            return 0;
        }
        let mut c = FileTime { lo: 0, hi: 0 };
        let mut e = FileTime { lo: 0, hi: 0 };
        let mut k = FileTime { lo: 0, hi: 0 };
        let mut u = FileTime { lo: 0, hi: 0 };
        let ok = GetProcessTimes(h, &mut c, &mut e, &mut k, &mut u);
        CloseHandle(h);
        if ok != 0 {
            filetime_to_unix(c.lo, c.hi)
        } else {
            0
        }
    }

    pub fn wps_processes() -> Vec<ProcInfo> {
        let mut out: Vec<ProcInfo> = Vec::new();
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snap == -1 || snap == 0 {
                return out;
            }
            let wins = visible_pids();
            let mut pe: ProcessEntry32W = std::mem::zeroed();
            pe.dw_size = std::mem::size_of::<ProcessEntry32W>() as u32;
            if Process32FirstW(snap, &mut pe) != 0 {
                loop {
                    let len = pe.sz_exe_file.iter().position(|&c| c == 0).unwrap_or(pe.sz_exe_file.len());
                    let name = String::from_utf16_lossy(&pe.sz_exe_file[..len]);
                    if name.eq_ignore_ascii_case("wps.exe") {
                        let pid = pe.th32_process_id;
                        let started = creation_time(pid);
                        out.push(ProcInfo {
                            pid,
                            started_at: started,
                            has_window: wins.contains(&pid),
                        });
                    }
                    if Process32NextW(snap, &mut pe) == 0 {
                        break;
                    }
                }
            }
            CloseHandle(snap);
        }
        out.sort_by_key(|p| (p.started_at, p.pid));
        out
    }
}

#[cfg(not(windows))]
mod win {
    use super::ProcInfo;
    pub fn wps_processes() -> Vec<ProcInfo> {
        Vec::new()
    }
    pub fn terminate_process(_pid: u32) -> bool {
        false
    }
}

pub fn wps_processes() -> Vec<ProcInfo> {
    win::wps_processes()
}

pub fn wps_process_count() -> usize {
    wps_processes().len()
}

pub fn wps_running() -> bool {
    !wps_processes().is_empty()
}

/// WPS 进程概况：返回 (总数, 有可见窗口数, 疑似无窗口残留数)，用于更新提示文案。
pub fn wps_breakdown() -> (usize, usize, usize) {
    let procs = wps_processes();
    let total = procs.len();
    let visible = procs.iter().filter(|p| p.has_window).count();
    let residual = if visible == 0 { total } else { residual_count(&procs) };
    (total, visible, residual)
}

/// 清理候选筛选（纯函数，便于单测）：
/// - 有可见 WPS 时，只结束比最新可见实例早 >60s 的无窗口旧实例（正常的无窗口同级子进程不动）；
/// - 无任何可见 WPS 时，只结束启动 >=30s 的无窗口实例，刚启动的计入 skipped_recent；
/// - 有可见窗口的进程永不进入清理名单。
pub fn cleanup_plan(procs: &[ProcInfo], now: i64) -> (Vec<u32>, usize) {
    let visible_newest = procs
        .iter()
        .filter(|p| p.has_window)
        .map(|p| p.started_at)
        .max()
        .unwrap_or(0);
    let mut pids = Vec::new();
    let mut skipped_recent = 0usize;
    for p in procs {
        if p.has_window || p.started_at <= 0 {
            continue;
        }
        if visible_newest > 0 {
            if visible_newest - p.started_at > RESIDUAL_GAP_SECS {
                pids.push(p.pid);
            }
        } else if now - p.started_at >= CLEANUP_MIN_AGE_SECS {
            pids.push(p.pid);
        } else {
            skipped_recent += 1;
        }
    }
    (pids, skipped_recent)
}

/// 结束已确认的无窗口旧 wps.exe 残留进程（管理页「清理残留」按钮）。
/// 只调用 Win32 TerminateProcess，不派生子进程（沙箱/受限环境也能用）。
pub fn cleanup_residual_wps() -> Value {
    let now = now_secs();
    let procs = wps_processes();
    let (pids, skipped_recent) = cleanup_plan(&procs, now);
    let mut killed: Vec<u32> = Vec::new();
    let mut failed: Vec<u32> = Vec::new();
    for pid in pids {
        if win::terminate_process(pid) {
            killed.push(pid);
        } else {
            failed.push(pid);
        }
    }
    if !killed.is_empty() {
        std::thread::sleep(Duration::from_millis(250));
    }
    let after = wps_processes();
    let now2 = now_secs();
    let svc = SVC_START.load(Ordering::SeqCst);
    let last_ribbon = LAST_RIBBON.load(Ordering::SeqCst);
    let ev = evaluate(&after, now2, last_ribbon, svc);
    let message = if killed.is_empty() && failed.is_empty() {
        if skipped_recent > 0 {
            format!(
                "有 {} 个无窗口 WPS 进程启动不足 {} 秒，暂未清理；如确实没有打开的 WPS，请稍等片刻再点「清理残留」",
                skipped_recent, CLEANUP_MIN_AGE_SECS
            )
        } else {
            "没有需要清理的 WPS 残留进程（只清理无窗口的旧 wps.exe，不会关闭有窗口的 WPS）".to_string()
        }
    } else {
        let mut m = format!("已清理 {} 个无窗口 WPS 残留进程", killed.len());
        if !failed.is_empty() {
            m.push_str(&format!("，{} 个结束失败（可能已退出）", failed.len()));
        }
        if skipped_recent > 0 {
            m.push_str(&format!("；跳过 {} 个启动不足 {} 秒的无窗口进程", skipped_recent, CLEANUP_MIN_AGE_SECS));
        }
        m.push_str(&format!("；当前 WPS 进程 {} 个（有窗口 {}）", after.len(), ev.visible));
        m
    };
    if !killed.is_empty() || !failed.is_empty() {
        log_diag_line(&format!(
            "清理残留 WPS 进程：结束 {:?}，失败 {:?}，跳过刚启动 {} 个，剩余 {} 个（有窗口 {}）",
            killed, failed, skipped_recent, after.len(), ev.visible
        ));
    }
    json!({
        "ok": true,
        "action": "kill-residual",
        "killed": killed,
        "killedCount": killed.len(),
        "failed": failed,
        "failedCount": failed.len(),
        "skippedRecent": skipped_recent,
        "wpsProcessCount": after.len(),
        "wpsVisibleCount": ev.visible,
        "wpsResidualCount": ev.residual,
        "addonState": ev.state,
        "message": message,
    })
}

/// 加载/未加载判定（纯函数，便于单测）。
pub struct AddonEval {
    pub state: &'static str,
    pub loaded: bool,
    pub visible: usize,
    pub residual: usize,
    pub hint: String,
}

fn residual_count(procs: &[ProcInfo]) -> usize {
    let newest_any = procs.iter().map(|p| p.started_at).max().unwrap_or(0);
    if newest_any <= 0 {
        return 0;
    }
    procs
        .iter()
        .filter(|p| !p.has_window && p.started_at > 0 && newest_any - p.started_at > RESIDUAL_GAP_SECS)
        .count()
}

fn visible_newest_start(procs: &[ProcInfo]) -> i64 {
    procs.iter().filter(|p| p.has_window).map(|p| p.started_at).max().unwrap_or(0)
}

pub fn evaluate(procs: &[ProcInfo], now: i64, last_ribbon: i64, svc_start: i64) -> AddonEval {
    let visible_procs: Vec<&ProcInfo> = procs.iter().filter(|p| p.has_window).collect();
    let visible = visible_procs.len();
    let residual = residual_count(procs);
    let residual_hint = if residual > 0 {
        format!(
            "检测到 {} 个无窗口的旧 WPS 残留进程。若重开文档后没有 MathCraft 选项卡，可在管理界面「加载与诊断」点「清理残留」，或完全退出所有 WPS 进程（任务管理器确认无 wps.exe）后重新打开。",
            residual
        )
    } else {
        String::new()
    };
    if procs.is_empty() {
        return AddonEval {
            state: "no-wps",
            loaded: false,
            visible: 0,
            residual: 0,
            hint: String::new(),
        };
    }
    if visible == 0 {
        return AddonEval {
            state: "no-window",
            loaded: false,
            visible: 0,
            residual: procs.len(),
            hint: format!(
                "检测到 {} 个无窗口的 WPS 残留进程；如 MathCraft 选项卡未出现，可在管理界面「加载与诊断」点「清理残留」，或完全退出所有 WPS 进程后重新打开文档。",
                procs.len()
            ),
        };
    }
    let newest = visible_newest_start(procs);
    let loaded = last_ribbon > 0 && newest > 0 && last_ribbon >= newest - 2;
    if loaded {
        return AddonEval {
            state: "loaded",
            loaded: true,
            visible,
            residual,
            hint: residual_hint,
        };
    }
    // 服务在 WPS 启动之后才启动：无法判断本次是否已经拉过加载项（可能只是重启了服务）
    if svc_start > 0 && newest > 0 && svc_start > newest + 5 {
        return AddonEval {
            state: "unknown",
            loaded: false,
            visible,
            residual,
            hint: if residual_hint.is_empty() {
                "服务在 WPS 启动之后才启动，无法判断加载项是否已加载；若看不到 MathCraft 选项卡，请完全退出 WPS 后重新打开文档。".to_string()
            } else {
                residual_hint
            },
        };
    }
    let elapsed = if newest > 0 { now - newest } else { 0 };
    if newest > 0 && elapsed < ADDON_TIMEOUT_SECS {
        return AddonEval {
            state: "starting",
            loaded: false,
            visible,
            residual,
            hint: residual_hint,
        };
    }
    let extra = if residual > 0 {
        format!("（另有 {} 个无窗口残留 WPS 进程）", residual)
    } else {
        String::new()
    };
    AddonEval {
        state: "timeout",
        loaded: false,
        visible,
        residual,
        hint: format!(
            "MathCraft 选项卡可能未加载：WPS 已运行 {} 秒，但本地服务未收到 ribbon.xml 请求{}。请先保存文档，再完全退出所有 WPS 进程（任务管理器确认无 wps.exe）后重新打开文档；如存在残留，可在管理界面「加载与诊断」点「清理残留」。",
            elapsed.max(0),
            extra
        ),
    }
}

fn recent_push(entry: Value) {
    let q = RECENT.get_or_init(|| Mutex::new(VecDeque::new()));
    if let Ok(mut q) = q.lock() {
        if q.len() >= RECENT_MAX {
            q.pop_front();
        }
        q.push_back(entry);
    }
}

/// 记录一次 addon 静态资源请求（由 HTTP 处理线程调用）
pub fn record_addon_request(method: &str, path: &str, status: u16, ua: &str) {
    let now = now_secs();
    LAST_ADDON.store(now, Ordering::SeqCst);
    ADDON_COUNT.fetch_add(1, Ordering::SeqCst);
    let p_low = path.to_ascii_lowercase();
    if p_low == "/ribbon.xml" || p_low.starts_with("/ribbon.xml?") {
        LAST_RIBBON.store(now, Ordering::SeqCst);
    }
    let ua_clean: String = ua
        .chars()
        .filter(|c| !c.is_control())
        .take(118)
        .collect();
    recent_push(json!({
        "at": now,
        "method": method,
        "path": path,
        "status": status,
        "ua": ua_clean,
    }));
    let line = format!(
        "[addon] {} {} {} ua={}",
        method,
        path,
        status,
        if ua_clean.is_empty() { "-" } else { ua_clean.as_str() }
    );
    let b = base();
    let p = b.join("service.log");
    if let Ok(meta) = fs::metadata(&p) {
        if meta.len() > 128 * 1024 {
            let _ = fs::remove_file(&p);
        }
    }
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(&p) {
        let _ = writeln!(f, "[{}] {}", now, line);
    }
}

fn read_publish_info() -> Value {
    let appdata = std::env::var("APPDATA").unwrap_or_default();
    let dir = PathBuf::from(&appdata).join("kingsoft").join("wps").join("jsaddons");
    let p = dir.join("publish.xml");
    let (exists, has, url) = match fs::read_to_string(&p) {
        Ok(s) => (
            true,
            s.contains("MathCraftWps"),
            s.contains("127.0.0.1:8799"),
        ),
        Err(_) => (false, false, false),
    };
    json!({
        "path": p.display().to_string(),
        "exists": exists,
        "hasMathCraftWps": has,
        "hasLocalUrl": url,
    })
}

fn read_auth_info() -> Value {
    let appdata = std::env::var("APPDATA").unwrap_or_default();
    let dir = PathBuf::from(&appdata).join("kingsoft").join("wps").join("jsaddons");
    let p = dir.join("authaddin.json");
    let txt = match fs::read_to_string(&p) {
        Ok(s) => s,
        Err(_) => {
            return json!({
                "path": p.display().to_string(),
                "exists": false,
                "mathcraft": [],
            })
        }
    };
    let mut items: Vec<Value> = Vec::new();
    if let Ok(v) = serde_json::from_str::<Value>(&txt) {
        if let Some(wps) = v.get("wps").and_then(|x| x.as_object()) {
            for (_k, e) in wps {
                if e.get("name").and_then(|x| x.as_str()) == Some("MathCraftWps") {
                    items.push(json!({
                        "enable": e.get("enable").and_then(|x| x.as_bool()),
                        "isload": e.get("isload").and_then(|x| x.as_bool()),
                        "path": e.get("path").and_then(|x| x.as_str()),
                    }));
                }
            }
        }
    }
    json!({
        "path": p.display().to_string(),
        "exists": true,
        "mathcraft": items,
    })
}

pub fn snapshot_json() -> Value {
    let now = now_secs();
    let procs = wps_processes();
    let svc = SVC_START.load(Ordering::SeqCst);
    let last_ribbon = LAST_RIBBON.load(Ordering::SeqCst);
    let last_addon = LAST_ADDON.load(Ordering::SeqCst);
    let ev = evaluate(&procs, now, last_ribbon, svc);
    let newest_any = procs.iter().map(|p| p.started_at).max().unwrap_or(0);
    let procs_json: Vec<Value> = procs
        .iter()
        .map(|p| {
            json!({
                "pid": p.pid,
                "startedAt": p.started_at,
                "startedAgoSecs": if p.started_at > 0 { now - p.started_at } else { -1 },
                "hasWindow": p.has_window,
                "residual": !p.has_window && p.started_at > 0 && newest_any - p.started_at > RESIDUAL_GAP_SECS,
            })
        })
        .collect();
    let recent: Vec<Value> = RECENT
        .get_or_init(|| Mutex::new(VecDeque::new()))
        .lock()
        .map(|q| q.iter().cloned().collect())
        .unwrap_or_default();
    let b = base();
    json!({
        "ok": true,
        "name": "MathCraft",
        "version": env!("CARGO_PKG_VERSION"),
        "port": 8799,
        "now": now,
        "serviceStartedAt": svc,
        "baseDir": b.display().to_string(),
        "wpsRunning": !procs.is_empty(),
        "wpsProcessCount": procs.len(),
        "wpsVisibleCount": ev.visible,
        "wpsResidualCount": ev.residual,
        "wpsProcesses": procs_json,
        "lastRibbonRequestAt": last_ribbon,
        "lastAddonRequestAt": last_addon,
        "addonRequestCount": ADDON_COUNT.load(Ordering::SeqCst),
        "addonState": ev.state,
        "addonLoaded": ev.loaded,
        "addonLoadedHint": ev.hint,
        "recentAddonRequests": recent,
        "publishXml": read_publish_info(),
        "authAddin": read_auth_info(),
    })
}

/// 合并进 /update/status 的加载诊断字段（不包含大数组）
pub fn status_fields() -> Value {
    let snap = snapshot_json();
    let mut m = serde_json::Map::new();
    for k in [
        "wpsProcessCount",
        "wpsVisibleCount",
        "wpsResidualCount",
        "lastRibbonRequestAt",
        "lastAddonRequestAt",
        "addonRequestCount",
        "addonState",
        "addonLoaded",
        "addonLoadedHint",
        "serviceStartedAt",
    ] {
        if let Some(v) = snap.get(k) {
            m.insert(k.to_string(), v.clone());
        }
    }
    Value::Object(m)
}

/// 尽力弹 Windows 气泡通知（PowerShell NotifyIcon）；失败静默，调用方写日志。
#[cfg(windows)]
fn spawn_notify(title: &str, text: &str) -> Result<(), String> {
    let esc = |s: &str| s.replace('\'', "''");
    let script = format!(
        "Add-Type -AssemblyName System.Windows.Forms\r\nAdd-Type -AssemblyName System.Drawing\r\n$n = New-Object System.Windows.Forms.NotifyIcon\r\n$n.Icon = [System.Drawing.SystemIcons]::Warning\r\n$n.Visible = $true\r\n$n.BalloonTipIcon = [System.Windows.Forms.ToolTipIcon]::Warning\r\n$n.BalloonTipTitle = '{}'\r\n$n.BalloonTipText = '{}'\r\n$n.ShowBalloonTip(8000)\r\nStart-Sleep -Seconds 10\r\n$n.Dispose()\r\n",
        esc(title),
        esc(text)
    );
    let p = std::env::temp_dir().join("mathcraft_notify.ps1");
    let mut bytes: Vec<u8> = vec![0xEF, 0xBB, 0xBF];
    bytes.extend_from_slice(script.as_bytes());
    fs::write(&p, &bytes).map_err(|e| format!("写通知脚本失败：{}", e))?;
    let ps = std::env::var("SystemRoot")
        .ok()
        .map(|r| PathBuf::from(r).join("System32").join("WindowsPowerShell").join("v1.0").join("powershell.exe"))
        .filter(|p| p.is_file())
        .unwrap_or_else(|| PathBuf::from("powershell.exe"));
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut cmd = std::process::Command::new(ps);
    cmd.args([
        "-NoProfile",
        "-NonInteractive",
        "-WindowStyle",
        "Hidden",
        "-ExecutionPolicy",
        "Bypass",
        "-File",
        &p.to_string_lossy(),
    ])
    .stdin(std::process::Stdio::null())
    .stdout(std::process::Stdio::null())
    .stderr(std::process::Stdio::null())
    .creation_flags(CREATE_NO_WINDOW);
    cmd.spawn().map_err(|e| format!("启动通知进程失败：{}", e))?;
    Ok(())
}

#[cfg(not(windows))]
fn spawn_notify(_title: &str, _text: &str) -> Result<(), String> {
    Ok(())
}

fn monitor_loop(base: PathBuf) {
    let mut last_sig = String::new();
    let mut notified_launch: i64 = -1;
    let mut last_notify_at: i64 = 0;
    loop {
        std::thread::sleep(std::time::Duration::from_secs(2));
        let procs = wps_processes();
        let sig = procs
            .iter()
            .map(|p| format!("{}@{}:{}", p.pid, p.started_at, if p.has_window { "W" } else { "H" }))
            .collect::<Vec<_>>()
            .join(",");
        if sig != last_sig {
            last_sig = sig.clone();
            let desc = if procs.is_empty() {
                "无 wps.exe".to_string()
            } else {
                procs
                    .iter()
                    .map(|p| {
                        format!(
                            "pid={} started={} {}",
                            p.pid,
                            p.started_at,
                            if p.has_window { "有窗口" } else { "无窗口" }
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("; ")
            };
            log_diag(&base, &format!("wps 进程变化：{} 个（{}）", procs.len(), desc));
        }
        let now = now_secs();
        let ev = evaluate(
            &procs,
            now,
            LAST_RIBBON.load(Ordering::SeqCst),
            SVC_START.load(Ordering::SeqCst),
        );
        if ev.state == "timeout" {
            let launch = visible_newest_start(&procs);
            if launch > 0
                && launch != notified_launch
                && (last_notify_at == 0 || now - last_notify_at > NOTIFY_COOLDOWN_SECS)
            {
                notified_launch = launch;
                last_notify_at = now;
                log_diag(
                    &base,
                    &format!(
                        "未收到 ribbon.xml 请求（WPS 已运行 {} 秒），判定加载项可能未加载；尝试弹系统通知",
                        now - launch
                    ),
                );
                match spawn_notify("MathCraft 选项卡未加载", &ev.hint) {
                    Ok(()) => log_diag(&base, "已启动系统气泡通知进程"),
                    Err(e) => log_diag(&base, &format!("系统通知失败：{}", e)),
                }
            }
        }
        if ev.state == "loaded" {
            notified_launch = -1;
        }
    }
}

pub fn init(base_dir: PathBuf) {
    if INITED.swap(true, Ordering::SeqCst) {
        return;
    }
    let _ = BASE.set(base_dir.clone());
    let now = now_secs();
    SVC_START.store(now, Ordering::SeqCst);
    let _ = RECENT.get_or_init(|| Mutex::new(VecDeque::new()));
    std::thread::spawn(move || monitor_loop(base_dir));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(pid: u32, started_at: i64, has_window: bool) -> ProcInfo {
        ProcInfo {
            pid,
            started_at,
            has_window,
        }
    }

    #[test]
    fn eval_no_wps() {
        let ev = evaluate(&[], 1000, 0, 0);
        assert_eq!(ev.state, "no-wps");
        assert!(!ev.loaded);
        assert!(ev.hint.is_empty());
    }

    #[test]
    fn eval_starting_then_timeout_then_loaded() {
        let procs = vec![p(10, 1000, true)];
        let ev = evaluate(&procs, 1005, 0, 0);
        assert_eq!(ev.state, "starting");
        assert!(ev.hint.is_empty());
        let ev = evaluate(&procs, 1020, 0, 0);
        assert_eq!(ev.state, "timeout");
        assert!(!ev.loaded);
        assert!(ev.hint.contains("15") || ev.hint.contains("ribbon.xml"));
        assert!(ev.hint.contains("完全退出"));
        // ribbon.xml 在 WPS 启动后请求到 → loaded
        let ev = evaluate(&procs, 1020, 1012, 0);
        assert_eq!(ev.state, "loaded");
        assert!(ev.loaded);
        assert!(ev.hint.is_empty());
    }

    #[test]
    fn eval_residual_old_process_warns_even_if_loaded() {
        // 模拟来信：15:43 无窗口旧进程 + 16:36 新进程（窗口）且已加载
        let old = 15 * 3600 + 43 * 60;
        let new = 16 * 3600 + 36 * 60;
        let procs = vec![p(43148, old, false), p(7228, new, true), p(46840, new, true)];
        let ev = evaluate(&procs, new + 60, new + 5, 0);
        assert_eq!(ev.state, "loaded");
        assert_eq!(ev.residual, 1);
        assert!(ev.hint.contains("残留"));
        // 多实例但都是同时启动（正常子进程）不算残留
        let procs2 = vec![p(1, new, true), p(2, new, false)];
        let ev2 = evaluate(&procs2, new + 60, new + 5, 0);
        assert_eq!(ev2.residual, 0);
        assert!(ev2.hint.is_empty());
    }

    #[test]
    fn eval_service_restarted_after_wps_is_unknown() {
        let procs = vec![p(10, 1000, true)];
        let ev = evaluate(&procs, 1100, 0, 1080);
        assert_eq!(ev.state, "unknown");
        assert!(!ev.loaded);
    }

    #[test]
    fn eval_no_window_stale_process() {
        let procs = vec![p(10, 1000, false)];
        let ev = evaluate(&procs, 2000, 0, 0);
        assert_eq!(ev.state, "no-window");
        assert!(ev.hint.contains("残留"));
        assert!(ev.hint.contains("清理残留"));
    }

    #[test]
    fn cleanup_plan_no_visible_kills_old_skips_recent() {
        // 无可见 WPS：老的无窗口进程清理，刚启动的跳过，绝不误杀启动中的 WPS
        let procs = vec![p(11, 100, false), p(12, 190, false), p(13, 1000, true)];
        let (pids, skipped) = cleanup_plan(&procs, 200);
        assert_eq!(pids, vec![11, 12]);
        assert_eq!(skipped, 0);
        let procs2 = vec![p(21, 100, false), p(22, 195, false)];
        let (pids2, skipped2) = cleanup_plan(&procs2, 200);
        assert_eq!(pids2, vec![21]);
        assert_eq!(skipped2, 1);
    }

    #[test]
    fn cleanup_plan_with_visible_only_old_residuals() {
        // 有可见 WPS：同级无窗口子进程（同时启动）不动；只清比最新可见实例早 60s 以上的旧残留
        let procs = vec![
            p(31, 1000, true),
            p(32, 1001, false),
            p(33, 900, false),
            p(34, 500, true),
        ];
        let (pids, skipped) = cleanup_plan(&procs, 2000);
        assert_eq!(pids, vec![33]);
        assert_eq!(skipped, 0);
    }
}
