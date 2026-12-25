//! MathCraft 本地服务：为 WPS 加载项提供静态资源（addon/）、插图上传（/upload-png）
//! 与临时图片访问（/tmp/*.png），以及自动更新接口（/update/*）、加载诊断（/diag），
//! 仅监听 127.0.0.1:8799。
//! 纯 std + serde_json；更新联网走内置 HTTP 客户端（net 模块，不依赖系统 curl）。
#![windows_subsystem = "windows"]

mod diag;
mod net;
mod update;

use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[cfg(windows)]
use std::os::windows::process::CommandExt;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const PORT: u16 = 8799;
const MAX_HEADER: usize = 64 * 1024;
const MAX_BODY: usize = 40 * 1024 * 1024;

fn base_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."))
}

fn log(msg: &str) {
    let dir = base_dir();
    let p = dir.join("service.log");
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    if let Ok(meta) = fs::metadata(&p) {
        if meta.len() > 128 * 1024 {
            let _ = fs::remove_file(&p);
        }
    }
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(&p) {
        let _ = writeln!(f, "[{}] {}", now, msg);
    }
}

fn mime_of(path: &str) -> &'static str {
    let p = path.to_ascii_lowercase();
    if p.ends_with(".html") || p.ends_with(".htm") {
        "text/html; charset=utf-8"
    } else if p.ends_with(".js") || p.ends_with(".mjs") {
        "application/javascript; charset=utf-8"
    } else if p.ends_with(".css") {
        "text/css; charset=utf-8"
    } else if p.ends_with(".wasm") {
        "application/wasm"
    } else if p.ends_with(".json") {
        "application/json; charset=utf-8"
    } else if p.ends_with(".xml") {
        "application/xml; charset=utf-8"
    } else if p.ends_with(".png") {
        "image/png"
    } else if p.ends_with(".svg") {
        "image/svg+xml"
    } else if p.ends_with(".ico") {
        "image/x-icon"
    } else {
        "application/octet-stream"
    }
}

fn send(stream: &mut TcpStream, status: &str, ctype: &str, body: &[u8]) {
    let head = format!(
        "HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n",
        status,
        ctype,
        body.len()
    );
    let _ = stream.write_all(head.as_bytes());
    if !body.is_empty() {
        let _ = stream.write_all(body);
    }
    let _ = stream.flush();
}

fn send_attachment(stream: &mut TcpStream, status: &str, ctype: &str, filename: &str, body: &[u8]) {
    let head = format!(
        "HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nContent-Disposition: attachment; filename=\"{}\"\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n",
        status,
        ctype,
        body.len(),
        filename
    );
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
}

fn crc32(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            crc = if crc & 1 != 0 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

/// 生成纯存储（不压缩）ZIP：服务端自己打包诊断包，不依赖子进程/外部 cli
fn zip_stored(files: &[(&str, Vec<u8>)]) -> Vec<u8> {
    let mut out: Vec<u8> = Vec::new();
    let mut central: Vec<u8> = Vec::new();
    let dos_time: u16 = 0;
    let dos_date: u16 = 0x0021; // 1980-01-01
    for (name, data) in files {
        let name_b = name.as_bytes();
        let crc = crc32(data);
        let offset = out.len() as u32;
        // local file header
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0x0800u16.to_le_bytes()); // UTF-8 文件名
        out.extend_from_slice(&0u16.to_le_bytes()); // stored
        out.extend_from_slice(&dos_time.to_le_bytes());
        out.extend_from_slice(&dos_date.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(name_b.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name_b);
        out.extend_from_slice(data);
        // central directory entry
        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&0x0800u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&dos_time.to_le_bytes());
        central.extend_from_slice(&dos_date.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&(data.len() as u32).to_le_bytes());
        central.extend_from_slice(&(data.len() as u32).to_le_bytes());
        central.extend_from_slice(&(name_b.len() as u16).to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes()); // extra
        central.extend_from_slice(&0u16.to_le_bytes()); // comment
        central.extend_from_slice(&0u16.to_le_bytes()); // disk
        central.extend_from_slice(&0u16.to_le_bytes()); // internal attrs
        central.extend_from_slice(&0u32.to_le_bytes()); // external attrs
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name_b);
    }
    let cd_offset = out.len() as u32;
    let cd_size = central.len() as u32;
    out.extend_from_slice(&central);
    // end of central directory
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&(files.len() as u16).to_le_bytes());
    out.extend_from_slice(&(files.len() as u16).to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

fn diag_summary_text(d: &serde_json::Value) -> String {
    let mut l: Vec<String> = Vec::new();
    let s = |k: &str| d.get(k).and_then(|v| v.as_str()).unwrap_or("").to_string();
    let n = |k: &str| d.get(k).and_then(|v| v.as_i64()).unwrap_or(0);
    l.push(format!("MathCraft 诊断包（服务 v{}）", env!("CARGO_PKG_VERSION")));
    l.push(format!("加载状态：{} ({})", s("addonState"), if d.get("addonLoaded").and_then(|v| v.as_bool()).unwrap_or(false) { "已加载" } else { "未加载/未知" }));
    if !s("addonLoadedHint").is_empty() {
        l.push(format!("提示：{}", s("addonLoadedHint")));
    }
    l.push(format!("WPS 进程：{} 个（有窗口 {}，疑似残留 {}）", n("wpsProcessCount"), n("wpsVisibleCount"), n("wpsResidualCount")));
    if let Some(procs) = d.get("wpsProcesses").and_then(|v| v.as_array()) {
        for p in procs {
            l.push(format!(
                "  pid={} 启动时间={} 有窗口={} 残留={}",
                p.get("pid").and_then(|v| v.as_u64()).unwrap_or(0),
                p.get("startedAt").and_then(|v| v.as_i64()).unwrap_or(0),
                p.get("hasWindow").and_then(|v| v.as_bool()).unwrap_or(false),
                p.get("residual").and_then(|v| v.as_bool()).unwrap_or(false)
            ));
        }
    }
    l.push(format!("最近 ribbon.xml 请求：{}", n("lastRibbonRequestAt")));
    l.push(format!("最近 addon 请求：{}；累计 {} 次", n("lastAddonRequestAt"), n("addonRequestCount")));
    if let Some(px) = d.get("publishXml") {
        l.push(format!("publish.xml：exists={} MathCraftWps={} localUrl={}", px.get("exists").and_then(|v| v.as_bool()).unwrap_or(false), px.get("hasMathCraftWps").and_then(|v| v.as_bool()).unwrap_or(false), px.get("hasLocalUrl").and_then(|v| v.as_bool()).unwrap_or(false)));
    }
    if let Some(ax) = d.get("authAddin") {
        l.push(format!("authaddin.json：{}", ax.to_string()));
    }
    l.push(format!("安装目录：{}", s("baseDir")));
    l.push(String::new());
    l.push("更多信息见 diag.json / service.log；也可运行 mathcraft-cli doctor 查看人话结论。".to_string());
    l.join("\r\n")
}

/// 生成诊断包 zip 字节（服务端原生打包，不依赖外部进程）
fn build_diag_zip() -> Result<Vec<u8>, String> {
    let base = base_dir();
    let snap = diag::snapshot_json();
    let data_dir = snap
        .get("baseDir")
        .and_then(|v| v.as_str())
        .map(PathBuf::from)
        .unwrap_or_else(|| base.clone());
    let mut files: Vec<(&str, Vec<u8>)> = Vec::new();
    files.push(("summary.txt", diag_summary_text(&snap).into_bytes()));
    files.push(("diag.json", serde_json::to_string_pretty(&snap).unwrap_or_else(|_| snap.to_string()).into_bytes()));
    for (real, entry) in [("service.log", "service.log"), ("update.json", "update.json")] {
        if let Ok(b) = fs::read(data_dir.join(real)) {
            files.push((entry, b));
        }
    }
    let appdata = std::env::var("APPDATA").unwrap_or_default();
    let jsdir = PathBuf::from(appdata).join("kingsoft").join("wps").join("jsaddons");
    for (real, entry) in [("publish.xml", "publish.xml"), ("authaddin.json", "authaddin.json")] {
        if let Ok(b) = fs::read(jsdir.join(real)) {
            files.push((entry, b));
        }
    }
    let mut tl = String::new();
    if let Some(procs) = snap.get("wpsProcesses").and_then(|v| v.as_array()) {
        for p in procs {
            tl.push_str(&format!(
                "wps.exe pid={} startedAt={} hasWindow={} residual={}\r\n",
                p.get("pid").and_then(|v| v.as_u64()).unwrap_or(0),
                p.get("startedAt").and_then(|v| v.as_i64()).unwrap_or(0),
                p.get("hasWindow").and_then(|v| v.as_bool()).unwrap_or(false),
                p.get("residual").and_then(|v| v.as_bool()).unwrap_or(false)
            ));
        }
    }
    if tl.is_empty() {
        tl.push_str("(no wps.exe)\r\n");
    }
    files.push(("wps_tasklist.txt", tl.into_bytes()));
    let meta = format!(
        "{{\"serviceVersion\":\"{}\",\"generatedBy\":\"mathcraft-service /diag/zip\",\"baseDir\":\"{}\"}}",
        env!("CARGO_PKG_VERSION"),
        data_dir.display().to_string().replace('\\', "\\\\")
    );
    files.push(("meta.json", meta.into_bytes()));
    Ok(zip_stored(&files))
}

/// 找到安装目录里的卸载程序（MathCraft-Setup-<ver>.exe，取版本名最大的）
fn find_setup_exe(dir: &Path) -> Option<PathBuf> {
    let cur = dir.join(format!("MathCraft-Setup-{}.exe", env!("CARGO_PKG_VERSION")));
    if cur.is_file() {
        return Some(cur);
    }
    let rd = fs::read_dir(dir).ok()?;
    let mut best: Option<PathBuf> = None;
    for ent in rd.flatten() {
        let name = ent.file_name().to_string_lossy().to_string();
        if name.starts_with("MathCraft-Setup-") && name.ends_with(".exe") {
            if best.as_ref().map(|b| name > b.file_name().unwrap().to_string_lossy().to_string()).unwrap_or(true) {
                best = Some(ent.path());
            }
        }
    }
    best
}

fn send_status(stream: &mut TcpStream, status: &str) {
    let head = format!("HTTP/1.1 {}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n", status);
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.flush();
}

fn status_for(status: u16) -> &'static str {
    match status {
        200 => "200 OK",
        204 => "204 No Content",
        400 => "400 Bad Request",
        403 => "403 Forbidden",
        404 => "404 Not Found",
        405 => "405 Method Not Allowed",
        413 => "413 Payload Too Large",
        500 => "500 Internal Server Error",
        _ => "200 OK",
    }
}

fn safe_rel_path(raw: &str) -> Option<Vec<String>> {
    // raw 已去掉前导 '/' 和 query；拒绝含 .. / 反向斜杠 / 控制字符的路径
    let decoded_hash = raw.rsplit('/').next().unwrap_or("").split('#').next().unwrap_or("");
    let _ = decoded_hash;
    let mut parts = Vec::new();
    for seg in raw.split('/') {
        if seg.is_empty() || seg == "." {
            continue;
        }
        if seg == ".." || seg.contains('\\') || seg.contains(':') || seg.contains('\0') {
            return None;
        }
        parts.push(seg.to_string());
    }
    if parts.is_empty() {
        return None;
    }
    Some(parts)
}

fn b64_decode(input: &str) -> Option<Vec<u8>> {
    let bytes: Vec<u8> = input.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    let mut out = Vec::with_capacity(bytes.len() * 3 / 4 + 3);
    let mut buf: u32 = 0;
    let mut bits: u32 = 0;
    for &c in &bytes {
        let v: u32 = match c {
            b'A'..=b'Z' => (c - b'A') as u32,
            b'a'..=b'z' => (c - b'a' + 26) as u32,
            b'0'..=b'9' => (c - b'0' + 52) as u32,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' => break,
            _ => return None,
        };
        buf = (buf << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xff) as u8);
        }
    }
    Some(out)
}

fn header_value(headers: &str, name: &str) -> Option<String> {
    let lname = name.to_ascii_lowercase();
    for line in headers.lines() {
        if let Some((k, v)) = line.split_once(':') {
            if k.trim().to_ascii_lowercase() == lname {
                return Some(v.trim().to_string());
            }
        }
    }
    None
}

fn now_id() -> String {
    let ms = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let r = (ms as u64).wrapping_mul(2654435761) % 1_000_000;
    format!("{}_{}", ms, r)
}

fn cleanup_tmp(tmp: &Path) {
    let now = SystemTime::now();
    if let Ok(rd) = fs::read_dir(tmp) {
        for ent in rd.flatten() {
            let p = ent.path();
            if let Ok(meta) = ent.metadata() {
                if let Ok(m) = meta.modified() {
                    if let Ok(age) = now.duration_since(m) {
                        if age.as_secs() > 24 * 3600 {
                            let _ = fs::remove_file(&p);
                        }
                    }
                }
            }
        }
    }
}

fn handle(mut stream: TcpStream, addon_dir: PathBuf, tmp_dir: PathBuf, host_default: String) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(15)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(15)));

    // 读头部
    let mut buf: Vec<u8> = Vec::with_capacity(4096);
    let mut tmp = [0u8; 4096];
    let hdr_end;
    loop {
        if let Some(pos) = find_head_end(&buf) {
            hdr_end = pos;
            break;
        }
        if buf.len() > MAX_HEADER {
            send_status(&mut stream, status_for(400));
            return;
        }
        match stream.read(&mut tmp) {
            Ok(0) => return,
            Ok(n) => buf.extend_from_slice(&tmp[..n]),
            Err(_) => return,
        }
    }
    let head = String::from_utf8_lossy(&buf[..hdr_end]).to_string();
    let body_start = hdr_end + 4;
    let first = head.lines().next().unwrap_or("");
    let mut it = first.split_whitespace();
    let method = it.next().unwrap_or("");
    let target = it.next().unwrap_or("/");
    if method.is_empty() || !target.starts_with('/') {
        send_status(&mut stream, status_for(400));
        return;
    }
    let path_only = target.split('?').next().unwrap_or("/");
    let content_len: usize = header_value(&head, "content-length")
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(0);
    if content_len > MAX_BODY {
        send_status(&mut stream, status_for(413));
        return;
    }
    let host = header_value(&head, "host").unwrap_or(host_default);
    let ua = header_value(&head, "user-agent").unwrap_or_default();

    // 路由（不需要 body 的先处理）
    match (method, path_only) {
        ("GET", "/health") => {
            let body = format!("{{\"ok\":true,\"name\":\"MathCraft\",\"port\":{}}}", PORT);
            send(&mut stream, status_for(200), "application/json; charset=utf-8", body.as_bytes());
            return;
        }
        ("GET", "/diag") => {
            let body = diag::snapshot_json().to_string();
            send(&mut stream, status_for(200), "application/json; charset=utf-8", body.as_bytes());
            return;
        }
        ("GET", "/diag/zip") => {
            match build_diag_zip() {
                Ok(data) => send_attachment(&mut stream, status_for(200), "application/zip", "MathCraft-diag.zip", &data),
                Err(e) => {
                    let js = format!("{{\"ok\":false,\"error\":\"{}\"}}", e.replace('\\', "\\\\").replace('"', "\\\""));
                    send(&mut stream, status_for(500), "application/json; charset=utf-8", js.as_bytes());
                }
            }
            return;
        }
        ("POST", "/sys/uninstall") => {
            // 管理页「卸载」：要求自定义头，避免跨站简单请求误触
            // 先把请求体读掉，避免 403 早退时内核因未读 body 发 RST（客户端看到 connection reset）
            let _ = read_body(&mut stream, &buf, body_start, content_len);
            let ok_header = header_value(&head, "x-mathcraft-action")
                .map(|v| v.eq_ignore_ascii_case("confirm"))
                .unwrap_or(false);
            if !ok_header {
                send(&mut stream, "403 Forbidden", "application/json; charset=utf-8", b"{\"ok\":false,\"error\":\"missing X-MathCraft-Action: confirm\"}");
                return;
            }
            let dir = base_dir();
            match find_setup_exe(&dir) {
                Some(setup) => {
                    diag::log_diag_line(&format!("收到卸载请求，准备启动：{}", setup.display()));
                    std::thread::spawn(move || {
                        std::thread::sleep(Duration::from_millis(800));
                        let mut cmd = Command::new(&setup);
                        cmd.arg("--uninstall")
                            .arg("--silent")
                            .stdin(Stdio::null())
                            .stdout(Stdio::null())
                            .stderr(Stdio::null());
                        #[cfg(windows)]
                        cmd.creation_flags(CREATE_NO_WINDOW);
                        let _ = cmd.spawn();
                    });
                    let js = "{\"ok\":true,\"message\":\"已开始卸载 MathCraft（后台服务将退出，安装目录会被清理）\"}";
                    send(&mut stream, status_for(200), "application/json; charset=utf-8", js.as_bytes());
                }
                None => {
                    let js = "{\"ok\":false,\"error\":\"找不到 MathCraft-Setup-*.exe 卸载程序\"}";
                    send(&mut stream, status_for(404), "application/json; charset=utf-8", js.as_bytes());
                }
            }
            return;
        }
        ("POST", "/diag/kill-residual") => {
            // 管理页「清理残留」：要求自定义头，且只结束无窗口的旧 wps.exe（见 diag::cleanup_plan）
            let _ = read_body(&mut stream, &buf, body_start, content_len);
            let ok_header = header_value(&head, "x-mathcraft-action")
                .map(|v| v.eq_ignore_ascii_case("confirm"))
                .unwrap_or(false);
            if !ok_header {
                send(&mut stream, "403 Forbidden", "application/json; charset=utf-8", b"{\"ok\":false,\"error\":\"missing X-MathCraft-Action: confirm\"}");
                return;
            }
            let body = diag::cleanup_residual_wps().to_string();
            send(&mut stream, status_for(200), "application/json; charset=utf-8", body.as_bytes());
            return;
        }
        ("POST", "/upload-png") => {
            // 读取 body（可能已有一部分在 buf 里）
            let mut body = Vec::with_capacity(content_len.min(MAX_BODY));
            if buf.len() > body_start {
                let take = (buf.len() - body_start).min(content_len);
                body.extend_from_slice(&buf[body_start..body_start + take]);
            }
            while body.len() < content_len {
                match stream.read(&mut tmp) {
                    Ok(0) => break,
                    Ok(n) => {
                        let need = content_len - body.len();
                        body.extend_from_slice(&tmp[..n.min(need)]);
                    }
                    Err(_) => break,
                }
            }
            let text = String::from_utf8_lossy(&body);
            let text = text.trim();
            let b64 = if let Some(i) = text.find("base64,") {
                &text[i + 7..]
            } else {
                text
            };
            let bytes = match b64_decode(b64) {
                Some(b) if !b.is_empty() => b,
                _ => {
                    send(&mut stream, status_for(400), "application/json", b"{\"error\":\"bad base64\"}");
                    return;
                }
            };
            let id = now_id();
            let fname = format!("{}.png", id);
            let fpath = tmp_dir.join(&fname);
            if fs::write(&fpath, &bytes).is_err() {
                send(&mut stream, status_for(500), "application/json", b"{\"error\":\"write failed\"}");
                return;
            }
            let url = format!("http://{}/tmp/{}", host, fname);
            let js = format!("{{\"url\":\"{}\"}}", url.replace('\\', "\\\\").replace('"', "\\\""));
            send(&mut stream, status_for(200), "application/json; charset=utf-8", js.as_bytes());
            return;
        }
        (_, "/ping") | (_, "/publish.xml") => {
            send_status(&mut stream, status_for(204));
            return;
        }
        _ => {}
    }

    if path_only.starts_with("/update/") {
        let body = if method == "POST" {
            read_body(&mut stream, &buf, body_start, content_len)
        } else {
            Vec::new()
        };
        let text = String::from_utf8_lossy(&body).to_string();
        if let Some((code, js)) = update::handle(method, path_only, &text) {
            let st = match code {
                200 => "200 OK",
                400 => "400 Bad Request",
                405 => "405 Method Not Allowed",
                500 => "500 Internal Server Error",
                _ => "200 OK",
            };
            send(&mut stream, st, "application/json; charset=utf-8", js.as_bytes());
            return;
        }
    }

    if method != "GET" && method != "HEAD" {
        send_status(&mut stream, status_for(405));
        return;
    }

    // /tmp/*.png 临时图
    if let Some(rest) = path_only.strip_prefix("/tmp/") {
        let ok = !rest.is_empty()
            && rest.len() < 128
            && rest.ends_with(".png")
            && rest.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-' || b == b'.');
        if ok {
            if let Ok(data) = fs::read(tmp_dir.join(rest)) {
                send(&mut stream, status_for(200), "image/png", &data);
                return;
            }
        }
        send_status(&mut stream, status_for(404));
        return;
    }

    // 静态文件（addon/）
    let parts = match safe_rel_path(path_only) {
        Some(p) => p,
        None => {
            diag::record_addon_request(method, path_only, 404, &ua);
            send_status(&mut stream, status_for(404));
            return;
        }
    };
    let mut fp = addon_dir.clone();
    for p in &parts {
        fp.push(p);
    }
    match fs::read(&fp) {
        Ok(data) => {
            let mime = mime_of(path_only);
            if method == "HEAD" {
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
                    mime,
                    data.len()
                );
                let _ = stream.write_all(head.as_bytes());
            } else {
                send(&mut stream, status_for(200), mime, &data);
            }
            diag::record_addon_request(method, path_only, 200, &ua);
        }
        Err(_) => {
            diag::record_addon_request(method, path_only, 404, &ua);
            send_status(&mut stream, status_for(404));
        }
    }
}

/// 读取请求体（可能已有一部分在 buf 里）
fn read_body(stream: &mut TcpStream, buf: &[u8], body_start: usize, content_len: usize) -> Vec<u8> {
    let mut body = Vec::with_capacity(content_len.min(MAX_BODY));
    if buf.len() > body_start {
        let take = (buf.len() - body_start).min(content_len);
        body.extend_from_slice(&buf[body_start..body_start + take]);
    }
    let mut tmp = [0u8; 4096];
    while body.len() < content_len {
        match stream.read(&mut tmp) {
            Ok(0) => break,
            Ok(n) => {
                let need = content_len - body.len();
                body.extend_from_slice(&tmp[..n.min(need)]);
            }
            Err(_) => break,
        }
    }
    body
}

fn find_head_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n")
}

fn main() {
    let base = base_dir();
    let addon_dir = base.join("addon");
    let tmp_dir = base.join("tmp_png");
    let _ = fs::create_dir_all(&tmp_dir);
    cleanup_tmp(&tmp_dir);
    if !addon_dir.join("taskpane.html").is_file() {
        log("addon/taskpane.html not found next to service exe; abort");
        return;
    }
    let listener = match TcpListener::bind(("127.0.0.1", PORT)) {
        Ok(l) => l,
        Err(e) => {
            log(&format!("bind 127.0.0.1:{} failed (already running?): {}", PORT, e));
            return;
        }
    };
    log(&format!("service started on 127.0.0.1:{} base={} version={}", PORT, base.display(), env!("CARGO_PKG_VERSION")));
    diag::init(base.clone());
    update::init(base.clone());
    let host_default = format!("127.0.0.1:{}", PORT);
    for conn in listener.incoming() {
        match conn {
            Ok(stream) => {
                let a = addon_dir.clone();
                let t = tmp_dir.clone();
                let h = host_default.clone();
                std::thread::spawn(move || {
                    handle(stream, a, t, h);
                });
            }
            Err(_) => continue,
        }
    }
}
