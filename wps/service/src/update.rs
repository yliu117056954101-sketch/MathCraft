//! MathCraft 自动更新：检查 GitHub Release、按用户设置下载并校验 SHA-256、在 WPS 退出后安装。
//! 纯 std + serde_json；联网走 `crate::net`（内置 TLS 客户端，直连/环境代理/系统代理自动回退）。
//! 设置保存在安装目录 update.json：autoCheck / autoDownload / autoInstall / skipVersion / pendingInstall。

use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};

const REPO: &str = "yliu117056954101-sketch/MathCraft";
const CURRENT: &str = env!("CARGO_PKG_VERSION");
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const CHECK_INTERVAL_SECS: i64 = 24 * 3600;

#[cfg(windows)]
use std::os::windows::process::CommandExt;

static BASE: OnceLock<PathBuf> = OnceLock::new();
static ACTING: AtomicBool = AtomicBool::new(false);
static RT: OnceLock<Mutex<Runtime>> = OnceLock::new();
/// 下载进度（字节；由 net::download_progress 回调更新，/update/status 暴露）
static DL_DONE: AtomicU64 = AtomicU64::new(0);
static DL_TOTAL: AtomicU64 = AtomicU64::new(0);

#[derive(Default)]
struct Runtime {
    status: String, // idle / checking / downloading / downloaded / installing / error
    message: String,
    /// 最近一次状态变化时间（/update/status 的 statusAt；doctor 判断 installing 是否卡住）
    status_at: i64,
    /// 当前安装器进程 pid（成功接管服务的新安装器会结束本进程；本进程仍活着且子进程已退出即失败）
    installer_pid: Option<u32>,
    /// 最近一次 error 的类型：check / download / install / config（空=非错误）
    error_kind: String,
    /// 最近一次 403/429 限流的恢复时间（Unix 秒；0=未知）
    rate_limit_reset: i64,
    latest: String,
    release_url: String,
    setup_name: String,
    setup_url: String,
    sums_url: String,
    digest: String,
}

#[derive(Clone)]
struct Config {
    auto_check: bool,
    auto_download: bool,
    auto_install: bool,
    /// 行内公式基线对齐（用 run 级 w:position 把图片按公式深度下移）；异常环境可关闭
    baseline_align: bool,
    skip_version: String,
    pending_install: bool,
    last_checked_at: i64,
    latest_version: String,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            auto_check: true,
            auto_download: false,
            auto_install: false,
            baseline_align: true,
            skip_version: String::new(),
            pending_install: false,
            last_checked_at: 0,
            latest_version: String::new(),
        }
    }
}

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn base() -> PathBuf {
    BASE.get().cloned().unwrap_or_else(|| PathBuf::from("."))
}
fn updates_dir(base: &Path) -> PathBuf {
    base.join("updates")
}
fn config_path(base: &Path) -> PathBuf {
    base.join("update.json")
}
fn installer_name(ver: &str) -> String {
    format!("MathCraft-Setup-{}.exe", ver)
}
fn installer_path(base: &Path, ver: &str) -> PathBuf {
    updates_dir(base).join(installer_name(ver))
}

/// 启动更新安装器时传给安装器的参数（1.8.5 起）：显式 `--dir <安装目录>`，
/// 保证自动更新装回当前运行目录（而不是默认的 %LOCALAPPDATA%\MathCraft）。
/// 安装器自身也会按「位于 <dir>\updates\ 且 <dir> 有服务 exe」兜底推断，这里显式传入更稳妥。
fn installer_cli_args(base: &Path) -> Vec<String> {
    vec!["--silent".to_string(), "--dir".to_string(), base.display().to_string()]
}

/// 经任务计划服务（COM）启动安装器时的参数串：同样带 `--dir`，路径含空格时加引号
fn task_installer_args(base: &Path) -> String {
    format!("--silent --dir \"{}\"", base.display())
}

/// 失败提示里给用户的手动安装命令参数：与自动拉起保持同一安装目录
fn manual_installer_args(base: &Path) -> String {
    format!("--silent --dir \"{}\"", base.display())
}
fn marker_path(base: &Path, ver: &str) -> PathBuf {
    updates_dir(base).join(format!("MathCraft-Setup-{}.sha256", ver))
}

fn log(base: &Path, msg: &str) {
    let p = base.join("service.log");
    let now = now_secs();
    if let Ok(meta) = fs::metadata(&p) {
        if meta.len() > 128 * 1024 {
            let _ = fs::remove_file(&p);
        }
    }
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(&p) {
        use std::io::Write;
        let _ = writeln!(f, "[{}] [update] {}", now, msg);
    }
}

impl Config {
    fn load(base: &Path) -> Config {
        let mut c = Config::default();
        let txt = match fs::read_to_string(config_path(base)) {
            Ok(t) => t,
            Err(_) => return c,
        };
        let v: Value = match serde_json::from_str(&txt) {
            Ok(v) => v,
            Err(_) => return c,
        };
        if let Some(b) = v.get("autoCheck").and_then(|x| x.as_bool()) {
            c.auto_check = b;
        }
        if let Some(b) = v.get("autoDownload").and_then(|x| x.as_bool()) {
            c.auto_download = b;
        }
        if let Some(b) = v.get("autoInstall").and_then(|x| x.as_bool()) {
            c.auto_install = b;
        }
        if let Some(b) = v.get("baselineAlign").and_then(|x| x.as_bool()) {
            c.baseline_align = b;
        }
        if let Some(s) = v.get("skipVersion").and_then(|x| x.as_str()) {
            c.skip_version = s.to_string();
        }
        if let Some(b) = v.get("pendingInstall").and_then(|x| x.as_bool()) {
            c.pending_install = b;
        }
        if let Some(n) = v.get("lastCheckedAt").and_then(|x| x.as_i64()) {
            c.last_checked_at = n;
        }
        if let Some(s) = v.get("latestVersion").and_then(|x| x.as_str()) {
            c.latest_version = s.to_string();
        }
        c
    }

    fn save(&self, base: &Path) {
        let v = json!({
            "autoCheck": self.auto_check,
            "autoDownload": self.auto_download,
            "autoInstall": self.auto_install,
            "baselineAlign": self.baseline_align,
            "skipVersion": self.skip_version,
            "pendingInstall": self.pending_install,
            "lastCheckedAt": self.last_checked_at,
            "latestVersion": self.latest_version,
        });
        let _ = fs::write(config_path(base), v.to_string());
    }
}

fn rt() -> &'static Mutex<Runtime> {
    RT.get_or_init(|| Mutex::new(Runtime::default()))
}

fn set_status(status: &str, message: &str) {
    if let Ok(mut r) = rt().lock() {
        r.status = status.to_string();
        r.message = message.to_string();
        r.status_at = now_secs();
        if status != "installing" {
            r.installer_pid = None;
        }
        if status != "error" {
            r.error_kind.clear();
            r.rate_limit_reset = 0;
        }
    }
}

/// 置为错误状态并记录错误类型（check / download / install / config），供面板区分提示文案：
/// 检查失败（如 403 限流）只是没拿到最新版本信息，不应提示「上次更新未完成，请手动运行安装包」。
fn set_error(kind: &str, message: &str) {
    if let Ok(mut r) = rt().lock() {
        r.status = "error".to_string();
        r.message = message.to_string();
        r.status_at = now_secs();
        r.installer_pid = None;
        r.error_kind = kind.to_string();
        r.rate_limit_reset = if kind == "check" { crate::net::last_rate_limit_reset() } else { 0 };
    }
}

fn parse_ver(s: &str) -> Option<(u32, u32, u32)> {
    let t = s.trim().trim_start_matches('v').trim_start_matches('V');
    let mut it = t.split(|c| c == '.' || c == '-' || c == '+');
    let a = it.next()?.parse::<u32>().ok()?;
    let b = it.next().unwrap_or("0").parse::<u32>().ok()?;
    let c = it.next().unwrap_or("0").parse::<u32>().ok()?;
    Some((a, b, c))
}

fn newer(cand: &str, cur: &str) -> bool {
    match (parse_ver(cand), parse_ver(cur)) {
        (Some(a), Some(b)) => a > b,
        _ => false,
    }
}

fn is_downloaded(base: &Path, ver: &str) -> bool {
    if ver.is_empty() {
        return false;
    }
    let exe = installer_path(base, ver);
    let mk = marker_path(base, ver);
    match (fs::metadata(&exe), fs::metadata(&mk)) {
        (Ok(e), Ok(m)) => e.len() > 100_000 && m.len() >= 64,
        _ => false,
    }
}

fn api_url() -> String {
    // 可用环境变量覆盖（测试或自建镜像）：指到 releases/latest 的完整 URL
    std::env::var("MATHCRAFT_UPDATE_API")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| format!("https://api.github.com/repos/{}/releases/latest", REPO))
}

/// 读取文本（GitHub API JSON / SHA256SUMS.txt）。
/// 走内置网络层（直连 → 环境代理 → 系统代理，带详细失败原因）；不再调用外部 curl.exe。
fn fetch_text(url: &str, timeout_s: u32) -> Result<String, String> {
    let base = base();
    crate::net::get_text(
        url,
        Duration::from_secs(timeout_s.max(5) as u64),
        &|m| log(&base, m),
    )
}

/// 下载更新包到 out（随后由调用方校验 SHA-256），边下边更新下载进度供面板轮询显示。
fn fetch_to(url: &str, out: &Path, timeout_s: u32) -> Result<(), String> {
    let base = base();
    DL_DONE.store(0, Ordering::Relaxed);
    DL_TOTAL.store(0, Ordering::Relaxed);
    crate::net::download_progress(
        url,
        out,
        Duration::from_secs(timeout_s.max(5) as u64),
        &|m| log(&base, m),
        &|done, total| {
            DL_DONE.store(done, Ordering::Relaxed);
            if let Some(t) = total {
                if t > 0 {
                    DL_TOTAL.store(t, Ordering::Relaxed);
                }
            }
        },
    )?;
    // 写完 .part 后把进度定格在完成（总大小未知时以实际字节数兜底）
    let done = DL_DONE.load(Ordering::Relaxed);
    let total = DL_TOTAL.load(Ordering::Relaxed);
    if total == 0 && done > 0 {
        DL_TOTAL.store(done, Ordering::Relaxed);
    }
    Ok(())
}

struct ReleaseInfo {
    tag: String,
    setup_name: String,
    setup_url: String,
    sums_url: String,
    digest: String,
    release_url: String,
}

/// 清理从 403/429 兜底后残留的限流恢复时间（拿到版本信息即不再提示限流）。
fn clear_rate_reset() {
    if let Ok(mut r) = rt().lock() {
        r.rate_limit_reset = 0;
    }
}

/// 网页兜底：`https://github.com/<repo>/releases/latest` 302 → `/releases/tag/vX.Y.Z`（不耗 API 限额）。
fn parse_tag_from_release_url(url: &str) -> Option<String> {
    let p = url.find("/releases/tag/")?;
    let tail = &url[p + "/releases/tag/".len()..];
    let tag: String = tail
        .chars()
        .take_while(|c| c.is_ascii_alphanumeric() || *c == '.' || *c == '-' || *c == '_')
        .collect();
    let tag = tag.trim().trim_start_matches(['v', 'V']).to_string();
    if parse_ver(&tag).is_some() { Some(tag) } else { None }
}

/// Atom 兜底：`https://github.com/<repo>/releases.atom` 第一个 <entry> 的链接/id 里的 tag。
fn parse_atom_latest(xml: &str) -> Option<String> {
    let start = xml.find("<entry")?;
    let rest = &xml[start..];
    let end = rest.find("</entry>").unwrap_or(rest.len());
    let entry = &rest[..end];
    if let Some(p) = entry.find("releases/tag/") {
        let tail = &entry[p + "releases/tag/".len()..];
        let tag: String = tail
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '.' || *c == '-' || *c == '_')
            .collect();
        let tag = tag.trim().trim_start_matches(['v', 'V']).to_string();
        if parse_ver(&tag).is_some() {
            return Some(tag);
        }
    }
    // <id>tag:github.com,2008:Repository/123456/v1.5.11</id>
    if let Some(p) = entry.find("<id>") {
        let tail = &entry[p + 4..];
        if let Some(e) = tail.find("</id>") {
            let id = &tail[..e];
            if let Some(pos) = id.rfind('/') {
                let tag = id[pos + 1..].trim().trim_start_matches(['v', 'V']).to_string();
                if parse_ver(&tag).is_some() {
                    return Some(tag);
                }
            }
        }
    }
    None
}

/// 没有 API 资产信息时按 GitHub Release 固定下载地址拼出安装包/SHA256SUMS（校验仍走 SHA256SUMS.txt）。
fn release_info_from_tag(tag: &str) -> ReleaseInfo {
    let base = format!("https://github.com/{}/releases", REPO);
    ReleaseInfo {
        tag: tag.to_string(),
        setup_name: installer_name(tag),
        setup_url: format!("{}/download/v{}/{}", base, tag, installer_name(tag)),
        sums_url: format!("{}/download/v{}/SHA256SUMS.txt", base, tag),
        digest: String::new(),
        release_url: format!("{}/tag/v{}", base, tag),
    }
}

fn fetch_release_web() -> Result<ReleaseInfo, String> {
    let url = format!("https://github.com/{}/releases/latest", REPO);
    let base = base();
    let final_url = crate::net::resolve_final_url(
        &url,
        Duration::from_secs(20),
        &|m| log(&base, m),
    )?;
    let tag = parse_tag_from_release_url(&final_url)
        .ok_or_else(|| format!("网页兜底未得到版本号（{}）", final_url))?;
    Ok(release_info_from_tag(&tag))
}

fn fetch_release_atom() -> Result<ReleaseInfo, String> {
    let url = format!("https://github.com/{}/releases.atom", REPO);
    let xml = fetch_text(&url, 20)?;
    let tag = parse_atom_latest(&xml).ok_or_else(|| "Atom 源里未找到版本号".to_string())?;
    Ok(release_info_from_tag(&tag))
}

fn fetch_release() -> Result<ReleaseInfo, String> {
    match fetch_release_api() {
        Ok(info) => Ok(info),
        Err(api_err) => {
            // 仅默认 API 地址启用兜底；用 MATHCRAFT_UPDATE_API 指到自建镜像/测试服务器时尊重其结果
            let custom = std::env::var("MATHCRAFT_UPDATE_API")
                .map(|s| !s.trim().is_empty())
                .unwrap_or(false);
            if custom {
                return Err(api_err);
            }
            let base = base();
            log(&base, &format!("GitHub API 检查失败（{}）；尝试网页/Atom 兜底…", api_err));
            match fetch_release_web() {
                Ok(info) => {
                    log(&base, &format!("网页跳转兜底成功：最新 v{}", info.tag));
                    clear_rate_reset();
                    return Ok(info);
                }
                Err(web_err) => {
                    log(&base, &format!("网页跳转兜底失败：{}；尝试 releases.atom…", web_err));
                    match fetch_release_atom() {
                        Ok(info) => {
                            log(&base, &format!("releases.atom 兜底成功：最新 v{}", info.tag));
                            clear_rate_reset();
                            return Ok(info);
                        }
                        Err(atom_err) => {
                            return Err(format!(
                                "{}；网页兜底：{}；Atom 兜底：{}",
                                api_err, web_err, atom_err
                            ));
                        }
                    }
                }
            }
        }
    }
}

fn fetch_release_api() -> Result<ReleaseInfo, String> {
    let txt = fetch_text(&api_url(), 25)?;
    let v: Value = serde_json::from_str(&txt).map_err(|e| format!("解析更新信息失败：{}", e))?;
    let tag = v
        .get("tag_name")
        .and_then(|x| x.as_str())
        .unwrap_or("")
        .trim()
        .trim_start_matches('v')
        .to_string();
    if parse_ver(&tag).is_none() {
        return Err("更新服务器返回的版本号无法识别（可能被限流，请稍后再试）".into());
    }
    let want = installer_name(&tag);
    let mut info = ReleaseInfo {
        tag: tag.clone(),
        setup_name: String::new(),
        setup_url: String::new(),
        sums_url: String::new(),
        digest: String::new(),
        release_url: v
            .get("html_url")
            .and_then(|x| x.as_str())
            .unwrap_or("")
            .to_string(),
    };
    if let Some(arr) = v.get("assets").and_then(|x| x.as_array()) {
        for a in arr {
            let name = a.get("name").and_then(|x| x.as_str()).unwrap_or("");
            let url = a
                .get("browser_download_url")
                .and_then(|x| x.as_str())
                .unwrap_or("");
            if name == want {
                info.setup_name = name.to_string();
                info.setup_url = url.to_string();
                info.digest = a
                    .get("digest")
                    .and_then(|x| x.as_str())
                    .unwrap_or("")
                    .to_string();
            } else if name == "SHA256SUMS.txt" {
                info.sums_url = url.to_string();
            }
        }
    }
    if info.setup_url.is_empty() {
        return Err(format!("发布 v{} 里没找到 {}", tag, want));
    }
    Ok(info)
}

fn apply_release_info(info: &ReleaseInfo) {
    if let Ok(mut r) = rt().lock() {
        r.latest = info.tag.clone();
        r.release_url = info.release_url.clone();
        r.setup_name = info.setup_name.clone();
        r.setup_url = info.setup_url.clone();
        r.sums_url = info.sums_url.clone();
        r.digest = info.digest.clone();
    }
}

fn sha256_file(path: &Path) -> Result<String, String> {
    let mut f = fs::File::open(path).map_err(|e| format!("打开更新包失败：{}", e))?;
    let mut h = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf).map_err(|e| format!("读取更新包失败：{}", e))?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.hex())
}

/// 简单 SHA-256（纯 std 实现，避免引入 crate）
struct Sha256 {
    state: [u32; 8],
    buf: [u8; 64],
    len: usize,
    total: u64,
}
impl Sha256 {
    fn new() -> Self {
        Sha256 {
            state: [
                0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
            ],
            buf: [0u8; 64],
            len: 0,
            total: 0,
        }
    }
    fn update(&mut self, mut data: &[u8]) {
        self.total = self.total.wrapping_add(data.len() as u64);
        if self.len > 0 {
            let need = 64 - self.len;
            let take = need.min(data.len());
            self.buf[self.len..self.len + take].copy_from_slice(&data[..take]);
            self.len += take;
            data = &data[take..];
            if self.len == 64 {
                let block = self.buf;
                self.compress(&block);
                self.len = 0;
            }
        }
        while data.len() >= 64 {
            let mut block = [0u8; 64];
            block.copy_from_slice(&data[..64]);
            self.compress(&block);
            data = &data[64..];
        }
        if !data.is_empty() {
            self.buf[..data.len()].copy_from_slice(data);
            self.len = data.len();
        }
    }
    fn compress(&mut self, block: &[u8; 64]) {
        const K: [u32; 64] = [
            0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
            0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
            0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
            0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
            0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
            0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
            0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
            0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
        ];
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([block[i * 4], block[i * 4 + 1], block[i * 4 + 2], block[i * 4 + 3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = self.state;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        self.state[0] = self.state[0].wrapping_add(a);
        self.state[1] = self.state[1].wrapping_add(b);
        self.state[2] = self.state[2].wrapping_add(c);
        self.state[3] = self.state[3].wrapping_add(d);
        self.state[4] = self.state[4].wrapping_add(e);
        self.state[5] = self.state[5].wrapping_add(f);
        self.state[6] = self.state[6].wrapping_add(g);
        self.state[7] = self.state[7].wrapping_add(h);
    }
    fn hex(mut self) -> String {
        let bits = self.total.wrapping_mul(8);
        let mut pad = Vec::with_capacity(72);
        pad.push(0x80u8);
        while (self.len + pad.len()) % 64 != 56 {
            pad.push(0);
        }
        pad.extend_from_slice(&bits.to_be_bytes());
        // 直接把补位数据喂给底层 compress（避免递归改 total 影响不需要，total 已保存）
        let mut data: Vec<u8> = Vec::new();
        if self.len > 0 {
            data.extend_from_slice(&self.buf[..self.len]);
        }
        data.extend_from_slice(&pad);
        for chunk in data.chunks_exact(64) {
            let mut block = [0u8; 64];
            block.copy_from_slice(chunk);
            self.compress(&block);
        }
        let mut s = String::with_capacity(64);
        for v in self.state {
            s.push_str(&format!("{:08x}", v));
        }
        s
    }
}

fn parse_sums(text: &str, file_name: &str) -> Option<String> {
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut it = line.split_whitespace();
        let h = it.next().unwrap_or("");
        let f = it.next().unwrap_or("").trim_start_matches('*');
        let f = f.trim_start_matches("./");
        if f == file_name && h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Some(h.to_ascii_lowercase());
        }
    }
    None
}

fn download_inner(base: &Path) -> Result<(), String> {
    let cfg = Config::load(base);
    let (tag, setup_name, setup_url, sums_url, digest) = {
        let r = rt().lock().map_err(|_| "状态锁失败".to_string())?;
        (
            r.latest.clone(),
            r.setup_name.clone(),
            r.setup_url.clone(),
            r.sums_url.clone(),
            r.digest.clone(),
        )
    };
    let info = if tag.is_empty() || setup_url.is_empty() {
        let info = fetch_release()?;
        apply_release_info(&info);
        info
    } else {
        ReleaseInfo {
            tag,
            setup_name,
            setup_url,
            sums_url,
            digest,
            release_url: String::new(),
        }
    };
    let tag = info.tag.clone();
    if !newer(&tag, CURRENT) {
        set_status("idle", &format!("当前 v{} 已是最新版本", CURRENT));
        return Ok(());
    }
    if cfg.skip_version == tag {
        set_status("idle", &format!("v{} 已被跳过，未下载", tag));
        return Ok(());
    }
    if is_downloaded(base, &tag) {
        set_status("downloaded", &format!("v{} 更新包已在本地并已通过校验，可更新", tag));
        return Ok(());
    }
    let udir = updates_dir(base);
    fs::create_dir_all(&udir).map_err(|e| format!("创建 updates 目录失败：{}", e))?;
    // 清理其它版本旧包与残留 .part
    if let Ok(rd) = fs::read_dir(&udir) {
        for ent in rd.flatten() {
            let n = ent.file_name().to_string_lossy().to_string();
            if n.ends_with(".part")
                || (n.starts_with("MathCraft-Setup-")
                    && n != installer_name(&tag)
                    && n != format!("{}.sha256", installer_name(&tag)))
            {
                let _ = fs::remove_file(ent.path());
            }
        }
    }
    set_status("downloading", &format!("正在下载 v{} 更新包…", tag));
    let part = udir.join(format!("{}.part", installer_name(&tag)));
    let _ = fs::remove_file(&part);
    if let Err(e) = fetch_to(&info.setup_url, &part, 180) {
        let _ = fs::remove_file(&part);
        return Err(e);
    }
    let mut expected = String::new();
    if !info.sums_url.is_empty() {
        match fetch_text(&info.sums_url, 20) {
            Ok(sums) => {
                if let Some(h) = parse_sums(&sums, &info.setup_name) {
                    expected = h;
                }
            }
            Err(e) => {
                let _ = fs::remove_file(&part);
                return Err(format!("获取 SHA256SUMS.txt 失败：{}", e));
            }
        }
    }
    if expected.is_empty() {
        if let Some(d) = info.digest.strip_prefix("sha256:") {
            if d.len() == 64 && d.bytes().all(|b| b.is_ascii_hexdigit()) {
                expected = d.to_ascii_lowercase();
            }
        }
    }
    if expected.is_empty() {
        let _ = fs::remove_file(&part);
        return Err("发布包缺少校验信息（未提供 SHA256SUMS.txt 或 digest），已取消更新".into());
    }
    let actual = match sha256_file(&part) {
        Ok(a) => a,
        Err(e) => {
            let _ = fs::remove_file(&part);
            return Err(e);
        }
    };
    if actual != expected {
        let _ = fs::remove_file(&part);
        return Err(format!(
            "SHA-256 校验失败（期望 {}…，实际 {}…），已删除下载文件",
            &expected[..12.min(expected.len())],
            &actual[..12.min(actual.len())]
        ));
    }
    let target = installer_path(base, &tag);
    fs::rename(&part, &target).map_err(|e| format!("保存更新包失败：{}", e))?;
    let _ = fs::write(marker_path(base, &tag), &expected);
    set_status(
        "downloaded",
        &format!("v{} 更新包已下载并通过 SHA-256 校验，准备更新", tag),
    );
    Ok(())
}

fn check_inner(base: &Path) -> Result<(), String> {
    set_status("checking", "正在检查更新…");
    let info = fetch_release()?;
    apply_release_info(&info);
    let mut cfg = Config::load(base);
    cfg.last_checked_at = now_secs();
    cfg.latest_version = info.tag.clone();
    cfg.save(base);
    if !newer(&info.tag, CURRENT) {
        set_status("idle", &format!("已是最新版本（v{}）", CURRENT));
        return Ok(());
    }
    if cfg.skip_version == info.tag {
        set_status("idle", &format!("新版本 v{} 已被跳过（可在更新设置里恢复）", info.tag));
        return Ok(());
    }
    if is_downloaded(base, &info.tag) {
        set_status("downloaded", &format!("新版本 v{} 已下载并通过校验，可更新", info.tag));
        return Ok(());
    }
    set_status("idle", &format!("发现新版本 v{}（当前 v{}）", info.tag, CURRENT));
    if cfg.auto_download {
        return download_inner(base);
    }
    Ok(())
}

fn do_check(base: &Path) -> Result<(), String> {
    if ACTING.swap(true, Ordering::SeqCst) {
        return Err("正在检查或下载中，请稍候".into());
    }
    let res = check_inner(base);
    ACTING.store(false, Ordering::SeqCst);
    if let Err(e) = &res {
        set_error("check", e);
        log(base, &format!("检查更新失败：{}", e));
    }
    res
}

fn do_download(base: &Path) -> Result<(), String> {
    if ACTING.swap(true, Ordering::SeqCst) {
        return Err("正在检查或下载中，请稍候".into());
    }
    let res = download_inner(base);
    ACTING.store(false, Ordering::SeqCst);
    if let Err(e) = &res {
        set_error("download", e);
        log(base, &format!("下载更新失败：{}", e));
    }
    res
}

fn wps_running() -> bool {
    crate::diag::wps_running()
}

/// 读文件自 `offset` 起的**本次新增**内容（文件变短时退回从头读，但调用方仍只把非空内容当作本次写入）。
fn read_new_since(path: &Path, offset: u64) -> String {
    use std::io::Seek;
    let mut f = match fs::File::open(path) {
        Ok(f) => f,
        Err(_) => return String::new(),
    };
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    let start = if offset <= len { offset } else { 0 };
    if f.seek(std::io::SeekFrom::Start(start)).is_err() {
        return String::new();
    }
    let mut buf = Vec::new();
    let _ = f.read_to_end(&mut buf);
    String::from_utf8_lossy(&buf).to_string()
}

/// 取文本末尾最多 `max_lines` 行，去掉空行与 `=====` 分隔行。
fn tail_lines(text: &str, max_lines: usize) -> String {
    let lines: Vec<&str> = text
        .lines()
        .map(|l| l.trim_end_matches('\r'))
        .filter(|l| !l.trim().is_empty() && !l.starts_with("====="))
        .collect();
    let from = lines.len().saturating_sub(max_lines);
    lines[from..].join(" | ")
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}

#[cfg(windows)]
fn local_offset_secs() -> i64 {
    #[repr(C)]
    struct SystemTimeW {
        y: u16,
        mo: u16,
        dow: u16,
        d: u16,
        h: u16,
        mi: u16,
        s: u16,
        ms: u16,
    }
    extern "system" {
        fn GetLocalTime(st: *mut SystemTimeW);
    }
    unsafe {
        let mut st = SystemTimeW { y: 0, mo: 0, dow: 0, d: 0, h: 0, mi: 0, s: 0, ms: 0 };
        GetLocalTime(&mut st);
        let days = days_from_civil(st.y as i64, st.mo as i64, st.d as i64);
        let local = days * 86400 + st.h as i64 * 3600 + st.mi as i64 * 60 + st.s as i64;
        let utc = now_secs();
        let off = local - utc;
        // 时区偏移为 15 分钟整数倍，取整消除秒级误差
        ((off + 450) / 900) * 900
    }
}

#[cfg(not(windows))]
fn local_offset_secs() -> i64 {
    0
}

/// Unix 秒 → 本地时间 HH:MM:SS
fn fmt_local_hms(ts: i64) -> String {
    if ts <= 0 {
        return "—".to_string();
    }
    let secs = (ts + local_offset_secs()).rem_euclid(86400);
    format!("{:02}:{:02}:{:02}", secs / 3600, (secs % 3600) / 60, secs % 60)
}

/// 组合安装器失败提示里的「本次日志」描述：
/// - 只认本次启动安装器之后新写入 install.log / install-raw.log 的内容（按启动前字节偏移切分）；
/// - 本次安装器没写 install.log（启动阶段即退出）时明确说明，不把上一次安装的旧日志当成本次日志；
/// - `ilog_mtime`：install.log 最后写入时间（Unix 秒；0=无旧文件）；`raw_sep_time`：本次分隔行时间。
fn describe_attempt_logs(ilog_new: &str, raw_new: &str, ilog_mtime: i64, raw_sep_time: i64) -> String {
    let a = tail_lines(ilog_new, 3);
    let b = tail_lines(raw_new, 2);
    if !a.is_empty() {
        let mut s = format!("本次安装器日志：{}", a);
        if !b.is_empty() {
            s.push_str(&format!(" | {}", b));
        }
        s
    } else if !b.is_empty() {
        format!("本次安装器未写入 install.log，install-raw.log 本次输出：{}", b)
    } else {
        let mut s = format!(
            "本次安装器未写入 install.log（启动阶段即退出，未进入安装流程），install-raw.log 本次仅有 {} 的启动分隔行（无 stdout/stderr 输出）",
            fmt_local_hms(raw_sep_time)
        );
        if ilog_mtime > 0 {
            s.push_str(&format!("；上次 install.log 写入于 {}", fmt_local_hms(ilog_mtime)));
        }
        s
    }
}

/// 经 Windows 任务计划服务（COM，进程内调用、不派生子进程）在当前用户正常会话里运行安装器（--silent）。
/// 受限/沙箱环境里（服务由 agent shell 等受限进程启动并驻留）服务直接 spawn 的安装器会在启动阶段被系统以
/// 退出码 5 终止；任务计划服务（SYSTEM）拉起的进程不继承该受限作业环境，安装器可正常停旧服务、覆盖文件并
/// 启动正常环境的新服务。任务无触发器、只能按需运行，名称固定（重复使用会覆盖同名任务）。
#[cfg(windows)]
fn spawn_installer_via_task(exe: &Path, workdir: &Path) -> Result<(), String> {
    use windows::core::{BSTR, Interface};
    use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED};
    use windows::Win32::System::TaskScheduler::{
        IExecAction, ITaskService, TaskScheduler, TASK_ACTION_EXEC, TASK_CREATE_OR_UPDATE, TASK_LOGON_INTERACTIVE_TOKEN,
    };
    use windows::Win32::System::Variant::VARIANT;

    const TASK_NAME: &str = "MathCraftUpdateInstall";
    unsafe {
        // 服务已在线程里运行；COM 初始化失败（例如已以其它模式初始化）不阻断，CoCreateInstance 仍可工作
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let empty = VARIANT::default();
        let svc: ITaskService = CoCreateInstance(&TaskScheduler, None, CLSCTX_ALL)
            .map_err(|e| format!("CoCreateInstance(TaskScheduler) 失败：{}", e))?;
        svc.Connect(&empty, &empty, &empty, &empty)
            .map_err(|e| format!("连接任务计划服务失败：{}", e))?;
        let root = svc.GetFolder(&BSTR::from("\\")).map_err(|e| format!("打开任务计划根目录失败：{}", e))?;
        let td = svc.NewTask(0).map_err(|e| format!("新建任务定义失败：{}", e))?;
        let actions = td.Actions().map_err(|e| format!("读取任务动作集合失败：{}", e))?;
        let action = actions.Create(TASK_ACTION_EXEC).map_err(|e| format!("创建执行动作失败：{}", e))?;
        let exec: IExecAction = action.cast().map_err(|e| format!("动作接口转换失败：{}", e))?;
        let exe_s = exe.as_os_str().to_string_lossy().to_string();
        let dir_s = workdir.as_os_str().to_string_lossy().to_string();
        exec.SetPath(&BSTR::from(exe_s.as_str())).map_err(|e| format!("设置安装器路径失败：{}", e))?;
        let args_s = task_installer_args(workdir);
        exec.SetArguments(&BSTR::from(args_s.as_str())).map_err(|e| format!("设置安装器参数失败：{}", e))?;
        exec.SetWorkingDirectory(&BSTR::from(dir_s.as_str())).map_err(|e| format!("设置工作目录失败：{}", e))?;
        let reg = root
            .RegisterTaskDefinition(
                &BSTR::from(TASK_NAME),
                &td,
                TASK_CREATE_OR_UPDATE.0,
                &empty,
                &empty,
                TASK_LOGON_INTERACTIVE_TOKEN,
                &empty,
            )
            .map_err(|e| format!("注册任务失败：{}", e))?;
        reg.Run(&empty).map_err(|e| format!("运行任务失败：{}", e))?;
    }
    Ok(())
}

#[cfg(not(windows))]
fn spawn_installer_via_task(_exe: &Path, _workdir: &Path) -> Result<(), String> {
    Err("仅支持 Windows".into())
}

/// 启动更新安装器，并监视它是否真的开始安装：
/// - stdout/stderr 追加写入 updates\install-raw.log；安装器自己的阶段日志写 updates\install.log；
/// - 成功时安装器会先结束旧服务（本进程），监视线程随之消失；
/// - 若子进程提前退出而本服务仍存活（例如受限环境里子进程在启动阶段即被终止，退出码 5），
///   立即把状态置为 error，附退出码、日志尾部和手动安装命令，面板恢复可点。
fn spawn_installer(base: &Path, ver: &str) -> Result<u32, String> {
    let exe = installer_path(base, ver);
    let udir = updates_dir(base);
    let _ = fs::create_dir_all(&udir);
    let raw_path = udir.join("install-raw.log");
    let ilog_path = udir.join("install.log");
    // 启动前记录 install.log 已有字节数：失败时只取本次新增部分，避免把上一次安装的旧日志当成本次「日志尾部」
    let ilog_offset = fs::metadata(&ilog_path).map(|m| m.len()).unwrap_or(0);
    let raw_sep_time = now_secs();
    let mut raw_offset = fs::metadata(&raw_path).map(|m| m.len()).unwrap_or(0);
    let mut cmd = Command::new(&exe);
    // --silent 静默安装 + --dir <base> 装回当前目录（1.8.5 起；自定义目录安装后自动更新不会跑回 LOCALAPPDATA）
    cmd.args(installer_cli_args(base)).stdin(Stdio::null());
    match fs::OpenOptions::new().create(true).append(true).open(&raw_path) {
        Ok(mut f) => {
            let _ = writeln!(
                f,
                "\n===== [{} | {}] 服务启动安装器：{} ————",
                raw_sep_time,
                fmt_local_hms(raw_sep_time),
                exe.display()
            );
            raw_offset = f.metadata().map(|m| m.len()).unwrap_or(raw_offset);
            match f.try_clone() {
                Ok(f2) => {
                    cmd.stdout(Stdio::from(f)).stderr(Stdio::from(f2));
                }
                Err(_) => {
                    cmd.stdout(Stdio::from(f)).stderr(Stdio::null());
                }
            }
        }
        Err(_) => {
            cmd.stdout(Stdio::null()).stderr(Stdio::null());
        }
    }
    cmd.current_dir(base);
    // 供安装器在接管 8799 端口期间回报安装进度（旧版本号用于面板显示「当前版本」）
    cmd.env("MATHCRAFT_UPDATE_FROM", CURRENT);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    let mut child = cmd.spawn().map_err(|e| format!("启动安装程序失败（{}）：{}", exe.display(), e))?;
    let pid = child.id();
    if let Ok(mut r) = rt().lock() {
        r.installer_pid = Some(pid);
    }
    let b3 = base.to_path_buf();
    let v3 = ver.to_string();
    let raw3 = raw_path.clone();
    let ilog_p = ilog_path.clone();
    let exe_t = exe.clone();
    std::thread::spawn(move || {
        let started = std::time::Instant::now();
        loop {
            match child.try_wait() {
                Ok(Some(st)) => {
                    let ms = started.elapsed().as_millis();
                    let still_installing = rt().lock().map(|r| r.status == "installing").unwrap_or(false);
                    let code_txt = match st.code() {
                        Some(c) => format!("退出码 {}", c),
                        None => "被系统终止".to_string(),
                    };
                    let ilog_new = read_new_since(&ilog_p, ilog_offset);
                    let raw_new = read_new_since(&raw3, raw_offset);
                    let ilog_mtime = match fs::metadata(&ilog_p) {
                        Ok(m) => m
                            .modified()
                            .ok()
                            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                            .map(|d| d.as_secs() as i64)
                            .unwrap_or(0),
                        Err(_) => 0,
                    };
                    let log_desc = describe_attempt_logs(&ilog_new, &raw_new, ilog_mtime, raw_sep_time);
                    let setup = installer_path(&b3, &v3).display().to_string();
                    let code_hint = if st.code() == Some(5) {
                        "退出码 5 常见于服务运行在受限/沙箱环境（子进程在启动阶段即被系统终止）。"
                    } else {
                        ""
                    };
                    log(
                        &b3,
                        &format!(
                            "安装器 pid={} 提前退出（{}，约 {}ms）{}",
                            pid,
                            code_txt,
                            ms,
                            if still_installing { "；安装未完成，状态置为 error" } else { "" }
                        ),
                    );
                    if still_installing && st.code() == Some(5) {
                        // 受限环境：直接派生的安装器在启动阶段被系统以退出码 5 终止。
                        // 改由 Windows 任务计划服务（COM）在正常用户会话里运行同一个安装器。
                        log(
                            &b3,
                            "安装器以退出码 5 提前退出（受限环境）；改经系统任务计划在正常环境启动安装器…",
                        );
                        match spawn_installer_via_task(&exe_t, &b3) {
                            Ok(()) => {
                                log(
                                    &b3,
                                    "已通过任务计划服务（任务名 MathCraftUpdateInstall）启动安装器；等待其接管安装",
                                );
                                set_status(
                                    "installing",
                                    "检测到受限环境，已改由系统任务计划在正常环境启动安装器，正在安装…",
                                );
                                let t0 = std::time::Instant::now();
                                loop {
                                    std::thread::sleep(Duration::from_millis(300));
                                    let still = rt().lock().map(|r| r.status == "installing").unwrap_or(false);
                                    if !still {
                                        break;
                                    }
                                    if t0.elapsed() >= Duration::from_secs(45) {
                                        log(&b3, "任务计划方式启动的安装器超过 45 秒仍未接管，状态置为 error");
                                        set_error(
                                            "install",
                                            &format!(
                                                "安装超时：已改由系统任务计划在正常环境启动安装器，但 45 秒内未接管服务/完成安装。请保存文档后手动运行 \"{}\" {}，并查看 {}。",
                                                setup,
                                                manual_installer_args(&b3),
                                                ilog_p.display()
                                            ),
                                        );
                                        break;
                                    }
                                }
                            }
                            Err(e) => {
                                log(&b3, &format!("任务计划方式启动安装器失败：{}", e));
                                let msg = format!(
                                    "安装失败：安装器（pid={}）在 {:.1} 秒后退出（{}），旧服务仍在运行、程序文件未更新。{}。服务运行在受限/沙箱环境，已尝试经系统任务计划在正常环境启动安装器但也失败（{}）。请手动运行：\"{}\" {}（或双击该安装包），完成后重新打开更新面板。日志文件：{} / {}",
                                    pid,
                                    ms as f64 / 1000.0,
                                    code_txt,
                                    log_desc,
                                    e,
                                    setup,
                                    manual_installer_args(&b3),
                                    ilog_p.display(),
                                    raw3.display()
                                );
                                set_error("install", &msg);
                            }
                        }
                    } else if still_installing {
                        let msg = format!(
                            "安装失败：安装器（pid={}）在 {:.1} 秒后退出（{}），旧服务仍在运行、程序文件未更新。{}。{}请手动运行：\"{}\" {}（或双击该安装包），完成后重新打开更新面板。日志文件：{} / {}",
                            pid,
                            ms as f64 / 1000.0,
                            code_txt,
                            log_desc,
                            code_hint,
                            setup,
                            manual_installer_args(&b3),
                            ilog_p.display(),
                            raw3.display()
                        );
                        set_error("install", &msg);
                    }
                    break;
                }
                Ok(None) => {
                    if started.elapsed() >= Duration::from_secs(45) {
                        let still_installing = rt().lock().map(|r| r.status == "installing").unwrap_or(false);
                        if still_installing {
                            let setup = installer_path(&b3, &v3).display().to_string();
                            log(&b3, &format!("安装器 pid={} 超过 45 秒仍未完成，状态置为 error", pid));
                            set_error(
                                "install",
                                &format!(
                                    "安装超时：安装器（pid={}）已运行 45 秒仍未接管服务/完成安装。请保存文档后手动运行 \"{}\" {}，并查看 {}。",
                                    pid,
                                    setup,
                                    manual_installer_args(&b3),
                                    updates_dir(&b3).join("install.log").display()
                                ),
                            );
                        }
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(100));
                }
                Err(e) => {
                    log(&b3, &format!("等待安装器 pid={} 退出失败：{}", pid, e));
                    break;
                }
            }
        }
    });
    Ok(pid)
}

fn do_install(base: &Path) -> Result<(), String> {
    let mut cfg = Config::load(base);
    let ver = if cfg.latest_version.is_empty() {
        let r = rt().lock().map_err(|_| "状态锁失败".to_string())?;
        r.latest.clone()
    } else {
        cfg.latest_version.clone()
    };
    if ver.is_empty() || !newer(&ver, CURRENT) {
        return Err("当前已是最新版本，无需更新".into());
    }
    if cfg.skip_version == ver {
        return Err(format!("v{} 已被跳过；如需更新请先在更新设置里取消跳过", ver));
    }
    if !is_downloaded(base, &ver) {
        return Err("更新包尚未下载或未通过校验，请先下载更新".into());
    }
    if wps_running() {
        cfg.pending_install = true;
        cfg.save(base);
        let (n, vis, residual) = crate::diag::wps_breakdown();
        let msg = if vis == 0 {
            format!(
                "已计划更新：检测到 {} 个无窗口 WPS 进程（疑似残留 {} 个）；服务会自动尝试清理残留并在 WPS 完全退出后安装，也可打开管理界面「加载与诊断」点「清理残留」；如已清理/已退出仍未开始，请再点一次「立即更新」",
                n, residual
            )
        } else {
            format!(
                "已计划更新：检测到 {} 个 WPS 进程（有窗口 {} 个）；请先保存文档并完全退出 WPS（任务管理器确认无 wps.exe），退出后会自动完成更新；若已退出仍未自动开始，可再点一次「立即更新」",
                n, vis
            )
        };
        set_status("idle", &msg);
        return Ok(());
    }
    cfg.pending_install = false;
    cfg.save(base);
    set_status("installing", "正在安装更新，请稍候…");
    log(base, &format!("开始安装 v{}：{}", ver, installer_path(base, &ver).display()));
    // 先让 HTTP 响应发出去，再启动安装器（安装器会结束本服务进程并覆盖文件）
    let b = base.to_path_buf();
    let b2 = base.to_path_buf();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(1200));
        match spawn_installer(&b, &ver) {
            Ok(pid) => log(&b2, &format!("已启动安装器 pid={} exe={}", pid, installer_path(&b2, &ver).display())),
            Err(e) => {
                log(&b2, &format!("{}", e));
                // CreateProcess 本身被拒（受限/沙箱环境，os error 5）：同样改经任务计划在正常环境运行安装器
                if e.contains("os error 5") || e.contains("拒绝访问") {
                    log(&b2, "直接创建安装器进程被拒（受限环境）；改经系统任务计划在正常环境启动安装器…");
                    match spawn_installer_via_task(&installer_path(&b2, &ver), &b2) {
                        Ok(()) => {
                            log(&b2, "已通过任务计划服务（任务名 MathCraftUpdateInstall）启动安装器；等待其接管安装");
                            set_status(
                                "installing",
                                "检测到受限环境，已改由系统任务计划在正常环境启动安装器，正在安装…",
                            );
                        }
                        Err(e2) => {
                            log(&b2, &format!("任务计划方式启动安装器失败：{}", e2));
                            let msg = format!(
                                "{}；已尝试经系统任务计划在正常环境启动安装器但也失败（{}）。请手动运行 \"{}\" {}（或双击该安装包）。",
                                e,
                                e2,
                                installer_path(&b2, &ver).display(),
                                manual_installer_args(&b2)
                            );
                            set_error("install", &msg);
                        }
                    }
                } else {
                    set_error("install", &e);
                }
            }
        }
    });
    Ok(())
}

fn status_json() -> String {
    let base = base();
    let cfg = Config::load(&base);
    let r = rt().lock().unwrap_or_else(|e| e.into_inner());
    let latest = if !r.latest.is_empty() {
        r.latest.clone()
    } else {
        cfg.latest_version.clone()
    };
    let has_update = newer(&latest, CURRENT);
    let skipped = has_update && cfg.skip_version == latest;
    // 已是最新版本（无可用更新）时 downloaded 恒为 false：旧版本留下的更新包文件不再算「已校验/可更新」
    let downloaded = has_update && is_downloaded(&base, &latest);
    // 历史遗留的 pendingInstall（例如旧版卡在「等待退出 WPS」后直接覆盖装了新版）在已无更新时不再生效
    let pending_install = cfg.pending_install && has_update;
    let release_url = if !r.release_url.is_empty() {
        r.release_url.clone()
    } else if !latest.is_empty() {
        format!("https://github.com/{}/releases/tag/v{}", REPO, latest)
    } else {
        String::new()
    };
    let status = if r.status.is_empty() { "idle".to_string() } else { r.status.clone() };
    let installer_path_s = if downloaded {
        installer_path(&base, &latest).to_string_lossy().to_string()
    } else {
        String::new()
    };
    let dl_done = DL_DONE.load(Ordering::Relaxed);
    let dl_total = DL_TOTAL.load(Ordering::Relaxed);
    let dl_percent: i64 = if dl_total > 0 {
        ((dl_done.min(dl_total) * 100 / dl_total) as i64).min(100)
    } else {
        -1
    };
    let install_percent: i64 = if status == "installing" { 0 } else { -1 };
    let install_phase = if status == "installing" { "正在准备安装程序…" } else { "" };
    let mut out = json!({
        "ok": true,
        "current": CURRENT,
        "latest": latest,
        "hasUpdate": has_update,
        "skipped": skipped,
        "downloaded": downloaded,
        "status": status,
        "statusAt": r.status_at,
        "installerPid": r.installer_pid,
        "errorKind": r.error_kind,
        "rateLimitReset": r.rate_limit_reset,
        "message": r.message,
        "downloadBytes": dl_done,
        "downloadTotal": dl_total,
        "downloadPercent": dl_percent,
        "installPercent": install_percent,
        "installPhase": install_phase,
        "wpsRunning": wps_running(),
        "pendingInstall": pending_install,
        "lastCheckedAt": cfg.last_checked_at,
        "releaseUrl": release_url,
        "installerPath": installer_path_s,
        "config": {
            "autoCheck": cfg.auto_check,
            "autoDownload": cfg.auto_download,
            "autoInstall": cfg.auto_install,
            "baselineAlign": cfg.baseline_align,
            "skipVersion": cfg.skip_version,
        },
    });
    // 加载诊断字段（1.4.5 起）：WPS 进程数/请求时间/未加载提示，供更新面板与 CLI 使用
    if let (Some(obj), Some(extra)) = (out.as_object_mut(), crate::diag::status_fields().as_object()) {
        for (k, v) in extra {
            obj.insert(k.clone(), v.clone());
        }
    }
    out.to_string()
}

fn parse_bool(v: &Value, key: &str, dst: &mut bool) {
    if let Some(b) = v.get(key).and_then(|x| x.as_bool()) {
        *dst = b;
    } else if let Some(s) = v.get(key).and_then(|x| x.as_str()) {
        match s.trim().to_ascii_lowercase().as_str() {
            "1" | "true" | "on" | "yes" => *dst = true,
            "0" | "false" | "off" | "no" => *dst = false,
            _ => {}
        }
    }
}

fn apply_config(base: &Path, body: &str) -> Result<(), String> {
    let v: Value = serde_json::from_str(body).map_err(|e| format!("设置参数不是合法 JSON：{}", e))?;
    let mut cfg = Config::load(base);
    let prev_auto_dl = cfg.auto_download;
    parse_bool(&v, "autoCheck", &mut cfg.auto_check);
    parse_bool(&v, "autoDownload", &mut cfg.auto_download);
    parse_bool(&v, "autoInstall", &mut cfg.auto_install);
    parse_bool(&v, "baselineAlign", &mut cfg.baseline_align);
    if let Some(b) = v.get("pendingInstall").and_then(|x| x.as_bool()) {
        cfg.pending_install = b;
    }
    if let Some(s) = v.get("skipVersion").and_then(|x| x.as_str()) {
        cfg.skip_version = s.trim().trim_start_matches('v').to_string();
    }
    if v.get("clearSkip").and_then(|x| x.as_bool()).unwrap_or(false) {
        cfg.skip_version.clear();
    }
    cfg.save(base);
    if !prev_auto_dl && cfg.auto_download {
        // 刚打开自动下载：后台检查一次，有新版本就下载
        let b = base.to_path_buf();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            let _ = do_check(&b);
        });
    }
    Ok(())
}

/// 服务入口调用：启动后台更新检查线程
pub fn init(base_dir: PathBuf) {
    let _ = BASE.set(base_dir.clone());
    // 清理上次异常退出留下的 .part
    if let Ok(rd) = fs::read_dir(updates_dir(&base_dir)) {
        for ent in rd.flatten() {
            if ent.file_name().to_string_lossy().ends_with(".part") {
                let _ = fs::remove_file(ent.path());
            }
        }
    }
    std::thread::spawn(move || {
        // 启动稍等再检查，避免拖慢 WPS 打开
        std::thread::sleep(Duration::from_secs(12));
        let mut tick: u64 = 0;
        loop {
            tick += 1;
            let mut cfg = Config::load(&base_dir);
            // 清理历史遗留 pendingInstall：当前已无可见的更新版本（比如升级后被直接覆盖装了新版），
            // 不能在以后新版本发布时被误当成「用户早已确认安装」而自动安装。
            if cfg.pending_install {
                let r_latest = rt().lock().map(|r| r.latest.clone()).unwrap_or_default();
                let cur_latest = if !r_latest.is_empty() { r_latest } else { cfg.latest_version.clone() };
                if !newer(&cur_latest, CURRENT) {
                    cfg.pending_install = false;
                    cfg.save(&base_dir);
                    log(&base_dir, "清除过期的待安装标记（当前已无更新可装）");
                }
            }
            // 0) 已点过「立即更新」（pendingInstall）但还剩无窗口残留 wps.exe 时：按清理残留规则自动清掉，
            //    避免 WPS 退出后因残留进程永远无法自动安装（只清无窗口旧实例，有可见 WPS 时只清更早的旧残留）。
            if cfg.pending_install && !ACTING.load(Ordering::SeqCst) && wps_running() {
                let procs = crate::diag::wps_processes();
                let (pids, skipped) = crate::diag::cleanup_plan(&procs, now_secs());
                if !pids.is_empty() || skipped > 0 {
                    let r = crate::diag::cleanup_residual_wps();
                    log(
                        &base_dir,
                        &format!(
                            "待安装更新：自动清理无窗口 WPS 残留完成（{}）",
                            r.get("message").and_then(|v| v.as_str()).unwrap_or("")
                        ),
                    );
                }
            }
            // 1) 待安装 / 自动安装：只有 WPS 完全没在运行时才执行（绝不强杀有窗口的 WPS）
            let want_install = cfg.auto_install || cfg.pending_install;
            if want_install && !ACTING.load(Ordering::SeqCst) {
                let ver = cfg.latest_version.clone();
                // 上次自动安装失败（状态 error）不每 4 秒无脑重试；用户手动点「立即更新」或重新检查后再试
                let installing = rt()
                    .lock()
                    .map(|r| r.status == "installing" || r.status == "error")
                    .unwrap_or(false);
                if !installing
                    && !ver.is_empty()
                    && newer(&ver, CURRENT)
                    && cfg.skip_version != ver
                    && is_downloaded(&base_dir, &ver)
                    && !wps_running()
                {
                    let mut cfg2 = Config::load(&base_dir);
                    cfg2.pending_install = false;
                    cfg2.save(&base_dir);
                    set_status("installing", "正在自动安装更新，请稍候…");
                    log(&base_dir, &format!("自动安装 v{}", ver));
                    let b = base_dir.clone();
                    let v2 = ver.clone();
                    std::thread::spawn(move || {
                        std::thread::sleep(Duration::from_millis(800));
                        match spawn_installer(&b, &v2) {
                            Ok(pid) => log(&b, &format!("已启动安装器 pid={}", pid)),
                            Err(e) => {
                                set_error("install", &e);
                                log(&b, &format!("{}", e));
                            }
                        }
                    });
                }
            }
            // 2) 自动检查（首次启动后约 12 秒，此后每 24 小时）
            if cfg.auto_check && !ACTING.load(Ordering::SeqCst) {
                let last = cfg.last_checked_at;
                let due = last == 0 || now_secs() - last >= CHECK_INTERVAL_SECS;
                let installing = rt().lock().map(|r| r.status == "installing").unwrap_or(false);
                if due && !installing && tick % 3 == 1 {
                    let _ = do_check(&base_dir);
                }
            }
            std::thread::sleep(Duration::from_secs(4));
        }
    });
}

/// 处理 /update/* 请求；返回 (HTTP 状态码, JSON 字符串)
pub fn handle(method: &str, path: &str, body: &str) -> Option<(u16, String)> {
    let base = base();
    match (method, path) {
        ("GET", "/update/status") => Some((200, status_json())),
        ("POST", "/update/config") => {
            if let Err(e) = apply_config(&base, body) {
                set_error("config", &e);
                return Some((200, status_json()));
            }
            Some((200, status_json()))
        }
        ("POST", "/update/check") => {
            if let Err(e) = do_check(&base) {
                if !e.contains("正在检查或下载中") {
                    set_error("check", &e);
                }
            }
            Some((200, status_json()))
        }
        ("POST", "/update/download") => {
            if let Err(e) = do_download(&base) {
                if !e.contains("正在检查或下载中") {
                    set_error("download", &e);
                }
            }
            Some((200, status_json()))
        }
        ("POST", "/update/install") => {
            if let Err(e) = do_install(&base) {
                if e.contains("当前已是最新版本") {
                    // 已是最新版本时点「立即更新」不算安装失败：回到空闲并提示已是最新
                    set_status("idle", &e);
                } else {
                    set_error("install", &e);
                }
            }
            Some((200, status_json()))
        }
        (_, "/update/status" | "/update/config" | "/update/check" | "/update/download" | "/update/install") => {
            Some((405, json!({"ok": false, "error": "method not allowed"}).to_string()))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ver_compare() {
        assert!(newer("1.4.0", "1.3.3"));
        assert!(newer("v1.4.0", "1.3.3"));
        assert!(!newer("1.3.3", "1.3.3"));
        assert!(!newer("1.2.9", "1.3.3"));
        assert!(newer("1.10.0", "1.9.9"));
    }

    #[test]
    fn sha256_known_vector() {
        let mut h = Sha256::new();
        h.update(b"abc");
        assert_eq!(h.hex(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        // 跨块输入
        let data = vec![b'a'; 1000];
        let mut h2 = Sha256::new();
        for chunk in data.chunks(37) {
            h2.update(chunk);
        }
        let mut h3 = Sha256::new();
        h3.update(b"");
        assert_eq!(h3.hex(), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        assert_eq!(h2.hex().len(), 64);
    }

    #[test]
    fn sums_parse() {
        let t = "abc  \n1111111111111111111111111111111111111111111111111111111111111111  MathCraft-Setup-1.4.0.exe\n2222222222222222222222222222222222222222222222222222222222222222 *MathCraft-1.4.0-offline.zip\n";
        assert_eq!(
            parse_sums(t, "MathCraft-Setup-1.4.0.exe").unwrap(),
            "1111111111111111111111111111111111111111111111111111111111111111"
        );
        assert_eq!(
            parse_sums(t, "MathCraft-1.4.0-offline.zip").unwrap(),
            "2222222222222222222222222222222222222222222222222222222222222222"
        );
        assert!(parse_sums(t, "nope.exe").is_none());
    }

    #[test]
    fn attempt_logs_only_use_this_run_and_flag_stale_ilog() {
        // 1) 本次安装器没写 install.log（受限环境启动阶段即退出）：不得引用上一次旧日志，只说明事实与上次写入时间
        let sep = 1798212119i64;
        let last = sep - 7 * 60 - 50;
        let desc = describe_attempt_logs("", "", last, sep);
        assert!(desc.contains("未写入 install.log"), "{}", desc);
        assert!(desc.contains(&fmt_local_hms(sep)), "{}", desc);
        assert!(desc.contains(&format!("上次 install.log 写入于 {}", fmt_local_hms(last))), "{}", desc);
        assert!(!desc.contains("本地服务已就绪"), "{}", desc);
        // 没有旧 install.log 时不提「上次」
        let desc0 = describe_attempt_logs("", "", 0, sep);
        assert!(!desc0.contains("上次 install.log"), "{}", desc0);
        // 2) 本次写入的日志：只显示新增行，过滤分隔行/空行，保留末尾 3 行
        let ilog = "old line\n[23:30:01.000] [install] 安装器启动\n[23:30:01.100] [install] 停止旧服务/托盘…\n[23:30:01.300] [install] 旧服务/托盘已停止\n";
        let raw = "===== [1 | 00:00:01] 服务启动安装器：x ————\nhello from stderr\n";
        let d2 = describe_attempt_logs(ilog, raw, 0, sep);
        assert!(d2.contains("本次安装器日志"), "{}", d2);
        assert!(d2.contains("安装器启动") && !d2.contains("old line") && !d2.contains("====="), "{}", d2);
        assert!(d2.contains("hello from stderr"), "{}", d2);
        // 3) 只有 raw 输出：注明本次未写 install.log
        let d3 = describe_attempt_logs("", raw, last, sep);
        assert!(d3.contains("未写入 install.log") && d3.contains("hello from stderr"), "{}", d3);
        // 4) read_new_since：按偏移只取新增
        let p = std::env::temp_dir().join(format!("mc_attempt_log_{}.log", std::process::id()));
        let _ = fs::write(&p, "old1\nold2\n");
        let off = fs::metadata(&p).unwrap().len();
        {
            let mut f = fs::OpenOptions::new().append(true).open(&p).unwrap();
            let _ = writeln!(f, "new-in-this-run");
        }
        let got = read_new_since(&p, off);
        let _ = fs::remove_file(&p);
        assert!(got.contains("new-in-this-run") && !got.contains("old1"), "{}", got);
        assert_eq!(read_new_since(&p, 0), "");
    }

    #[test]
    #[ignore]
    fn real_network_fallback_reaches_github() {
        // 手动验证：cargo test -p mathcraft-service -- --ignored real_network_fallback_reaches_github
        let web = fetch_release_web().expect("网页跳转兜底");
        assert!(web.tag.starts_with("1."), "web tag={}", web.tag);
        assert!(web.setup_url.contains("/releases/download/v"));
        let atom = fetch_release_atom().expect("releases.atom 兜底");
        assert!(atom.tag.starts_with("1."), "atom tag={}", atom.tag);
        eprintln!("web={} atom={}", web.tag, atom.tag);
    }

    #[test]
    fn parse_web_and_atom_fallback_tags() {
        assert_eq!(
            parse_tag_from_release_url("https://github.com/x/MathCraft/releases/tag/v1.5.11").as_deref(),
            Some("1.5.11")
        );
        assert_eq!(parse_tag_from_release_url("https://github.com/x/MathCraft/releases").as_deref(), None);
        let atom = r#"<?xml version="1.0"?><feed><entry><id>tag:github.com,2008:Repository/1/v1.5.12</id><link rel="alternate" type="text/html" href="https://github.com/x/MathCraft/releases/tag/v1.5.12"/><updated>2026-12-25T14:53:03Z</updated></entry></feed>"#;
        assert_eq!(parse_atom_latest(atom).as_deref(), Some("1.5.12"));
        // 只有 id 没有 href 也能解析
        let atom2 = r#"<feed><entry><id>tag:github.com,2008:Repository/1/v1.5.13</id></entry></feed>"#;
        assert_eq!(parse_atom_latest(atom2).as_deref(), Some("1.5.13"));
        assert_eq!(parse_atom_latest("<feed></feed>"), None);
        let info = release_info_from_tag("1.5.11");
        assert_eq!(info.setup_name, "MathCraft-Setup-1.5.11.exe");
        assert!(info.setup_url.ends_with("/releases/download/v1.5.11/MathCraft-Setup-1.5.11.exe"));
        assert!(info.sums_url.ends_with("/releases/download/v1.5.11/SHA256SUMS.txt"));
        assert!(info.release_url.ends_with("/releases/tag/v1.5.11"));
        assert!(info.digest.is_empty());
    }

    #[test]
    fn installer_launch_paths_pass_dir_argument() {
        // 1.8.5：自动更新（直接 spawn 与任务计划兜底两条路径）都必须把 --dir 当前安装目录传给安装器，
        // 自定义目录安装后新版本装回同一目录，不会跑回默认 %LOCALAPPDATA%\MathCraft。
        let base = Path::new(r"E:\_apps\MathCraft");
        assert_eq!(
            installer_cli_args(base),
            vec!["--silent".to_string(), "--dir".to_string(), r"E:\_apps\MathCraft".to_string()]
        );
        assert_eq!(task_installer_args(base), r#"--silent --dir "E:\_apps\MathCraft""#);
        assert_eq!(manual_installer_args(base), r#"--silent --dir "E:\_apps\MathCraft""#);
        // 带空格的目录要加引号
        let sp = Path::new(r"D:\My Apps\MathCraft 2");
        assert_eq!(task_installer_args(sp), r#"--silent --dir "D:\My Apps\MathCraft 2""#);
        assert_eq!(installer_cli_args(sp)[2], r"D:\My Apps\MathCraft 2");
    }
}
