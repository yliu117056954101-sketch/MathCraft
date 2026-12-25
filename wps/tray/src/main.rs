//! MathCraft 托盘与桌面入口（纯 Win32，无第三方 GUI 依赖）
//! - 常驻托盘：双击打开管理界面；右键菜单：打开管理界面 / 打开公式编辑器 / 检查更新 /
//!   诊断与日志 / 打开安装目录 / 退出托盘（不停止后台服务）。
//! - 管理界面/独立编辑器：优先用系统 Edge 的 --app 应用窗口（无地址栏，等价 WebView2/Chromium 渲染），
//!   找不到 Edge 时退回默认浏览器。
//! - 单实例：再次运行 --manage / --pane 会把请求转给已运行的托盘窗口。
//! 用法：mathcraft-tray.exe           后台托盘
//!       mathcraft-tray.exe --manage  打开管理界面（已有托盘则唤起之）
//!       mathcraft-tray.exe --pane    打开独立公式编辑器（预览/排版）
//!       mathcraft-tray.exe --quit    退出托盘图标（服务继续运行）
#![windows_subsystem = "windows"]

use std::ffi::c_void;
use std::io::{Read, Write};
use std::mem::size_of;
use std::net::TcpStream;
use std::os::windows::process::CommandExt;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering};
use std::time::Duration;

type Handle = isize;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const WM_CREATE: u32 = 0x0001;
const WM_DESTROY: u32 = 0x0002;
const WM_CLOSE: u32 = 0x0010;
const WM_COMMAND: u32 = 0x0111;
const WM_CONTEXTMENU: u32 = 0x007B;
const WM_LBUTTONDBLCLK: u32 = 0x0203;
const WM_RBUTTONUP: u32 = 0x0205;
const WM_APP: u32 = 0x8000;
const WM_APP_TRAY: u32 = WM_APP + 1;
const WM_APP_OPEN_MANAGE: u32 = WM_APP + 2;
const WM_APP_OPEN_PANE: u32 = WM_APP + 3;
const WM_APP_OPEN_DIAG: u32 = WM_APP + 4;
const WM_APP_QUIT: u32 = WM_APP + 5;

const NIM_ADD: u32 = 0;
const NIM_DELETE: u32 = 2;
const NIF_MESSAGE: u32 = 0x01;
const NIF_ICON: u32 = 0x02;
const NIF_TIP: u32 = 0x04;

const IMAGE_ICON: u32 = 1;
const LR_LOADFROMFILE: u32 = 0x0010;
const SM_CXSMICON: i32 = 49;
const SM_CYSMICON: i32 = 50;

const MF_STRING: u32 = 0x0000;
const MF_SEPARATOR: u32 = 0x0800;
const TPM_RETURNCMD: u32 = 0x0100;
const TPM_RIGHTBUTTON: u32 = 0x0002;

const MB_OK: u32 = 0x0;
const MB_YESNO: u32 = 0x4;
const MB_ICONINFORMATION: u32 = 0x40;
const MB_ICONQUESTION: u32 = 0x20;
const IDYES: i32 = 6;
const SW_SHOWNORMAL: i32 = 1;

static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);
static TRAY_HWND: AtomicIsize = AtomicIsize::new(0);

#[repr(C)]
struct Point {
    x: i32,
    y: i32,
}

#[repr(C)]
struct Msg {
    hwnd: Handle,
    message: u32,
    wparam: usize,
    lparam: isize,
    time: u32,
    pt: Point,
}

#[repr(C)]
struct WndClassExW {
    cb_size: u32,
    style: u32,
    lpfn_wnd_proc: Option<unsafe extern "system" fn(Handle, u32, usize, isize) -> isize>,
    cb_cls_extra: i32,
    cb_wnd_extra: i32,
    h_instance: Handle,
    h_icon: Handle,
    h_cursor: Handle,
    hbr_background: Handle,
    lpsz_menu_name: *const u16,
    lpsz_class_name: *const u16,
    h_icon_sm: Handle,
}

#[repr(C)]
struct NotifyIconDataW {
    cb_size: u32,
    hwnd: Handle,
    u_id: u32,
    u_flags: u32,
    u_callback_message: u32,
    h_icon: Handle,
    sz_tip: [u16; 128],
    dw_state: u32,
    dw_state_mask: u32,
    sz_info: [u16; 256],
    u_version: u32,
    sz_info_title: [u16; 64],
    dw_info_flags: u32,
    guid_item: [u32; 4],
    h_balloon_icon: Handle,
}

#[link(name = "user32")]
extern "system" {
    fn RegisterClassExW(wc: *const WndClassExW) -> u16;
    fn CreateWindowExW(
        ex_style: u32,
        class_name: *const u16,
        window_name: *const u16,
        style: u32,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        parent: Handle,
        menu: Handle,
        instance: Handle,
        param: *mut c_void,
    ) -> Handle;
    fn DefWindowProcW(hwnd: Handle, msg: u32, wp: usize, lp: isize) -> isize;
    fn GetMessageW(msg: *mut Msg, hwnd: Handle, min: u32, max: u32) -> i32;
    fn TranslateMessage(msg: *const Msg) -> i32;
    fn DispatchMessageW(msg: *const Msg) -> isize;
    fn PostQuitMessage(code: i32);
    fn PostMessageW(hwnd: Handle, msg: u32, wp: usize, lp: isize) -> i32;
    fn FindWindowW(class_name: *const u16, window_name: *const u16) -> Handle;
    fn MessageBoxW(hwnd: Handle, text: *const u16, caption: *const u16, utype: u32) -> i32;
    fn LoadImageW(instance: Handle, name: *const u16, ty: u32, cx: i32, cy: i32, flags: u32) -> Handle;
    fn LoadIconW(instance: Handle, name: *const u16) -> Handle;
    fn GetSystemMetrics(index: i32) -> i32;
    fn CreatePopupMenu() -> Handle;
    fn AppendMenuW(menu: Handle, flags: u32, id: usize, text: *const u16) -> i32;
    fn TrackPopupMenu(menu: Handle, flags: u32, x: i32, y: i32, reserved: i32, hwnd: Handle, rect: *const c_void) -> i32;
    fn DestroyMenu(menu: Handle) -> i32;
    fn SetForegroundWindow(hwnd: Handle) -> i32;
    fn GetCursorPos(pt: *mut Point) -> i32;
    fn RegisterWindowMessageW(name: *const u16) -> u32;
}

#[link(name = "shell32")]
extern "system" {
    fn Shell_NotifyIconW(msg: u32, data: *const NotifyIconDataW) -> i32;
    fn ShellExecuteW(
        hwnd: Handle,
        op: *const u16,
        file: *const u16,
        params: *const u16,
        dir: *const u16,
        show: i32,
    ) -> Handle;
}

#[link(name = "kernel32")]
extern "system" {
    fn GetModuleHandleW(name: *const u16) -> Handle;
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn copy_wide(dst: &mut [u16], s: &str) {
    let w: Vec<u16> = s.encode_utf16().collect();
    let n = w.len().min(dst.len().saturating_sub(1));
    dst[..n].copy_from_slice(&w[..n]);
    dst[n] = 0;
}

fn app_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."))
}

fn service_exe_candidates() -> Vec<PathBuf> {
    let mut v = vec![app_dir().join("mathcraft-service.exe")];
    if let Ok(la) = std::env::var("LOCALAPPDATA") {
        v.push(PathBuf::from(la).join("MathCraft").join("mathcraft-service.exe"));
    }
    v
}

fn icon_path() -> Option<PathBuf> {
    let cands = [
        app_dir().join("addon").join("images").join("mathcraft.ico"),
        app_dir().join("mathcraft.ico"),
    ];
    cands.into_iter().find(|p| p.is_file())
}

fn service_alive() -> bool {
    let addr = match "127.0.0.1:8799".parse() {
        Ok(a) => a,
        Err(_) => return false,
    };
    TcpStream::connect_timeout(&addr, Duration::from_millis(400)).is_ok()
}

fn ensure_service() {
    if service_alive() {
        return;
    }
    if let Some(svc) = service_exe_candidates().into_iter().find(|p| p.is_file()) {
        let mut cmd = Command::new(&svc);
        cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        if let Some(d) = svc.parent() {
            cmd.current_dir(d);
        }
        cmd.creation_flags(CREATE_NO_WINDOW);
        let _ = cmd.spawn();
        for _ in 0..25 {
            std::thread::sleep(Duration::from_millis(200));
            if service_alive() {
                break;
            }
        }
    }
}

fn msedge_path() -> Option<PathBuf> {
    let mut cands: Vec<PathBuf> = Vec::new();
    if let Ok(pf) = std::env::var("ProgramFiles(x86)") {
        cands.push(PathBuf::from(pf).join("Microsoft/Edge/Application/msedge.exe"));
    }
    if let Ok(pf) = std::env::var("ProgramFiles") {
        cands.push(PathBuf::from(pf).join("Microsoft/Edge/Application/msedge.exe"));
    }
    if let Ok(la) = std::env::var("LOCALAPPDATA") {
        cands.push(PathBuf::from(la).join("Microsoft/Edge/Application/msedge.exe"));
    }
    cands.into_iter().find(|p| p.is_file())
}

/// 优先用 Edge 的 --app 应用窗口（独立窗口、无地址栏）；否则用默认浏览器打开。
/// 使用 MathCraft 专属 user-data-dir（不混用用户日常 Edge 配置/会话，窗口尺寸才可靠生效）。
fn open_url(url: &str, width: u32, height: u32, profile: &str) {
    ensure_service();
    if let Some(edge) = msedge_path() {
        let mut cmd = Command::new(edge);
        let mut args = vec![
            format!("--app={}", url),
            format!("--window-size={},{}", width, height),
            "--no-first-run".to_string(),
            "--no-default-browser-check".to_string(),
            "--disable-extensions".to_string(),
            "--disable-sync".to_string(),
            "--disable-background-networking".to_string(),
            "--disable-features=msEdgeOnRamp,msEdgeFRE,msEdgeSyncPromo,msEdgeSidebarV2".to_string(),
        ];
        if let Ok(la) = std::env::var("LOCALAPPDATA") {
            let dir = PathBuf::from(la).join("MathCraft").join(profile);
            let _ = std::fs::create_dir_all(&dir);
            args.push(format!("--user-data-dir={}", dir.display()));
        }
        cmd.args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if cmd.spawn().is_ok() {
            return;
        }
    }
    // 回退：默认浏览器
    let op = wide("open");
    let u = wide(url);
    unsafe {
        ShellExecuteW(0, op.as_ptr(), u.as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL);
    }
}

const MANAGE_URL: &str = "http://127.0.0.1:8799/manage.html";
const PANE_URL: &str = "http://127.0.0.1:8799/taskpane.html?standalone=1";

fn open_manage() {
    open_url(MANAGE_URL, 1000, 880, "edge-profile-manage");
}
fn open_pane() {
    open_url(PANE_URL, 500, 880, "edge-profile-pane");
}
fn open_diag() {
    open_url("http://127.0.0.1:8799/manage.html#diag", 1000, 880, "edge-profile-manage");
}

fn open_install_dir() {
    let dir = app_dir();
    let mut cmd = Command::new("explorer.exe");
    cmd.arg(&dir).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    let _ = cmd.spawn();
}

fn http_call(method: &str, path: &str, body: &str) -> Result<String, String> {
    let addr = "127.0.0.1:8799".parse().map_err(|_| "地址解析失败".to_string())?;
    let mut s = TcpStream::connect_timeout(&addr, Duration::from_millis(800))
        .map_err(|_| "本地服务未运行".to_string())?;
    let _ = s.set_read_timeout(Some(Duration::from_secs(40)));
    let _ = s.set_write_timeout(Some(Duration::from_secs(5)));
    let req = format!(
        "{} {} HTTP/1.0\r\nHost: 127.0.0.1:8799\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        method,
        path,
        body.as_bytes().len(),
        body
    );
    s.write_all(req.as_bytes()).map_err(|e| format!("请求失败：{}", e))?;
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).map_err(|e| format!("读取响应失败：{}", e))?;
    let text = String::from_utf8_lossy(&raw).to_string();
    match text.split_once("\r\n\r\n") {
        Some((_, b)) => Ok(b.trim().to_string()),
        None => Err("服务响应异常".to_string()),
    }
}

fn check_update_dialog(hwnd: Handle) {
    ensure_service();
    let title = wide("MathCraft 检查更新");
    match http_call("POST", "/update/check", "{}") {
        Ok(txt) => match serde_json::from_str::<serde_json::Value>(&txt) {
            Ok(v) => {
                let current = v.get("current").and_then(|x| x.as_str()).unwrap_or("?");
                let latest = v.get("latest").and_then(|x| x.as_str()).unwrap_or("—");
                let msg = v.get("message").and_then(|x| x.as_str()).unwrap_or("");
                let has = v.get("hasUpdate").and_then(|x| x.as_bool()).unwrap_or(false);
                let text = format!("当前版本：v{}\n最新版本：v{}\n\n{}", current, latest, msg);
                let t = wide(&text);
                unsafe {
                    MessageBoxW(hwnd, t.as_ptr(), title.as_ptr(), MB_OK | MB_ICONINFORMATION);
                }
                if has {
                    let ask = wide("发现新版本，是否打开管理界面进行下载/更新？");
                    let r = unsafe {
                        MessageBoxW(hwnd, ask.as_ptr(), title.as_ptr(), MB_YESNO | MB_ICONQUESTION)
                    };
                    if r == IDYES {
                        open_manage();
                    }
                }
            }
            Err(_) => {
                let t = wide(&format!("无法解析服务返回：{}", txt.chars().take(200).collect::<String>()));
                unsafe {
                    MessageBoxW(hwnd, t.as_ptr(), title.as_ptr(), MB_OK | MB_ICONINFORMATION);
                }
            }
        },
        Err(e) => {
            let t = wide(&format!("检查更新失败：{}", e));
            unsafe {
                MessageBoxW(hwnd, t.as_ptr(), title.as_ptr(), MB_OK | MB_ICONINFORMATION);
            }
        }
    }
}

fn is_icon_big(hwnd: Handle) -> bool {
    let _ = hwnd;
    false
}

unsafe fn add_tray(hwnd: Handle) -> bool {
    let mut nid: NotifyIconDataW = std::mem::zeroed();
    nid.cb_size = size_of::<NotifyIconDataW>() as u32;
    nid.hwnd = hwnd;
    nid.u_id = 1;
    nid.u_flags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    nid.u_callback_message = WM_APP_TRAY;
    let cx = GetSystemMetrics(SM_CXSMICON);
    let cy = GetSystemMetrics(SM_CYSMICON);
    let mut hicon: Handle = 0;
    if let Some(p) = icon_path() {
        let w = wide(&p.to_string_lossy());
        hicon = LoadImageW(0, w.as_ptr(), IMAGE_ICON, cx, cy, LR_LOADFROMFILE);
    }
    if hicon == 0 {
        hicon = LoadIconW(0, 32512 as *const u16); // IDI_APPLICATION
    }
    nid.h_icon = hicon;
    copy_wide(&mut nid.sz_tip, "MathCraft 公式编辑器（双击打开管理界面）");
    let _ = is_icon_big(hwnd);
    Shell_NotifyIconW(NIM_ADD, &nid) != 0
}

unsafe fn remove_tray(hwnd: Handle) {
    let mut nid: NotifyIconDataW = std::mem::zeroed();
    nid.cb_size = size_of::<NotifyIconDataW>() as u32;
    nid.hwnd = hwnd;
    nid.u_id = 1;
    Shell_NotifyIconW(NIM_DELETE, &nid);
}

const CMD_MANAGE: usize = 1001;
const CMD_PANE: usize = 1002;
const CMD_CHECK: usize = 1003;
const CMD_DIAG: usize = 1004;
const CMD_DIR: usize = 1005;
const CMD_QUIT: usize = 1006;

unsafe fn handle_command(hwnd: Handle, cmd: usize) {
    match cmd {
        CMD_MANAGE => open_manage(),
        CMD_PANE => open_pane(),
        CMD_CHECK => check_update_dialog(hwnd),
        CMD_DIAG => open_diag(),
        CMD_DIR => open_install_dir(),
        CMD_QUIT => {
            remove_tray(hwnd);
            PostQuitMessage(0);
        }
        _ => {}
    }
}

unsafe fn show_menu(hwnd: Handle) {
    let menu = CreatePopupMenu();
    if menu == 0 {
        return;
    }
    let add = |flags: u32, id: usize, label: &str| {
        let w = wide(label);
        AppendMenuW(menu, flags, id, w.as_ptr());
    };
    add(MF_STRING, CMD_MANAGE, "打开管理界面");
    add(MF_STRING, CMD_PANE, "打开公式编辑器（独立预览）");
    add(MF_SEPARATOR, 0, "");
    add(MF_STRING, CMD_CHECK, "检查更新…");
    add(MF_STRING, CMD_DIAG, "诊断与日志");
    add(MF_STRING, CMD_DIR, "打开安装目录");
    add(MF_SEPARATOR, 0, "");
    add(MF_STRING, CMD_QUIT, "退出托盘（服务继续运行）");
    let mut pt = Point { x: 0, y: 0 };
    GetCursorPos(&mut pt);
    SetForegroundWindow(hwnd);
    let cmd = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, pt.x, pt.y, 0, hwnd, std::ptr::null());
    PostMessageW(hwnd, 0, 0, 0);
    DestroyMenu(menu);
    if cmd > 0 {
        handle_command(hwnd, cmd as usize);
    }
}

unsafe extern "system" fn wnd_proc(hwnd: Handle, msg: u32, wp: usize, lp: isize) -> isize {
    let tb = TASKBAR_CREATED.load(Ordering::SeqCst);
    if tb != 0 && msg == tb {
        add_tray(hwnd);
        return 0;
    }
    match msg {
        WM_CREATE => {
            TRAY_HWND.store(hwnd, Ordering::SeqCst);
            add_tray(hwnd);
            0
        }
        WM_APP_TRAY => {
            let ev = (lp as u32) & 0xFFFF;
            match ev {
                WM_RBUTTONUP | WM_CONTEXTMENU => show_menu(hwnd),
                WM_LBUTTONDBLCLK => open_manage(),
                _ => {}
            }
            0
        }
        WM_APP_OPEN_MANAGE => {
            open_manage();
            0
        }
        WM_APP_OPEN_PANE => {
            open_pane();
            0
        }
        WM_APP_OPEN_DIAG => {
            open_diag();
            0
        }
        WM_APP_QUIT => {
            remove_tray(hwnd);
            PostQuitMessage(0);
            0
        }
        WM_COMMAND => {
            handle_command(hwnd, wp & 0xFFFF);
            0
        }
        WM_CLOSE => {
            // 关闭托盘窗口不退出？保持图标后台；只有菜单退出才 PostQuitMessage
            0
        }
        WM_DESTROY => {
            remove_tray(hwnd);
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let want_manage = args.iter().any(|a| a == "--manage");
    let want_pane = args.iter().any(|a| a == "--pane");
    let want_diag = args.iter().any(|a| a == "--diag");
    let want_quit = args.iter().any(|a| a == "--quit");

    let class = wide("MathCraftTrayWnd");
    let title = wide("MathCraft");
    unsafe {
        let existing = FindWindowW(class.as_ptr(), title.as_ptr());
        if existing != 0 {
            if want_manage {
                PostMessageW(existing, WM_APP_OPEN_MANAGE, 0, 0);
            } else if want_pane {
                PostMessageW(existing, WM_APP_OPEN_PANE, 0, 0);
            } else if want_diag {
                PostMessageW(existing, WM_APP_OPEN_DIAG, 0, 0);
            } else if want_quit {
                PostMessageW(existing, WM_APP_QUIT, 0, 0);
            }
            return;
        }
        TASKBAR_CREATED.store(RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()), Ordering::SeqCst);
        let hinst = GetModuleHandleW(std::ptr::null());
        let mut hicon: Handle = 0;
        if let Some(p) = icon_path() {
            let w = wide(&p.to_string_lossy());
            hicon = LoadImageW(0, w.as_ptr(), IMAGE_ICON, 32, 32, LR_LOADFROMFILE);
        }
        let wc = WndClassExW {
            cb_size: size_of::<WndClassExW>() as u32,
            style: 0,
            lpfn_wnd_proc: Some(wnd_proc),
            cb_cls_extra: 0,
            cb_wnd_extra: 0,
            h_instance: hinst,
            h_icon: hicon,
            h_cursor: 0,
            hbr_background: 0,
            lpsz_menu_name: std::ptr::null(),
            lpsz_class_name: class.as_ptr(),
            h_icon_sm: hicon,
        };
        RegisterClassExW(&wc);
        let hwnd = CreateWindowExW(
            0,
            class.as_ptr(),
            title.as_ptr(),
            0,
            0,
            0,
            0,
            0,
            0,
            0,
            hinst,
            std::ptr::null_mut(),
        );
        if hwnd == 0 {
            return;
        }
        if want_manage {
            open_manage();
        } else if want_pane {
            open_pane();
        } else if want_diag {
            open_diag();
        }
        let mut msg: Msg = std::mem::zeroed();
        while GetMessageW(&mut msg, 0, 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}
