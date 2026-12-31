//! MathCraft 离线安装/卸载器（单文件 exe，内嵌加载项与本地服务）
//! 安装：把文件解到指定目录（`--dir <目录>` / `--dir=<目录>`；缺省沿用已登记安装目录，否则
//! %LOCALAPPDATA%\MathCraft），写 publish.xml、注册 HKCU 开机自启并启动本地服务；
//! 并自动迁移旧版 FormulaPad（清理旧入口、旧自启项与旧目录）。
//! 卸载：MathCraft-Setup-1.8.5.exe --uninstall（或 Windows 设置→应用→已安装的应用）
#![windows_subsystem = "console"]

mod payload_files;
use payload_files::PAYLOAD;

use std::env;
use std::fs;
use std::io::{ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Mutex, OnceLock};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const APP_NAME: &str = "MathCraft";
const VERSION: &str = "1.8.5";
const SERVICE_EXE: &str = "mathcraft-service.exe";
const TRAY_EXE: &str = "mathcraft-tray.exe";
const SETUP_EXE: &str = "MathCraft-Setup-1.8.5.exe";
const UNINSTALL_CMD: &str = "卸载MathCraft.cmd";
const README_NAME: &str = "使用说明.txt";
const PORT: u16 = 8799;
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE: &str = "MathCraftService";
const RUN_VALUE_TRAY: &str = "MathCraftTray";
const LEGACY_APP_NAME: &str = "FormulaPad";
const LEGACY_SERVICE_EXE: &str = "formulapad-service.exe";
const LEGACY_RUN_VALUE: &str = "FormulaPadService";
const RIBBON_UI_KEY: &str = r"Software\Kingsoft\Office\6.0\wps\wpsongmani";
const RIBBON_UI_VALUE: &str = "ShowRibbonGroupNames";
const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\MathCraft";
const PUBLISH_ENTRY: &str =
    "  <jspluginonline name=\"MathCraftWps\" type=\"wps\" url=\"http://127.0.0.1:8799/\" debug=\"\" enable=\"enable_dev\" install=\"null\"/>";
const README: &str = include_str!("readme.txt");

#[repr(C)]
struct SystemTimeLocal {
    year: u16,
    month: u16,
    day_of_week: u16,
    day: u16,
    hour: u16,
    minute: u16,
    second: u16,
    millis: u16,
}

#[link(name = "kernel32")]
extern "system" {
    fn SetConsoleOutputCP(cp: u32) -> i32;
    fn SetConsoleCP(cp: u32) -> i32;
    fn SetCurrentDirectoryW(path: *const u16) -> i32;
    fn MoveFileExW(existing: *const u16, new_name: *const u16, flags: u32) -> i32;
    fn GetLocalTime(t: *mut SystemTimeLocal);
}

fn now_hms_ms() -> String {
    let mut t = SystemTimeLocal {
        year: 0, month: 0, day_of_week: 0, day: 0, hour: 0, minute: 0, second: 0, millis: 0,
    };
    unsafe { GetLocalTime(&mut t) };
    format!("{:02}:{:02}:{:02}.{:03}", t.hour, t.minute, t.second, t.millis)
}

/// 安装日志：同时打印到 stdout 与追加写入 <安装目录>\updates\install.log（带时间戳）。
/// 由更新服务拉起时 stdout 可能不可见，install.log 是事后定位的关键（服务也会把原始 stdout/stderr
/// 重定向到 见 service 的 spawn_installer）。
/// 只写入已存在的 updates 目录（不重建被卸载删除的目录）。
fn ilog(msg: &str) {
    let line = format!("[{}] [install] {}", now_hms_ms(), msg);
    println!("{}", line);
    if let Some(p) = ILOG_PATH.get() {
        if p.parent().map(|d| d.is_dir()).unwrap_or(false) {
            if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(p) {
                let _ = writeln!(f, "{}", line);
            }
        }
    }
}

#[link(name = "advapi32")]
extern "system" {
    fn RegCreateKeyExW(
        hkey: isize,
        sub_key: *const u16,
        reserved: u32,
        class: *const u16,
        options: u32,
        sam: u32,
        security: *const core::ffi::c_void,
        result: *mut isize,
        disposition: *mut u32,
    ) -> i32;
    fn RegSetValueExW(
        hkey: isize,
        value_name: *const u16,
        reserved: u32,
        ty: u32,
        data: *const u8,
        cb_data: u32,
    ) -> i32;
    fn RegDeleteValueW(hkey: isize, value_name: *const u16) -> i32;
    fn RegDeleteTreeW(hkey: isize, sub_key: *const u16) -> i32;
    fn RegCloseKey(hkey: isize) -> i32;
    fn RegOpenKeyExW(hkey: isize, sub_key: *const u16, options: u32, sam: u32, result: *mut isize) -> i32;
    fn RegQueryValueExW(
        hkey: isize,
        value_name: *const u16,
        reserved: *mut u32,
        ty: *mut u32,
        data: *mut u8,
        cb_data: *mut u32,
    ) -> i32;
}

const HKEY_CURRENT_USER: isize = 0x8000_0001u32 as i32 as isize;
const KEY_SET_VALUE: u32 = 0x0002;
const KEY_READ: u32 = 0x2001_9;
const REG_SZ: u32 = 1;
const REG_EXPAND_SZ: u32 = 2;
const REG_DWORD: u32 = 4;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn env_dir(key: &str) -> PathBuf {
    PathBuf::from(env::var_os(key).unwrap_or_default())
}

/// 默认安装目录：%LOCALAPPDATA%\MathCraft（保留 1.8.4 及更早版本的默认行为）。
/// 环境变量缺失时返回空路径（由 choose_install_dir 报中文错误）。
fn default_install_dir() -> PathBuf {
    match env::var_os("LOCALAPPDATA") {
        Some(v) if !v.is_empty() => PathBuf::from(v).join(APP_NAME),
        _ => PathBuf::new(),
    }
}

/// 本次安装/卸载操作的安装目录（main 解析完参数后用 set_target_dir 写入）
static TARGET_DIR: OnceLock<PathBuf> = OnceLock::new();
/// 安装日志文件路径（<安装目录>\updates\install.log；目录不存在时不写，避免卸载后重建目录）
static ILOG_PATH: OnceLock<PathBuf> = OnceLock::new();

fn install_dir() -> PathBuf {
    TARGET_DIR.get().cloned().unwrap_or_else(default_install_dir)
}

fn set_target_dir(dir: &Path) {
    let _ = TARGET_DIR.set(dir.to_path_buf());
    if dir.join("updates").is_dir() {
        let _ = ILOG_PATH.set(dir.join("updates").join("install.log"));
    }
}

fn publish_dir() -> PathBuf {
    env_dir("APPDATA").join("kingsoft").join("wps").join("jsaddons")
}
fn publish_path() -> PathBuf {
    publish_dir().join("publish.xml")
}

fn hidden(program: &str, args: &[&str]) -> Option<std::process::Output> {
    Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()
}

/// 检查本机服务健康：GET /health 返回含 "ok":true 即视为就绪
fn health_ok(timeout_ms: u64) -> bool {
    let addr = format!("127.0.0.1:{}", PORT);
    let sock = match addr.parse() {
        Ok(a) => a,
        Err(_) => return false,
    };
    let mut s = match TcpStream::connect_timeout(&sock, Duration::from_millis(timeout_ms)) {
        Ok(s) => s,
        Err(_) => return false,
    };
    let _ = s.set_read_timeout(Some(Duration::from_millis(800)));
    let _ = s.set_write_timeout(Some(Duration::from_millis(800)));
    let req = format!("GET /health HTTP/1.0\r\nHost: 127.0.0.1:{}\r\nConnection: close\r\n\r\n", PORT);
    if s.write_all(req.as_bytes()).is_err() {
        return false;
    }
    let mut buf = [0u8; 256];
    let mut all = Vec::new();
    for _ in 0..4 {
        match s.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                all.extend_from_slice(&buf[..n]);
                if all.windows(9).any(|w| w == b"\"ok\":true") {
                    return true;
                }
            }
            Err(_) => break,
        }
    }
    String::from_utf8_lossy(&all).contains("\"ok\":true")
}

fn wait_health(ms: u64) -> bool {
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(ms) {
        if health_ok(300) {
            return true;
        }
        thread::sleep(Duration::from_millis(120));
    }
    false
}

/// 直接 Win32 枚举/结束进程（替代 taskkill/tasklist：本机实测这两个外部命令每次耗时约 10 秒，
/// 会让升级安装停顿几十秒、面板看起来像卡住）。只结束指定 exe 名或指定 PID。
#[cfg(windows)]
mod procwin {
    type Handle = isize;
    const TH32CS_SNAPPROCESS: u32 = 0x0000_0002;
    const PROCESS_TERMINATE: u32 = 0x0001;
    const SYNCHRONIZE: u32 = 0x0010_0000;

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

    extern "system" {
        fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> Handle;
        fn Process32FirstW(snap: Handle, pe: *mut ProcessEntry32W) -> i32;
        fn Process32NextW(snap: Handle, pe: *mut ProcessEntry32W) -> i32;
        fn CloseHandle(h: Handle) -> i32;
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> Handle;
        fn TerminateProcess(h: Handle, code: u32) -> i32;
        fn WaitForSingleObject(h: Handle, ms: u32) -> u32;
    }

    fn list_pids() -> Vec<(u32, String)> {
        let mut out = Vec::new();
        unsafe {
            let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snap == -1 || snap == 0 {
                return out;
            }
            let mut pe: ProcessEntry32W = std::mem::zeroed();
            pe.dw_size = std::mem::size_of::<ProcessEntry32W>() as u32;
            if Process32FirstW(snap, &mut pe) != 0 {
                loop {
                    let len = pe.sz_exe_file.iter().position(|&c| c == 0).unwrap_or(pe.sz_exe_file.len());
                    let name = String::from_utf16_lossy(&pe.sz_exe_file[..len]);
                    out.push((pe.th32_process_id, name));
                    if Process32NextW(snap, &mut pe) == 0 {
                        break;
                    }
                }
            }
            CloseHandle(snap);
        }
        out
    }

    pub fn count_by_name(exe: &str) -> usize {
        list_pids().iter().filter(|(_, n)| n.eq_ignore_ascii_case(exe)).count()
    }

    pub fn kill_pid(pid: u32) -> bool {
        let me = std::process::id();
        if pid == 0 || pid == me {
            return false;
        }
        unsafe {
            let h = OpenProcess(PROCESS_TERMINATE | SYNCHRONIZE, 0, pid);
            if h == 0 {
                return false;
            }
            let ok = TerminateProcess(h, 1);
            if ok != 0 {
                let _ = WaitForSingleObject(h, 2000);
            }
            CloseHandle(h);
            ok != 0
        }
    }

    pub fn kill_by_name(exe: &str) -> usize {
        let me = std::process::id();
        let mut n = 0usize;
        for (pid, name) in list_pids() {
            if pid != me && name.eq_ignore_ascii_case(exe) && kill_pid(pid) {
                n += 1;
            }
        }
        n
    }
}

#[cfg(not(windows))]
mod procwin {
    pub fn count_by_name(_exe: &str) -> usize {
        0
    }
    pub fn kill_pid(_pid: u32) -> bool {
        false
    }
    pub fn kill_by_name(_exe: &str) -> usize {
        0
    }
}

fn kill_pid(pid: &str) {
    if !pid.is_empty() && pid.chars().all(|c| c.is_ascii_digit()) {
        if let Ok(p) = pid.parse::<u32>() {
            procwin::kill_pid(p);
        }
    }
}

/// 停掉正在占用 8799 的 MathCraft / 旧版 FormulaPad 服务（按 exe 名 + 端口属主两种方式）
// ---------------- 安装进度回报（更新时旧服务已被停掉，由安装器临时接管 127.0.0.1:8799） ----------------
// 更新面板在「正在安装」期间轮询 /update/status；安装器停掉旧服务后绑定同一端口，把当前阶段/百分比
// 通过 /update/status 返回，直到即将启动新服务前释放端口。这样安装过程可见、不像是卡住了。
static PROG_STOP: AtomicBool = AtomicBool::new(false);
static PROG_PERCENT: AtomicU32 = AtomicU32::new(0);
static PROG_STEP: AtomicU32 = AtomicU32::new(1);
static PROG_PHASE: Mutex<String> = Mutex::new(String::new());
const PROG_TOTAL_STEPS: u32 = 5;

fn set_progress(step: u32, percent: u32, phase: &str) {
    PROG_STEP.store(step.max(1).min(PROG_TOTAL_STEPS), Ordering::Relaxed);
    PROG_PERCENT.store(percent.min(100), Ordering::Relaxed);
    if let Ok(mut p) = PROG_PHASE.lock() {
        *p = phase.to_string();
    }
}

fn json_str(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

fn progress_status_json(old_version: &str) -> String {
    let phase = PROG_PHASE.lock().map(|p| p.clone()).unwrap_or_default();
    let pct = PROG_PERCENT.load(Ordering::Relaxed);
    let step = PROG_STEP.load(Ordering::Relaxed).max(1).min(PROG_TOTAL_STEPS);
    let cur = old_version.trim().trim_start_matches(['v', 'V']);
    let release_url = format!("https://github.com/yliu117056954101-sketch/MathCraft/releases/tag/v{}", VERSION);
    format!(
        "{{\"ok\":true,\"current\":{},\"latest\":{},\"hasUpdate\":true,\"skipped\":false,\"downloaded\":true,\"status\":\"installing\",\"message\":{},\"wpsRunning\":false,\"pendingInstall\":false,\"lastCheckedAt\":0,\"releaseUrl\":{},\"installerPath\":\"\",\"downloadBytes\":0,\"downloadTotal\":0,\"downloadPercent\":-1,\"installPercent\":{},\"installStep\":{},\"installTotalSteps\":{},\"installPhase\":{},\"config\":{{\"autoCheck\":true,\"autoDownload\":false,\"autoInstall\":false,\"baselineAlign\":true,\"skipVersion\":\"\"}},\"addonLoadedHint\":\"\"}}",
        json_str(cur),
        json_str(VERSION),
        json_str(&phase),
        json_str(&release_url),
        pct,
        step,
        PROG_TOTAL_STEPS,
        json_str(&phase)
    )
}

fn start_progress_server(old_version: String) -> Option<thread::JoinHandle<()>> {
    let listener = TcpListener::bind(("127.0.0.1", PORT)).ok()?;
    if listener.set_nonblocking(true).is_err() {
        return None;
    }
    PROG_STOP.store(false, Ordering::SeqCst);
    let handle = thread::spawn(move || loop {
        if PROG_STOP.load(Ordering::SeqCst) {
            break;
        }
        match listener.accept() {
            Ok((mut stream, _)) => {
                let _ = stream.set_read_timeout(Some(Duration::from_millis(400)));
                let _ = stream.set_write_timeout(Some(Duration::from_millis(400)));
                let mut buf = [0u8; 1024];
                let n = stream.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..n]);
                let path = req
                    .lines()
                    .next()
                    .unwrap_or("")
                    .split_whitespace()
                    .nth(1)
                    .unwrap_or("/");
                let (status_line, body) = if path.starts_with("/update/status") {
                    ("HTTP/1.1 200 OK", progress_status_json(&old_version))
                } else {
                    ("HTTP/1.1 404 Not Found", "{\"ok\":false}".to_string())
                };
                let head = format!(
                    "{}\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
                    status_line,
                    body.as_bytes().len()
                );
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(body.as_bytes());
                let _ = stream.flush();
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock => thread::sleep(Duration::from_millis(15)),
            Err(_) => break,
        }
    });
    Some(handle)
}

fn stop_progress_server(handle: Option<thread::JoinHandle<()>>) {
    PROG_STOP.store(true, Ordering::SeqCst);
    if let Some(h) = handle {
        let _ = h.join();
    }
    // 等监听端口真正释放，避免紧接着启动的新服务绑定 8799 失败
    thread::sleep(Duration::from_millis(150));
}

fn stop_service() {
    // 用 Win32 枚举 + TerminateProcess，不再调 taskkill（每次 ~10 秒，升级会卡几十秒）
    let nt = procwin::kill_by_name(TRAY_EXE);
    let ns = procwin::kill_by_name(SERVICE_EXE);
    let nl = procwin::kill_by_name(LEGACY_SERVICE_EXE);
    let mut nport = 0usize;
    if let Some(out) = hidden("netstat", &["-ano", "-p", "tcp"]) {
        let text = String::from_utf8_lossy(&out.stdout);
        let port_tag = format!(":{}", PORT);
        for line in text.lines() {
            if line.contains(&port_tag) && line.to_ascii_uppercase().contains("LISTENING") {
                if let Some(pid) = line.split_whitespace().last() {
                    kill_pid(pid);
                    nport += 1;
                }
            }
        }
    }
    ilog(&format!(
        "stop_service: tray={} service={} legacy={} port_owner={}",
        nt, ns, nl, nport
    ));
    thread::sleep(Duration::from_millis(250));
}

fn write_readme(dir: &Path) -> std::io::Result<()> {
    let text = README.replace("\r\n", "\n").replace('\n', "\r\n");
    let mut bytes = Vec::with_capacity(text.len() + 3);
    bytes.extend_from_slice(&[0xEF, 0xBB, 0xBF]); // UTF-8 BOM，老记事本也不乱码
    bytes.extend_from_slice(text.as_bytes());
    fs::write(dir.join(README_NAME), bytes)
}

fn write_file(path: &Path, data: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("创建目录失败 {}: {}", parent.display(), e))?;
    }
    fs::write(path, data).map_err(|e| format!("写入失败 {}: {}", path.display(), e))
}

/// 合并写入 publish.xml：写入 MathCraftWps（并清掉旧版 FormulaPadWps），其它加载项保留；原文件备份一次
fn write_publish_xml() -> Result<PathBuf, String> {
    let dir = publish_dir();
    fs::create_dir_all(&dir).map_err(|e| format!("创建 WPS 加载项目录失败: {}", e))?;
    let path = publish_path();
    let existing = fs::read_to_string(&path).unwrap_or_default();
    if !existing.trim().is_empty() {
        let bak = dir.join("publish.xml.bak-mathcraft");
        if !bak.exists() {
            let _ = fs::write(&bak, existing.as_bytes());
        }
    }
    let fresh = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n<jsplugins>\r\n{}\r\n</jsplugins>\r\n",
        PUBLISH_ENTRY
    );
    let new_content = if existing.trim().is_empty() || !existing.contains("<jsplugins") {
        fresh
    } else {
        let mut lines: Vec<String> = existing
            .lines()
            .filter(|l| !l.contains("MathCraftWps") && !l.contains("FormulaPadWps"))
            .map(|l| l.trim_end_matches('\r').to_string())
            .collect();
        if let Some(idx) = lines.iter().position(|l| l.contains("</jsplugins>")) {
            lines.insert(idx, PUBLISH_ENTRY.to_string());
            lines.join("\r\n") + "\r\n"
        } else {
            fresh
        }
    };
    fs::write(&path, new_content.as_bytes()).map_err(|e| format!("写入 publish.xml 失败: {}", e))?;
    Ok(path)
}

fn remove_publish_entry() {
    let path = publish_path();
    if let Ok(text) = fs::read_to_string(&path) {
        if text.contains("MathCraftWps") || text.contains("FormulaPadWps") {
            let kept: Vec<&str> = text
                .lines()
                .filter(|l| !l.contains("MathCraftWps") && !l.contains("FormulaPadWps"))
                .map(|l| l.trim_end_matches('\r'))
                .collect();
            let out = kept.join("\r\n") + "\r\n";
            let _ = fs::write(&path, out.as_bytes());
        }
    }
}

/// 开启 WPS 文字「显示功能区分组名」：WPS 对第三方加载项的选项卡固定预留了分组名那一行，
/// 关闭该选项时内置选项卡会变矮、自定义选项卡不缩，导致「MathCraft」标签比别的标签高约 8px；
/// 开启后各选项卡高度一致（分组名会显示在所有选项卡下方，可在功能区右键随时改回）。
fn set_ribbon_group_names() -> bool {
    let sub = wide(RIBBON_UI_KEY);
    let mut hkey: isize = 0;
    let rc = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            sub.as_ptr(),
            0,
            std::ptr::null(),
            0,
            KEY_SET_VALUE,
            std::ptr::null(),
            &mut hkey,
            std::ptr::null_mut(),
        )
    };
    if rc != 0 {
        return false;
    }
    let name = wide(RIBBON_UI_VALUE);
    let data: Vec<u16> = "true".encode_utf16().chain(std::iter::once(0)).collect();
    let rc2 = unsafe {
        RegSetValueExW(
            hkey,
            name.as_ptr(),
            0,
            REG_SZ,
            data.as_ptr() as *const u8,
            (data.len() * 2) as u32,
        )
    };
    unsafe {
        RegCloseKey(hkey);
    }
    rc2 == 0
}

/// 直接调用 Windows 注册表 API 写/删 HKCU Run 项（不依赖 reg.exe）
fn set_autostart(svc_path: &Path) -> bool {
    set_autostart_value(RUN_VALUE, svc_path)
}

fn set_autostart_value(value_name: &str, exe_path: &Path) -> bool {
    let sub = wide(RUN_KEY);
    let mut hkey: isize = 0;
    let rc = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            sub.as_ptr(),
            0,
            std::ptr::null(),
            0,
            KEY_SET_VALUE,
            std::ptr::null(),
            &mut hkey,
            std::ptr::null_mut(),
        )
    };
    if rc != 0 {
        return false;
    }
    let name = wide(value_name);
    let data: Vec<u16> = format!("\"{}\"", exe_path.display())
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    let rc2 = unsafe {
        RegSetValueExW(
            hkey,
            name.as_ptr(),
            0,
            REG_SZ,
            data.as_ptr() as *const u8,
            (data.len() * 2) as u32,
        )
    };
    unsafe {
        RegCloseKey(hkey);
    }
    rc2 == 0
}

/// 写字符串值到 HKCU 下指定键（不存在会创建）；供卸载入口登记用
fn reg_set_str(subkey: &str, name: &str, val: &str) -> bool {
    let sub = wide(subkey);
    let mut hkey: isize = 0;
    let rc = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            sub.as_ptr(),
            0,
            std::ptr::null(),
            0,
            KEY_SET_VALUE,
            std::ptr::null(),
            &mut hkey,
            std::ptr::null_mut(),
        )
    };
    if rc != 0 {
        return false;
    }
    let nm = wide(name);
    let data: Vec<u16> = val.encode_utf16().chain(std::iter::once(0)).collect();
    let rc2 = unsafe {
        RegSetValueExW(
            hkey,
            nm.as_ptr(),
            0,
            REG_SZ,
            data.as_ptr() as *const u8,
            (data.len() * 2) as u32,
        )
    };
    unsafe {
        RegCloseKey(hkey);
    }
    rc2 == 0
}

fn reg_set_dword(subkey: &str, name: &str, val: u32) -> bool {
    let sub = wide(subkey);
    let mut hkey: isize = 0;
    let rc = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            sub.as_ptr(),
            0,
            std::ptr::null(),
            0,
            KEY_SET_VALUE,
            std::ptr::null(),
            &mut hkey,
            std::ptr::null_mut(),
        )
    };
    if rc != 0 {
        return false;
    }
    let nm = wide(name);
    let bytes = val.to_le_bytes();
    let rc2 = unsafe {
        RegSetValueExW(
            hkey,
            nm.as_ptr(),
            0,
            REG_DWORD,
            bytes.as_ptr(),
            bytes.len() as u32,
        )
    };
    unsafe {
        RegCloseKey(hkey);
    }
    rc2 == 0
}

/// 读 HKCU 下指定键的字符串值（读不到返回 None）；用于无 --dir 时定位已登记安装目录
fn reg_get_str(subkey: &str, name: &str) -> Option<String> {
    let sub = wide(subkey);
    let mut hkey: isize = 0;
    let rc = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, sub.as_ptr(), 0, KEY_READ, &mut hkey) };
    if rc != 0 {
        return None;
    }
    let nm = wide(name);
    let mut ty: u32 = 0;
    let mut cb: u32 = 0;
    let rc1 = unsafe {
        RegQueryValueExW(hkey, nm.as_ptr(), std::ptr::null_mut(), &mut ty, std::ptr::null_mut(), &mut cb)
    };
    if rc1 != 0 || cb == 0 || cb > 32768 {
        unsafe {
            RegCloseKey(hkey);
        }
        return None;
    }
    let mut buf: Vec<u16> = vec![0u16; (cb as usize / 2) + 2];
    let mut cb2 = cb;
    let rc2 = unsafe {
        RegQueryValueExW(hkey, nm.as_ptr(), std::ptr::null_mut(), &mut ty, buf.as_mut_ptr() as *mut u8, &mut cb2)
    };
    unsafe {
        RegCloseKey(hkey);
    }
    if rc2 != 0 || (ty != REG_SZ && ty != REG_EXPAND_SZ) {
        return None;
    }
    let n = (cb2 as usize / 2).min(buf.len());
    let mut s: Vec<u16> = buf[..n].to_vec();
    while s.last() == Some(&0) {
        s.pop();
    }
    let out = String::from_utf16_lossy(&s).trim().to_string();
    if out.is_empty() {
        None
    } else {
        Some(out)
    }
}

/// 在 Windows「设置 → 应用 → 已安装的应用」登记卸载入口（当前用户，无需管理员）
fn register_uninstall_entry() -> bool {
    let dir = install_dir();
    let setup = dir.join(SETUP_EXE);
    let setup_s = setup.to_string_lossy().to_string();
    let uninstall_cmd = format!("\"{}\" --uninstall", setup_s);
    let quiet_cmd = format!("\"{}\" --uninstall --silent", setup_s);
    let mut ok = true;
    ok &= reg_set_str(UNINSTALL_KEY, "DisplayName", "MathCraft 公式编辑器");
    ok &= reg_set_str(UNINSTALL_KEY, "DisplayVersion", VERSION);
    ok &= reg_set_str(UNINSTALL_KEY, "Publisher", "MathCraft");
    ok &= reg_set_str(UNINSTALL_KEY, "InstallLocation", &dir.to_string_lossy());
    ok &= reg_set_str(UNINSTALL_KEY, "DisplayIcon", &format!("{},0", setup_s));
    ok &= reg_set_str(UNINSTALL_KEY, "UninstallString", &uninstall_cmd);
    ok &= reg_set_str(UNINSTALL_KEY, "QuietUninstallString", &quiet_cmd);
    ok &= reg_set_dword(UNINSTALL_KEY, "NoModify", 1);
    ok &= reg_set_dword(UNINSTALL_KEY, "NoRepair", 1);
    // EstimatedSize 以 KB 计：安装目录文件总大小
    let mut total = 0u64;
    if let Ok(rd) = fs::read_dir(&dir) {
        for ent in rd.flatten() {
            if let Ok(md) = ent.metadata() {
                if md.is_file() {
                    total += md.len();
                }
            }
        }
    }
    let _ = reg_set_dword(UNINSTALL_KEY, "EstimatedSize", ((total + 1023) / 1024) as u32);
    ok
}

fn unregister_uninstall_entry() {
    let sub = wide(UNINSTALL_KEY);
    unsafe {
        RegDeleteTreeW(HKEY_CURRENT_USER, sub.as_ptr());
    }
}

fn delete_run_value(value: &str) {
    let sub = wide(RUN_KEY);
    let mut hkey: isize = 0;
    let rc = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            sub.as_ptr(),
            0,
            std::ptr::null(),
            0,
            KEY_SET_VALUE,
            std::ptr::null(),
            &mut hkey,
            std::ptr::null_mut(),
        )
    };
    if rc == 0 {
        let name = wide(value);
        unsafe {
            RegDeleteValueW(hkey, name.as_ptr());
            RegCloseKey(hkey);
        }
    }
}

fn remove_autostart() {
    delete_run_value(RUN_VALUE);
    delete_run_value(RUN_VALUE_TRAY);
}

/// 用系统自带脚本宿主创建/删除 .lnk 快捷方式（桌面 + 开始菜单；都在当前用户目录，无需管理员）
fn run_ps_script(body: &str) -> bool {
    let ps = std::env::var("SystemRoot")
        .ok()
        .map(|r| PathBuf::from(r).join("System32").join("WindowsPowerShell").join("v1.0").join("powershell.exe"))
        .filter(|p| p.is_file())
        .unwrap_or_else(|| PathBuf::from("powershell.exe"));
    let p = env::temp_dir().join(format!("mathcraft-shortcut-{}.ps1", std::process::id()));
    let mut bytes: Vec<u8> = vec![0xEF, 0xBB, 0xBF];
    bytes.extend_from_slice(body.as_bytes());
    if fs::write(&p, &bytes).is_err() {
        return false;
    }
    let ok = Command::new(ps)
        .args(["-NoProfile", "-NonInteractive", "-WindowStyle", "Hidden", "-ExecutionPolicy", "Bypass", "-File"])
        .arg(&p)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map(|st| st.success())
        .unwrap_or(false);
    let _ = fs::remove_file(&p);
    ok
}

fn ps_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

fn create_shortcuts(dir: &Path) -> bool {
    let tray = dir.join(TRAY_EXE);
    let icon = dir.join("addon").join("images").join("mathcraft.ico");
    let icon_loc = format!("{},0", icon.to_string_lossy());
    let mut script = String::new();
    script.push_str("$ws = New-Object -ComObject WScript.Shell\r\n");
    script.push_str("$desktop = [Environment]::GetFolderPath('Desktop')\r\n");
    script.push_str("$lnk = $ws.CreateShortcut((Join-Path $desktop 'MathCraft.lnk'))\r\n");
    script.push_str(&format!("$lnk.TargetPath = {}\r\n", ps_quote(&tray.to_string_lossy())));
    script.push_str("$lnk.Arguments = '--manage'\r\n");
    script.push_str(&format!("$lnk.WorkingDirectory = {}\r\n", ps_quote(&dir.to_string_lossy())));
    script.push_str(&format!("$lnk.IconLocation = {}\r\n", ps_quote(&icon_loc)));
    script.push_str("$lnk.Description = 'MathCraft 公式编辑器（管理界面与后台托盘）'\r\n");
    script.push_str("$lnk.Save()\r\n");
    script.push_str("$prog = Join-Path ([Environment]::GetFolderPath('Programs')) 'MathCraft'\r\n");
    script.push_str("New-Item -ItemType Directory -Force -Path $prog | Out-Null\r\n");
    script.push_str("$lnk2 = $ws.CreateShortcut((Join-Path $prog 'MathCraft.lnk'))\r\n");
    script.push_str(&format!("$lnk2.TargetPath = {}\r\n", ps_quote(&tray.to_string_lossy())));
    script.push_str("$lnk2.Arguments = '--manage'\r\n");
    script.push_str(&format!("$lnk2.WorkingDirectory = {}\r\n", ps_quote(&dir.to_string_lossy())));
    script.push_str(&format!("$lnk2.IconLocation = {}\r\n", ps_quote(&icon_loc)));
    script.push_str("$lnk2.Description = 'MathCraft 公式编辑器（管理界面与后台托盘）'\r\n");
    script.push_str("$lnk2.Save()\r\n");
    run_ps_script(&script)
}

fn remove_shortcuts() -> bool {
    let mut script = String::new();
    script.push_str("$desktop = [Environment]::GetFolderPath('Desktop')\r\n");
    script.push_str("Remove-Item -LiteralPath (Join-Path $desktop 'MathCraft.lnk') -Force -ErrorAction SilentlyContinue\r\n");
    script.push_str("$prog = Join-Path ([Environment]::GetFolderPath('Programs')) 'MathCraft'\r\n");
    script.push_str("Remove-Item -LiteralPath $prog -Recurse -Force -ErrorAction SilentlyContinue\r\n");
    run_ps_script(&script)
}

fn start_tray(dir: &Path) {
    let tray = dir.join(TRAY_EXE);
    if !tray.is_file() {
        return;
    }
    let mut cmd = Command::new(&tray);
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).current_dir(dir);
    cmd.creation_flags(CREATE_NO_WINDOW);
    match cmd.spawn() {
        Ok(_) => println!("已启动托盘程序：{}（桌面/开始菜单快捷方式与托盘可打开管理界面）", tray.display()),
        Err(e) => println!("[提示] 托盘程序启动失败：{}（可双击桌面 MathCraft 快捷方式）", e),
    }
}

/// 迁移旧版 FormulaPad：删掉旧开机自启项与旧安装目录（%LOCALAPPDATA%\FormulaPad）
fn cleanup_legacy_formulapad() -> bool {
    delete_run_value(LEGACY_RUN_VALUE);
    let old_dir = env_dir("LOCALAPPDATA").join(LEGACY_APP_NAME);
    if old_dir.exists() {
        let _ = fs::remove_dir_all(&old_dir);
        !old_dir.exists()
    } else {
        true
    }
}

// ---------------- 1.8.5：安装目录解析（--dir / 升级 / 卸载共用的定位规则） ----------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DirSource {
    /// 命令行 --dir / --dir= 显式指定
    Explicit,
    /// 由安装器自身位置推断（安装目录内，或 <安装目录>\updates\ 内）
    SelfLocation,
    /// 注册表卸载登记里的 InstallLocation（已存在且像 MathCraft 安装目录）
    Registered,
    /// 默认 %LOCALAPPDATA%\MathCraft
    Default,
}

impl DirSource {
    fn label(self) -> &'static str {
        match self {
            DirSource::Explicit => "--dir 指定",
            DirSource::SelfLocation => "由安装器自身位置推断",
            DirSource::Registered => "沿用已登记安装目录（卸载信息 InstallLocation）",
            DirSource::Default => "默认 %LOCALAPPDATA%\\MathCraft",
        }
    }
}

/// 解析命令行里的 `--dir <路径>` / `--dir=<路径>`；未指定返回 Ok(None)。
/// 多次指定时以最后一次为准；缺值/空值返回中文错误。
fn parse_dir_arg(args: &[String]) -> Result<Option<String>, String> {
    let mut found: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if a == "--dir" {
            let v = match args.get(i + 1) {
                Some(v) => v,
                None => return Err("--dir 后面需要给出安装目录路径（用法：--dir <目录> 或 --dir=<目录>）".to_string()),
            };
            if v.starts_with("--") {
                return Err(format!("--dir 后面需要给出安装目录路径（读到的是选项 {}）", v));
            }
            if v.trim().is_empty() {
                return Err("--dir 后面需要给出非空的安装目录路径".to_string());
            }
            found = Some(v.clone());
            i += 2;
            continue;
        }
        if let Some(rest) = a.strip_prefix("--dir=") {
            if rest.trim().is_empty() {
                return Err("--dir= 后面需要给出非空的安装目录路径".to_string());
            }
            found = Some(rest.to_string());
        }
        i += 1;
    }
    Ok(found)
}

/// 纯词法规范化路径：去掉 `.`、折叠 `..`、去掉末尾多余分隔符（不访问磁盘，不解析链接）
fn normalize_lexical(p: &Path) -> PathBuf {
    use std::path::Component;
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                let popped = out.pop();
                if !popped {
                    // 已到根，忽略多余的 ..
                }
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// 把 --dir 的原始字符串解析成绝对路径（相对路径按当前工作目录解析）并做合法性检查。
fn resolve_target_path(raw: &str, cwd: &Path) -> Result<PathBuf, String> {
    let s = raw.trim();
    if s.is_empty() {
        return Err("安装目录路径不能为空".to_string());
    }
    if s.chars().any(|c| (c as u32) < 0x20) {
        return Err(format!("安装目录路径包含非法控制字符：{}", s));
    }
    for ch in ['<', '>', '"', '|', '?', '*'] {
        if s.contains(ch) {
            return Err(format!("安装目录路径包含 Windows 不允许的字符 {}：{}", ch, s));
        }
    }
    let p = Path::new(s);
    #[cfg(windows)]
    {
        use std::path::Prefix;
        if let Some(std::path::Component::Prefix(pf)) = p.components().next() {
            let drive_relative = matches!(pf.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)) && !p.is_absolute();
            if drive_relative {
                return Err(format!("不支持「盘符:相对路径」写法（{}）；请写完整路径，如 E:\\目录", s));
            }
        }
    }
    let abs = if p.is_absolute() { p.to_path_buf() } else { cwd.join(p) };
    let norm = normalize_lexical(&abs);
    if norm.as_os_str().is_empty() || !norm.is_absolute() {
        return Err(format!("无法把安装目录解析为绝对路径：{}", raw));
    }
    if norm.parent().is_none() {
        return Err(format!("安装目录不能是盘符根目录：{}（请指定一个子目录，如 E:\\MathCraft）", norm.display()));
    }
    Ok(norm)
}

/// 像已安装的 MathCraft 目录（含本地服务 exe）——作为「这是真实安装目录」的判据
fn looks_like_install_dir(dir: &Path) -> bool {
    dir.is_dir() && dir.join(SERVICE_EXE).is_file()
}

/// 像 MathCraft 安装目录：卸载定位与删除前的安全判据。
/// 只认安装器才会释放的文件（服务/托盘/卸载脚本，或 addon\taskpane.html + Setup 副本）——
/// 注意不能只凭 mathcraft-cli.exe / MathCraft-Setup-*.exe 判定：离线 zip 解压出来的下载目录也会同时有这两样，
/// 绝不能把这种目录当成安装目录去删。
fn looks_like_uninstall_dir(dir: &Path) -> bool {
    if !dir.is_dir() {
        return false;
    }
    if dir.join(SERVICE_EXE).is_file() || dir.join(TRAY_EXE).is_file() || dir.join(UNINSTALL_CMD).is_file() {
        return true;
    }
    if dir.join("addon").join("taskpane.html").is_file() {
        if let Ok(rd) = fs::read_dir(dir) {
            for ent in rd.flatten() {
                let n = ent.file_name().to_string_lossy().to_string();
                if n.starts_with("MathCraft-Setup-") && n.ends_with(".exe") {
                    return true;
                }
            }
        }
    }
    false
}

fn is_updates_dir(dir: &Path) -> bool {
    dir.file_name()
        .map(|n| n.to_string_lossy().eq_ignore_ascii_case("updates"))
        .unwrap_or(false)
}

/// 从安装器自身位置推断安装目录：
/// - exe 就在安装目录里（目录内含 mathcraft-service.exe，如运行安装目录里的 Setup 副本/卸载 cmd）→ 该目录；
/// - exe 在 <dir>\updates\ 里且 <dir> 含 mathcraft-service.exe → <dir>（更新服务拉起更新包时的兜底，
///   优先于注册表：即使卸载登记被清掉也能装回同一目录）。
fn infer_install_dir_from_exe(exe: &Path) -> Option<PathBuf> {
    let exe_dir = exe.parent()?;
    if exe_dir.as_os_str().is_empty() {
        return None;
    }
    if looks_like_install_dir(exe_dir) {
        return Some(exe_dir.to_path_buf());
    }
    if is_updates_dir(exe_dir) {
        if let Some(parent) = exe_dir.parent() {
            if looks_like_install_dir(parent) {
                return Some(parent.to_path_buf());
            }
        }
    }
    None
}

/// 卸载时的自身位置推断（判据放宽到 looks_like_uninstall_dir：服务 exe 被误删时仍能凭托盘/卸载脚本定位）
fn infer_uninstall_dir_from_exe(exe: &Path) -> Option<PathBuf> {
    let exe_dir = exe.parent()?;
    if exe_dir.as_os_str().is_empty() {
        return None;
    }
    if looks_like_uninstall_dir(exe_dir) {
        return Some(exe_dir.to_path_buf());
    }
    if is_updates_dir(exe_dir) {
        if let Some(parent) = exe_dir.parent() {
            if looks_like_uninstall_dir(parent) {
                return Some(parent.to_path_buf());
            }
        }
    }
    None
}

/// 注册表登记的 InstallLocation 是否可用（必须绝对路径、目录存在且通过 check）
fn registered_dir(reg: Option<&str>, check: fn(&Path) -> bool) -> Option<PathBuf> {
    let raw = reg?.trim();
    if raw.is_empty() {
        return None;
    }
    let p = PathBuf::from(raw);
    if !p.is_absolute() {
        return None;
    }
    if check(&p) {
        Some(p)
    } else {
        None
    }
}

/// 安装时的目录选择优先级：
/// 1) 显式 `--dir`（跨目录安装也允许，旧目录不动）；
/// 2) 安装器自身位置推断（同目录覆盖升级 / 更新服务拉起的 updates 包）；
/// 3) 注册表 `HKCU\...\Uninstall\MathCraft\InstallLocation`（存在且含 mathcraft-service.exe）——
///    旧版服务（≤1.8.4，拉起安装器时不带 --dir）也能装回用户当初选择的目录；
/// 4) 默认 %LOCALAPPDATA%\MathCraft（全新安装、无任何登记时保持旧版默认行为）。
fn choose_install_dir(
    explicit: Option<&str>,
    cwd: &Path,
    exe: &Path,
    reg: Option<&str>,
    default_dir: &Path,
) -> Result<(PathBuf, DirSource), String> {
    if let Some(raw) = explicit {
        return Ok((resolve_target_path(raw, cwd)?, DirSource::Explicit));
    }
    if let Some(d) = infer_install_dir_from_exe(exe) {
        return Ok((d, DirSource::SelfLocation));
    }
    if let Some(d) = registered_dir(reg, looks_like_install_dir) {
        return Ok((d, DirSource::Registered));
    }
    if default_dir.as_os_str().is_empty() {
        return Err("找不到 LOCALAPPDATA 环境变量，无法确定默认安装目录；请用 --dir 指定安装目录".to_string());
    }
    Ok((default_dir.to_path_buf(), DirSource::Default))
}

/// 卸载时的目录选择优先级（必须在注销卸载登记之前调用）：
/// 1) 显式 `--dir`；2) 安装器自身位置（安装目录内或 <dir>\updates\）；
/// 3) 已登记 InstallLocation（须通过 looks_like_uninstall_dir 校验）；4) 默认目录。
fn choose_uninstall_dir(
    explicit: Option<&str>,
    cwd: &Path,
    exe: &Path,
    reg: Option<&str>,
    default_dir: &Path,
) -> Result<(PathBuf, DirSource), String> {
    if let Some(raw) = explicit {
        return Ok((resolve_target_path(raw, cwd)?, DirSource::Explicit));
    }
    if let Some(d) = infer_uninstall_dir_from_exe(exe) {
        return Ok((d, DirSource::SelfLocation));
    }
    if let Some(d) = registered_dir(reg, looks_like_uninstall_dir) {
        return Ok((d, DirSource::Registered));
    }
    Ok((default_dir.to_path_buf(), DirSource::Default))
}

/// 创建安装目录并做可写性探测（不可写/被文件占用时返回中文错误）
fn prepare_install_dir(dir: &Path) -> Result<(), String> {
    if dir.exists() && !dir.is_dir() {
        return Err(format!("安装目录路径已被同名文件占用：{}", dir.display()));
    }
    fs::create_dir_all(dir).map_err(|e| format!("创建安装目录失败：{}（{}）", dir.display(), e))?;
    let probe = dir.join(format!(".mathcraft-write-test-{}.tmp", std::process::id()));
    fs::write(&probe, b"ok").map_err(|e| format!("安装目录不可写：{}（{}）", dir.display(), e))?;
    let _ = fs::remove_file(&probe);
    let ud = dir.join("updates");
    fs::create_dir_all(&ud).map_err(|e| format!("创建日志目录失败：{}（{}）", ud.display(), e))?;
    Ok(())
}

/// 若目录是符号链接/联接（Junction），返回它指向的真实目录（去掉 \\?\ 前缀）；否则原样返回。
/// 这样即使 --dir 指向旧的 Junction 也不会再写出「登记路径是链接」的安装。
fn real_path_if_link(dir: &Path) -> PathBuf {
    let is_link = fs::symlink_metadata(dir).map(|m| m.file_type().is_symlink()).unwrap_or(false);
    if !is_link {
        return dir.to_path_buf();
    }
    match fs::canonicalize(dir) {
        Ok(c) => {
            let s = c.to_string_lossy().to_string();
            if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
                PathBuf::from(format!(r"\\{}", rest))
            } else if let Some(rest) = s.strip_prefix(r"\\?\") {
                PathBuf::from(rest)
            } else {
                c
            }
        }
        Err(_) => dir.to_path_buf(),
    }
}

/// 删除目录前的安全校验：必须是真实目录、不是盘符根/用户目录本身、且含 MathCraft 文件
fn safe_to_purge(dir: &Path) -> bool {
    let canon = match fs::canonicalize(dir) {
        Ok(c) => c,
        Err(_) => return false,
    };
    let depth = canon
        .components()
        .filter(|c| matches!(c, std::path::Component::Normal(_)))
        .count();
    if depth < 1 {
        return false;
    }
    for key in ["LOCALAPPDATA", "APPDATA", "USERPROFILE", "SystemRoot"] {
        if let Some(v) = env::var_os(key) {
            if !v.is_empty() {
                if let Ok(c) = fs::canonicalize(&v) {
                    if c == canon {
                        return false;
                    }
                }
            }
        }
    }
    looks_like_uninstall_dir(&canon)
}

fn pause_if_needed(silent: bool) {
    if !silent {
        println!("\n按回车键退出…");
        let mut s = String::new();
        let _ = std::io::stdin().read_line(&mut s);
    }
}

fn wps_process_count() -> usize {
    // Win32 快照计数（tasklist 在本机每次 ~10 秒）
    procwin::count_by_name("wps.exe")
}

fn install(silent: bool) -> i32 {
    println!("======================================================");
    println!(" MathCraft 公式编辑器 · WPS 文字加载项  安装程序 v{}", VERSION);
    println!("======================================================");
    println!(
        "用法：MathCraft-Setup-{}.exe [--silent] [--dir <安装目录>]（默认 {}）",
        VERSION,
        default_install_dir().display()
    );

    let dir = install_dir();
    if dir.as_os_str().is_empty() {
        let msg = "[错误] 找不到 LOCALAPPDATA 环境变量，无法确定安装目录；请用 --dir 指定。";
        ilog(msg);
        eprintln!("{}", msg);
        pause_if_needed(silent);
        return 2;
    }
    ilog(&format!("安装目录：{}", dir.display()));
    println!("安装目录：{}", dir.display());

    // 跨目录安装（旧安装目录与本次不同）：不擅自删除旧目录/用户数据，只提示位置
    if let Some(old) = reg_get_str(UNINSTALL_KEY, "InstallLocation") {
        let old_dir = PathBuf::from(old.trim());
        if !old_dir.as_os_str().is_empty()
            && old_dir.is_dir()
            && normalize_lexical(&old_dir) != normalize_lexical(&dir)
        {
            ilog(&format!("检测到旧安装目录：{}（本次安装到 {}；旧目录保留不删）", old_dir.display(), dir.display()));
            println!("[提示] 检测到旧安装目录：{}", old_dir.display());
            println!("       本次将安装到：{}；旧目录不会自动删除（其中的配置/日志保留）。", dir.display());
            println!("       确认新版本正常后可手动删除旧目录；卸载请用新目录里的「卸载MathCraft.cmd」或系统「设置 → 应用」里的卸载入口。");
        }
    }

    // 停掉旧服务，避免文件占用/端口冲突；并清理旧版 FormulaPad 的自启项与目录
    ilog("停止旧服务/托盘…");
    stop_service();
    ilog("旧服务/托盘已停止，等待 300ms");
    thread::sleep(Duration::from_millis(300));
    // 旧服务已退出：临时接管 127.0.0.1:8799 回报安装进度（直到启动新服务前释放）
    let old_version = env::var("MATHCRAFT_UPDATE_FROM").unwrap_or_default();
    set_progress(1, 4, "正在准备安装…");
    let prog_handle = start_progress_server(old_version);
    ilog(&format!(
        "进度服务 {}（127.0.0.1:{}）",
        if prog_handle.is_some() { "已接管" } else { "未能绑定" },
        PORT
    ));
    if cleanup_legacy_formulapad() {
        println!("已清理旧版 FormulaPad 残留（旧开机自启项与旧目录）");
    } else {
        println!("[提示] 旧版 FormulaPad 目录未能完全删除，可稍后手动删除 %LOCALAPPDATA%\\FormulaPad");
    }

    // 覆盖写 addon 目录（先清掉旧文件，避免旧版残留）
    let addon_dir = dir.join("addon");
    if addon_dir.exists() {
        let _ = fs::remove_dir_all(&addon_dir);
    }
    let total_files = PAYLOAD.len().max(1);
    set_progress(2, 8, "正在释放程序文件…");
    for (idx, (rel, bytes)) in PAYLOAD.iter().enumerate() {
        let p = dir.join(rel);
        if let Err(e) = write_file(&p, bytes) {
            set_progress(2, PROG_PERCENT.load(Ordering::Relaxed), &format!("安装失败：{}", e));
            println!("[错误] {}", e);
            pause_if_needed(silent);
            return 1;
        }
        let pct = 8 + (((idx + 1) * 54) / total_files) as u32;
        set_progress(2, pct.min(62), &format!("正在释放程序文件（{}/{}）…", idx + 1, total_files));
    }
    ilog(&format!("已释放 {} 个文件", PAYLOAD.len()));
    println!("已释放 {} 个文件（公式引擎 WASM + 加载项界面 + 管理界面 + 本地服务 + 托盘 + CLI）", PAYLOAD.len());

    set_progress(3, 65, "正在写入使用说明与卸载入口…");
    // 说明文件
    if let Err(e) = write_readme(&dir) {
        println!("[警告] 写使用说明失败：{}", e);
    }

    // 清理旧版本安装器副本（MathCraft-Setup-1.x.exe），只保留当前版本，避免目录越攒越大
    if let Ok(rd) = fs::read_dir(&dir) {
        for ent in rd.flatten() {
            let name = ent.file_name().to_string_lossy().to_string();
            if name.starts_with("MathCraft-Setup-") && name.ends_with(".exe") && name != SETUP_EXE {
                let _ = fs::remove_file(ent.path());
            }
        }
    }
    // 把安装器自身复制进安装目录，供以后修复/卸载使用
    let target_setup = dir.join(SETUP_EXE);
    if let Ok(cur) = env::current_exe() {
        let same = fs::canonicalize(&cur)
            .ok()
            .zip(fs::canonicalize(&target_setup).ok())
            .map(|(a, b)| a == b)
            .unwrap_or(false);
        if !same {
            let _ = fs::copy(&cur, &target_setup);
        }
    }
    // 卸载入口
    let bat = format!("@echo off\r\ncd /d \"%~dp0\"\r\n\"%~dp0{}\" --uninstall\r\n", SETUP_EXE);
    let _ = fs::write(dir.join(UNINSTALL_CMD), bat.as_bytes());

    // 登记系统卸载入口（设置 → 应用 → 已安装的应用）
    set_progress(3, 70, "正在登记卸载入口…");
    if register_uninstall_entry() {
        println!("已登记系统卸载入口：Windows「设置 → 应用 → 已安装的应用」→ MathCraft 公式编辑器");
    } else {
        println!("[提示] 未能登记系统卸载入口；仍可用 {} 卸载", dir.join(UNINSTALL_CMD).display());
    }

    // 注册到 WPS
    ilog("写入 WPS 加载项配置（publish.xml）…");
    set_progress(4, 76, "正在写入 WPS 加载项配置…");
    match write_publish_xml() {
        Ok(p) => println!("已写入 WPS 加载项配置：{}", p.display()),
        Err(e) => {
            println!("[错误] {}", e);
            pause_if_needed(silent);
            return 1;
        }
    }

    // 开机自启 + 立即启动服务
    set_progress(4, 82, "正在注册开机自启与托盘自启…");
    let svc = dir.join(SERVICE_EXE);
    if set_autostart(&svc) {
        println!("已注册登录自启：{}（HKCU Run）", svc.display());
    } else {
        println!("[警告] 注册开机自启失败（不影响本次使用；下次可手动运行服务 exe）");
    }
    let tray = dir.join(TRAY_EXE);
    if set_autostart_value(RUN_VALUE_TRAY, &tray) {
        println!("已注册托盘自启：{}（HKCU Run）", tray.display());
    } else {
        println!("[提示] 托盘自启注册失败；仍可双击桌面/开始菜单 MathCraft 快捷方式");
    }
    if set_ribbon_group_names() {
        println!("已开启 WPS 文字「显示功能区分组名」：MathCraft选项卡与内置选项卡高度一致（可在功能区右键改回）");
    } else {
        println!("[提示] 未能写入「显示功能区分组名」设置；若MathCraft标签偏高，请在功能区空白处右键勾选该项");
    }
    ilog("释放进度端口并启动新服务…");
    set_progress(5, 90, "正在启动本地服务…");
    // 释放 8799：让新服务可以绑定；之后前端轮询会直接命中新服务的 /update/status（显示新版本）
    stop_progress_server(prog_handle);
    if !health_ok(300) {
        let spawned = Command::new(&svc)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn();
        if spawned.is_err() {
            println!("[错误] 启动本地服务失败：{}", svc.display());
            pause_if_needed(silent);
            return 1;
        }
    }
    if wait_health(6000) {
        ilog("本地服务已就绪");
        println!("本地服务已就绪：http://127.0.0.1:{} （仅监听本机，不联网）", PORT);
    } else {
        ilog("本地服务未在 6 秒内就绪");
        println!("[警告] 本地服务未在 6 秒内就绪，请查看日志：{}", dir.join("service.log").display());
    }
    if create_shortcuts(&dir) {
        println!("已创建桌面与开始菜单快捷方式：MathCraft（指向托盘 --manage，打开管理界面）");
    } else {
        println!("[提示] 快捷方式创建失败；可手动运行 {} --manage", tray.display());
    }
    start_tray(&dir);
    ilog("快捷方式/托盘已处理，安装流程完成");

    let wps_n = wps_process_count();
    println!("\n------------- 安装完成，下一步 -------------");
    if wps_n > 0 {
        println!(
            "当前检测到 {} 个 wps.exe 进程：新加载项/更新必须完全退出所有 WPS 进程（任务管理器确认无 wps.exe 残留）后重新打开文档才生效。",
            wps_n
        );
    } else {
        println!("当前未检测到 WPS 进程：直接打开 WPS 即可。");
    }
    println!("1. 若 WPS 正在运行，请先完全退出（任务管理器确认无 wps.exe 残留）再重新打开；");
    println!("2. 首次载入会弹「加载项 MathCraftWps 位于 http://127.0.0.1:8799，是否信任」→ 点【确定】；");
    println!("   点完信任后若功能区还没出现【MathCraft】，请完全退出 WPS 再重开一次；");
    println!("3. 功能区出现【MathCraft】→ 点【插入/编辑公式】打开任务窗格；");
    println!("4. 在文档里【单击】公式图片即可载入编辑（双击无效，请用单击）；");
    println!("   改完点【确定】/Enter 原地替换，Ctrl+S 保存文档。");
    println!("5. 桌面「MathCraft」快捷方式或托盘图标（双击）可打开管理界面：更新、诊断、设置与卸载。");
    println!("无窗口命令行（agent 用）：{}（--help 查看用法）", dir.join("mathcraft-cli.exe").display());
    println!("使用说明：{}", dir.join(README_NAME).display());
    println!("卸载：Windows「设置 → 应用 → 已安装的应用」→ MathCraft 公式编辑器；");
    println!("      或运行 {}（也可 MathCraft-Setup-{}.exe --uninstall）", dir.join(UNINSTALL_CMD).display(), VERSION);
    pause_if_needed(silent);
    0
}

/// 卸载清理辅助：把批处理脚本写到 %TEMP% 的 .cmd 文件，再用 `cmd /c <文件>` 运行
/// （用于安装器退出后删除自身/临时副本；脚本写文件可避免 cmd /c 命令行引号转义问题）
fn spawn_delayed_delete(body: &str, tmp: &Path) -> bool {
    let bat = tmp.join(format!("mathcraft-uninst-{}.cmd", std::process::id()));
    if fs::write(&bat, body.as_bytes()).is_err() {
        return false;
    }
    Command::new("cmd.exe")
        .arg("/c")
        .arg(&bat)
        .current_dir(tmp)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn()
        .is_ok()
}

fn uninstall(silent: bool) -> i32 {
    println!("======================================================");
    println!(" MathCraft 公式编辑器 v{}  卸载程序", VERSION);
    println!("======================================================");
    // 卸载目标目录在 main 里已按「--dir → 自身位置 → 已登记 InstallLocation → 默认」解析好（在注销登记之前）；
    // 若登记/传入的是联接（Junction），卸载其指向的真实目录，最后把链接本身也删掉。
    let raw_dir = install_dir();
    let dir = real_path_if_link(&raw_dir);
    let link_to_remove = if dir != raw_dir { Some(raw_dir.clone()) } else { None };
    println!("卸载目录：{}", dir.display());
    stop_service();
    remove_autostart();
    let sc_ok = remove_shortcuts();
    remove_publish_entry();
    unregister_uninstall_entry();
    if sc_ok {
        println!("已删除桌面与开始菜单快捷方式。");
    }
    let cur = env::current_exe().ok();
    if dir.as_os_str().is_empty() || cur.is_none() || fs::canonicalize(&dir).is_err() {
        println!("已停止本地服务、删除开机自启并清理 publish.xml。");
        if let Some(l) = &link_to_remove {
            let _ = fs::remove_dir(l);
        }
        pause_if_needed(silent);
        return 0;
    }
    if !safe_to_purge(&dir) {
        println!(
            "[警告] 目录里没有 MathCraft 程序文件，为安全起见未删除目录：{}（已清理服务/自启/加载项登记）",
            dir.display()
        );
        if let Some(l) = &link_to_remove {
            let _ = fs::remove_dir(l);
        }
        pause_if_needed(silent);
        return 0;
    }
    // 清掉安装目录内容（若当前 exe 正在目录内，先留它自己，退出后由 cmd 延迟删除整个目录）
    let cur_path = cur.unwrap();
    let cur_dir = cur_path.parent().map(|p| p.to_path_buf()).unwrap_or_default();
    let running_inside = fs::canonicalize(&cur_dir).ok() == fs::canonicalize(&dir).ok();
    if let Ok(rd) = fs::read_dir(&dir) {
        for ent in rd.flatten() {
            let p = ent.path();
            if running_inside && p == cur_path {
                continue;
            }
            if p.is_dir() {
                let _ = fs::remove_dir_all(&p);
            } else {
                let _ = fs::remove_file(&p);
            }
        }
    }
    if running_inside {
        // 安装器自身正在安装目录里运行：退出前无法删除自己。
        // 同盘可把自身改名挪到 %TEMP% 后立即删目录，再让批处理延迟删除临时文件；
        // 跨盘（安装目录在 E: 而 %TEMP% 在 C:）无法 rename，则把「删自身 + 删空目录」交给
        // %TEMP% 下的批处理在本进程退出后执行。批处理内容写到 .cmd 文件里再 cmd /c 运行，
        // 避免把带引号的复杂命令行直接塞进 cmd /c 参数时的转义问题。
        let tmp = env::temp_dir();
        let tmp_w = wide(&tmp.to_string_lossy());
        unsafe {
            SetCurrentDirectoryW(tmp_w.as_ptr());
        }
        let tmp_target = tmp.join(format!("MathCraft-Setup-old-{}.tmp", std::process::id()));
        if fs::rename(&cur_path, &tmp_target).is_ok() {
            let _ = fs::remove_dir_all(&dir);
            let body = format!(
                "@echo off\r\nping -n 2 127.0.0.1 >nul\r\nfor /L %%i in (1,1,20) do (\r\n  del /f /q \"{p}\" >nul 2>&1\r\n  if not exist \"{p}\" goto done\r\n  ping -n 2 127.0.0.1 >nul\r\n)\r\n:done\r\ndel /f /q \"%~f0\" >nul 2>&1\r\n",
                p = tmp_target.display()
            );
            let delayed = spawn_delayed_delete(&body, &tmp);
            let tmp_target_w = wide(&tmp_target.to_string_lossy());
            unsafe {
                MoveFileExW(tmp_target_w.as_ptr(), std::ptr::null(), 4); // MOVEFILE_DELAY_UNTIL_REBOOT 兜底
            }
            let _ = delayed;
            println!("已卸载并删除安装目录：{}", dir.display());
        } else {
            let body = format!(
                "@echo off\r\nping -n 2 127.0.0.1 >nul\r\nfor /L %%i in (1,1,40) do (\r\n  del /f /q \"{cur}\" >nul 2>&1\r\n  rmdir \"{dir}\" >nul 2>&1\r\n  if not exist \"{cur}\" goto done\r\n  ping -n 2 127.0.0.1 >nul\r\n)\r\n:done\r\ndel /f /q \"%~f0\" >nul 2>&1\r\n",
                cur = cur_path.display(),
                dir = dir.display()
            );
            if spawn_delayed_delete(&body, &tmp) {
                println!("已卸载：安装目录内容已清理，安装器自身与空目录将在本进程退出后自动删除：{}", dir.display());
            } else {
                println!("已卸载：服务已停止、开机自启与 publish.xml 条目已移除。");
                println!("请手动删除安装目录：{}", dir.display());
            }
        }
    } else {
        let _ = fs::remove_dir_all(&dir);
        println!("已卸载并删除安装目录：{}", dir.display());
    }
    if let Some(l) = &link_to_remove {
        if fs::remove_dir(l).is_ok() {
            println!("已删除安装目录的联接（链接本身）：{}", l.display());
        }
    }
    println!("已移除：本地服务与开机自启、publish.xml 里的 MathCraftWps 条目、系统卸载入口");
    println!("原 WPS 加载项配置备份保留在：{}", publish_dir().join("publish.xml.bak-mathcraft").display());
    pause_if_needed(silent);
    0
}

fn main() {
    unsafe {
        SetConsoleOutputCP(65001);
        SetConsoleCP(65001);
    }
    let args: Vec<String> = env::args().skip(1).collect();
    let silent = args.iter().any(|a| a == "--silent");
    let uninstall_mode = args
        .iter()
        .any(|a| a == "--uninstall" || a == "/uninstall" || a == "-u");
    let started = format!(
        "安装器启动 v{} pid={} 参数={:?} from={} exe={} cwd={}",
        VERSION,
        std::process::id(),
        args,
        env::var("MATHCRAFT_UPDATE_FROM").unwrap_or_default(),
        env::current_exe().map(|p| p.display().to_string()).unwrap_or_default(),
        env::current_dir().map(|p| p.display().to_string()).unwrap_or_default()
    );
    let usage = format!(
        "用法：MathCraft-Setup-{}.exe [--silent] [--dir <安装目录>]    或    MathCraft-Setup-{}.exe --uninstall [--silent]",
        VERSION, VERSION
    );
    let dir_arg = match parse_dir_arg(&args) {
        Ok(v) => v,
        Err(e) => {
            println!("{}", started);
            eprintln!("[错误] {}", e);
            println!("{}", usage);
            std::process::exit(2);
        }
    };
    let cwd = env::current_dir().unwrap_or_default();
    let exe = env::current_exe().unwrap_or_default();
    let default_dir = default_install_dir();
    let registered = reg_get_str(UNINSTALL_KEY, "InstallLocation");
    let code = if uninstall_mode {
        match choose_uninstall_dir(dir_arg.as_deref(), &cwd, &exe, registered.as_deref(), &default_dir) {
            Ok((dir, src)) => {
                set_target_dir(&dir);
                ilog(&started);
                ilog(&format!("卸载目录：{}（来源：{}）", dir.display(), src.label()));
                uninstall(silent)
            }
            Err(e) => {
                println!("{}", started);
                eprintln!("[错误] {}", e);
                println!("{}", usage);
                2
            }
        }
    } else {
        let chosen = choose_install_dir(dir_arg.as_deref(), &cwd, &exe, registered.as_deref(), &default_dir);
        match chosen {
            Ok((dir, src)) => {
                // 指向旧的联接（Junction）时解析到真实目录，避免把登记路径写成链接
                let real = real_path_if_link(&dir);
                let dir = if real != dir {
                    println!("[提示] {} 是链接/联接，实际安装到其指向的目录：{}", dir.display(), real.display());
                    real
                } else {
                    dir
                };
                if let Err(e) = prepare_install_dir(&dir) {
                    println!("{}", started);
                    eprintln!("[错误] {}", e);
                    println!("{}", usage);
                    std::process::exit(1);
                }
                set_target_dir(&dir);
                ilog(&started);
                ilog(&format!("安装目录：{}（来源：{}）", dir.display(), src.label()));
                install(silent)
            }
            Err(e) => {
                println!("{}", started);
                eprintln!("[错误] {}", e);
                println!("{}", usage);
                2
            }
        }
    };
    ilog("安装器退出");
    std::process::exit(code);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sv(args: &[&str]) -> Vec<String> {
        args.iter().map(|s| s.to_string()).collect()
    }

    fn mk(p: &Path) {
        fs::create_dir_all(p).unwrap();
    }

    fn touch(p: &Path) {
        if let Some(par) = p.parent() {
            fs::create_dir_all(par).unwrap();
        }
        fs::write(p, b"x").unwrap();
    }

    #[test]
    fn parse_dir_arg_supports_both_forms_and_rejects_bad_values() {
        assert_eq!(parse_dir_arg(&sv(&[])).unwrap(), None);
        assert_eq!(parse_dir_arg(&sv(&["--silent", "--uninstall"])).unwrap(), None);
        assert_eq!(
            parse_dir_arg(&sv(&["--dir", r"E:\_apps\MathCraft"])).unwrap().as_deref(),
            Some(r"E:\_apps\MathCraft")
        );
        assert_eq!(
            parse_dir_arg(&sv(&["--silent", "--dir", r"E:\a b\MathCraft", "--uninstall"]))
                .unwrap()
                .as_deref(),
            Some(r"E:\a b\MathCraft")
        );
        assert_eq!(
            parse_dir_arg(&sv(&[r"--dir=E:\_apps\MathCraft"])).unwrap().as_deref(),
            Some(r"E:\_apps\MathCraft")
        );
        // 多次 --dir：最后一次生效
        assert_eq!(parse_dir_arg(&sv(&["--dir", r"D:\x", r"--dir=E:\y"])).unwrap().as_deref(), Some(r"E:\y"));
        // 缺值 \ 空值 \ 后面跟的是另一个选项 → 中文报错
        let e1 = parse_dir_arg(&sv(&["--dir"])).unwrap_err();
        assert!(e1.contains("--dir") && e1.contains("路径"), "{}", e1);
        let e2 = parse_dir_arg(&sv(&["--dir", "--silent"])).unwrap_err();
        assert!(e2.contains("--dir"), "{}", e2);
        let e3 = parse_dir_arg(&sv(&["--dir="])).unwrap_err();
        assert!(e3.contains("--dir="), "{}", e3);
        assert!(parse_dir_arg(&sv(&["--dir=   "])).is_err());
    }

    #[test]
    fn resolve_target_path_abs_rel_and_invalid() {
        let cwd = Path::new(r"E:\work\sub");
        assert_eq!(resolve_target_path(r"E:\_apps\MathCraft", cwd).unwrap(), PathBuf::from(r"E:\_apps\MathCraft"));
        assert_eq!(resolve_target_path(r"E:\_apps\MathCraft\", cwd).unwrap(), PathBuf::from(r"E:\_apps\MathCraft"));
        assert_eq!(resolve_target_path(r"E:\apps\x", cwd).unwrap(), PathBuf::from(r"E:\apps\x"));
        assert_eq!(resolve_target_path(r"..\other", cwd).unwrap(), PathBuf::from(r"E:\work\other"));
        assert_eq!(resolve_target_path(r"rel\dir", cwd).unwrap(), PathBuf::from(r"E:\work\sub\rel\dir"));
        assert_eq!(resolve_target_path(r".\a\..\b", cwd).unwrap(), PathBuf::from(r"E:\work\sub\b"));
        // 非法：空、控制字符、Windows 禁用字符、盘符根、盘符相对路径
        assert!(resolve_target_path("   ", cwd).is_err());
        let ctrl = char::from_u32(7).unwrap();
        let bad_ctrl = format!("E:{}bad{}name", ctrl, ctrl);
        assert!(resolve_target_path(&bad_ctrl, cwd).is_err());
        for ch in ['<', '>', '"', '|', '?', '*'] {
            let p = format!(r"E:\bad{}name", ch);
            let e = resolve_target_path(&p, cwd).unwrap_err();
            assert!(e.contains("非法") || e.contains("不允许"), "{}", e);
        }
        let er = resolve_target_path(r"E:\", cwd).unwrap_err();
        assert!(er.contains("根目录"), "{}", er);
        let ed = resolve_target_path(r"E:foo", cwd).unwrap_err();
        assert!(ed.contains("盘符") || ed.contains("完整路径"), "{}", ed);
    }

    #[test]
    fn choose_install_dir_priority() {
        let root = std::env::temp_dir().join(format!("mc_dirsel_inst_{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let custom = root.join("custom").join("MathCraft");
        touch(&custom.join(SERVICE_EXE));
        touch(&custom.join("updates").join("MathCraft-Setup-9.9.9.exe"));
        let default_dir = root.join("default").join("MathCraft");
        let elsewhere = root.join("downloads").join("MathCraft-Setup-9.9.9.exe");
        touch(&elsewhere);
        let reg = custom.to_string_lossy().to_string();
        let cwd = root.clone();

        // 1) 显式 --dir 最优先（即使已有登记目录）
        let (d, s) = choose_install_dir(Some(r"rel\dir"), &cwd, &elsewhere, Some(&reg), &default_dir).unwrap();
        assert_eq!(d, normalize_lexical(&cwd.join(r"rel\dir")));
        assert_eq!(s, DirSource::Explicit);

        // 2) 安装器位于 <dir>\updates\ 且 <dir> 含服务 exe → 自身位置推断（优先于登记）
        let exe_upd = custom.join("updates").join("MathCraft-Setup-9.9.9.exe");
        let (d, s) = choose_install_dir(None, &cwd, &exe_upd, None, &default_dir).unwrap();
        assert_eq!(d, custom);
        assert_eq!(s, DirSource::SelfLocation);

        // 2b) 安装器就在安装目录内（服务 exe 同目录）
        let exe_in = custom.join("MathCraft-Setup-9.9.9.exe");
        let (d, s) = choose_install_dir(None, &cwd, &exe_in, None, &default_dir).unwrap();
        assert_eq!(d, custom);
        assert_eq!(s, DirSource::SelfLocation);

        // 3) 安装器在别处（下载目录），登记了有效 InstallLocation → 沿用登记目录（旧版服务不带 --dir 也能装回原目录）
        let (d, s) = choose_install_dir(None, &cwd, &elsewhere, Some(&reg), &default_dir).unwrap();
        assert_eq!(d, custom);
        assert_eq!(s, DirSource::Registered);

        // 4) 登记目录不存在 \ 不像安装目录 → 默认 %LOCALAPPDATA%\MathCraft
        let missing = root.join("gone").to_string_lossy().to_string();
        let (d, s) = choose_install_dir(None, &cwd, &elsewhere, Some(&missing), &default_dir).unwrap();
        assert_eq!(d, default_dir);
        assert_eq!(s, DirSource::Default);
        let plain = root.join("plain");
        mk(&plain);
        let plain_s = plain.to_string_lossy().to_string();
        let (d, s) = choose_install_dir(None, &cwd, &elsewhere, Some(&plain_s), &default_dir).unwrap();
        assert_eq!(d, default_dir);
        assert_eq!(s, DirSource::Default);

        // 5) 全新安装（无登记、安装器在下载目录）→ 默认目录，保持旧版行为
        let (d, s) = choose_install_dir(None, &cwd, &elsewhere, None, &default_dir).unwrap();
        assert_eq!(d, default_dir);
        assert_eq!(s, DirSource::Default);

        // 6) 无 LOCALAPPDATA（默认目录为空）且无 --dir \ 无登记 → 中文报错
        let e = choose_install_dir(None, &cwd, &elsewhere, None, Path::new("")).unwrap_err();
        assert!(e.contains("--dir"), "{}", e);

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn choose_uninstall_dir_priority_and_safety() {
        let root = std::env::temp_dir().join(format!("mc_dirsel_uninst_{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let custom = root.join("custom").join("mc");
        touch(&custom.join(SERVICE_EXE));
        touch(&custom.join(UNINSTALL_CMD));
        let default_dir = root.join("default").join("MathCraft");
        let elsewhere = root.join("downloads").join("MathCraft-Setup-9.9.9.exe");
        touch(&elsewhere);
        let reg = custom.to_string_lossy().to_string();
        let cwd = root.clone();

        // 1) 显式 --dir
        let (d, s) = choose_uninstall_dir(Some(r"D:\x"), &cwd, &elsewhere, Some(&reg), &default_dir).unwrap();
        assert_eq!(d, PathBuf::from(r"D:\x"));
        assert_eq!(s, DirSource::Explicit);

        // 2) 自身位置（安装目录里的 Setup 副本 \ 卸载 cmd 调的 Setup）
        let exe_in = custom.join("MathCraft-Setup-9.9.9.exe");
        let (d, s) = choose_uninstall_dir(None, &cwd, &exe_in, None, &default_dir).unwrap();
        assert_eq!(d, custom);
        assert_eq!(s, DirSource::SelfLocation);

        // 2b) <dir>\updates\ 里的安装包
        let exe_upd = custom.join("updates").join("MathCraft-Setup-9.9.9.exe");
        let (d, s) = choose_uninstall_dir(None, &cwd, &exe_upd, None, &default_dir).unwrap();
        assert_eq!(d, custom);
        assert_eq!(s, DirSource::SelfLocation);

        // 3) 安装器在别处（如临时目录\下载目录）→ 读已登记的 InstallLocation（自定义目录，不是 LOCALAPPDATA）
        let (d, s) = choose_uninstall_dir(None, &cwd, &elsewhere, Some(&reg), &default_dir).unwrap();
        assert_eq!(d, custom);
        assert_eq!(s, DirSource::Registered);

        // 4) 登记不存在 → 默认；且默认目录里没有 MathCraft 文件时 safe_to_purge=false（不会误删）
        let missing = root.join("gone").to_string_lossy().to_string();
        let (d, s) = choose_uninstall_dir(None, &cwd, &elsewhere, Some(&missing), &default_dir).unwrap();
        assert_eq!(d, default_dir);
        assert_eq!(s, DirSource::Default);
        assert!(!safe_to_purge(&default_dir));

        // 5) 离线 zip 解压出来的下载目录（只有 Setup + cli + 说明）绝不能被当成安装目录
        let zipdir = root.join("offline_zip");
        touch(&zipdir.join("MathCraft-Setup-1.8.5.exe"));
        touch(&zipdir.join("mathcraft-cli.exe"));
        touch(&zipdir.join("使用说明.txt"));
        assert!(!looks_like_uninstall_dir(&zipdir));
        assert!(!safe_to_purge(&zipdir));

        // 6) 真实安装目录可安全清除；盘符根\用户目录不可
        assert!(looks_like_uninstall_dir(&custom));
        assert!(safe_to_purge(&custom));
        if let Some(la) = env::var_os("LOCALAPPDATA") {
            assert!(!safe_to_purge(Path::new(&la)));
        }

        // 7) 有 addon\taskpane.html + Setup 副本（服务\托盘\卸载脚本缺失的残缺安装）也算安装目录
        let broken = root.join("broken");
        touch(&broken.join("addon").join("taskpane.html"));
        touch(&broken.join("MathCraft-Setup-1.8.5.exe"));
        assert!(looks_like_uninstall_dir(&broken));
        assert!(safe_to_purge(&broken));

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn prepare_install_dir_checks_file_conflict_and_writability() {
        let root = std::env::temp_dir().join(format!("mc_prepdir_{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        mk(&root);
        // 被同名文件占用 → 中文报错
        let blocked = root.join("blocked");
        fs::write(&blocked, b"x").unwrap();
        let e = prepare_install_dir(&blocked).unwrap_err();
        assert!(e.contains("占用"), "{}", e);
        // 正常路径：创建目录、探测文件已清理、updates 已建
        let ok = root.join("ok").join("MathCraft");
        prepare_install_dir(&ok).unwrap();
        assert!(ok.is_dir());
        assert!(ok.join("updates").is_dir());
        let leftovers = fs::read_dir(&ok).unwrap().filter(|e| {
            e.as_ref().map(|e| e.file_name().to_string_lossy().starts_with(".mathcraft-write-test")).unwrap_or(false)
        }).count();
        assert_eq!(leftovers, 0);
        let _ = fs::remove_dir_all(&root);
    }
}
