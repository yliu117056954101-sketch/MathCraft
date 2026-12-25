//! 更新用的 HTTP(S) 客户端（内置实现，不再调用外部 curl.exe）。
//!
//! 每次请求按顺序尝试三种连接方式，任一成功即返回：
//!   1. 直连：完全忽略代理（不受环境变量/系统代理/curlrc/宿主环境干扰）；
//!   2. 环境代理：读取 HTTPS_PROXY / ALL_PROXY 等环境变量（与 PowerShell 里 curl 的行为一致）；
//!   3. 系统代理：读取当前用户「Internet 选项」代理设置（HKCU ProxyEnable / ProxyServer）。
//! 上一次成功的策略会在下一次请求时优先尝试，避免每次都先等直连超时。
//!
//! 全部失败时返回一条中文错误，里面带上每种策略各自的失败原因；完整细节同时交给日志回调，
//! 便于在 service.log 里排查（不会再出现只有一个 curl 退出码、看不清原因的情况）。
//! TLS 使用 rustls（优先系统证书库，平台校验器），自动跟随重定向。

use std::fs;
use std::io::Read;
use std::path::Path;
use std::sync::atomic::{AtomicI64, AtomicU8, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

static GOOD: AtomicU8 = AtomicU8::new(u8::MAX);

const ID_DIRECT: u8 = 0;
const ID_ENV: u8 = 1;
const ID_SYSTEM: u8 = 2;

const MAX_TEXT_BYTES: u64 = 2 * 1024 * 1024;
const MAX_DOWNLOAD_BYTES: u64 = 256 * 1024 * 1024;

struct Attempt {
    id: u8,
    label: String,
    proxy: Option<ureq::Proxy>,
}

enum AttemptErr {
    /// 传输层失败（DNS/连接/TLS/超时等）：换下一种策略重试
    Transport(String),
    /// 已拿到服务器明确回应（如 HTTP 403/404）：直接作为最终结果返回
    Final(String),
}

fn make_agent(proxy: Option<ureq::Proxy>, timeout: Duration) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(timeout))
        .http_status_as_error(false)
        .max_redirects(6)
        .user_agent("MathCraft-Updater")
        .proxy(proxy)
        .build()
        .into()
}

fn clip(s: &str, max: usize) -> String {
    let s = s.replace(['\r', '\n'], " ");
    let s = s.trim();
    if s.chars().count() <= max {
        s.to_string()
    } else {
        format!("{}…", s.chars().take(max).collect::<String>())
    }
}

fn fmt_ureq_err(e: &ureq::Error) -> String {
    let s = e.to_string();
    let s = s.trim();
    if s.is_empty() {
        format!("{:?}", e)
    } else {
        s.replace(['\r', '\n'], " ")
    }
}

/// 最近一次 403/429 限流响应里的恢复时间（Unix 秒；0=未知），供 /update/status 的 rateLimitReset 显示
static RATE_RESET: AtomicI64 = AtomicI64::new(0);

pub fn last_rate_limit_reset() -> i64 {
    RATE_RESET.load(Ordering::Relaxed)
}

fn now_secs_net() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// 非 2xx 状态转中文错误：403/429 尽量从 `X-RateLimit-Reset` / `Retry-After` 读出恢复时间。
fn map_status_error(status: u16, headers: &ureq::http::HeaderMap) -> String {
    if status == 403 || status == 429 {
        let now = now_secs_net();
        let mut reset = headers
            .get("x-ratelimit-reset")
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.trim().parse::<i64>().ok())
            .filter(|&v| v > 0)
            .unwrap_or(0);
        if reset == 0 {
            if let Some(secs) = headers
                .get("retry-after")
                .and_then(|v| v.to_str().ok())
                .and_then(|v| v.trim().parse::<i64>().ok())
            {
                if secs > 0 {
                    reset = now + secs;
                }
            }
        }
        RATE_RESET.store(reset, Ordering::Relaxed);
        if reset > now {
            format!("更新服务器返回 HTTP {}（GitHub API 限流，约 {} 秒后恢复）", status, reset - now)
        } else {
            format!("更新服务器返回 HTTP {}（GitHub API 可能限流，请稍后再试）", status)
        }
    } else {
        format!("网络请求失败（HTTP {}）", status)
    }
}

/// 代理地址里可能带账号密码，写日志/回显前去掉
fn redact_proxy_url(u: &str) -> String {
    let Some((scheme, rest)) = u.split_once("://") else {
        return u.to_string();
    };
    match rest.split_once('@') {
        Some((_, host)) => format!("{}://{}", scheme, host),
        None => u.to_string(),
    }
}

/// 从 Windows 的 ProxyServer 设置里挑出当前协议要用的代理：
/// 可能是 `host:port`，也可能是 `http=host:port;https=host:port`。
/// 没有对应协议条目时退回 `http=` 条目（不少本地代理只配 http 一项，HTTPS 也走它）。
fn pick_proxy_for(spec: &str, scheme: &str) -> Option<String> {
    let spec = spec.trim();
    if spec.is_empty() {
        return None;
    }
    if !spec.contains('=') {
        return Some(spec.to_string());
    }
    let scheme = scheme.to_ascii_lowercase();
    let mut fallback: Option<String> = None;
    for part in spec.split(';') {
        let Some((k, v)) = part.split_once('=') else {
            continue;
        };
        let k = k.trim().to_ascii_lowercase();
        let v = v.trim();
        if v.is_empty() {
            continue;
        }
        if k == scheme {
            return Some(v.to_string());
        }
        if k == "http" && fallback.is_none() {
            fallback = Some(v.to_string());
        }
    }
    fallback
}

fn normalize_proxy_url(s: &str) -> String {
    let s = s.trim();
    if s.contains("://") {
        s.to_string()
    } else {
        format!("http://{}", s)
    }
}

/// 环境变量里的代理（HTTPS_PROXY / ALL_PROXY …）。
/// 返回 Err 表示检测到变量但内容无法解析（把它作为排查线索带到错误信息里）。
fn env_proxy() -> Result<Option<(String, ureq::Proxy)>, String> {
    let mut set = Vec::new();
    for k in [
        "ALL_PROXY",
        "all_proxy",
        "HTTPS_PROXY",
        "https_proxy",
        "HTTP_PROXY",
        "http_proxy",
    ] {
        if let Ok(v) = std::env::var(k) {
            if !v.trim().is_empty() {
                set.push(k);
            }
        }
    }
    if set.is_empty() {
        return Ok(None);
    }
    match ureq::Proxy::try_from_env() {
        Some(p) => Ok(Some((format!("环境代理 {}", redact_proxy_url(p.uri().to_string().as_str())), p))),
        None => Err(format!(
            "环境代理变量 {} 已设置但无法解析（已忽略）",
            set.join("/")
        )),
    }
}

#[cfg(windows)]
fn read_system_proxy() -> Option<String> {
    use winreg::enums::{HKEY_CURRENT_USER, KEY_READ};
    use winreg::RegKey;
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let k = hkcu
        .open_subkey_with_flags(
            r"Software\Microsoft\Windows\CurrentVersion\Internet Settings",
            KEY_READ,
        )
        .ok()?;
    let enable: u32 = k.get_value("ProxyEnable").ok()?;
    if enable == 0 {
        return None;
    }
    let server: String = k.get_value("ProxyServer").ok()?;
    let chosen = pick_proxy_for(&server, "https")?;
    let url = normalize_proxy_url(&chosen);
    // 解析不了就不作为候选，避免制造无意义的失败项
    ureq::Proxy::new(&url).ok().map(|_| url)
}

#[cfg(not(windows))]
fn read_system_proxy() -> Option<String> {
    None
}

fn system_proxy() -> Option<(String, ureq::Proxy)> {
    let url = read_system_proxy()?;
    let p = ureq::Proxy::new(&url).ok()?;
    Some((format!("系统代理 {}", redact_proxy_url(&url)), p))
}

fn attempts() -> (Vec<Attempt>, Vec<String>) {
    let mut list = Vec::new();
    let mut notes = Vec::new();
    list.push(Attempt {
        id: ID_DIRECT,
        label: "直连".to_string(),
        proxy: None,
    });
    match env_proxy() {
        Ok(Some((label, p))) => list.push(Attempt {
            id: ID_ENV,
            label,
            proxy: Some(p),
        }),
        Ok(None) => {}
        Err(e) => notes.push(e),
    }
    if let Some((label, p)) = system_proxy() {
        list.push(Attempt {
            id: ID_SYSTEM,
            label,
            proxy: Some(p),
        });
    }
    // 上次成功的策略优先
    let good = GOOD.load(Ordering::Relaxed);
    if good != u8::MAX {
        list.sort_by_key(|a| if a.id == good { 0u8 } else { 1u8 });
    }
    (list, notes)
}

fn with_fallback<T>(
    fail_label: &str,
    timeout: Duration,
    log: &dyn Fn(&str),
    f: impl Fn(&ureq::Agent) -> Result<T, AttemptErr>,
) -> Result<T, String> {
    let (list, notes) = attempts();
    let good_before = GOOD.load(Ordering::Relaxed);
    let mut fails: Vec<String> = Vec::new();
    for a in &list {
        let agent = make_agent(a.proxy.clone(), timeout);
        match f(&agent) {
            Ok(v) => {
                if good_before != a.id {
                    GOOD.store(a.id, Ordering::Relaxed);
                    log(&format!("更新网络：{}可用", a.label));
                }
                return Ok(v);
            }
            Err(AttemptErr::Final(msg)) => {
                log(&format!("{}：{}（{}）", fail_label, msg, a.label));
                return Err(msg);
            }
            Err(AttemptErr::Transport(msg)) => {
                log(&format!("{}：{}失败：{}", fail_label, a.label, msg));
                fails.push(format!("{}（{}）", a.label, clip(&msg, 110)));
            }
        }
    }
    fails.extend(notes);
    Err(format!("{}：{}", fail_label, fails.join("；")))
}

/// GET 文本（API JSON / SHA256SUMS.txt 等），大小上限 2MB。
pub fn get_text(url: &str, timeout: Duration, log: &dyn Fn(&str)) -> Result<String, String> {
    with_fallback("连接更新服务器失败", timeout, log, |agent| {
        let mut resp = agent
            .get(url)
            .call()
            .map_err(|e| AttemptErr::Transport(fmt_ureq_err(&e)))?;
        let status = resp.status().as_u16();
        if !(200..300).contains(&status) {
            return Err(AttemptErr::Final(map_status_error(status, resp.headers())));
        }
        resp.body_mut()
            .with_config()
            .limit(MAX_TEXT_BYTES)
            .read_to_string()
            .map_err(|e| AttemptErr::Transport(fmt_ureq_err(&e)))
    })
}

/// GET 一个会重定向的网页地址并返回跟随重定向后的最终 URL（用于 GitHub `/releases/latest` 网页跳转兜底：
/// 302 → `/releases/tag/vX.Y.Z`，不消耗 GitHub API 的 60 次/小时/每 IP 限额）。
pub fn resolve_final_url(url: &str, timeout: Duration, log: &dyn Fn(&str)) -> Result<String, String> {
    with_fallback("检查更新服务器连接", timeout, log, |agent| {
        let resp = agent
            .get(url)
            .call()
            .map_err(|e| AttemptErr::Transport(fmt_ureq_err(&e)))?;
        let status = resp.status().as_u16();
        if !(200..300).contains(&status) {
            return Err(AttemptErr::Final(map_status_error(status, resp.headers())));
        }
        use ureq::ResponseExt;
        Ok(resp.get_uri().to_string())
    })
}

/// GET 二进制并写到 out（更新包安装器），大小上限 256MB。
pub fn download(url: &str, out: &Path, timeout: Duration, log: &dyn Fn(&str)) -> Result<(), String> {
    download_progress(url, out, timeout, log, &|_, _| {})
}

/// 同 download，但边读边回调 `progress(已下载字节, 总字节 Option)`（总字节取响应 Content-Length；未知为 None）。
pub fn download_progress(
    url: &str,
    out: &Path,
    timeout: Duration,
    log: &dyn Fn(&str),
    progress: &(dyn Fn(u64, Option<u64>) + Sync),
) -> Result<(), String> {
    let data = with_fallback("下载更新包失败", timeout, log, |agent| {
        let mut resp = agent
            .get(url)
            .call()
            .map_err(|e| AttemptErr::Transport(fmt_ureq_err(&e)))?;
        let status = resp.status().as_u16();
        if !(200..300).contains(&status) {
            return Err(AttemptErr::Final(map_status_error(status, resp.headers())));
        }
        let total = resp.body().content_length();
        let mut reader = resp.body_mut().with_config().limit(MAX_DOWNLOAD_BYTES).reader();
        let mut data: Vec<u8> = Vec::with_capacity(total.unwrap_or(0).min(MAX_DOWNLOAD_BYTES) as usize);
        let mut buf = [0u8; 64 * 1024];
        loop {
            match reader.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    data.extend_from_slice(&buf[..n]);
                    progress(data.len() as u64, total);
                }
                Err(e) => return Err(AttemptErr::Transport(format!("读取下载数据失败：{}", e))),
            }
        }
        Ok(data)
    })?;
    fs::write(out, &data).map_err(|e| format!("写入更新包失败（{}）：{}", out.display(), e))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpListener;

    fn start_server(n: usize, handler: fn(&str) -> (u16, &'static str, Vec<u8>)) -> u16 {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for _ in 0..n {
                let Ok((mut s, _)) = l.accept() else { break };
                let mut buf = [0u8; 4096];
                let k = s.read(&mut buf).unwrap_or(0);
                let req = String::from_utf8_lossy(&buf[..k]).to_string();
                let path = req
                    .lines()
                    .next()
                    .unwrap_or("")
                    .split_whitespace()
                    .nth(1)
                    .unwrap_or("/")
                    .to_string();
                let (code, ctype, body) = handler(&path);
                let reason = match code {
                    200 => "OK",
                    302 => "Found",
                    403 => "Forbidden",
                    404 => "Not Found",
                    _ => "Status",
                };
                let extra = if code == 302 {
                    format!("Location: http://127.0.0.1:{}/ok\r\n", port)
                } else if code == 403 {
                    format!("X-RateLimit-Reset: {}\r\nX-RateLimit-Remaining: 0\r\n", now_secs_net() + 120)
                } else {
                    String::new()
                };
                let head = format!(
                    "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n{}\r\n",
                    code,
                    reason,
                    ctype,
                    body.len(),
                    extra
                );
                let _ = s.write_all(head.as_bytes());
                let _ = s.write_all(&body);
                let _ = s.flush();
            }
        });
        port
    }

    #[test]
    fn proxy_spec_parsing() {
        assert_eq!(pick_proxy_for("127.0.0.1:7890", "https").as_deref(), Some("127.0.0.1:7890"));
        assert_eq!(
            pick_proxy_for("http=127.0.0.1:8080;https=127.0.0.1:8443", "https").as_deref(),
            Some("127.0.0.1:8443")
        );
        assert_eq!(
            pick_proxy_for("http=127.0.0.1:8080;https=127.0.0.1:8443", "http").as_deref(),
            Some("127.0.0.1:8080")
        );
        // 只有 http 条目时 https 也复用它
        assert_eq!(pick_proxy_for("http=127.0.0.1:8080", "https").as_deref(), Some("127.0.0.1:8080"));
        assert_eq!(pick_proxy_for("  ", "https"), None);
        assert_eq!(normalize_proxy_url("127.0.0.1:7890"), "http://127.0.0.1:7890");
        assert_eq!(normalize_proxy_url("http://127.0.0.1:7890"), "http://127.0.0.1:7890");
        assert_eq!(redact_proxy_url("http://user:pass@127.0.0.1:7890"), "http://127.0.0.1:7890");
        assert_eq!(redact_proxy_url("http://127.0.0.1:7890"), "http://127.0.0.1:7890");
    }

    #[test]
    fn http_roundtrip_and_errors() {
        let port = start_server(16, |p| match p {
            "/ok" => (200, "application/json", b"{\"ok\":true}".to_vec()),
            "/redir" => (302, "text/plain", Vec::new()),
            "/forbid" => (403, "text/plain", b"rate limited".to_vec()),
            "/file" => (
                200,
                "application/octet-stream",
                (0u8..=255).cycle().take(5000).collect(),
            ),
            _ => (404, "text/plain", b"nope".to_vec()),
        });
        let base = format!("http://127.0.0.1:{}", port);
        let nolog = |_: &str| {};
        assert_eq!(
            get_text(&format!("{}/ok", base), Duration::from_secs(5), &nolog).unwrap(),
            "{\"ok\":true}"
        );
        // 302 自动跟随
        assert_eq!(
            get_text(&format!("{}/redir", base), Duration::from_secs(5), &nolog).unwrap(),
            "{\"ok\":true}"
        );
        let e = get_text(&format!("{}/forbid", base), Duration::from_secs(5), &nolog).unwrap_err();
        assert!(e.contains("403") && e.contains("限流"), "{}", e);
        // 403 带 X-RateLimit-Reset：消息含约 N 秒后恢复，且 last_rate_limit_reset 记录恢复时间
        assert!(e.contains("秒后恢复"), "{}", e);
        let reset = last_rate_limit_reset();
        assert!(reset > now_secs_net() && reset <= now_secs_net() + 130, "reset={}", reset);
        // 跟随重定向后的最终 URL（GitHub 网页 releases/latest 兜底）
        let final_url = resolve_final_url(&format!("{}/redir", base), Duration::from_secs(5), &nolog).unwrap();
        assert!(final_url.ends_with("/ok"), "{}", final_url);
        let e = get_text(&format!("{}/missing", base), Duration::from_secs(5), &nolog).unwrap_err();
        assert!(e.contains("404"), "{}", e);

        let out = std::env::temp_dir().join(format!("mathcraft_net_test_{}.bin", std::process::id()));
        download(&format!("{}/file", base), &out, Duration::from_secs(5), &nolog).unwrap();
        let got = std::fs::read(&out).unwrap();
        let _ = std::fs::remove_file(&out);
        assert_eq!(got.len(), 5000);
        assert_eq!(got[0], 0);
        assert_eq!(got[255], 255);
        assert_eq!(got[256], 0);

        // 流式下载进度回调：应收到 Content-Length 总字节与递增的已下字节
        let prog: std::sync::Mutex<Vec<(u64, Option<u64>)>> = std::sync::Mutex::new(Vec::new());
        let out2 = std::env::temp_dir().join("mc_net_progress_test.bin");
        download_progress(
            &format!("{}/file", base),
            &out2,
            Duration::from_secs(5),
            &nolog,
            &|done, total| prog.lock().unwrap().push((done, total)),
        )
        .unwrap();
        let calls = prog.into_inner().unwrap();
        let _ = std::fs::remove_file(&out2);
        assert!(!calls.is_empty(), "download_progress should report progress");
        let last = *calls.last().unwrap();
        assert_eq!(last.0, 5000);
        assert_eq!(last.1, Some(5000));
        assert!(calls.len() == 1 || calls.windows(2).all(|w| w[1].0 >= w[0].0));

        // 不可达端口：错误信息里要能看到直连等各策略的具体原因
        let dead_port = {
            let l = TcpListener::bind("127.0.0.1:0").unwrap();
            l.local_addr().unwrap().port()
        };
        let logs: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());
        let rec = |m: &str| logs.lock().unwrap().push(m.to_string());
        let e = get_text(
            &format!("http://127.0.0.1:{}/x", dead_port),
            Duration::from_secs(2),
            &rec,
        )
        .unwrap_err();
        assert!(e.contains("连接更新服务器失败"), "{}", e);
        assert!(e.contains("直连"), "{}", e);
        let logs = logs.lock().unwrap().clone();
        assert!(logs.iter().any(|l| l.contains("直连失败")), "{:?}", logs);
    }
}
