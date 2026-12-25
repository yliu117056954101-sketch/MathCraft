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
use std::time::{Duration, SystemTime, UNIX_EPOCH};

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
