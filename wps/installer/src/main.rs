//! MathCraft 离线安装/卸载器（单文件 exe，内嵌加载项与本地服务）
//! 安装：把文件解到 %LOCALAPPDATA%\MathCraft，写 publish.xml、注册 HKCU 开机自启并启动本地服务；
//! 并自动迁移旧版 FormulaPad（清理旧入口、旧自启项与旧目录）。
//! 卸载：MathCraft-Setup-1.5.16.exe --uninstall（或 Windows 设置→应用→已安装的应用）
#![windows_subsystem = "console"]

mod payload_files;
use payload_files::PAYLOAD;

use std::env;
use std::fs;
use std::io::{ErrorKind, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Mutex;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const APP_NAME: &str = "MathCraft";
const VERSION: &str = "1.5.16";
const SERVICE_EXE: &str = "mathcraft-service.exe";
const TRAY_EXE: &str = "mathcraft-tray.exe";
const SETUP_EXE: &str = "MathCraft-Setup-1.5.16.exe";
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

/// 安装日志：同时打印到 stdout 与追加写入 %LOCALAPPDATA%\MathCraft\updates\install.log（带时间戳）。
/// 由更新服务拉起时 stdout 可能不可见，install.log 是事后定位的关键（服务也会把原始 stdout/stderr
/// 重定向到 见 service 的 spawn_installer）。
fn ilog(msg: &str) {
    let line = format!("[{}] [install] {}", now_hms_ms(), msg);
    println!("{}", line);
    let p = install_dir().join("updates").join("install.log");
    if let Some(par) = p.parent() {
        let _ = fs::create_dir_all(par);
    }
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(&p) {
        let _ = writeln!(f, "{}", line);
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
}

const HKEY_CURRENT_USER: isize = 0x8000_0001u32 as i32 as isize;
const KEY_SET_VALUE: u32 = 0x0002;
const REG_SZ: u32 = 1;
const REG_DWORD: u32 = 4;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn env_dir(key: &str) -> PathBuf {
    PathBuf::from(env::var_os(key).unwrap_or_default())
}
fn install_dir() -> PathBuf {
    env_dir("LOCALAPPDATA").join(APP_NAME)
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

fn install(silent: bool) {
    println!("======================================================");
    println!(" MathCraft 公式编辑器 · WPS 文字加载项  安装程序 v{}", VERSION);
    println!("======================================================");

    let dir = install_dir();
    if dir.as_os_str().is_empty() {
        ilog("[错误] 找不到 LOCALAPPDATA 环境变量，无法确定安装目录。");
        println!("[错误] 找不到 LOCALAPPDATA 环境变量，无法确定安装目录。");
        pause_if_needed(silent);
        return;
    }
    ilog(&format!("安装目录：{}", dir.display()));
    println!("安装目录：{}", dir.display());
    if let Err(e) = fs::create_dir_all(&dir) {
        ilog(&format!("[错误] 创建安装目录失败：{}", e));
        println!("[错误] 创建安装目录失败：{}", e);
        pause_if_needed(silent);
        return;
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
            return;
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
            return;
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
            return;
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
}

fn uninstall(silent: bool) {
    println!("======================================================");
    println!(" MathCraft 公式编辑器 v{}  卸载程序", VERSION);
    println!("======================================================");
    stop_service();
    remove_autostart();
    let sc_ok = remove_shortcuts();
    remove_publish_entry();
    unregister_uninstall_entry();
    if sc_ok {
        println!("已删除桌面与开始菜单快捷方式。");
    }
    let dir = install_dir();
    let cur = env::current_exe().ok();
    if cur.is_none() || fs::canonicalize(&dir).is_err() {
        println!("已停止本地服务、删除开机自启并清理 publish.xml。");
        pause_if_needed(silent);
        return;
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
        // 安装器自己正在安装目录里运行：先切走工作目录，把自身改名移到临时目录，
        // 这样安装目录可立即删除；临时里的旧 exe 尝试退出后删除/重启后删除。
        let tmp = env::temp_dir();
        let tmp_w = wide(&tmp.to_string_lossy());
        unsafe {
            SetCurrentDirectoryW(tmp_w.as_ptr());
        }
        let tmp_target = tmp.join(format!("MathCraft-Setup-old-{}.tmp", std::process::id()));
        if fs::rename(&cur_path, &tmp_target).is_ok() {
            let _ = fs::remove_dir_all(&dir);
            let _ = Command::new("cmd")
                .args(["/c", &format!("ping -n 2 127.0.0.1 >nul & del /f /q \"{}\"", tmp_target.display())])
                .current_dir(&tmp)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .creation_flags(CREATE_NO_WINDOW)
                .spawn();
            let tmp_target_w = wide(&tmp_target.to_string_lossy());
            unsafe {
                MoveFileExW(tmp_target_w.as_ptr(), std::ptr::null(), 4); // MOVEFILE_DELAY_UNTIL_REBOOT
            }
            println!("已卸载并删除安装目录：{}", dir.display());
        } else {
            println!("已卸载：服务已停止、开机自启与 publish.xml 条目已移除。");
            println!("请手动删除安装目录：{}", dir.display());
        }
    } else {
        let _ = fs::remove_dir_all(&dir);
        println!("已卸载并删除安装目录：{}", dir.display());
    }
    println!("已移除：本地服务与开机自启、publish.xml 里的 MathCraftWps 条目、系统卸载入口");
    println!("原 WPS 加载项配置备份保留在：{}", publish_dir().join("publish.xml.bak-mathcraft").display());
    pause_if_needed(silent);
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
    ilog(&format!(
        "安装器启动 v{} pid={} 参数={:?} from={} exe={} cwd={}",
        VERSION,
        std::process::id(),
        args,
        env::var("MATHCRAFT_UPDATE_FROM").unwrap_or_default(),
        env::current_exe().map(|p| p.display().to_string()).unwrap_or_default(),
        env::current_dir().map(|p| p.display().to_string()).unwrap_or_default()
    ));
    if uninstall_mode {
        uninstall(silent);
    } else {
        install(silent);
    }
    ilog("安装器退出");
}
