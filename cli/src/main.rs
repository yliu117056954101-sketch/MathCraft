//! mathcraft-cli —— MathCraft 无窗口公式写入器（直接改 .docx，不依赖 WPS 进程/任务窗格）
//!
//! 子命令：
//!   list    --docx FILE
//!   insert  --docx IN (--out OUT | --in-place) --latex TEX [--size 12] [--display]
//!           [--at end | --after "文字" | --para N | --cell R,C]
//!   replace --docx IN (--out OUT | --in-place) --latex NEW (--index N | --match "旧LaTeX")
//!           [--size 12] [--display | --inline]
//!   render  --latex TEX --out FILE.png [--size 12] [--display]
//!   update  [--check | --download | --install] [--auto-check on|off] [--auto-download on|off]
//!           [--auto-install on|off] [--skip VER | --clear-skip]
//!   doctor  [--zip [FILE]]     加载项/服务诊断（结论 + 可附诊断包 zip）
//!   pane    [--dry-run]        不依赖功能区：用默认浏览器打开独立公式编辑器（预览/排版）
//!
//! 写入的公式带 alt=`formula:v1:<base64 JSON>`（latex/fontSize/display）与行内基线 `w:position`，
//! 与 MathCraft 编辑器完全互通（稍后在 WPS 里单击公式仍可载入编辑）。
//! 1.8.6 起 insert/replace/redraw/retex/tex2formula 默认写 SVG 矢量（asvg:svgBlip）+ PNG 兜底；
//! `--no-vector` 只写 PNG，`--vector` 保留兼容（默认已开）。

use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

mod mcp;

use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine as _;
use eqx::font::Font;
use serde_json::{json, Value};

const VERSION: &str = "1.8.6";
const PX_PER_EM: f32 = 288.0;
const EMU_PER_PT: f64 = 12700.0;
const REL_IMAGE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/image";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    std::process::exit(run(&args));
}

fn run(args: &[String]) -> i32 {
    if args.is_empty() || matches!(args[0].as_str(), "-h" | "--help" | "help") {
        print_help();
        return if args.is_empty() { 2 } else { 0 };
    }
    if matches!(args[0].as_str(), "-V" | "--version") {
        println!("mathcraft-cli {}", VERSION);
        return 0;
    }
    let cmd = args[0].as_str();
    if cmd == "mcp" {
        // 1.8.0：标准 MCP stdio server（JSON-RPC 2.0；工具复用现有 CLI 子命令）
        return mcp::serve();
    }
    let rest = &args[1..];
    let a = match Args::parse(rest) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("参数错误：{}", e);
            return 2;
        }
    };
    let r = match cmd {
        "render" => cmd_render(&a),
        "insert" => cmd_insert(&a),
        "replace" => cmd_replace(&a),
        "list" | "formulas" => cmd_list(&a),
        "redraw" => cmd_batch_redraw(&a),
        "retex" => cmd_batch_retex(&a),
        "tex2formula" => cmd_tex2formula(&a),
        "number" => cmd_number(&a),
        "refs" => cmd_refs(&a),
        "update" => cmd_update(&a),
        "fix-baseline" => cmd_fix_baseline(&a),
        "doctor" => cmd_doctor(&a),
        "pane" => cmd_pane(&a),
        _ => Err(format!(
            "未知命令：{}（可用：list / insert / replace / redraw / retex / tex2formula / number / refs / render / fix-baseline / update / doctor / pane / mcp）",
            cmd
        )),
    };
    match r {
        Ok(Value::String(s)) => {
            println!("{}", s);
            0
        }
        Ok(v) => {
            println!("{}", v);
            0
        }
        Err(e) => {
            eprintln!("错误：{}", e);
            1
        }
    }
}

fn print_help() {
    println!(
        r#"mathcraft-cli {VERSION} —— MathCraft 无窗口公式写入器（直接改 .docx，不启动 WPS）

用法：
  mathcraft-cli list    --docx FILE    （每个公式含 display/positionHalfPt/positionOk，末尾 baseline 汇总）
  mathcraft-cli insert  --docx IN (--out OUT | --in-place) --latex TEX [--size 12] [--display] [--no-baseline] [--no-vector]
                        [--at end | --after "文字" | --para N | --cell R,C]
  mathcraft-cli replace --docx IN (--out OUT | --in-place) --latex NEW
                        (--index N | --match "旧LaTeX") [--size 12] [--display | --inline] [--no-baseline] [--no-vector]
  mathcraft-cli render  --latex TEX --out FILE.png [--size 12] [--display] [--svg] [--max-width EM]
                            --svg 输出矢量 SVG 到 --out；--max-width（em）对行间公式自动断行（优先断在关系符/二元运算符后）
                            JSON 含 warnings（告警文字）与 unknownCommands（未识别命令，如 "\foo"）；
                            未知命令仍按字面文本出图（兼容旧图），脚本可据此拦截
  mathcraft-cli redraw  --docx FILE (--out OUT.docx | --in-place) [--size N | --delta D] [--dry-run] [--no-baseline] [--no-vector]
                            批量重绘文档里所有公式（换字号/用当前引擎重排）；渲染失败的公式保留原图并列入 skipped（回退）；
                            默认写入 SVG（a:blip 内 asvg:svgBlip）+ PNG 兜底，可把既有公式批量换成矢量图；--no-vector 只写 PNG
  mathcraft-cli retex   --docx FILE (--out OUT.docx | --in-place) --find A --replace B [--dry-run] [--no-vector]
                            对全文公式的 LaTeX 做字面替换并重绘受影响公式（渲染失败保留原公式并列入 skipped）
  mathcraft-cli tex2formula --docx FILE (--out OUT.docx | --in-place) [--size 12] [--dry-run] [--no-vector]
                            扫描正文文本里的 LaTeX 定界符（$…$ / $$…$$ / \(…\) / \[…\]）批量转成公式图片（同一 run 内）
  mathcraft-cli number  --docx FILE (--out OUT.docx | --in-place) [--style continuous|chapter|section] [--sep .] [--start N]
                            [--paren en|zh] [--force] [--update-refs] [--dry-run]
                            给行间公式编号：独占一段的行间公式默认外置编号（公式居中、编号右对齐到文本区右缘，
                            用段落制表位排版；alt 元数据仍保留 \tag{{编号}}）；段落里有正文时回退图内编号；
                            --paren en|zh 编号括号：en=() / zh=（）（默认 en）；--inline-tag 始终把编号画进公式图；
                            --force 重排已有编号；chapter/section 按 1/2 级标题数字自动分章；
                            \tag{{名字}}（非纯数字）= 命名编号：alt 始终保留名字，显示按顺序自动取号；
                            \tag{{数字}} = 手动固定编号（仍占顺序位）；\tag*{{...}} = 字面标记（不计数不改）；
                            --update-refs 同时刷新正文里的 {{ref:name}}/{{eqref:name}} 引用（可用 \label 名或 \tag 名字））
  mathcraft-cli refs    --docx FILE (--out OUT.docx | --in-place) [--paren en|zh] [--dry-run]
                            按公式的 \tag{{编号/名字}} 与 \label{{name}} 刷新正文里的 {{ref:name}}（编号）/ {{eqref:name}}（(编号)）引用
  mathcraft-cli fix-baseline --docx IN (--out OUT | --in-place)
  mathcraft-cli update  [--check | --download | --install]
                        [--auto-check on|off] [--auto-download on|off] [--auto-install on|off]
                        [--skip VER | --clear-skip]
  mathcraft-cli doctor  [--zip [FILE]] [--docx FILE]
                            加载项/服务诊断（人话结论；--zip 同时导出诊断包；--docx 顺带检查该文档公式基线）
  mathcraft-cli pane    [--dry-run]      独立预览：不依赖 ribbon，用默认浏览器打开公式编辑器
  mathcraft-cli mcp                       以 MCP（Model Context Protocol）stdio 服务运行：从标准输入读 JSON-RPC 2.0、
                                          标准输出回响应；提供工具 mathcraft_list / mathcraft_check / mathcraft_render（只读）、
                                          mathcraft_number / mathcraft_refs / mathcraft_tex2formula（写入，默认写 out 新文件，
                                          inPlace=true 才覆盖原文档）；客户端配置 command=mathcraft-cli.exe args=["mcp"] 即可

更新（调用本机 MathCraft 服务 http://127.0.0.1:8799 的 /update/* 接口，无需打开 WPS）：
  · update                查看当前版本、最新版本、下载/安装状态与更新设置
  · update --check        立即检查 GitHub 最新 Release
  · update --download     下载最新安装包并校验 SHA-256
  · update --install      安装更新（WPS 开着时会计划更新：保存文档并完全退出 WPS 后自动安装；
                          未开 WPS 则立即静默覆盖安装并重启服务）
  · update --auto-check on|off --auto-download on|off --auto-install on|off
  · update --skip 1.4.1 / --clear-skip    跳过 / 恢复某版本

诊断与兜底（WPS 里 MathCraft 选项卡偶发不显示时）：
  · doctor                 检查 8799 服务、WPS 进程数与启动时间（识别无窗口残留）、最近一次
                           ribbon.xml/addon 请求、publish.xml/authaddin.json、日志尾，给出人话结论
  · doctor --zip [FILE]    同时导出诊断包 zip（summary.txt / diag.json / service.log / 配置 / tasklist）
                           不给 FILE 时写到当前目录 MathCraft-diag-<时间>.zip
  · doctor --docx FILE     顺带检查该文档里公式的基线 position（行间缺 position / 为正会被列出，并提示跑 fix-baseline）；
                           list 的 baseline 字段也会给出同样的统计
  · pane                   用默认浏览器打开独立编辑器（离线预览/排版；不经功能区，也不能直接写回 WPS 文档）

说明：
  · 默认行内公式，插到目标位置；--display 会新建一个居中段落放行间公式。
  · 定位（insert）：--at end 追加到最后一段末尾（默认）；--para N 插到第 N 个正文段落末尾（0 起，表格内段落不计）；
    --after "文字" 在第一个包含该文字的文本后面插入（行内：紧随其后；行间：在该段之后新起一段）；
    表格单元格里的文字同样适用（--display 会在单元格内另起居中段）。
    --cell R,C 表格第 R 行第 C 列（均从 1 起，仅顶层表格）：行内插到该单元格末尾，行间在该单元格内新起居中段。
  · 表格：list 会列出表格内公式（inTable/row/col），replace 可按 index 或 match 替换表格内公式。
  · replace：--index N 按 list 的序号替换；--match 按旧公式 LaTeX 精确匹配第一个。
    新公式默认沿用旧公式的字号/行内行间，可用 --size / --display / --inline 覆盖。
  · 写公式默认同时写入 SVG 矢量（word/media/imageN.svg，a:blip 内 asvg:svgBlip 扩展）与同名 PNG
    兜底（word/media/imageN.png）；Word 2016+ 等支持 SVG 的阅读器用矢量显示（导出 PDF 不再被降采样发虚），
    不认 SVG 的旧版/阅读器自动回退 PNG。alt 写 formula:v1:<base64 JSON>；公式图片所在 run 按基线深度写
    w:position（行内与正文对齐；行间让同段手写编号等文字与公式基线对齐），之后在 WPS 里单击公式仍可编辑。
    --no-baseline：不写 w:position（公式底部贴基线、略高；用于个别排版异常环境）。
  · 1.8.6 起 insert/replace/redraw/retex/tex2formula 默认即写矢量；--no-vector 只写 PNG（退回旧流程）；
    --vector 保留兼容（默认已开，可省略）。redraw 可把已有 PNG 公式整篇换成矢量图。
    render 命令行为不变：仍默认输出 PNG，加 --svg 才输出 SVG。
  · 诊断：render/insert/replace 的 JSON 返回 warnings / unknownCommands；redraw/retex/tex2formula
    另给 warnings 列表（含 index/latex）。未知命令仍按字面文本出图（兼容旧图），但不再静默。
    转义花括号等（反斜杠转义）按字面字符输出，不再出现反斜杠。
  · fix-baseline：修复被旧版（≤1.4.1）编辑器误伤的行内基线残留——删除正文文字 run 与段落标记
    (w:pPr/w:rPr) 上被错写的 w:position，并按公式实际深度改正每个公式 run 的 w:position
    （行内/行间都写；无基线偏移时清掉）。建议先 --out 输出副本核对，再替换原文件。
    输出 JSON 统计口径：formulaRunsFixed = 公式 run 的 w:position 实际被补写/改正的个数；
    displayPositionAdded / inlinePositionAdded = 其中原先没有 w:position（或为 0）、本次补齐的行间 / 行内公式数；
    formulaRunsCleared = 公式 run 的 position 被清空的个数（原本就正确的公式 run 不动、不计数）；
    removedPositions = 被删除的旧 w:position 标签总数（= 改正/清除的公式 run 旧标签 + 文字 run + 段落标记）；
    textRunsCleaned / paragraphMarksCleaned = 被清理的文字 run / 段落标记个数；message = 一行中文摘要。
  · 成功输出一行 JSON；失败 stderr 报错并非 0 退出。"#
    );
}

// ---------------- 参数解析 ----------------

struct Args {
    vals: BTreeMap<String, String>,
    switches: Vec<String>,
}

impl Args {
    fn parse(args: &[String]) -> Result<Self, String> {
        let mut vals = BTreeMap::new();
        let mut switches = Vec::new();
        let mut i = 0;
        while i < args.len() {
            let a = &args[i];
            if let Some(k) = a.strip_prefix("--") {
                if let Some((k, v)) = k.split_once('=') {
                    vals.insert(k.to_string(), v.to_string());
                } else if i + 1 < args.len() && !args[i + 1].starts_with("--") {
                    vals.insert(k.to_string(), args[i + 1].clone());
                    i += 1;
                } else {
                    switches.push(k.to_string());
                }
            } else {
                return Err(format!("多余的参数：{}", a));
            }
            i += 1;
        }
        Ok(Args { vals, switches })
    }
    fn get(&self, k: &str) -> Option<&str> {
        self.vals.get(k).map(|s| s.as_str())
    }
    fn has(&self, k: &str) -> bool {
        self.switches.iter().any(|s| s == k) || self.vals.contains_key(k)
    }
    fn need(&self, k: &str) -> Result<&str, String> {
        self.get(k).ok_or_else(|| format!("缺少参数 --{}", k))
    }
    fn opt_usize(&self, k: &str) -> Result<Option<usize>, String> {
        match self.get(k) {
            None => Ok(None),
            Some(v) => v
                .parse::<usize>()
                .map(Some)
                .map_err(|_| format!("--{} 需要非负整数，收到：{}", k, v)),
        }
    }
    fn size(&self) -> Result<f32, String> {
        let s = match self.get("size") {
            Some(v) => v
                .parse::<f32>()
                .map_err(|_| format!("--size 需要数字（磅），收到：{}", v))?,
            None => 12.0,
        };
        if !s.is_finite() || !(5.0..=96.0).contains(&s) {
            return Err(format!("--size 需在 5~96 磅之间，收到：{}", s));
        }
        Ok(s.round())
    }
}

/// 写入类子命令是否写 SVG 矢量（1.8.6 起默认）：`--no-vector` 显式退回只写 PNG；
/// `--vector` 保留兼容（默认已开，可省略）；两者同时出现时 `--no-vector` 优先。
fn vector_enabled(a: &Args) -> bool {
    !a.has("no-vector")
}

// ---------------- 渲染 ----------------

struct Rendered {
    png: Vec<u8>,
    width_px: u32,
    height_px: u32,
    width_pt: f32,
    height_pt: f32,
    below_pt: f32,
    pos_half_pt: i64,
    /// 解析告警（未知命令、字体不支持的文本字符等），让人/脚本能拦住“静默字面输出”
    warnings: Vec<String>,
    /// 未识别的 LaTeX 命令（形如 `\foo`）
    unknown_commands: Vec<String>,
}

fn render_node_formula(node: &eqx::ast::Node, size: f32, display: bool) -> Result<Rendered, String> {
    let font = Font::shared_math();
    let img = eqx::render::render_node_png(node, font, PX_PER_EM, display, 12.0)
        .map_err(|e| format!("渲染失败：{}", e))?;
    if img.png.len() < 33 {
        return Err("渲染结果为空".into());
    }
    let width_pt = img.width as f32 * size / PX_PER_EM;
    let height_pt = img.height as f32 * size / PX_PER_EM;
    let below_pt = img.below_baseline_px * size / PX_PER_EM;
    // 图片底边默认坐在段落基线上，要按“底边到公式基线的距离”下移，公式基线才与段落文字基线对齐：
    // - 行内：与正文文字对齐；
    // - 行间：同段右侧手写编号等文字与公式基线对齐（图片底边不再当基线，否则编号会掉到公式下沿）。
    // WPS/Word 的字符位置 w:position 以半磅存储；这里用整数磅（四舍五入），与编辑器一致。
    let mut pos_half_pt = 0i64;
    if below_pt >= 0.5 {
        pos_half_pt = -2 * (below_pt.round() as i64);
    }
    let dpi = PX_PER_EM * 72.0 / size.max(1.0);
    let png = png_with_dpi(&img.png, dpi);
    Ok(Rendered {
        png,
        width_px: img.width,
        height_px: img.height,
        width_pt,
        height_pt,
        below_pt,
        pos_half_pt,
        warnings: Vec::new(),
        unknown_commands: Vec::new(),
    })
}

fn render_formula(latex: &str, size: f32, display: bool) -> Result<Rendered, String> {
    if latex.trim().is_empty() {
        return Err("LaTeX 不能为空".into());
    }
    let (node, diag) = eqx::latex::parse_latex_checked(latex);
    let mut r = render_node_formula(&node, size, display)?;
    r.warnings = diag.warnings;
    r.unknown_commands = diag.unknown_commands;
    Ok(r)
}

/// 按 --max-width（em）对行间公式自动断行后再渲染；max_width 为空/≤0/非行间时按原公式渲染
fn render_formula_opt_wrap(latex: &str, size: f32, display: bool, max_width: Option<f32>) -> Result<Rendered, String> {
    if latex.trim().is_empty() {
        return Err("LaTeX 不能为空".into());
    }
    let (node, diag) = eqx::latex::parse_latex_checked(latex);
    let mut r = match max_width {
        Some(mw) if display && mw > 0.0 => {
            let font = Font::shared_math();
            let wrapped = eqx::layout::wrap_display(&node, font, mw);
            render_node_formula(&wrapped, size, display)?
        }
        _ => render_node_formula(&node, size, display)?,
    };
    r.warnings = diag.warnings;
    r.unknown_commands = diag.unknown_commands;
    Ok(r)
}

fn crc32(data: &[u8]) -> u32 {
    let mut c: u32 = 0xffff_ffff;
    for &b in data {
        c ^= b as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xedb8_8320 ^ (c >> 1) } else { c >> 1 };
        }
    }
    !c
}

/// 给 PNG 在 IHDR 之后插入 pHYs 块（像素/米），让 WPS 按目标磅值自然尺寸显示。
fn png_with_dpi(png: &[u8], dpi: f32) -> Vec<u8> {
    if dpi <= 0.0 || png.len() < 33 {
        return png.to_vec();
    }
    let ihdr_len = u32::from_be_bytes([png[8], png[9], png[10], png[11]]) as usize;
    let insert_at = 8 + 12 + ihdr_len;
    if insert_at > png.len() {
        return png.to_vec();
    }
    let ppm = ((dpi / 0.0254).round() as i64).max(1) as u32;
    let mut chunk = [0u8; 21];
    chunk[0..4].copy_from_slice(&9u32.to_be_bytes());
    chunk[4..8].copy_from_slice(b"pHYs");
    chunk[8..12].copy_from_slice(&ppm.to_be_bytes());
    chunk[12..16].copy_from_slice(&ppm.to_be_bytes());
    chunk[16] = 1;
    let c = crc32(&chunk[4..17]);
    chunk[17..21].copy_from_slice(&c.to_be_bytes());
    let mut out = Vec::with_capacity(png.len() + 21);
    out.extend_from_slice(&png[..insert_at]);
    out.extend_from_slice(&chunk);
    out.extend_from_slice(&png[insert_at..]);
    out
}

// ---------------- alt 编解码 ----------------

fn encode_alt(latex: &str, size: i64, display: bool) -> String {
    let latex_json = serde_json::to_string(latex).unwrap_or_else(|_| "\"\"".into());
    let j = format!(
        "{{\"latex\":{},\"fontSize\":{},\"display\":{}}}",
        latex_json, size, display
    );
    format!("formula:v1:{}", B64.encode(j.as_bytes()))
}

fn decode_alt(alt: &str) -> Option<(String, i64, bool)> {
    let b64 = alt.strip_prefix("formula:v1:")?;
    let bytes = B64.decode(b64.trim()).ok()?;
    let v: Value = serde_json::from_slice(&bytes).ok()?;
    let latex = v.get("latex")?.as_str()?.to_string();
    let size = v.get("fontSize").and_then(|x| x.as_f64()).unwrap_or(12.0).round() as i64;
    let display = v.get("display").and_then(|x| x.as_bool()).unwrap_or(false);
    Some((latex, size, display))
}

// ---------------- XML 小工具 ----------------

fn xml_unescape(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'&' {
            if let Some(semi) = s[i..].find(';').map(|x| i + x) {
                let ent = &s[i + 1..semi];
                let rep: Option<String> = match ent {
                    "amp" => Some("&".into()),
                    "lt" => Some("<".into()),
                    "gt" => Some(">".into()),
                    "quot" => Some("\"".into()),
                    "apos" => Some("'".into()),
                    _ if ent.starts_with("#x") || ent.starts_with("#X") => {
                        u32::from_str_radix(&ent[2..], 16).ok().and_then(char::from_u32).map(|c| c.to_string())
                    }
                    _ if ent.starts_with('#') => {
                        ent[1..].parse::<u32>().ok().and_then(char::from_u32).map(|c| c.to_string())
                    }
                    _ => None,
                };
                if let Some(r) = rep {
                    out.push_str(&r);
                    i = semi + 1;
                    continue;
                }
            }
        }
        let ch = s[i..].chars().next().unwrap();
        out.push(ch);
        i += ch.len_utf8();
    }
    out
}

/// 从一段开始标签（形如 `<wp:docPr id="1" descr="..."/>`）里取属性值（已反转义）
fn attr_of_tag(tag: &str, name: &str) -> Option<String> {
    let pat_dq = format!(" {}=\"", name);
    let pat_sq = format!(" {}='", name);
    let (pos, quote) = if let Some(p) = tag.find(&pat_dq) {
        (p + pat_dq.len(), '"')
    } else if let Some(p) = tag.find(&pat_sq) {
        (p + pat_sq.len(), '\'')
    } else if tag.starts_with(&format!("{}=", name)) {
        // 极端：属性在标签名之前不可能；忽略
        return None;
    } else {
        return None;
    };
    let rest = &tag[pos..];
    let end = rest.find(quote)?;
    Some(xml_unescape(&rest[..end]))
}

fn tag_end(bytes: &[u8], from: usize) -> Option<usize> {
    let mut i = from;
    let mut quote: u8 = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if quote != 0 {
            if b == quote {
                quote = 0;
            }
        } else if b == b'"' || b == b'\'' {
            quote = b;
        } else if b == b'>' {
            return Some(i);
        }
        i += 1;
    }
    None
}

fn find_from(hay: &str, from: usize, pat: &str) -> Option<usize> {
    if from >= hay.len() {
        return None;
    }
    hay[from..].find(pat).map(|x| x + from)
}

fn tag_name(tag: &str) -> &str {
    // tag 形如 "</w:p ..." 或 "<w:p ..."
    let t = tag.trim_start_matches('<').trim_start_matches('/');
    let end = t
        .find(|c: char| c.is_whitespace() || c == '/' || c == '>')
        .unwrap_or(t.len());
    &t[..end]
}

/// 正文段落（不含表格内的段落、文本框内的嵌套段落）；返回 (start, end_exclusive)
fn scan_paragraphs(xml: &str) -> Vec<(usize, usize)> {
    let bytes = xml.as_bytes();
    let mut out = Vec::new();
    let mut p_depth = 0usize;
    let mut tbl_depth = 0usize;
    let mut cur: Option<usize> = None;
    let mut i = 0usize;
    while let Some(lt) = find_from(xml, i, "<") {
        let te = match tag_end(bytes, lt + 1) {
            Some(e) => e,
            None => break,
        };
        let tag = &xml[lt..=te];
        let closing = tag.starts_with("</");
        let name = tag_name(tag);
        let self_close = tag.ends_with("/>");
        i = te + 1;
        if name == "w:p" {
            if closing {
                if p_depth > 0 {
                    p_depth -= 1;
                }
                if p_depth == 0 && tbl_depth == 0 {
                    if let Some(s) = cur.take() {
                        out.push((s, te + 1));
                    }
                }
            } else if self_close {
                if p_depth == 0 && tbl_depth == 0 {
                    out.push((lt, te + 1));
                }
            } else {
                if p_depth == 0 && tbl_depth == 0 {
                    cur = Some(lt);
                }
                p_depth += 1;
            }
        } else if name == "w:tbl" {
            if closing {
                if tbl_depth > 0 {
                    tbl_depth -= 1;
                }
            } else if !self_close && p_depth == 0 {
                tbl_depth += 1;
            }
        }
    }
    out
}

/// 顶层表格的单元格（行/列均从 1 起）；start/end 为 `<w:tc ...>...</w:tc>` 范围
struct TableCell {
    row: usize,
    col: usize,
    start: usize,
    end: usize,
}

/// 扫描正文顶层表格的单元格（嵌套表格不计入 --cell 行列）
fn scan_table_cells(xml: &str) -> Vec<TableCell> {
    let bytes = xml.as_bytes();
    let mut out = Vec::new();
    let mut i = 0usize;
    let mut tbl_depth = 0usize;
    let mut row = 0usize;
    let mut col = 0usize;
    let mut cell_start: Option<usize> = None;
    while let Some(lt) = find_from(xml, i, "<") {
        let te = match tag_end(bytes, lt + 1) {
            Some(e) => e,
            None => break,
        };
        let tag = &xml[lt..=te];
        let closing = tag.starts_with("</");
        let name = tag_name(tag);
        let self_close = tag.ends_with("/>");
        i = te + 1;
        if name == "w:tbl" {
            if closing {
                if tbl_depth > 0 {
                    tbl_depth -= 1;
                }
            } else if !self_close {
                tbl_depth += 1;
                if tbl_depth == 1 {
                    row = 0;
                    col = 0;
                }
            }
            continue;
        }
        if tbl_depth != 1 {
            continue;
        }
        if name == "w:tr" {
            if !closing && !self_close {
                row += 1;
                col = 0;
            }
        } else if name == "w:tc" {
            if closing {
                if let Some(start) = cell_start.take() {
                    out.push(TableCell { row, col, start, end: te + 1 });
                }
            } else if !self_close {
                col += 1;
                cell_start = Some(lt);
            }
        }
    }
    out
}

fn find_cell(xml: &str, row: usize, col: usize) -> Result<TableCell, String> {
    let cells = scan_table_cells(xml);
    if cells.is_empty() {
        return Err("文档里没有表格（--cell 只能用于表格单元格）".into());
    }
    let max_row = cells.iter().map(|c| c.row).max().unwrap_or(0);
    cells
        .into_iter()
        .find(|c| c.row == row && c.col == col)
        .ok_or_else(|| format!("找不到单元格（第 {} 行 第 {} 列）；表格共 {} 行，行列从 1 起", row, col, max_row))
}

/// 单元格内直接包含的段落范围（跳过嵌套表格内的段落）；返回 (start, end_exclusive)
fn cell_paragraphs(xml: &str, cell: &TableCell) -> Vec<(usize, usize)> {
    let slice = &xml[cell.start..cell.end];
    let bytes = slice.as_bytes();
    let mut out = Vec::new();
    let mut i = 0usize;
    let mut p_depth = 0usize;
    let mut tbl_depth = 0usize;
    let mut cur: Option<usize> = None;
    while let Some(lt) = find_from(slice, i, "<") {
        let te = match tag_end(bytes, lt + 1) {
            Some(e) => e,
            None => break,
        };
        let tag = &slice[lt..=te];
        let closing = tag.starts_with("</");
        let name = tag_name(tag);
        let self_close = tag.ends_with("/>");
        i = te + 1;
        if name == "w:p" {
            if closing {
                if p_depth > 0 {
                    p_depth -= 1;
                }
                if p_depth == 0 && tbl_depth == 0 {
                    if let Some(st) = cur.take() {
                        out.push((cell.start + st, cell.start + te + 1));
                    }
                }
            } else if self_close {
                if p_depth == 0 && tbl_depth == 0 {
                    out.push((cell.start + lt, cell.start + te + 1));
                }
            } else {
                if p_depth == 0 && tbl_depth == 0 {
                    cur = Some(lt);
                }
                p_depth += 1;
            }
        } else if name == "w:tbl" {
            if closing {
                if tbl_depth > 0 {
                    tbl_depth -= 1;
                }
            } else if !self_close && p_depth == 0 {
                tbl_depth += 1;
            }
        }
    }
    out
}

/// 包含指定偏移的最内层段落范围（含表格单元格内的段落、文本框内嵌套段落）
fn enclosing_paragraph(xml: &str, pos: usize) -> Option<(usize, usize)> {
    let bytes = xml.as_bytes();
    let mut stack: Vec<usize> = Vec::new();
    let mut best: Option<(usize, usize)> = None;
    let mut i = 0usize;
    while let Some(lt) = find_from(xml, i, "<") {
        let te = match tag_end(bytes, lt + 1) {
            Some(e) => e,
            None => break,
        };
        let tag = &xml[lt..=te];
        let closing = tag.starts_with("</");
        let name = tag_name(tag);
        let self_close = tag.ends_with("/>");
        i = te + 1;
        if name != "w:p" {
            continue;
        }
        if closing {
            if let Some(st) = stack.pop() {
                let end = te + 1;
                if st <= pos && pos < end && best.map_or(true, |(bs, _)| st >= bs) {
                    best = Some((st, end));
                }
            }
        } else if self_close {
            if lt <= pos && pos < te + 1 && best.map_or(true, |(bs, _)| lt >= bs) {
                best = Some((lt, te + 1));
            }
        } else {
            stack.push(lt);
        }
    }
    best
}

/// 在正文里找第一个包含 `pattern` 的 `<w:t>`；返回 (所属段落起, 所属段落止, 该文本所在 run 的结束位置)
fn find_text_run(xml: &str, pattern: &str) -> Option<(usize, usize, usize)> {
    let paras = scan_paragraphs(xml);
    let bytes = xml.as_bytes();
    let mut i = 0usize;
    while let Some(s) = find_from(xml, i, "<w:t") {
        let after = s + 4;
        let ok = matches!(bytes.get(after), Some(b' ') | Some(b'>'));
        if !ok {
            i = after;
            continue;
        }
        let te = tag_end(bytes, after)?;
        if xml[s..=te].ends_with("/>") {
            i = te + 1;
            continue;
        }
        let cstart = te + 1;
        let cend = find_from(xml, cstart, "</w:t>")?;
        let text = xml_unescape(&xml[cstart..cend]);
        if text.contains(pattern) {
            let run_close = find_from(xml, cend + 6, "</w:r>")?;
            let run_end = run_close + "</w:r>".len();
            let para = paras
                .iter()
                .copied()
                .find(|&(ps, pe)| ps <= s && run_end <= pe)
                .unwrap_or((run_end, run_end));
            return Some((para.0, para.1, run_end));
        }
        i = cend + 6;
    }
    None
}

/// 文档里出现的公式图片（带 formula:v1 alt 的 drawing）
#[allow(dead_code)]
struct FormulaHit {
    draw_start: usize,
    draw_end: usize, // exclusive
    run_start: usize,
    run_end: usize, // exclusive
    latex: String,
    size: i64,
    display: bool,
    pos_half_pt: Option<i64>,
    rid: Option<String>,
}

fn scan_formulas(xml: &str) -> Vec<FormulaHit> {
    let mut hits = Vec::new();
    let mut i = 0usize;
    while let Some(ds) = find_from(xml, i, "<w:drawing") {
        let de = match find_from(xml, ds, "</w:drawing>") {
            Some(e) => e + "</w:drawing>".len(),
            None => break,
        };
        i = de;
        let block = &xml[ds..de];
        let alt = find_docpr_alt(block);
        let (latex, size, display) = match alt.as_deref().and_then(decode_alt) {
            Some(v) => v,
            None => continue,
        };
        let prefix = &xml[..ds];
        let run_start = match prefix.rfind("<w:r>").or_else(|| prefix.rfind("<w:r ")) {
            Some(p) => p,
            None => continue,
        };
        let run_end = match find_from(xml, de, "</w:r>") {
            Some(e) => e + "</w:r>".len(),
            None => continue,
        };
        let rpr = &xml[run_start..ds];
        let pos_half_pt = find_position(rpr);
        let rid = attr_of_tag(block, "r:embed");
        hits.push(FormulaHit {
            draw_start: ds,
            draw_end: de,
            run_start,
            run_end,
            latex,
            size,
            display,
            pos_half_pt,
            rid,
        });
    }
    hits
}

fn find_docpr_alt(block: &str) -> Option<String> {
    let p = find_from(block, 0, "<wp:docPr")?;
    let te = tag_end(block.as_bytes(), p + 1)?;
    let tag = &block[p..=te];
    attr_of_tag(tag, "descr").or_else(|| attr_of_tag(tag, "title"))
}

fn find_position(rpr: &str) -> Option<i64> {
    let p = find_from(rpr, 0, "<w:position")?;
    let te = tag_end(rpr.as_bytes(), p + 1)?;
    attr_of_tag(&rpr[p..=te], "w:val").and_then(|v| v.trim().parse::<i64>().ok())
}

// ---------------- docx（zip）读写 ----------------

struct Docx {
    entries: Vec<(String, Vec<u8>)>,
}

impl Docx {
    fn read(path: &Path) -> Result<Self, String> {
        let f = fs::File::open(path).map_err(|e| format!("打开 {} 失败：{}", path.display(), e))?;
        let mut z = zip::ZipArchive::new(f).map_err(|e| format!("不是有效的 docx/zip：{}", e))?;
        let mut entries = Vec::new();
        for i in 0..z.len() {
            let mut zf = z.by_index(i).map_err(|e| format!("读取 zip 条目失败：{}", e))?;
            let name = zf.name().to_string();
            if zf.is_dir() {
                entries.push((name, Vec::new()));
            } else {
                let mut buf = Vec::new();
                zf.read_to_end(&mut buf).map_err(|e| format!("读取 {} 失败：{}", name, e))?;
                entries.push((name, buf));
            }
        }
        Ok(Docx { entries })
    }
    fn get(&self, name: &str) -> Option<&[u8]> {
        self.entries.iter().find(|(n, _)| n == name).map(|(_, d)| d.as_slice())
    }
    fn get_str(&self, name: &str) -> Option<String> {
        self.get(name).map(|b| String::from_utf8_lossy(b).into_owned())
    }
    fn set(&mut self, name: &str, data: Vec<u8>) {
        if let Some(e) = self.entries.iter_mut().find(|(n, _)| n == name) {
            e.1 = data;
        } else {
            self.entries.push((name.to_string(), data));
        }
    }
    fn remove(&mut self, name: &str) {
        self.entries.retain(|(n, _)| n != name);
    }
    fn write_to(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                let _ = fs::create_dir_all(parent);
            }
        }
        let f = fs::File::create(path).map_err(|e| format!("写入 {} 失败：{}", path.display(), e))?;
        let mut zw = zip::ZipWriter::new(f);
        let opts = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        for (name, data) in &self.entries {
            if name.ends_with('/') {
                zw.add_directory(name.trim_end_matches('/'), opts)
                    .map_err(|e| format!("写目录 {} 失败：{}", name, e))?;
            } else {
                zw.start_file(name.as_str(), opts)
                    .map_err(|e| format!("写条目 {} 失败：{}", name, e))?;
                zw.write_all(data).map_err(|e| format!("写数据 {} 失败：{}", name, e))?;
            }
        }
        zw.finish().map_err(|e| format!("收尾 zip 失败：{}", e))?;
        Ok(())
    }
}

struct Ctx {
    docx: Docx,
    doc_xml: String,
    rels: String,
    ct: String,
    docpr_next: u64,
    rel_next: u32,
    media_next: u32,
}

impl Ctx {
    fn load(path: &Path) -> Result<Self, String> {
        let docx = Docx::read(path)?;
        let doc_xml = docx
            .get_str("word/document.xml")
            .ok_or_else(|| "缺少 word/document.xml（不是 Word/WPS 文档？）".to_string())?;
        let rels = docx
            .get_str("word/_rels/document.xml.rels")
            .unwrap_or_else(|| {
                "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\r\n<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\"></Relationships>".to_string()
            });
        let ct = docx.get_str("[Content_Types].xml").unwrap_or_default();

        // 下一个 docPr id
        let mut docpr_next = 1u64;
        let mut k = 0usize;
        while let Some(p) = find_from(&doc_xml, k, "<wp:docPr") {
            if let Some(te) = tag_end(doc_xml.as_bytes(), p + 1) {
                if let Some(v) = attr_of_tag(&doc_xml[p..=te], "id").and_then(|v| v.trim().parse::<u64>().ok()) {
                    docpr_next = docpr_next.max(v + 1);
                }
                k = te + 1;
            } else {
                break;
            }
        }
        // 下一个 rId
        let mut rel_next = 1u32;
        let mut k = 0usize;
        while let Some(p) = find_from(&rels, k, "<Relationship") {
            if let Some(te) = tag_end(rels.as_bytes(), p + 1) {
                if let Some(id) = attr_of_tag(&rels[p..=te], "Id") {
                    if let Some(n) = id.strip_prefix("rId").and_then(|x| x.parse::<u32>().ok()) {
                        rel_next = rel_next.max(n + 1);
                    }
                }
                k = te + 1;
            } else {
                break;
            }
        }
        // 下一个 media 序号
        let mut media_next = 1u32;
        for (n, _) in &docx.entries {
            if let Some(rest) = n.strip_prefix("word/media/image") {
                let num: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
                if let Ok(v) = num.parse::<u32>() {
                    media_next = media_next.max(v + 1);
                }
            }
        }
        Ok(Ctx {
            docx,
            doc_xml,
            rels,
            ct,
            docpr_next,
            rel_next,
            media_next,
        })
    }

    fn alloc_image(&mut self, png: &[u8]) -> (String, String) {
        let mut media = String::new();
        loop {
            let cand = format!("image{}.png", self.media_next);
            self.media_next += 1;
            let path = format!("word/media/{}", cand);
            if self.docx.get(&path).is_none() {
                self.docx.set(&path, png.to_vec());
                media = cand;
                break;
            }
        }
        let rid = format!("rId{}", self.rel_next);
        self.rel_next += 1;
        let rel = format!(
            "<Relationship Id=\"{}\" Type=\"{}\" Target=\"media/{}\"/>",
            rid, REL_IMAGE, media
        );
        if let Some(p) = self.rels.rfind("</Relationships>") {
            self.rels.insert_str(p, &rel);
        } else if let Some(p) = self.rels.rfind("/>") {
            // 自闭合的空 <Relationships .../>（合法 OOXML）：展开成对标签后再追加关系
            let repl = format!(">{}{}</Relationships>", rel, "");
            self.rels.replace_range(p..p + 2, &repl);
        } else {
            self.rels.push_str(&rel);
        }
        // 确保 [Content_Types].xml 有 png 默认类型（插在 <Types ...> 开标签之后，不能插到 XML 声明后）
        if !self.ct.contains("Extension=\"png\"") && self.ct.contains("<Types") {
            if let Some(gt) = self.ct.find("<Types").and_then(|tp| self.ct[tp..].find('>').map(|o| tp + o)) {
                self.ct.insert_str(
                    gt + 1,
                    "<Default Extension=\"png\" ContentType=\"image/png\"/>",
                );
            }
        }
        (rid, media)
    }

    /// 同时写入矢量 SVG 与 PNG 兜底图（Word 2016+/WPS 走 asvg:svgBlip，旧版/导出不认时回退 PNG）。
    /// 返回 (png_rid, png_media, svg_rid, svg_media)。
    fn alloc_vector(&mut self, png: &[u8], svg: &str) -> (String, String, String, String) {
        let mut num = 0u32;
        loop {
            let cand = self.media_next;
            self.media_next += 1;
            let p_path = format!("word/media/image{}.png", cand);
            let s_path = format!("word/media/image{}.svg", cand);
            if self.docx.get(&p_path).is_none() && self.docx.get(&s_path).is_none() {
                self.docx.set(&p_path, png.to_vec());
                self.docx.set(&s_path, svg.as_bytes().to_vec());
                num = cand;
                break;
            }
        }
        let png_media = format!("image{}.png", num);
        let svg_media = format!("image{}.svg", num);
        let png_rid = self.add_image_rel(&png_media);
        let svg_rid = self.add_image_rel(&svg_media);
        // 确保 [Content_Types].xml 有 png / svg 默认类型
        for (ext, ctype) in [("png", "image/png"), ("svg", "image/svg+xml")] {
            let key = format!("Extension=\"{}\"", ext);
            if !self.ct.contains(&key) && self.ct.contains("<Types") {
                if let Some(gt) = self.ct.find("<Types").and_then(|tp| self.ct[tp..].find('>').map(|o| tp + o)) {
                    self.ct.insert_str(
                        gt + 1,
                        &format!("<Default Extension=\"{}\" ContentType=\"{}\"/>", ext, ctype),
                    );
                }
            }
        }
        (png_rid, png_media, svg_rid, svg_media)
    }

    fn add_image_rel(&mut self, media: &str) -> String {
        let rid = format!("rId{}", self.rel_next);
        self.rel_next += 1;
        let rel = format!(
            "<Relationship Id=\"{}\" Type=\"{}\" Target=\"media/{}\"/>",
            rid, REL_IMAGE, media
        );
        if let Some(p) = self.rels.rfind("</Relationships>") {
            self.rels.insert_str(p, &rel);
        } else if let Some(p) = self.rels.rfind("/>") {
            let repl = format!(">{}</Relationships>", rel);
            self.rels.replace_range(p..p + 2, &repl);
        } else {
            self.rels.push_str(&rel);
        }
        rid
    }

    fn next_docpr(&mut self) -> u64 {
        let id = self.docpr_next;
        self.docpr_next += 1;
        id
    }

    /// 若旧 rId 已不再被 document.xml 引用，则清掉 rel 与其独占的 media，避免文件越改越胖
    fn release_rid_if_unused(&mut self, rid: &str) {
        if rid.is_empty() {
            return;
        }
        if self.doc_xml.contains(&format!("r:embed=\"{}\"", rid)) {
            return;
        }
        let key = format!("Id=\"{}\"", rid);
        let mut target: Option<String> = None;
        let mut cut: Option<(usize, usize)> = None;
        let mut k = 0usize;
        while let Some(p) = find_from(&self.rels, k, "<Relationship") {
            if let Some(te) = tag_end(self.rels.as_bytes(), p + 1) {
                let tag = &self.rels[p..=te];
                if tag.contains(&key) {
                    target = attr_of_tag(tag, "Target");
                    cut = Some((p, te + 1));
                    break;
                }
                k = te + 1;
            } else {
                break;
            }
        }
        if let Some((s, e)) = cut {
            self.rels.replace_range(s..e, "");
            if let Some(t) = target {
                // 其它关系仍指向同一 Target 就不删媒体
                let still = self.rels.contains(&format!("Target=\"{}\"", t));
                if !still {
                    if let Some(media) = t.strip_prefix("media/") {
                        let path = format!("word/media/{}", media);
                        self.docx.remove(&path);
                    }
                }
            }
        }
    }

    fn save(&mut self, input: &Path, out: Option<&Path>, in_place: bool) -> Result<PathBuf, String> {
        self.docx.set("word/document.xml", self.doc_xml.as_bytes().to_vec());
        self.docx
            .set("word/_rels/document.xml.rels", self.rels.as_bytes().to_vec());
        if !self.ct.is_empty() {
            self.docx.set("[Content_Types].xml", self.ct.as_bytes().to_vec());
        }
        let dest = if in_place {
            input.to_path_buf()
        } else {
            out.ok_or_else(|| "需要 --out 输出路径（或 --in-place 原地修改）".to_string())?
                .to_path_buf()
        };
        let tmp = dest.with_file_name(format!(
            ".{}.{}.tmp",
            dest.file_name().and_then(|s| s.to_str()).unwrap_or("docx"),
            std::process::id()
        ));
        self.docx.write_to(&tmp)?;
        // 目标存在时先删再改名（Windows rename 不覆盖）
        if dest.exists() {
            fs::remove_file(&dest).map_err(|e| format!("替换目标 {} 失败：{}", dest.display(), e))?;
        }
        fs::rename(&tmp, &dest).map_err(|e| format!("移动到 {} 失败：{}", dest.display(), e))?;
        Ok(dest)
    }
}

// ---------------- 生成 drawing 的 run XML ----------------

fn build_run_xml(rid: &str, docpr_id: u64, r: &Rendered, alt: &str) -> String {
    build_run_xml_ex(rid, None, docpr_id, r, alt)
}

/// 生成公式 drawing 的 run XML；`svg_rid` 有值时在 a:blip 内追加 asvg:svgBlip 扩展
/// （Word 2016+ / 支持 SVG 的阅读器优先用矢量图；PNG 作为兜底图与旧版兼容）。
fn build_run_xml_ex(rid: &str, svg_rid: Option<&str>, docpr_id: u64, r: &Rendered, alt: &str) -> String {
    let cx = (r.width_pt as f64 * EMU_PER_PT).round() as i64;
    let cy = (r.height_pt as f64 * EMU_PER_PT).round() as i64;
    let rpr = if r.pos_half_pt != 0 {
        format!("<w:rPr><w:position w:val=\"{}\"/></w:rPr>", r.pos_half_pt)
    } else {
        String::new()
    };
    let blip = match svg_rid {
        Some(s) => format!(
            "<a:blip r:embed=\"{rid}\"><a:extLst><a:ext uri=\"{{96DAC541-7B7A-43D3-8B79-37D633B846F1}}\">\
<asvg:svgBlip xmlns:asvg=\"http://schemas.microsoft.com/office/drawing/2016/SVG/main\" r:embed=\"{s}\"/>\
</a:ext></a:extLst></a:blip>"
        ),
        None => format!("<a:blip r:embed=\"{rid}\"/>"),
    };
    format!(
        "<w:r>{rpr}<w:drawing><wp:inline distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\">\
<wp:extent cx=\"{cx}\" cy=\"{cy}\"/><wp:effectExtent l=\"0\" t=\"0\" r=\"0\" b=\"0\"/>\
<wp:docPr id=\"{id}\" name=\"MathCraft Formula {id}\" descr=\"{alt}\" title=\"{alt}\"/>\
<wp:cNvGraphicFramePr><a:graphicFrameLocks xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" noChangeAspect=\"1\"/></wp:cNvGraphicFramePr>\
<a:graphic xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\"><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/picture\">\
<pic:pic xmlns:pic=\"http://schemas.openxmlformats.org/drawingml/2006/picture\"><pic:nvPicPr><pic:cNvPr id=\"0\" name=\"formula.png\" descr=\"{alt}\" title=\"{alt}\"/>\
<pic:cNvPicPr/></pic:nvPicPr><pic:blipFill>{blip}<a:stretch><a:fillRect/></a:stretch></pic:blipFill>\
<pic:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"{cx}\" cy=\"{cy}\"/></a:xfrm>\
<a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r>",
        rpr = rpr,
        cx = cx,
        cy = cy,
        id = docpr_id,
        alt = alt,
        blip = blip
    )
}

/// 从旧公式 run 里找出 svgBlip 的 r:embed（如果有），用于替换后释放旧矢量关系
fn svg_rid_in_run(xml: &str, run_start: usize, run_end: usize) -> Option<String> {
    let run = xml.get(run_start..run_end)?;
    let p = find_from(run, 0, "<asvg:svgBlip")?;
    let te = tag_end(run.as_bytes(), p + 1)?;
    attr_of_tag(&run[p..=te], "r:embed").map(|s| s.to_string())
}

// ---------------- 位置计算 ----------------

#[derive(Clone, Debug)]
enum Anchor {
    End,
    Para(usize),
    After(String),
    Cell(usize, usize),
}

fn parse_cell_arg(s: &str) -> Result<(usize, usize), String> {
    let parts: Vec<&str> = s.split(|ch| ch == ',' || ch == '，').collect();
    if parts.len() != 2 {
        return Err(format!("--cell 需要 \"行,列\"（从 1 起），收到：{}", s));
    }
    let r: usize = parts[0]
        .trim()
        .parse()
        .map_err(|_| format!("--cell 行列需为正整数，收到：{}", s))?;
    let c: usize = parts[1]
        .trim()
        .parse()
        .map_err(|_| format!("--cell 行列需为正整数，收到：{}", s))?;
    if r == 0 || c == 0 {
        return Err(format!("--cell 行列从 1 起（如 --cell 1,2），收到：{}", s));
    }
    Ok((r, c))
}

fn parse_anchor(a: &Args) -> Result<Anchor, String> {
    let after = a.get("after").map(|s| s.to_string());
    let para = a.opt_usize("para")?;
    let at = a.get("at");
    let cell = match a.get("cell") {
        Some(v) => Some(parse_cell_arg(v)?),
        None => None,
    };
    if after.is_some() && para.is_some() {
        return Err("--after 与 --para 只能选一个".into());
    }
    if cell.is_some() && (after.is_some() || para.is_some()) {
        return Err("--cell 不能与 --after / --para 同时使用".into());
    }
    if let Some((r, c)) = cell {
        return Ok(Anchor::Cell(r, c));
    }
    if let Some(after_text) = after {
        if after_text.is_empty() {
            return Err("--after 需要一段非空文字".into());
        }
        return Ok(Anchor::After(after_text));
    }
    if let Some(n) = para {
        return Ok(Anchor::Para(n));
    }
    if let Some(v) = at {
        if v != "end" {
            return Err(format!("--at 只支持 end（或用 --para N / --after 文字），收到：{}", v));
        }
    }
    Ok(Anchor::End)
}

fn body_insert_pos_for_new_paragraph(xml: &str) -> usize {
    if let Some(be) = xml.rfind("</w:body>") {
        if let Some(sp) = xml[..be].rfind("<w:sectPr") {
            let tail = xml[sp..be].trim_end();
            if tail.ends_with("</w:sectPr>") && !xml[sp..be].contains("</w:p>") {
                return sp;
            }
        }
        return be;
    }
    xml.len()
}

// ---------------- 子命令 ----------------

// ---------------- update（调用本地服务 /update/*） ----------------

fn service_http(method: &str, path: &str, body: &str) -> Result<String, String> {
    service_http_timeout(method, path, body, 200)
}

fn service_http_timeout(method: &str, path: &str, body: &str, read_secs: u64) -> Result<String, String> {
    use std::io::{Read, Write};
    use std::net::TcpStream;
    let mut s = TcpStream::connect_timeout(
        &"127.0.0.1:8799".parse().map_err(|_| "地址解析失败".to_string())?,
        Duration::from_millis(1500),
    )
    .map_err(|_| "连不上 MathCraft 本地服务（127.0.0.1:8799）；请确认已安装并启动 MathCraft（或运行 mathcraft-service.exe）".to_string())?;
    let _ = s.set_read_timeout(Some(Duration::from_secs(read_secs)));
    let _ = s.set_write_timeout(Some(Duration::from_secs(10)));
    let req = format!(
        "{} {} HTTP/1.0\r\nHost: 127.0.0.1:8799\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        method,
        path,
        body.as_bytes().len(),
        body
    );
    s.write_all(req.as_bytes()).map_err(|e| format!("发送请求失败：{}", e))?;
    let mut raw = Vec::new();
    s.read_to_end(&mut raw).map_err(|e| format!("读取服务响应失败：{}", e))?;
    let text = String::from_utf8_lossy(&raw);
    let body = text
        .split_once("\r\n\r\n")
        .map(|(_, b)| b.to_string())
        .ok_or_else(|| "服务响应异常（无正文）".to_string())?;
    if body.trim().is_empty() {
        return Err("服务返回空响应（可能正在重启）".to_string());
    }
    Ok(body.trim().to_string())
}

fn cmd_update(a: &Args) -> Result<Value, String> {
    let mut cfg = serde_json::Map::new();
    if let Some(v) = a.get("auto-check") {
        cfg.insert("autoCheck".into(), Value::String(v.to_string()));
    }
    if let Some(v) = a.get("auto-download") {
        cfg.insert("autoDownload".into(), Value::String(v.to_string()));
    }
    if let Some(v) = a.get("auto-install") {
        cfg.insert("autoInstall".into(), Value::String(v.to_string()));
    }
    if let Some(v) = a.get("skip") {
        cfg.insert("skipVersion".into(), Value::String(v.to_string()));
    }
    if a.has("clear-skip") {
        cfg.insert("clearSkip".into(), Value::Bool(true));
    }
    let text = if !cfg.is_empty() {
        let body = Value::Object(cfg).to_string();
        service_http("POST", "/update/config", &body)?
    } else if a.has("check") {
        service_http("POST", "/update/check", "{}")?
    } else if a.has("download") {
        service_http("POST", "/update/download", "{}")?
    } else if a.has("install") {
        service_http("POST", "/update/install", "{}")?
    } else {
        service_http("GET", "/update/status", "")?
    };
    let v: Value = serde_json::from_str(&text).map_err(|e| format!("解析更新状态失败：{}（{}）", e, text.chars().take(160).collect::<String>()))?;
    Ok(v)
}


// ---------------- doctor（加载项/服务诊断） ----------------

fn cli_now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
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

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719468;
    let era = if z >= 0 { z } else { z - 146096 } / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    (if m <= 2 { y + 1 } else { y }, m as u32, d as u32)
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
        let utc = cli_now();
        let off = local - utc;
        // 时区偏移为 15 分钟整数倍，取整消除秒级误差
        ((off + 450) / 900) * 900
    }
}
#[cfg(not(windows))]
fn local_offset_secs() -> i64 {
    0
}

fn fmt_ts(ts: i64) -> String {
    if ts <= 0 {
        return "—".to_string();
    }
    let local = ts + local_offset_secs();
    let days = local.div_euclid(86400);
    let secs = local.rem_euclid(86400);
    let (y, mo, d) = civil_from_days(days);
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        y,
        mo,
        d,
        secs / 3600,
        (secs % 3600) / 60,
        secs % 60
    )
}

fn fmt_ts_hms(ts: i64) -> String {
    if ts <= 0 {
        return "—".to_string();
    }
    let s = fmt_ts(ts);
    s.rsplit(' ').next().unwrap_or(&s).to_string()
}

fn now_compact() -> String {
    let local = cli_now() + local_offset_secs();
    let days = local.div_euclid(86400);
    let secs = local.rem_euclid(86400);
    let (y, mo, d) = civil_from_days(days);
    format!(
        "{:04}{:02}{:02}-{:02}{:02}{:02}",
        y,
        mo,
        d,
        secs / 3600,
        (secs % 3600) / 60,
        secs % 60
    )
}

fn jsaddons_dir() -> PathBuf {
    PathBuf::from(std::env::var("APPDATA").unwrap_or_default())
        .join("kingsoft")
        .join("wps")
        .join("jsaddons")
}

fn tasklist_wps() -> String {
    let mut cmd = std::process::Command::new("tasklist");
    cmd.args(["/FI", "IMAGENAME eq wps.exe", "/FO", "CSV", "/NH"])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000);
    }
    match cmd.output() {
        Ok(o) => String::from_utf8_lossy(&o.stdout).to_string(),
        Err(e) => format!("tasklist 执行失败：{}", e),
    }
}

fn write_diag_zip(out: &Path, summary: &str, diag_raw: &str, base_dir: &Path) -> Result<(), String> {
    let f = fs::File::create(out).map_err(|e| format!("创建 {} 失败：{}", out.display(), e))?;
    let mut zw = zip::ZipWriter::new(f);
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    let mut put = |name: &str, data: &[u8]| -> Result<(), String> {
        zw.start_file(name, opts).map_err(|e| format!("写 zip 条目 {} 失败：{}", name, e))?;
        zw.write_all(data).map_err(|e| format!("写 zip 条目 {} 失败：{}", name, e))
    };
    put("summary.txt", summary.as_bytes())?;
    put("diag.json", diag_raw.as_bytes())?;
    for (file_name, entry) in [("service.log", "service.log"), ("update.json", "update.json")] {
        let p = base_dir.join(file_name);
        if let Ok(b) = fs::read(&p) {
            put(entry, &b)?;
        }
    }
    let js = jsaddons_dir();
    for (file_name, entry) in [("publish.xml", "publish.xml"), ("authaddin.json", "authaddin.json")] {
        let p = js.join(file_name);
        if let Ok(b) = fs::read(&p) {
            put(entry, &b)?;
        }
    }
    let tl = tasklist_wps();
    put("wps_tasklist.txt", tl.as_bytes())?;
    let meta = json!({
        "cliVersion": VERSION,
        "generatedAt": cli_now(),
        "generatedAtText": fmt_ts(cli_now()),
        "serviceBaseDir": base_dir.display().to_string(),
        "jsaddonsDir": js.display().to_string(),
    });
    put("meta.json", meta.to_string().as_bytes())?;
    zw.finish().map_err(|e| format!("收尾 zip 失败：{}", e))?;
    Ok(())
}

fn cmd_doctor(a: &Args) -> Result<Value, String> {
    let diag_raw_res = service_http_timeout("GET", "/diag", "", 4);
    let diag: Option<Value> = diag_raw_res
        .as_ref()
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(t).ok());
    let mut lines: Vec<String> = Vec::new();
    let mut problems: Vec<String> = Vec::new();
    let mut conclusion = String::new();

    lines.push(format!("MathCraft 诊断报告  （mathcraft-cli {}，{}）", VERSION, fmt_ts(cli_now())));

    // 1) 本地服务与 /diag
    // 安装目录可自定义（--dir）：/diag 不可用时按 CLI 自身所在目录（CLI 与安装目录同级）推断，
    // 不再假设 %LOCALAPPDATA%\MathCraft
    let base_dir = diag
        .as_ref()
        .and_then(|d| d.get("baseDir").and_then(|v| v.as_str()))
        .map(PathBuf::from)
        .unwrap_or_else(default_base_dir);
    let svc_ok = diag.is_some();
    if let Some(d) = &diag {
        lines.push(format!(
            "【服务】127.0.0.1:8799 运行中（服务版本 {}，启动于 {}，目录 {}）",
            d.get("version").and_then(|v| v.as_str()).unwrap_or("?"),
            fmt_ts(d.get("serviceStartedAt").and_then(|v| v.as_i64()).unwrap_or(0)),
            base_dir.display()
        ));
    } else {
        let health = service_http_timeout("GET", "/health", "", 2);
        if health.is_ok() {
            lines.push("【服务】127.0.0.1:8799 有响应（/health ok），但不支持 /diag：这是旧版服务".to_string());
            problems.push("服务为旧版（不支持 /diag）".to_string());
            conclusion = "⚠ 本地服务是旧版（不支持 /diag 诊断）：请重新运行 MathCraft 安装包覆盖安装（不会丢配置与文档）。".to_string();
        } else {
            lines.push("【服务】❌ 127.0.0.1:8799 连不上（/health 与 /diag 均失败）".to_string());
            problems.push("本地服务未运行".to_string());
            conclusion = format!(
                "❌ 本地服务未运行：请先运行 {}（或重新运行安装包），再重试。",
                base_dir.join("mathcraft-service.exe").display()
            );
        }
    }

    // 2) WPS 进程
    if let Some(d) = &diag {
        let procs = d.get("wpsProcesses").and_then(|v| v.as_array()).cloned().unwrap_or_default();
        let cnt = procs.len();
        let vis = d.get("wpsVisibleCount").and_then(|v| v.as_i64()).unwrap_or(0);
        let res = d.get("wpsResidualCount").and_then(|v| v.as_i64()).unwrap_or(0);
        lines.push(format!("【WPS 进程】{} 个（有窗口 {} 个，疑似无窗口残留 {} 个）", cnt, vis, res));
        for p in procs.iter() {
            let pid = p.get("pid").and_then(|v| v.as_u64()).unwrap_or(0);
            let st = p.get("startedAt").and_then(|v| v.as_i64()).unwrap_or(0);
            let hw = p.get("hasWindow").and_then(|v| v.as_bool()).unwrap_or(false);
            let residual = p.get("residual").and_then(|v| v.as_bool()).unwrap_or(false);
            lines.push(format!(
                "    pid={} 启动于 {}（{} 前）{}",
                pid,
                fmt_ts_hms(st),
                fmt_age(cli_now().saturating_sub(st)),
                if hw {
                    "有可见窗口".to_string()
                } else if residual {
                    "无窗口（疑似残留）".to_string()
                } else {
                    "无窗口".to_string()
                }
            ));
        }
    } else {
        let tl = tasklist_wps();
        let n = tl.lines().filter(|l| l.to_ascii_lowercase().contains("wps.exe")).count();
        lines.push(format!("【WPS 进程】tasklist 检测到 {} 个 wps.exe（服务不可用，无法读取启动时间/窗口）", n));
    }

    // 3) 加载项请求与判定
    if let Some(d) = &diag {
        let last_r = d.get("lastRibbonRequestAt").and_then(|v| v.as_i64()).unwrap_or(0);
        let last_a = d.get("lastAddonRequestAt").and_then(|v| v.as_i64()).unwrap_or(0);
        let nreq = d.get("addonRequestCount").and_then(|v| v.as_u64()).unwrap_or(0);
        let state = d.get("addonState").and_then(|v| v.as_str()).unwrap_or("?");
        let hint = d.get("addonLoadedHint").and_then(|v| v.as_str()).unwrap_or("");
        lines.push(format!(
            "【加载项请求】最近 ribbon.xml 请求：{}；最近 addon 资源请求：{}；共 {} 次；状态 {}",
            if last_r > 0 { fmt_ts(last_r) } else { "从未收到".to_string() },
            if last_a > 0 { fmt_ts(last_a) } else { "从未收到".to_string() },
            nreq,
            state
        ));
        if let Some(reqs) = d.get("recentAddonRequests").and_then(|v| v.as_array()) {
            for r in reqs.iter().rev().take(5).rev() {
                lines.push(format!(
                    "    {} {} {} → {}  ua={}",
                    fmt_ts_hms(r.get("at").and_then(|v| v.as_i64()).unwrap_or(0)),
                    r.get("method").and_then(|v| v.as_str()).unwrap_or("GET"),
                    r.get("path").and_then(|v| v.as_str()).unwrap_or("?"),
                    r.get("status").and_then(|v| v.as_u64()).unwrap_or(0),
                    r.get("ua").and_then(|v| v.as_str()).unwrap_or("-")
                ));
            }
        }
        if !hint.is_empty() {
            lines.push(format!("【加载提示】{}", hint));
        }
        let svc_ver = d.get("version").and_then(|v| v.as_str()).unwrap_or("");
        if !svc_ver.is_empty() && svc_ver != VERSION {
            lines.push(format!("【版本】注意：服务版本 {} 与 CLI 版本 {} 不一致（可能刚更新一半，重装安装包可对齐）", svc_ver, VERSION));
        }
        // 结论（服务可用时）
        if problems.is_empty() {
            conclusion = match state {
                "loaded" => {
                    if hint.is_empty() {
                        format!(
                            "✅ 加载项已加载（最近 ribbon.xml 请求于 {}；WPS 进程 {} 个）。",
                            fmt_ts_hms(last_r),
                            d.get("wpsProcessCount").and_then(|v| v.as_i64()).unwrap_or(0)
                        )
                    } else {
                        format!("⚠ 加载项已加载，但发现异常：{}", hint)
                    }
                }
                "starting" => "⏳ WPS 正在启动（不足 15 秒）：请稍等；若稍后仍看不到 MathCraft 选项卡，再运行一次 doctor。".to_string(),
                "timeout" => format!("❌ MathCraft 选项卡未加载：{}", hint),
                "no-wps" => "ℹ 当前没有运行中的 WPS：请打开 WPS 与任意文档后再运行 doctor；若在 WPS 里没有 MathCraft 选项卡，多在窗口启动后复测。".to_string(),
                "no-window" => format!("⚠ {}", hint),
                "unknown" => format!("⚠ {}", hint),
                _ => format!("ℹ 当前加载状态：{}", state),
            };
        }
    }

    // 4) WPS 注册 / 信任配置
    let js = jsaddons_dir();
    let pub_path = js.join("publish.xml");
    match fs::read_to_string(&pub_path) {
        Ok(txt) => {
            let has_name = txt.contains("MathCraftWps");
            let has_url = txt.contains("127.0.0.1:8799");
            lines.push(format!(
                "【publish.xml】存在（{}）；包含 MathCraftWps={}，指向 127.0.0.1:8799={}",
                pub_path.display(),
                has_name,
                has_url
            ));
            if !has_name || !has_url {
                problems.push("publish.xml 未登记 MathCraftWps/本地地址".to_string());
                if svc_ok {
                    conclusion = "❌ WPS 加载项登记缺失：publish.xml 里没有 MathCraftWps 或不是 http://127.0.0.1:8799/，重新运行 MathCraft 安装包可恢复。".to_string();
                }
            }
        }
        Err(e) => {
            lines.push(format!("【publish.xml】读取失败（{}）：{}", pub_path.display(), e));
            problems.push("publish.xml 不存在或不可读".to_string());
        }
    }
    let auth_path = js.join("authaddin.json");
    match fs::read_to_string(&auth_path) {
        Ok(txt) => {
            let mut found = Vec::new();
            if let Ok(v) = serde_json::from_str::<Value>(&txt) {
                if let Some(wps) = v.get("wps").and_then(|x| x.as_object()) {
                    for (_k, e) in wps {
                        if e.get("name").and_then(|x| x.as_str()) == Some("MathCraftWps") {
                            let b2s = |v: Option<&Value>| match v.and_then(|x| x.as_bool()) {
                                Some(true) => "true".to_string(),
                                Some(false) => "false".to_string(),
                                None => "?".to_string(),
                            };
                            found.push(format!(
                                "enable={} isload={} path={}",
                                b2s(e.get("enable")),
                                b2s(e.get("isload")),
                                e.get("path").and_then(|x| x.as_str()).unwrap_or("?")
                            ));
                        }
                    }
                }
            }
            if found.is_empty() {
                lines.push("【authaddin.json】存在，但还没有 MathCraftWps 记录（首次信任加载项后会由 WPS 写入）".to_string());
            } else {
                lines.push(format!("【authaddin.json】MathCraftWps：{}", found.join("；")));
            }
        }
        Err(_) => lines.push("【authaddin.json】不存在（WPS 尚未信任过加载项：首次打开文档点「确定/信任」后生成；若没弹过且无选项卡，可完全退出 WPS 重开）".to_string()),
    }

    // 5) 日志尾
    let log_path = base_dir.join("service.log");
    match fs::read(&log_path) {
        Ok(b) => {
            let txt = String::from_utf8_lossy(&b);
            let all: Vec<&str> = txt.lines().filter(|l| !l.trim().is_empty()).collect();
            let tail: Vec<&str> = all.iter().rev().take(8).rev().cloned().collect();
            lines.push(format!("【service.log 尾 8 行】（{}）", log_path.display()));
            for l in tail {
                let short: String = l.chars().take(220).collect();
                lines.push(format!("    {}", short));
            }
        }
        Err(_) => lines.push(format!("【service.log】不存在：{}", log_path.display())),
    }

    // 5b) 文档公式基线自检（可选：--docx FILE；升级 1.5.7+ 后旧稿常缺行间 w:position）
    let mut docx_problem: Option<String> = None;
    if let Some(docx) = a.get("docx") {
        match Ctx::load(Path::new(docx)) {
            Ok(ctx) => {
                let chk = check_document_baseline(&ctx.doc_xml);
                lines.push(format!(
                    "【公式基线（{}）】公式 {} 条：行间 {} 条（缺 w:position {} 条、position 为正 {} 条）；行内 {} 条（缺 position {} 条、为正 {} 条）",
                    docx,
                    chk.formulas,
                    chk.display_total,
                    chk.display_missing,
                    chk.display_positive,
                    chk.inline_total,
                    chk.inline_missing,
                    chk.inline_positive
                ));
                let fix = format!(
                    "mathcraft-cli fix-baseline --docx \"{}\" --out 修复稿.docx（或 --in-place；也可在 WPS 里重新单击公式→确定）",
                    docx
                );
                if chk.needs_fix() > 0 {
                    for (idx, kind, pos) in chk.samples.iter().take(5) {
                        lines.push(format!(
                            "    第 {} 条：{}（position {}）",
                            idx,
                            kind,
                            pos.map(|v| format!("{} 半磅", v)).unwrap_or_else(|| "无".to_string())
                        ));
                    }
                    if chk.needs_fix() > 5 {
                        lines.push(format!("    …另有 {} 条未列出", chk.needs_fix() - 5));
                    }
                    lines.push(format!(
                        "    建议：{} 条公式未按 1.5.7 约定写基线位置（多为旧版或第三方生成器写入），同段手写编号会掉到公式下沿；请运行 {}",
                        chk.needs_fix(),
                        fix
                    ));
                    docx_problem = Some(format!(
                        "文档基线：{} 条公式缺 position 或为正，建议 mathcraft-cli fix-baseline 补齐",
                        chk.needs_fix()
                    ));
                } else if chk.inline_missing > 0 {
                    lines.push(format!(
                        "    行内公式有 {} 条无 w:position（多为 --no-baseline 或更早文档，不算错）；若要行内也按基线对齐，可运行 {}",
                        chk.inline_missing, fix
                    ));
                } else {
                    lines.push("    结论：✅ 行间公式都带负值 w:position，无需补基线".to_string());
                }
            }
            Err(e) => {
                lines.push(format!("【公式基线（{}）】读取失败：{}", docx, e));
                docx_problem = Some(format!("--docx 文档读取失败：{}", e));
            }
        }
    }

    // 5c) 更新状态（/update/status）：安装中/失败给出可操作提示（手动运行 updates 里的安装包）
    let mut upd_problem: Option<String> = None;
    if svc_ok {
        if let Ok(t) = service_http_timeout("GET", "/update/status", "", 3) {
            if let Ok(u) = serde_json::from_str::<Value>(&t) {
                let cur = u.get("current").and_then(|v| v.as_str()).unwrap_or("?");
                let latest = u.get("latest").and_then(|v| v.as_str()).unwrap_or("?");
                let st = u.get("status").and_then(|v| v.as_str()).unwrap_or("?");
                let status_at = u.get("statusAt").and_then(|v| v.as_i64()).unwrap_or(0);
                let ipid = u.get("installerPid").and_then(|v| v.as_u64()).unwrap_or(0);
                let age = if status_at > 0 { cli_now().saturating_sub(status_at).max(0) } else { 0 };
                let extra = if status_at > 0 { format!("，已持续 {}", fmt_age(age)) } else { String::new() };
                let pid_txt = if ipid > 0 { format!("，安装器 pid={}", ipid) } else { String::new() };
                lines.push(format!(
                    "【更新状态】当前 v{}，最新 v{}，状态 {}{}{}",
                    cur, latest, st, extra, pid_txt
                ));
                let setup = u.get("installerPath").and_then(|v| v.as_str()).unwrap_or("");
                let dir_hint = base_dir.display().to_string();
                let setup_hint = if setup.is_empty() {
                    format!("updates 文件夹里的 MathCraft-Setup-<最新版>.exe --silent --dir \"{}\"", dir_hint)
                } else {
                    format!("\"{}\" --silent --dir \"{}\"", setup, dir_hint)
                };
                if st == "error" {
                    let msg = u.get("message").and_then(|v| v.as_str()).unwrap_or("");
                    let kind = u.get("errorKind").and_then(|v| v.as_str()).unwrap_or("");
                    let reset = u.get("rateLimitReset").and_then(|v| v.as_i64()).unwrap_or(0);
                    lines.push(format!("    错误信息：{}", msg));
                    if reset > cli_now() {
                        lines.push(format!("    限流预计恢复时间：{}（约 {} 秒后）", fmt_ts(reset), reset - cli_now()));
                    }
                    upd_problem = Some(match kind {
                        "check" => "检查更新失败（GitHub API 限流或网络不通；不代表已是最新版本，稍后重试即可，不影响已安装版本）".to_string(),
                        "download" => "下载更新失败（不影响已安装版本；可稍后重试下载）".to_string(),
                        "install" => "更新安装失败（可按提示手动运行 updates 里的 Setup 安装包 --silent --dir <安装目录>）".to_string(),
                        "config" => "更新设置保存失败（请重试或检查 update.json 权限）".to_string(),
                        _ => "更新出错（请查看错误信息后重试；不影响已安装版本）".to_string(),
                    });
                } else if st == "installing" && age >= 25 {
                    lines.push(format!(
                        "    注意：更新停在「正在安装」已 {}，安装器可能已退出（可先看 {}）；请手动运行 {}，或重新运行 updates 里的安装包",
                        fmt_age(age),
                        base_dir.join("updates").join("install.log").display(),
                        setup_hint
                    ));
                    upd_problem = Some("更新停在正在安装，安装器可能已退出，可手动运行 updates 里的安装包".to_string());
                } else if st == "installing" {
                    lines.push(format!(
                        "    正在安装：若长时间（>25 秒）无变化，可手动运行 {}（日志见 updates\\install.log）",
                        setup_hint
                    ));
                }
            }
        }
    }

    // 6) 结论
    if conclusion.is_empty() {
        conclusion = "ℹ 诊断未发现明确异常；若 WPS 里仍无 MathCraft 选项卡，请完全退出所有 WPS 进程后重开并复测。".to_string();
    }
    if let Some(dp) = &docx_problem {
        let base = conclusion.trim_end_matches(['。', '；']).to_string();
        conclusion = format!("{}；另：{}。", base, dp);
    }
    if let Some(up) = &upd_problem {
        let base = conclusion.trim_end_matches(['。', '；']).to_string();
        conclusion = format!("{}；另：{}。", base, up);
    }
    lines.push(String::new());
    lines.push(format!("【结论】{}", conclusion));

    // 7) 导出诊断包
    let want_zip: Option<PathBuf> = if let Some(v) = a.get("zip") {
        Some(PathBuf::from(v))
    } else if let Some(v) = a.get("out") {
        Some(PathBuf::from(v))
    } else if a.has("zip") || a.has("out") {
        Some(std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")).join(format!("MathCraft-diag-{}.zip", now_compact())))
    } else {
        None
    };
    let mut summary = lines.join("\n") + "\n";
    if let Some(zp) = want_zip {
        let diag_text = diag_raw_res.clone().unwrap_or_else(|e| format!("{{\"ok\":false,\"error\":\"{}\"}}", e.replace('"', "'")));
        match write_diag_zip(&zp, &summary, &diag_text, &base_dir) {
            Ok(()) => summary.push_str(&format!("诊断包已导出：{}\n", zp.display())),
            Err(e) => summary.push_str(&format!("诊断包导出失败：{}\n", e)),
        }
    }
    Ok(Value::String(summary))
}

fn fmt_age(secs: i64) -> String {
    if secs < 0 {
        return "未知".to_string();
    }
    if secs < 60 {
        format!("{} 秒", secs)
    } else if secs < 3600 {
        format!("{} 分 {} 秒", secs / 60, secs % 60)
    } else {
        format!("{} 小时 {} 分", secs / 3600, (secs % 3600) / 60)
    }
}

// ---------------- pane（独立入口：不依赖功能区） ----------------

/// CLI 与安装目录同级：/diag 不可用时按 CLI 自身所在目录推断安装目录（安装目录可自定义，不假设 %LOCALAPPDATA%\MathCraft）
fn default_base_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .filter(|d| !d.as_os_str().is_empty())
        .unwrap_or_else(|| PathBuf::from("."))
}

/// 本地服务只取 CLI 同目录（安装目录可自定义；不再回退到 %LOCALAPPDATA%\MathCraft）
fn service_exe_candidates() -> Vec<PathBuf> {
    vec![default_base_dir().join("mathcraft-service.exe")]
}

fn cmd_pane(a: &Args) -> Result<Value, String> {
    let url = "http://127.0.0.1:8799/taskpane.html?standalone=1";
    let healthy = service_http_timeout("GET", "/health", "", 1).is_ok();
    let mut started = false;
    if !healthy {
        let svc = service_exe_candidates().into_iter().find(|p| p.is_file());
        if let Some(svc) = svc {
            let mut cmd = std::process::Command::new(&svc);
            cmd.stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null());
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                cmd.creation_flags(0x0800_0000);
            }
            if cmd.spawn().is_ok() {
                started = true;
                for _ in 0..25 {
                    std::thread::sleep(Duration::from_millis(200));
                    if service_http_timeout("GET", "/health", "", 1).is_ok() {
                        break;
                    }
                }
            }
        }
        if service_http_timeout("GET", "/health", "", 1).is_err() {
            return Err("本地服务未运行且无法启动；请重新运行 MathCraft 安装包".to_string());
        }
    }
    let dry = a.has("dry-run");
    if !dry {
        let mut cmd = std::process::Command::new("cmd");
        cmd.args(["/C", "start", "", url])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000);
        }
        cmd.spawn().map_err(|e| format!("打开浏览器失败：{}", e))?;
    }
    Ok(json!({
        "ok": true,
        "action": "pane",
        "standalone": true,
        "startedService": started,
        "opened": !dry,
        "url": url,
        "message": "独立预览页：可在浏览器里输入 LaTeX / 看预览 / 复制源码；它不连接 WPS 文档，写回文档请在 WPS 任务窗格里操作。",
    }))
}

struct SvgRendered {
    svg: String,
    width_px: u32,
    height_px: u32,
    width_pt: f32,
    height_pt: f32,
    below_pt: f32,
    warnings: Vec<String>,
    unknown_commands: Vec<String>,
}

fn render_node_svg_out(node: &eqx::ast::Node, size: f32, display: bool) -> Result<SvgRendered, String> {
    let font = Font::shared_math();
    let img = eqx::render::render_node_svg(node, font, PX_PER_EM, display, 12.0);
    let width_pt = img.width as f32 * size / PX_PER_EM;
    let height_pt = img.height as f32 * size / PX_PER_EM;
    let below_pt = img.below_baseline_px * size / PX_PER_EM;
    Ok(SvgRendered {
        svg: img.svg,
        width_px: img.width,
        height_px: img.height,
        width_pt,
        height_pt,
        below_pt,
        warnings: Vec::new(),
        unknown_commands: Vec::new(),
    })
}

fn render_formula_svg(latex: &str, size: f32, display: bool, max_width: Option<f32>) -> Result<SvgRendered, String> {
    if latex.trim().is_empty() {
        return Err("LaTeX 不能为空".into());
    }
    let (node, diag) = eqx::latex::parse_latex_checked(latex);
    let mut r = match max_width {
        Some(mw) if display && mw > 0.0 => {
            let font = Font::shared_math();
            let wrapped = eqx::layout::wrap_display(&node, font, mw);
            render_node_svg_out(&wrapped, size, display)?
        }
        _ => render_node_svg_out(&node, size, display)?,
    };
    r.warnings = diag.warnings;
    r.unknown_commands = diag.unknown_commands;
    Ok(r)
}

fn cmd_render(a: &Args) -> Result<Value, String> {
    let latex = a.need("latex")?;
    let out = a.need("out")?;
    let size = a.size()?;
    let display = a.has("display");
    let max_width: Option<f32> = match a.get("max-width") {
        Some(v) => Some(v.parse::<f32>().map_err(|_| format!("--max-width 需要数字（em），收到：{v}"))?),
        None => None,
    };
    if a.has("svg") {
        let s = render_formula_svg(latex, size, display, max_width)?;
        let p = Path::new(out);
        if let Some(par) = p.parent() {
            if !par.as_os_str().is_empty() {
                let _ = fs::create_dir_all(par);
            }
        }
        fs::write(p, &s.svg).map_err(|e| format!("写 {} 失败：{}", out, e))?;
        return Ok(json!({
            "ok": true,
            "action": "render",
            "format": "svg",
            "out": out,
            "latex": latex,
            "fontSize": size as i64,
            "display": display,
            "widthPx": s.width_px,
            "heightPx": s.height_px,
            "widthPt": round2(s.width_pt),
            "heightPt": round2(s.height_pt),
            "belowBaselinePt": round2(s.below_pt),
            "svgBytes": s.svg.len(),
            "warnings": s.warnings,
            "unknownCommands": s.unknown_commands,
        }));
    }
    let r = render_formula_opt_wrap(latex, size, display, max_width)?;
    let p = Path::new(out);
    if let Some(par) = p.parent() {
        if !par.as_os_str().is_empty() {
            let _ = fs::create_dir_all(par);
        }
    }
    fs::write(p, &r.png).map_err(|e| format!("写 {} 失败：{}", out, e))?;
    Ok(json!({
        "ok": true,
        "action": "render",
        "out": out,
        "maxWidthEm": max_width.map(|v| round2(v)),
        "latex": latex,
        "fontSize": size as i64,
        "display": display,
        "widthPx": r.width_px,
        "heightPx": r.height_px,
        "widthPt": round2(r.width_pt),
        "heightPt": round2(r.height_pt),
        "belowBaselinePt": round2(r.below_pt),
        "positionHalfPt": r.pos_half_pt,
        "pngBytes": r.png.len(),
        "warnings": r.warnings,
        "unknownCommands": r.unknown_commands,
    }))
}

fn cmd_list(a: &Args) -> Result<Value, String> {
    let docx = a.need("docx")?;
    let ctx = Ctx::load(Path::new(docx))?;
    let paras = scan_paragraphs(&ctx.doc_xml);
    let cells = scan_table_cells(&ctx.doc_xml);
    let hits = scan_formulas(&ctx.doc_xml);
    let baseline = check_document_baseline(&ctx.doc_xml);
    let items: Vec<Value> = hits
        .iter()
        .enumerate()
        .map(|(i, h)| {
            let para_idx = paras
                .iter()
                .position(|&(s, e)| s <= h.draw_start && h.draw_start < e);
            let tcell = cells
                .iter()
                .find(|c| c.start <= h.draw_start && h.draw_start < c.end);
            let numbered = h.display && hit_in_numbered_paragraph(&ctx.doc_xml, h);
            json!({
                "index": i,
                "latex": h.latex,
                "fontSize": h.size,
                "display": h.display,
                "positionHalfPt": h.pos_half_pt.unwrap_or(0),
                // 行间须有负值 position；外置编号段例外（图不位移，编号文本自己上移）；行内无 position（--no-baseline）不算错，正值算错
                "positionOk": if numbered { h.pos_half_pt.unwrap_or(0) == 0 } else { h.pos_half_pt.map_or(!h.display, |v| v < 0) },
                "numberLayout": numbered,
                "paragraphIndex": para_idx,
                "inTable": tcell.is_some(),
                "row": tcell.map(|c| c.row),
                "col": tcell.map(|c| c.col),
            })
        })
        .collect();
    Ok(json!({
        "ok": true,
        "action": "list",
        "docx": docx,
        "count": items.len(),
        "formulas": items,
        "baseline": {
            "ok": baseline.needs_fix() == 0,
            "needsFix": baseline.needs_fix(),
            "displayTotal": baseline.display_total,
            "displayMissing": baseline.display_missing,
            "displayPositive": baseline.display_positive,
            "inlineTotal": baseline.inline_total,
            "inlineMissing": baseline.inline_missing,
            "inlinePositive": baseline.inline_positive,
        },
    }))
}

fn cmd_insert(a: &Args) -> Result<Value, String> {
    let docx_in = a.need("docx")?;
    let latex = a.need("latex")?;
    let size = a.size()?;
    let display = a.has("display");
    let in_place = a.has("in-place");
    let out = a.get("out");
    if !in_place && out.is_none() {
        return Err("需要 --out OUT.docx（或 --in-place 原地修改）".into());
    }
    let anchor = parse_anchor(a)?;
    let input = Path::new(docx_in);
    let mut ctx = Ctx::load(input)?;
    let vector = vector_enabled(a);
    let mut r = render_formula(latex, size, display)?;
    if a.has("no-baseline") {
        r.pos_half_pt = 0;
    }
    let svg = if vector {
        Some(render_formula_svg(latex, size, display, None)?.svg)
    } else {
        None
    };
    let (rid, media, svg_rid, svg_bytes) = match &svg {
        Some(s) => {
            let (prid, pmedia, srid, _smedia) = ctx.alloc_vector(&r.png, s);
            (prid, pmedia, Some(srid), Some(s.len()))
        }
        None => {
            let (prid, pmedia) = ctx.alloc_image(&r.png);
            (prid, pmedia, None, None)
        }
    };
    let id = ctx.next_docpr();
    let alt = encode_alt(latex, size as i64, display);
    let run = build_run_xml_ex(&rid, svg_rid.as_deref(), id, &r, &alt);

    let xml = &mut ctx.doc_xml;
    let paras = scan_paragraphs(xml);

    if display {
        let new_p = format!("<w:p><w:pPr><w:jc w:val=\"center\"/></w:pPr>{}</w:p>", run);
        let insert_at = match &anchor {
            Anchor::End => body_insert_pos_for_new_paragraph(xml),
            Anchor::Para(n) => {
                let &(_, e) = paras
                    .get(*n)
                    .ok_or_else(|| format!("--para {} 超出范围（共 {} 个正文段落，0 起）", n, paras.len()))?;
                e
            }
            Anchor::After(text) => {
                let (_, _, run_end) = find_text_run(xml, text)
                    .ok_or_else(|| format!("文档里没找到文字：{}", text))?;
                // 段落可能在表格单元格里：用最内层包含 run_end 的段落，插到该段之后（单元格内合法）
                enclosing_paragraph(xml, run_end).map(|(_, e)| e).unwrap_or(run_end)
            }
            Anchor::Cell(r, c) => {
                let cell = find_cell(xml, *r, *c)?;
                let cps = cell_paragraphs(xml, &cell);
                cps.last()
                    .map(|&(_, e)| e)
                    .unwrap_or(cell.end - "</w:tc>".len())
            }
        };
        xml.insert_str(insert_at, &new_p);
    } else {
        let (insert_at, wrap_in_para) = match &anchor {
            Anchor::End => {
                if let Some(&(_, e)) = paras.last() {
                    // 插在最后一个正文段落的 </w:p> 之前
                    let p = find_from(xml, e.saturating_sub(6), "</w:p>")
                        .filter(|&p| p < e)
                        .unwrap_or(e);
                    (p, false)
                } else {
                    (body_insert_pos_for_new_paragraph(xml), true)
                }
            }
            Anchor::Para(n) => {
                let &(_, e) = paras
                    .get(*n)
                    .ok_or_else(|| format!("--para {} 超出范围（共 {} 个正文段落，0 起）", n, paras.len()))?;
                let p = find_from(xml, e.saturating_sub(6), "</w:p>").filter(|&p| p < e).unwrap_or(e);
                (p, false)
            }
            Anchor::After(text) => {
                let (_, _, run_end) = find_text_run(xml, text)
                    .ok_or_else(|| format!("文档里没找到文字：{}", text))?;
                (run_end, false)
            }
            Anchor::Cell(r, c) => {
                let cell = find_cell(xml, *r, *c)?;
                let cps = cell_paragraphs(xml, &cell);
                match cps.last() {
                    Some(&(_, e)) => {
                        // 插到单元格内最后一段的 </w:p> 之前
                        let p = find_from(xml, e.saturating_sub(6), "</w:p>")
                            .filter(|&p| p < e)
                            .unwrap_or(e);
                        (p, false)
                    }
                    // 空单元格（无段落）：直接补一个含公式的段落，保证 w:tc 以块级元素结束
                    None => (cell.end - "</w:tc>".len(), true),
                }
            }
        };
        if wrap_in_para {
            let new_p = format!("<w:p>{}</w:p>", run);
            xml.insert_str(insert_at, &new_p);
        } else {
            xml.insert_str(insert_at, &run);
        }
    }
    let written = ctx.save(input, out.map(Path::new), in_place)?;
    let formulas = scan_formulas(&ctx.doc_xml).len();
    Ok(json!({
        "ok": true,
        "action": "insert",
        "docx": written.display().to_string(),
        "latex": latex,
        "fontSize": size as i64,
        "display": display,
        "widthPt": round2(r.width_pt),
        "heightPt": round2(r.height_pt),
        "belowBaselinePt": round2(r.below_pt),
        "positionHalfPt": r.pos_half_pt,
        "media": format!("word/media/{}", media),
        "relationship": rid,
        "docPrId": id,
        "formulaCount": formulas,
        "vector": vector,
        "svgRelationship": svg_rid,
        "svgBytes": svg_bytes,
        "warnings": r.warnings,
        "unknownCommands": r.unknown_commands,
    }))
}

fn cmd_replace(a: &Args) -> Result<Value, String> {
    let docx_in = a.need("docx")?;
    let new_latex = a.need("latex")?;
    let in_place = a.has("in-place");
    let out = a.get("out");
    if !in_place && out.is_none() {
        return Err("需要 --out OUT.docx（或 --in-place 原地修改）".into());
    }
    let idx_opt = a.opt_usize("index")?;
    let match_opt = a.get("match");
    if idx_opt.is_none() && match_opt.is_none() {
        return Err("replace 需要 --index N 或 --match \"旧LaTeX\" 指定要替换的公式".into());
    }
    let input = Path::new(docx_in);
    let mut ctx = Ctx::load(input)?;
    let hits = scan_formulas(&ctx.doc_xml);
    if hits.is_empty() {
        return Err("文档里没有带 formula:v1 标记的公式".into());
    }
    let target_idx = if let Some(n) = idx_opt {
        if n >= hits.len() {
            return Err(format!("--index {} 超出范围（共 {} 个公式，0 起）", n, hits.len()));
        }
        n
    } else {
        let m = match_opt.unwrap();
        hits.iter()
            .position(|h| h.latex == m)
            .ok_or_else(|| format!("没找到 LaTeX 为 {} 的公式（可用 list 查看）", m))?
    };
    let h = &hits[target_idx];
    let old_size = h.size.clamp(5, 96) as f32;
    let size = if a.get("size").is_some() { a.size()? } else { old_size };
    let display = if a.has("inline") {
        false
    } else if a.has("display") {
        true
    } else {
        h.display
    };
    let vector = vector_enabled(a);
    let mut r = render_formula(new_latex, size, display)?;
    if a.has("no-baseline") {
        r.pos_half_pt = 0;
    }
    let svg = if vector {
        Some(render_formula_svg(new_latex, size, display, None)?.svg)
    } else {
        None
    };
    let (rid, media, svg_rid, svg_bytes) = match &svg {
        Some(s) => {
            let (prid, pmedia, srid, _smedia) = ctx.alloc_vector(&r.png, s);
            (prid, pmedia, Some(srid), Some(s.len()))
        }
        None => {
            let (prid, pmedia) = ctx.alloc_image(&r.png);
            (prid, pmedia, None, None)
        }
    };
    let id = ctx.next_docpr();
    let alt = encode_alt(new_latex, size as i64, display);
    let new_run = build_run_xml_ex(&rid, svg_rid.as_deref(), id, &r, &alt);
    let old_rid = h.rid.clone().unwrap_or_default();
    let old_svg_rid = svg_rid_in_run(&ctx.doc_xml, h.run_start, h.run_end).unwrap_or_default();
    let (rs, re) = (h.run_start, h.run_end);
    ctx.doc_xml.replace_range(rs..re, &new_run);
    ctx.release_rid_if_unused(&old_rid);
    if !old_svg_rid.is_empty() {
        ctx.release_rid_if_unused(&old_svg_rid);
    }
    let written = ctx.save(input, out.map(Path::new), in_place)?;
    let count = scan_formulas(&ctx.doc_xml).len();
    Ok(json!({
        "ok": true,
        "action": "replace",
        "docx": written.display().to_string(),
        "index": target_idx,
        "latex": new_latex,
        "fontSize": size as i64,
        "display": display,
        "widthPt": round2(r.width_pt),
        "heightPt": round2(r.height_pt),
        "belowBaselinePt": round2(r.below_pt),
        "positionHalfPt": r.pos_half_pt,
        "media": format!("word/media/{}", media),
        "relationship": rid,
        "docPrId": id,
        "releasedRelationship": old_rid,
        "formulaCount": count,
        "vector": vector,
        "svgRelationship": svg_rid,
        "svgBytes": svg_bytes,
        "warnings": r.warnings,
        "unknownCommands": r.unknown_commands,
    }))
}

// ---------------- 文档级批量操作（redraw / retex / tex2formula） ----------------

/// 输出文件约定：需要 --out OUT.docx 或 --in-place（--dry-run 时可不写盘）。
fn require_out_or_inplace(a: &Args) -> Result<(bool, Option<&str>), String> {
    let in_place = a.has("in-place");
    let out = a.get("out");
    if !in_place && out.is_none() && !a.has("dry-run") {
        return Err("需要 --out OUT.docx（或 --in-place 原地修改；--dry-run 仅预检不写盘）".into());
    }
    Ok((in_place, out))
}

/// 批量重绘：按 --size / --delta 调整字号（默认保持原字号，用当前引擎重排）；
/// 每个公式先渲染（预检），失败则保留原图并记入 skipped（回退）；成功才替换。
fn cmd_batch_redraw(a: &Args) -> Result<Value, String> {
    let docx_in = a.need("docx")?;
    let (in_place, out) = require_out_or_inplace(a)?;
    let dry_run = a.has("dry-run");
    let size_opt: Option<f32> = match a.get("size") {
        Some(_) => Some(a.size()?),
        None => None,
    };
    let delta: i64 = match a.get("delta") {
        Some(v) => v.parse::<i64>().map_err(|_| format!("--delta 需要整数，收到：{v}"))?,
        None => 0,
    };
    let input = Path::new(docx_in);
    let mut ctx = Ctx::load(input)?;
    let hits = scan_formulas(&ctx.doc_xml);
    let total = hits.len();
    if total == 0 {
        return Ok(json!({"ok": true, "action": "redraw", "total": 0, "redrawn": 0, "skipped": [], "skippedCount": 0, "dryRun": dry_run}));
    }
    let vector = vector_enabled(a);
    let mut plan: Vec<Option<(Rendered, Option<String>)>> = (0..total).map(|_| None).collect();
    let mut skipped: Vec<Value> = Vec::new();
    let mut warned: Vec<Value> = Vec::new();
    let mut new_sizes: Vec<i64> = Vec::with_capacity(total);
    for (i, h) in hits.iter().enumerate() {
        let ns = match size_opt {
            Some(v) => v.round() as i64,
            None => (h.size + delta).clamp(5, 96),
        };
        let ns = ns.clamp(5, 96);
        new_sizes.push(ns);
        // 外置编号版式：图片只画公式本体（	ag 由段落里的编号文本承担），alt 仍保留 	ag
        let render_latex = if hit_in_numbered_paragraph(&ctx.doc_xml, h) {
            let (base, _) = split_top_tag(&h.latex);
            base.trim_end().to_string()
        } else {
            h.latex.clone()
        };
        let numbered_para = hit_in_numbered_paragraph(&ctx.doc_xml, h);
        match render_formula(&render_latex, ns as f32, h.display) {
            Ok(mut r) => {
                if a.has("no-baseline") || numbered_para {
                    r.pos_half_pt = 0;
                }
                if !r.warnings.is_empty() || !r.unknown_commands.is_empty() {
                    warned.push(json!({"index": i, "latex": h.latex, "warnings": r.warnings.clone(), "unknownCommands": r.unknown_commands.clone()}));
                }
                let svg = if vector {
                    match render_formula_svg(&render_latex, ns as f32, h.display, None) {
                        Ok(s) => Some(s.svg),
                        Err(e) => {
                            skipped.push(json!({"index": i, "latex": h.latex, "error": e}));
                            continue;
                        }
                    }
                } else {
                    None
                };
                plan[i] = Some((r, svg));
            }
            Err(e) => skipped.push(json!({"index": i, "latex": h.latex, "error": e})),
        }
    }
    let mut redrawn = 0usize;
    if !dry_run {
        // 逆序替换，前面公式的字节偏移保持有效
        for i in (0..total).rev() {
            let Some((r, svg)) = plan[i].take() else { continue };
            let h = &hits[i];
            let ns = new_sizes[i];
            let (rid, pdf_media, svg_rid) = match &svg {
                Some(s) => {
                    let (prid, pmedia, srid, _) = ctx.alloc_vector(&r.png, s);
                    (prid, pmedia, Some(srid))
                }
                None => {
                    let (prid, pmedia) = ctx.alloc_image(&r.png);
                    (prid, pmedia, None)
                }
            };
            let _ = pdf_media;
            let id = ctx.next_docpr();
            let alt = encode_alt(&h.latex, ns, h.display);
            let new_run = build_run_xml_ex(&rid, svg_rid.as_deref(), id, &r, &alt);
            let old_rid = h.rid.clone().unwrap_or_default();
            let old_svg_rid = svg_rid_in_run(&ctx.doc_xml, h.run_start, h.run_end).unwrap_or_default();
            ctx.doc_xml.replace_range(h.run_start..h.run_end, &new_run);
            ctx.release_rid_if_unused(&old_rid);
            if !old_svg_rid.is_empty() {
                ctx.release_rid_if_unused(&old_svg_rid);
            }
            redrawn += 1;
        }
    } else {
        redrawn = plan.iter().filter(|p| p.is_some()).count();
    }
    let written = if dry_run {
        None
    } else {
        Some(ctx.save(input, out.map(Path::new), in_place)?.display().to_string())
    };
    Ok(json!({
        "ok": true,
        "action": "redraw",
        "docx": written,
        "dryRun": dry_run,
        "total": total,
        "redrawn": redrawn,
        "skippedCount": skipped.len(),
        "skipped": skipped,
        "size": size_opt.map(|v| v as i64),
        "delta": delta,
        "vector": vector,
        "warnings": warned,
        "warningsCount": warned.len(),
        "formulaCount": if dry_run { total } else { scan_formulas(&ctx.doc_xml).len() },
    }))
}

/// 批量改 LaTeX：对所有公式的 LaTeX 做字面替换 --find → --replace，重绘受影响公式；
/// 渲染失败保留原公式并列入 skipped；未命中的公式不动。
fn cmd_batch_retex(a: &Args) -> Result<Value, String> {
    let docx_in = a.need("docx")?;
    let (in_place, out) = require_out_or_inplace(a)?;
    let dry_run = a.has("dry-run");
    let find = a.need("find")?;
    let repl = a.get("replace").unwrap_or("");
    if find.is_empty() {
        return Err("--find 不能为空".into());
    }
    let input = Path::new(docx_in);
    let mut ctx = Ctx::load(input)?;
    let vector = vector_enabled(a);
    let hits = scan_formulas(&ctx.doc_xml);
    let total = hits.len();
    let mut plan: Vec<Option<(String, Rendered, Option<String>)>> = (0..total).map(|_| None).collect();
    let mut skipped: Vec<Value> = Vec::new();
    let mut warned: Vec<Value> = Vec::new();
    let mut matched = 0usize;
    for (i, h) in hits.iter().enumerate() {
        if !h.latex.contains(find) {
            continue;
        }
        matched += 1;
        let new_latex = h.latex.replace(find, repl);
        let render_latex = if hit_in_numbered_paragraph(&ctx.doc_xml, h) {
            let (base, _) = split_top_tag(&new_latex);
            base.trim_end().to_string()
        } else {
            new_latex.clone()
        };
        match render_formula(&render_latex, h.size.clamp(5, 96) as f32, h.display) {
            Ok(mut r) => {
                if hit_in_numbered_paragraph(&ctx.doc_xml, h) {
                    r.pos_half_pt = 0;
                }
                if !r.warnings.is_empty() || !r.unknown_commands.is_empty() {
                    warned.push(json!({"index": i, "latex": new_latex, "warnings": r.warnings.clone(), "unknownCommands": r.unknown_commands.clone()}));
                }
                let svg = if vector {
                    match render_formula_svg(&render_latex, h.size.clamp(5, 96) as f32, h.display, None) {
                        Ok(s) => Some(s.svg),
                        Err(e) => {
                            skipped.push(json!({"index": i, "latex": h.latex, "newLatex": new_latex, "error": e}));
                            continue;
                        }
                    }
                } else {
                    None
                };
                plan[i] = Some((new_latex, r, svg));
            }
            Err(e) => skipped.push(json!({"index": i, "latex": h.latex, "newLatex": new_latex, "error": e})),
        }
    }
    let mut replaced = 0usize;
    if !dry_run {
        for i in (0..total).rev() {
            let Some((new_latex, r, svg)) = plan[i].take() else { continue };
            let h = &hits[i];
            let (rid, _media, svg_rid) = match &svg {
                Some(s) => {
                    let (prid, pmedia, srid, _) = ctx.alloc_vector(&r.png, s);
                    (prid, pmedia, Some(srid))
                }
                None => {
                    let (prid, pmedia) = ctx.alloc_image(&r.png);
                    (prid, pmedia, None)
                }
            };
            let id = ctx.next_docpr();
            let alt = encode_alt(&new_latex, h.size.clamp(5, 96), h.display);
            let new_run = build_run_xml_ex(&rid, svg_rid.as_deref(), id, &r, &alt);
            let old_rid = h.rid.clone().unwrap_or_default();
            let old_svg_rid = svg_rid_in_run(&ctx.doc_xml, h.run_start, h.run_end).unwrap_or_default();
            ctx.doc_xml.replace_range(h.run_start..h.run_end, &new_run);
            ctx.release_rid_if_unused(&old_rid);
            if !old_svg_rid.is_empty() {
                ctx.release_rid_if_unused(&old_svg_rid);
            }
            replaced += 1;
        }
    } else {
        replaced = plan.iter().filter(|p| p.is_some()).count();
    }
    let written = if dry_run {
        None
    } else {
        Some(ctx.save(input, out.map(Path::new), in_place)?.display().to_string())
    };
    Ok(json!({
        "ok": true,
        "action": "retex",
        "docx": written,
        "dryRun": dry_run,
        "total": total,
        "matched": matched,
        "replaced": replaced,
        "skippedCount": skipped.len(),
        "skipped": skipped,
        "find": find,
        "replace": repl,
        "vector": vector,
        "warnings": warned,
        "warningsCount": warned.len(),
        "formulaCount": if dry_run { total } else { scan_formulas(&ctx.doc_xml).len() },
    }))
}

/// 正文文本里的 LaTeX 定界符片段：(起始字节, 结束字节, 内部 LaTeX, 是否行间)
fn find_tex_segments(text: &str) -> Vec<(usize, usize, String, bool)> {
    let b = text.as_bytes();
    let mut out: Vec<(usize, usize, String, bool)> = Vec::new();
    let mut i = 0usize;
    while i < b.len() {
        if b[i] == b'\\' && i + 1 < b.len() {
            let (close, display): (&str, bool) = match b[i + 1] {
                b'(' => ("\\)", false),
                b'[' => ("\\]", true),
                _ => ("", false),
            };
            if !close.is_empty() {
                if let Some(rel) = text[i + 2..].find(close) {
                    let end = i + 2 + rel;
                    if end > i + 2 {
                        out.push((i, end + 2, text[i + 2..end].to_string(), display));
                        i = end + 2;
                        continue;
                    }
                }
            }
            i += 2;
            continue;
        }
        if b[i] == b'$' {
            let is_dd = i + 1 < b.len() && b[i + 1] == b'$';
            let need = if is_dd { "$$" } else { "$" };
            let from = i + need.len();
            if let Some(rel) = text[from..].find(need) {
                let end = from + rel;
                if end > from {
                    out.push((i, end + need.len(), text[from..end].to_string(), is_dd));
                    i = end + need.len();
                    continue;
                }
            }
        }
        i += 1;
    }
    out
}

struct TextRunInfo {
    run_start: usize,
    run_end: usize,
    rpr: String,
    text: String,
}

/// 找出「只含一个 w:t、且不含 drawing」的普通文本 run（用于 tex2formula 改写）
fn scan_text_runs(xml: &str) -> Vec<TextRunInfo> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while let Some(p) = find_from(xml, i, "<w:r") {
        let after = xml.as_bytes().get(p + 4).copied();
        if !matches!(after, Some(b'>') | Some(b' ') | Some(b'\t') | Some(b'\r') | Some(b'\n')) {
            i = p + 4;
            continue;
        }
        let Some(open_end) = tag_end(xml.as_bytes(), p + 1) else { break };
        let open_end = open_end + 1;
        let Some(rel_end) = xml[open_end..].find("</w:r>") else { break };
        let run_end = open_end + rel_end + "</w:r>".len();
        let block = &xml[p..run_end];
        i = run_end;
        if block.contains("<w:drawing") {
            continue;
        }
        // 只处理恰好一个 <w:t ...>...</w:t> 的 run
        let mut t_found: Option<(usize, usize, usize)> = None;
        let mut k = 0usize;
        let mut count = 0usize;
        while let Some(tp) = find_from(block, k, "<w:t") {
            let na = block.as_bytes().get(tp + 4).copied();
            if !matches!(na, Some(b'>') | Some(b' ')) {
                k = tp + 4;
                continue;
            }
            count += 1;
            if count == 1 {
                if let Some(te) = tag_end(block.as_bytes(), tp + 1) {
                    let content_start = te + 1;
                    if let Some(ce) = block[content_start..].find("</w:t>") {
                        t_found = Some((tp, content_start, content_start + ce));
                    }
                }
            }
            k = tp + 4;
        }
        if count != 1 {
            continue;
        }
        let Some((t_tag_start, c_start, c_end)) = t_found else { continue };
        let text = xml_unescape(&block[c_start..c_end]);
        let rpr = block[open_end - p..t_tag_start].to_string();
        out.push(TextRunInfo {
            run_start: p,
            run_end,
            rpr,
            text,
        });
    }
    out
}

fn xml_escape_text(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}

/// 扫描正文文本 run 里的 $…$ / $$…$$ / \(…\) / \[…\]，渲染成公式图片替换文本；
/// 预检失败的片段保留原文（回退）并列入 skipped。
fn cmd_tex2formula(a: &Args) -> Result<Value, String> {
    let docx_in = a.need("docx")?;
    let (in_place, out) = require_out_or_inplace(a)?;
    let dry_run = a.has("dry-run");
    let size = if a.get("size").is_some() { a.size()? } else { 12.0 };
    let input = Path::new(docx_in);
    let mut ctx = Ctx::load(input)?;

    struct Edit {
        run_start: usize,
        run_end: usize,
        segments: Vec<(usize, usize, String, bool)>,
        text: String,
        rpr: String,
    }
    let mut edits: Vec<Edit> = Vec::new();
    for run in scan_text_runs(&ctx.doc_xml) {
        if !run.text.contains('$') && !run.text.contains("\\(") && !run.text.contains("\\[") {
            continue;
        }
        let segs = find_tex_segments(&run.text);
        if segs.is_empty() {
            continue;
        }
        edits.push(Edit {
            run_start: run.run_start,
            run_end: run.run_end,
            segments: segs,
            text: run.text,
            rpr: run.rpr,
        });
    }
    let mut converted = 0usize;
    let mut segments_total = 0usize;
    let mut skipped: Vec<Value> = Vec::new();
    let mut warned: Vec<Value> = Vec::new();
    let vector = vector_enabled(a);
    let mut replacements: Vec<(usize, usize, String)> = Vec::new();
    for ed in &edits {
        let mut xml = String::new();
        let mut pos = 0usize; // 当前在 text 的字节位置
        let mut emitted_formula = false;
        for (s, e, raw_latex, display) in &ed.segments {
            segments_total += 1;
            let latex = raw_latex.trim().to_string();
            // 预检：渲染失败的片段按原样文本保留（回退）
            match render_formula(&latex, size, *display) {
                Err(err) => {
                    skipped.push(json!({"latex": raw_latex, "error": err}));
                    continue;
                }
                Ok(mut r) => {
                    if *s < pos {
                        continue;
                    }
                    // 片段前的普通文本
                    if *s > pos {
                        let piece = &ed.text[pos..*s];
                        if !piece.is_empty() {
                            xml.push_str(&format!(
                                "<w:r>{}<w:t xml:space=\"preserve\">{}</w:t></w:r>",
                                ed.rpr,
                                xml_escape_text(piece)
                            ));
                        }
                    }
                    let svg = if vector {
                        match render_formula_svg(&latex, size, *display, None) {
                            Ok(s) => Some(s.svg),
                            Err(err) => {
                                skipped.push(json!({"latex": raw_latex, "error": err}));
                                continue;
                            }
                        }
                    } else {
                        None
                    };
                    let (rid, _media, svg_rid) = match &svg {
                        Some(s) => {
                            let (prid, pmedia, srid, _) = ctx.alloc_vector(&r.png, s);
                            (prid, pmedia, Some(srid))
                        }
                        None => {
                            let (prid, pmedia) = ctx.alloc_image(&r.png);
                            (prid, pmedia, None)
                        }
                    };
                    let id = ctx.next_docpr();
                    let alt = encode_alt(&latex, size as i64, *display);
                    if a.has("no-baseline") {
                        r.pos_half_pt = 0;
                    }
                    if !r.warnings.is_empty() || !r.unknown_commands.is_empty() {
                        warned.push(json!({"latex": latex, "warnings": r.warnings.clone(), "unknownCommands": r.unknown_commands.clone()}));
                    }
                    xml.push_str(&build_run_xml_ex(&rid, svg_rid.as_deref(), id, &r, &alt));
                    pos = *e;
                    emitted_formula = true;
                    converted += 1;
                }
            }
        }
        if !emitted_formula {
            continue;
        }
        if pos < ed.text.len() {
            let tail = &ed.text[pos..];
            if !tail.is_empty() {
                xml.push_str(&format!(
                    "<w:r>{}<w:t xml:space=\"preserve\">{}</w:t></w:r>",
                    ed.rpr,
                    xml_escape_text(tail)
                ));
            }
        }
        replacements.push((ed.run_start, ed.run_end, xml));
    }
    if !dry_run {
        // 逆序替换（run 范围来自原始 doc_xml，前面偏移保持不变）
        for (s, e, xml) in replacements.into_iter().rev() {
            ctx.doc_xml.replace_range(s..e, &xml);
        }
    }
    let written = if dry_run {
        None
    } else {
        Some(ctx.save(input, out.map(Path::new), in_place)?.display().to_string())
    };
    Ok(json!({
        "ok": true,
        "action": "tex2formula",
        "docx": written,
        "dryRun": dry_run,
        "total": segments_total,
        "converted": converted,
        "skippedCount": skipped.len(),
        "skipped": skipped,
        "size": size as i64,
        "vector": vector,
        "warnings": warned,
        "warningsCount": warned.len(),
        "formulaCount": scan_formulas(&ctx.doc_xml).len(),
    }))
}

// ---------------- 公式编号与交叉引用（number / refs） ----------------

/// 拆出顶层 \tag{...} / \tag*{...}：返回 (去掉 tag 的 LaTeX, Some(编号文本))
fn split_top_tag(latex: &str) -> (String, Option<String>) {
    let (base, t) = split_top_tag_ex(latex);
    (base, t.map(|(s, _)| s))
}

/// 同 split_top_tag，并返回 \tag*（星号版：编号不带圆括号）
fn split_top_tag_ex(latex: &str) -> (String, Option<(String, bool)>) {
    let b = latex.as_bytes();
    let mut depth = 0i32;
    let mut env = 0i32;
    let mut i = 0usize;
    let mut cuts: Vec<(usize, usize)> = Vec::new();
    let mut tag_text: Option<(String, bool)> = None;
    let mut tag_star = false;
    while i < b.len() {
        if b[i] == b'\\' && i + 1 < b.len() {
            let mut j = i + 1;
            if b[j].is_ascii_alphabetic() {
                while j < b.len() && b[j].is_ascii_alphabetic() {
                    j += 1;
                }
                let name = &latex[i + 1..j];
                match name {
                    "begin" => {
                        if depth == 0 {
                            env += 1;
                        }
                    }
                    "end" => {
                        if depth == 0 && env > 0 {
                            env -= 1;
                        }
                    }
                    "tag" if depth == 0 && env == 0 => {
                        let mut k = j;
                        let mut star = false;
                        if k < b.len() && b[k] == b'*' {
                            star = true;
                            k += 1;
                        }
                        while k < b.len() && (b[k] == b' ' || b[k] == b'\t') {
                            k += 1;
                        }
                        if k < b.len() && b[k] == b'{' {
                            let start = k;
                            let mut d = 0i32;
                            while k < b.len() {
                                if b[k] == b'{' {
                                    d += 1;
                                } else if b[k] == b'}' {
                                    d -= 1;
                                    if d == 0 {
                                        k += 1;
                                        break;
                                    }
                                }
                                k += 1;
                            }
                            if k > start + 1 && k <= b.len() && b[k - 1] == b'}' {
                                let txt = latex[start + 1..k - 1].trim().to_string();
                                if !txt.is_empty() {
                                    tag_text = Some((txt, star));
                                    tag_star = star;
                                }
                                cuts.push((i, k));
                            }
                        }
                        i = k;
                        continue;
                    }
                    _ => {}
                }
                i = j;
                continue;
            } else {
                i += 2;
                continue;
            }
        }
        if b[i] == b'{' {
            depth += 1;
        } else if b[i] == b'}' {
            depth -= 1;
        }
        i += 1;
    }
    if cuts.is_empty() {
        return (latex.to_string(), None);
    }
    let mut out = String::new();
    let mut pos = 0usize;
    for (s, e) in cuts {
        out.push_str(&latex[pos..s]);
        pos = e;
    }
    out.push_str(&latex[pos..]);
    let _ = tag_star;
    (out.trim_end().to_string(), tag_text)
}

/// 找出 LaTeX 里所有 \label{name}
fn find_labels(latex: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut from = 0usize;
    while let Some(rel) = latex[from..].find("\\label{") {
        let s = from + rel + "\\label{".len();
        let Some(e) = latex[s..].find('}') else { break };
        let name = latex[s..s + e].trim().to_string();
        if !name.is_empty() {
            out.push(name);
        }
        from = s + e + 1;
    }
    out
}

/// 纯数字（手动）编号：3、1-1、1.2、1–1 等（含至少一位 ASCII 数字，其余只能是数字或分隔符）。
/// 与任务窗格 core/equation-number.js 的 isNumericTag 保持同一口径：其余一律视为「名字」。
fn is_numeric_tag(tag: &str) -> bool {
    let t = tag.trim();
    if t.is_empty() {
        return false;
    }
    let mut has_digit = false;
    for ch in t.chars() {
        if ch.is_ascii_digit() {
            has_digit = true;
        } else if !matches!(ch, '.' | '-' | '_' | '–' | '—') {
            return false;
        }
    }
    has_digit
}

/// 编号文本规范化成引用里显示的形式：去掉外层圆括号
fn norm_ref_num(tag: &str) -> String {
    let t = tag.trim();
    for (open, close) in [('(', ')'), ('（', '）')] {
        if t.starts_with(open) && t.ends_with(close) && t.len() >= open.len_utf8() + close.len_utf8() {
            return t[open.len_utf8()..t.len() - close.len_utf8()].to_string();
        }
    }
    t.to_string()
}

/// 扫描 1/2 级标题段落（pStyle 含 heading1/标题1 等）：(段落起始位置, 级别, 标题里的第一个整数)
fn scan_headings(xml: &str) -> Vec<(usize, u8, Option<i64>)> {
    let mut out = Vec::new();
    for (ps, pe) in scan_paragraphs(xml) {
        let block = &xml[ps..pe];
        let style = find_from(block, 0, "<w:pStyle").and_then(|p| {
            let te = tag_end(block.as_bytes(), p + 1)?;
            attr_of_tag(&block[p..=te], "w:val")
        });
        let Some(st) = style else { continue };
        let low = st.to_ascii_lowercase();
        let level: u8 = if low.contains("heading1") || low.contains("标题 1") || low.contains("标题1") || low == "1" {
            1
        } else if low.contains("heading2") || low.contains("标题 2") || low.contains("标题2") || low == "2" {
            2
        } else {
            continue;
        };
        let mut text = String::new();
        let mut i = 0usize;
        while let Some(p) = find_from(block, i, "<w:t") {
            let na = block.as_bytes().get(p + 4).copied();
            if !matches!(na, Some(b'>') | Some(b' ')) {
                i = p + 4;
                continue;
            }
            let Some(te) = tag_end(block.as_bytes(), p + 1) else { break };
            let cs = te + 1;
            let Some(rel) = block[cs..].find("</w:t>") else { break };
            let ce = cs + rel;
            text.push_str(&xml_unescape(&block[cs..ce]));
            i = ce + 6;
        }
        let digits: String = text
            .chars()
            .skip_while(|c| !c.is_ascii_digit())
            .take_while(|c| c.is_ascii_digit())
            .collect();
        out.push((ps, level, digits.parse::<i64>().ok()));
    }
    out
}

/// 刷新正文 <w:t> 里的引用占位：{eqref:name} → (编号)，{ref:name} → 编号；未解析的保留原样并记录
fn update_ref_tokens(xml: &str, map: &BTreeMap<String, String>, zh_paren: bool) -> (String, usize, Vec<String>) {
    let mut edits: Vec<(usize, usize, String)> = Vec::new();
    let mut replaced = 0usize;
    let mut unresolved: Vec<String> = Vec::new();
    let mut i = 0usize;
    while let Some(p) = find_from(xml, i, "<w:t") {
        let na = xml.as_bytes().get(p + 4).copied();
        if !matches!(na, Some(b'>') | Some(b' ')) {
            i = p + 4;
            continue;
        }
        let Some(te) = tag_end(xml.as_bytes(), p + 1) else { break };
        let cs = te + 1;
        let Some(rel) = xml[cs..].find("</w:t>") else { break };
        let ce = cs + rel;
        i = ce + 6;
        let raw = &xml[cs..ce];
        if !raw.contains("{eqref:") && !raw.contains("{ref:") {
            continue;
        }
        let text = xml_unescape(raw);
        let b = text.as_bytes();
        let mut k = 0usize;
        let mut out = String::new();
        let mut changed = false;
        while k < b.len() {
            if b[k] == b'{' {
                let mut handled = false;
                for (tok, wrap) in [("{eqref:", true), ("{ref:", false)] {
                    if text[k..].starts_with(tok) {
                        let body = &text[k + tok.len()..];
                        if let Some(end) = body.find('}') {
                            let name = body[..end].trim().to_string();
                            let total = tok.len() + end + 1;
                            if let Some(v) = map.get(&name) {
                                if wrap {
                                    out.push(if zh_paren { '（' } else { '(' });
                                    out.push_str(v);
                                    out.push(if zh_paren { '）' } else { ')' });
                                } else {
                                    out.push_str(v);
                                }
                                replaced += 1;
                                changed = true;
                            } else {
                                unresolved.push(name);
                                out.push_str(&text[k..k + total]);
                            }
                            k += total;
                            handled = true;
                            break;
                        }
                    }
                }
                if handled {
                    continue;
                }
            }
            let ch = text[k..].chars().next().unwrap_or(' ');
            out.push(ch);
            k += ch.len_utf8();
        }
        if changed {
            edits.push((cs, ce, xml_escape_text(&out)));
        }
    }
    let mut outxml = xml.to_string();
    for (s, e, rep) in edits.into_iter().rev() {
        outxml.replace_range(s..e, &rep);
    }
    (outxml, replaced, unresolved)
}

/// 给行间公式编号：把 \tag{编号} 写进公式（渲染在右侧，带圆括号），--force 时重排已有编号；
/// --style chapter/section 按文档里 1/2 级标题（pStyle heading1/标题1 等）的数字自动分章分节；
/// --update-refs 同时刷新正文 {ref:name}/{eqref:name} 引用。

// ---------------- 行间公式外置编号（段落制表位：公式居中 / 编号右对齐） ----------------

/// 文档文本区制表位（twips）：(文本区宽, 居中位置, 右缘位置)。读文档级 sectPr 的 pgSz/pgMar；
/// 缺失时按 A4 + 1800 左右边距估算。Word/WPS 的 <w:tab w:pos> 以左边距为 0 起算。
fn doc_text_tabs(xml: &str) -> (i64, i64, i64) {
    let mut pw = 11906i64;
    let mut left = 1800i64;
    let mut right = 1800i64;
    let mut gutter = 0i64;
    if let Some(sp) = xml.rfind("<w:sectPr") {
        if let Some(se) = find_from(xml, sp, "</w:sectPr>") {
            let sec = &xml[sp..se];
            if let Some(ps) = find_from(sec, 0, "<w:pgSz") {
                if let Some(te) = tag_end(sec.as_bytes(), ps + 1) {
                    if let Some(v) = attr_of_tag(&sec[ps..=te], "w:w")
                        .and_then(|v| v.trim().parse::<i64>().ok())
                    {
                        pw = v;
                    }
                }
            }
            if let Some(pm) = find_from(sec, 0, "<w:pgMar") {
                if let Some(te) = tag_end(sec.as_bytes(), pm + 1) {
                    let t = &sec[pm..=te];
                    if let Some(v) = attr_of_tag(t, "w:left").and_then(|v| v.trim().parse::<i64>().ok()) {
                        left = v;
                    }
                    if let Some(v) = attr_of_tag(t, "w:right").and_then(|v| v.trim().parse::<i64>().ok()) {
                        right = v;
                    }
                    if let Some(v) = attr_of_tag(t, "w:gutter").and_then(|v| v.trim().parse::<i64>().ok()) {
                        gutter = v;
                    }
                }
            }
        }
    }
    let width = (pw - left - right - gutter).max(2000);
    (width, width / 2, width)
}

/// 段落分类：能否整段重排为「公式居中 + 编号右对齐」
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ParaKind {
    /// 只含该公式（可带空白 run / 书签）
    PlainExclusive,
    /// 已是「tab + 公式 + tab + 编号文本」的整行版式（可重复编号重排）
    NumberedLayout,
    /// 段落里还有正文或其他内容：不做整行重排（回退图内编号）
    Mixed,
}

/// 取 run 里 <w:t> 文本（拼接，反转义）
fn run_plain_text(run_xml: &str) -> String {
    let mut out = String::new();
    let bytes = run_xml.as_bytes();
    let mut i = 0usize;
    while let Some(p) = find_from(run_xml, i, "<w:t") {
        let na = bytes.get(p + 4).copied();
        if !matches!(na, Some(b'>') | Some(b' ')) {
            i = p + 4;
            continue;
        }
        let Some(te) = tag_end(bytes, p + 1) else { break };
        if run_xml[p..=te].ends_with("/>") {
            i = te + 1;
            continue;
        }
        let cs = te + 1;
        let Some(ct) = find_from(run_xml, cs, "</w:t>") else { break };
        out.push_str(&xml_unescape(&run_xml[cs..ct]));
        i = ct + "</w:t>".len();
    }
    out
}

/// 像编号的文本：短、无空白、含数字（(1) / (1.2) / 1-1 / A.1 等）
fn number_text_like(s: &str) -> bool {
    let t = s.trim();
    if t.is_empty() || t.len() > 24 {
        return false;
    }
    !t.chars().any(|c| c.is_whitespace()) && t.chars().any(|c| c.is_ascii_digit())
}

/// 判断段落相对该公式的版式（只看顶层；表格单元格内段落同样适用）
fn para_formula_kind(xml: &str, ps: usize, pe: usize, h: &FormulaHit) -> ParaKind {
    if h.run_start < ps || h.run_end > pe || pe <= ps {
        return ParaKind::Mixed;
    }
    let block = &xml[ps..pe];
    let bytes = block.as_bytes();
    let Some(open_end) = tag_end(bytes, 1) else { return ParaKind::Mixed };
    let mut i = open_end + 1;
    if block[i..].starts_with("<w:pPr") {
        let Some(te) = tag_end(bytes, i + 1) else { return ParaKind::Mixed };
        if block[i..=te].ends_with("/>") {
            i = te + 1;
        } else {
            match find_from(block, te + 1, "</w:pPr>") {
                Some(e) => i = e + "</w:pPr>".len(),
                None => return ParaKind::Mixed,
            }
        }
    }
    // 序列：0=tab run，1=公式 run，2=文本 run，3=其它内容
    let mut seq: Vec<u8> = Vec::new();
    let mut tail_text = String::new();
    let mut guard = 0usize;
    while i < block.len() && guard < 4000 {
        guard += 1;
        let Some(lt) = find_from(block, i, "<") else { break };
        let Some(te) = tag_end(bytes, lt + 1) else { break };
        let tag = &block[lt..=te];
        let name = tag_name(tag).to_string();
        let closing = tag.starts_with("</");
        let self_close = tag.ends_with("/>");
        if closing {
            if name == "w:p" {
                break;
            }
            i = te + 1;
            continue;
        }
        if self_close {
            // 书签 / proofErr / commentRange* 等不占内容
            i = te + 1;
            continue;
        }
        if name == "w:p" {
            break;
        }
        if name != "w:r" {
            let close = format!("</{}>", name);
            match find_from(block, te + 1, &close) {
                Some(e) => i = e + close.len(),
                None => return ParaKind::Mixed,
            }
            seq.push(3);
            continue;
        }
        let Some(rel) = find_from(block, te + 1, "</w:r>") else { return ParaKind::Mixed };
        let run_end_rel = rel + "</w:r>".len();
        let run_block = &block[lt..run_end_rel];
        let run_abs_s = ps + lt;
        let run_abs_e = ps + run_end_rel;
        i = run_end_rel;
        if run_abs_s == h.run_start && run_abs_e == h.run_end {
            seq.push(1);
            continue;
        }
        if run_block.contains("<w:drawing") || run_block.contains("<w:object") || run_block.contains("<w:pict") {
            seq.push(3);
            continue;
        }
        let txt = run_plain_text(run_block);
        if run_block.contains("<w:br") {
            seq.push(3);
            continue;
        }
        if txt.trim().is_empty() {
            if run_block.contains("<w:tab/>") || run_block.contains("<w:tab ") {
                seq.push(0);
            }
            continue;
        }
        tail_text = txt.trim().to_string();
        seq.push(2);
    }
    if seq.iter().any(|&x| x == 3) {
        return ParaKind::Mixed;
    }
    if seq.iter().filter(|&&x| x == 1).count() != 1 {
        return ParaKind::Mixed;
    }
    if seq.iter().all(|&x| x == 1 || x == 0) {
        return ParaKind::PlainExclusive;
    }
    let compact: Vec<u8> = seq.iter().copied().filter(|&x| x != 0).collect();
    if compact == vec![1, 2] && seq.contains(&0) && number_text_like(&tail_text) {
        return ParaKind::NumberedLayout;
    }
    ParaKind::Mixed
}

/// 该公式所在段落是否已是我们生成的外置编号版式（批量重绘时图里不能再画 \tag，否则编号重复）
fn hit_in_numbered_paragraph(xml: &str, h: &FormulaHit) -> bool {
    enclosing_paragraph(xml, h.draw_start)
        .map(|(ps, pe)| para_formula_kind(xml, ps, pe, h) == ParaKind::NumberedLayout)
        .unwrap_or(false)
}

/// pPr 子元素顺序（CT_PPrBase 规定顺序；用于插入 tabs/ind/jc 后仍合法）
fn ppr_rank(name: &str) -> u16 {
    match name {
        "w:pStyle" => 10,
        "w:keepNext" => 20,
        "w:keepLines" => 30,
        "w:pageBreakBefore" => 40,
        "w:framePr" => 50,
        "w:widowControl" => 60,
        "w:numPr" => 70,
        "w:suppressLineNumbers" => 80,
        "w:pBdr" => 90,
        "w:shd" => 100,
        "w:tabs" => 110,
        "w:suppressAutoHyphens" => 120,
        "w:kinsoku" => 130,
        "w:wordWrap" => 140,
        "w:overflowPunct" => 150,
        "w:topLinePunct" => 160,
        "w:autoSpaceDE" => 170,
        "w:autoSpaceDN" => 180,
        "w:bidi" => 190,
        "w:adjustRightInd" => 200,
        "w:snapToGrid" => 210,
        "w:spacing" => 220,
        "w:ind" => 230,
        "w:contextualSpacing" => 240,
        "w:mirrorIndents" => 250,
        "w:suppressOverlap" => 260,
        "w:jc" => 270,
        "w:textDirection" => 280,
        "w:textAlignment" => 290,
        "w:textboxTightWrap" => 300,
        "w:outlineLvl" => 310,
        "w:divId" => 320,
        "w:cnfStyle" => 330,
        "w:rPr" => 340,
        "w:sectPr" => 350,
        "w:pPrChange" => 360,
        _ => 335,
    }
}

/// 原 pPr 内容 → 新 pPr：保留 pStyle 等，替换 tabs/ind/jc
/// 制表位：居中 tab 在文本区一半（公式居中）、右对齐 tab 在文本区右缘（编号贴右边距）；
/// 清零首行缩进/左右缩进并左对齐，保证 tab 位置按文本区计算。
fn wrap_numbered_ppr(inner: &str, center: i64, right: i64) -> String {
    let mut items: Vec<(u16, String)> = Vec::new();
    let bytes = inner.as_bytes();
    let mut i = 0usize;
    while let Some(lt) = find_from(inner, i, "<") {
        let Some(te) = tag_end(bytes, lt + 1) else { break };
        let tag = &inner[lt..=te];
        if tag.starts_with("</") {
            i = te + 1;
            continue;
        }
        let self_close = tag.ends_with("/>");
        let name = tag_name(tag).to_string();
        let end = if self_close {
            te + 1
        } else {
            let close = format!("</{}>", name);
            match find_from(inner, te + 1, &close) {
                Some(p) => p + close.len(),
                None => return inner.to_string(),
            }
        };
        let elem = inner[lt..end].to_string();
        i = end;
        if matches!(name.as_str(), "w:tabs" | "w:ind" | "w:jc") {
            continue;
        }
        items.push((ppr_rank(&name), elem));
    }
    items.push((
        110,
        format!(
            "<w:tabs><w:tab w:val=\"center\" w:pos=\"{}\"/><w:tab w:val=\"right\" w:pos=\"{}\"/></w:tabs>",
            center, right
        ),
    ));
    items.push((
        230,
        "<w:ind w:left=\"0\" w:leftChars=\"0\" w:firstLine=\"0\" w:firstLineChars=\"0\"/>".to_string(),
    ));
    items.push((270, "<w:jc w:val=\"left\"/>".to_string()));
    items.sort_by_key(|(r, _)| *r);
    items.into_iter().map(|(_, e)| e).collect::<Vec<_>>().join("")
}

/// 把整段重排为：<tab> 公式图 <tab> 编号文本；pPr 设居中/右对齐制表位
fn build_numbered_paragraph(
    orig: &str,
    formula_run: &str,
    number_text: &str,
    size: i64,
    num_pos_half: i64,
    center: i64,
    right: i64,
) -> String {
    let bytes = orig.as_bytes();
    let open_end = tag_end(bytes, 1).unwrap_or(0);
    let open_tag = &orig[..=open_end];
    let mut i = open_end + 1;
    let mut ppr_inner = String::new();
    if orig[i..].starts_with("<w:pPr") {
        if let Some(te) = tag_end(bytes, i + 1) {
            if orig[i..=te].ends_with("/>") {
                i = te + 1;
            } else {
                let cs = te + 1;
                if let Some(e) = find_from(orig, cs, "</w:pPr>") {
                    ppr_inner = orig[cs..e].to_string();
                    i = e + "</w:pPr>".len();
                }
            }
        }
    }
    let _ = i;
    let ppr = wrap_numbered_ppr(&ppr_inner, center, right);
    let sz = size.clamp(5, 96);
    let mut rpr = String::new();
    if num_pos_half != 0 {
        rpr.push_str(&format!("<w:position w:val=\"{}\"/>", num_pos_half));
    }
    rpr.push_str(&format!("<w:sz w:val=\"{}\"/><w:szCs w:val=\"{}\"/>", sz * 2, sz * 2));
    format!(
        "{open}<w:pPr>{ppr}</w:pPr><w:r><w:tab/></w:r>{formula}<w:r><w:tab/></w:r>\
<w:r><w:rPr>{rpr}</w:rPr><w:t xml:space=\"preserve\">{num}</w:t></w:r></w:p>",
        open = open_tag,
        ppr = ppr,
        formula = formula_run,
        rpr = rpr,
        num = xml_escape_text(number_text)
    )
}

/// 编号文本相对基线的垂直微调（半磅）：让编号的视觉中心大致对准公式几何中心
fn number_position_half_pt(r: &Rendered, size: f32) -> i64 {
    // 外置编号段里公式图不做基线位移（图底边在基线上），公式几何中心在基线上方 图高/2；
    // 编号文本视觉中心约在基线上方 0.30em（含中文括号也近似）；上移差即编号 w:position（半磅，正=上移）。
    let shift = r.height_pt / 2.0 - 0.30 * size;
    let half = (shift * 2.0).round() as i64;
    if half.abs() <= 1 {
        0
    } else {
        half.clamp(-30, 200)
    }
}

struct NumPlan {
    alt_latex: String,
    r: Rendered,
    para: Option<(usize, usize)>,
    number_text: String,
    num_pos_half: i64,
}

fn cmd_number(a: &Args) -> Result<Value, String> {
    let docx_in = a.need("docx")?;
    let (in_place, out) = require_out_or_inplace(a)?;
    let dry_run = a.has("dry-run");
    let style = a.get("style").unwrap_or("continuous").to_string();
    if !matches!(style.as_str(), "continuous" | "chapter" | "section") {
        return Err(format!("--style 只支持 continuous / chapter / section，收到：{style}"));
    }
    let sep = a.get("sep").unwrap_or(".").to_string();
    let start: i64 = match a.get("start") {
        Some(v) => v.parse().map_err(|_| format!("--start 需要整数，收到：{v}"))?,
        None => 1,
    };
    let force = a.has("force");
    let update_refs = a.has("update-refs");
    let inline_tag = a.has("inline-tag");
    let paren = a.get("paren").unwrap_or("en").to_string();
    if !matches!(paren.as_str(), "en" | "zh") {
        return Err(format!("--paren 只支持 en / zh，收到：{paren}"));
    }
    let zh_paren = paren == "zh";
    let input = Path::new(docx_in);
    let mut ctx = Ctx::load(input)?;
    let hits = scan_formulas(&ctx.doc_xml);
    let headings = scan_headings(&ctx.doc_xml);
    let (_text_w, center, right) = doc_text_tabs(&ctx.doc_xml);
    let mut plan: Vec<Option<NumPlan>> = (0..hits.len()).map(|_| None).collect();
    let mut refmap: BTreeMap<String, String> = BTreeMap::new();
    let mut numbers: Vec<Value> = Vec::new();
    let mut skipped: Vec<Value> = Vec::new();
    let mut numbered = 0usize;
    let mut kept = 0usize;
    let mut aligned = 0usize;
    let mut inline_tagged = 0usize;
    let mut inline_fallback = 0usize;
    let mut seq: i64 = start - 1;
    let mut group_k: i64 = 0;
    let mut cur_chap: Option<i64> = None;
    let mut cur_sec: Option<i64> = None;
    for (i, h) in hits.iter().enumerate() {
        if !h.display {
            continue;
        }
        let para_span = enclosing_paragraph(&ctx.doc_xml, h.draw_start);
        let para_start = para_span.map(|(s, _)| s).unwrap_or(0);
        for (ps, level, num) in &headings {
            if *ps < para_start {
                if *level == 1 {
                    cur_chap = Some(num.unwrap_or(0));
                    cur_sec = None;
                    group_k = 0;
                } else if *level == 2 {
                    cur_sec = Some(num.unwrap_or(0));
                    group_k = 0;
                }
            }
        }
        seq += 1;
        group_k += 1;
        let auto_num = match style.as_str() {
            "chapter" => match cur_chap {
                Some(c) if c > 0 => format!("{c}{sep}{group_k}"),
                _ => format!("{group_k}"),
            },
            "section" => match (cur_chap, cur_sec) {
                (Some(c), Some(s)) if c > 0 && s > 0 => format!("{c}{sep}{s}{sep}{group_k}"),
                (Some(c), _) if c > 0 => format!("{c}{sep}{group_k}"),
                _ => format!("{group_k}"),
            },
            _ => format!("{seq}"),
        };
        let (base, old_tag) = split_top_tag_ex(&h.latex);
        // 命名编号（1.7.0）：非星号且非纯数字的 \tag{名字} 是标识，显示按顺序自动取号（源码/alt 保留名字）；
        // \tag{数字} 仍为手动固定编号（占用顺序位）；\tag* 是字面标记（不参与计数、字面保留）。
        let named_tag: Option<String> = match &old_tag {
            Some((t, false)) if !is_numeric_tag(t) => Some(t.clone()),
            _ => None,
        };
        let is_named = named_tag.is_some();
        let (num_ref, need_render, tag_text, tag_star) = match &old_tag {
            Some((t, true)) if !force => (norm_ref_num(t), false, t.clone(), true),
            Some((t, false)) if is_named => (auto_num.clone(), true, auto_num.clone(), false),
            Some((t, false)) if !force => (norm_ref_num(t), false, t.clone(), false),
            _ => (auto_num.clone(), true, auto_num.clone(), false),
        };
        for lbl in find_labels(&base) {
            refmap.insert(lbl, num_ref.clone());
        }
        if let Some(name) = &named_tag {
            refmap.insert(name.clone(), num_ref.clone());
        }
        let size = h.size.clamp(5, 96);
        let kind = para_span
            .map(|(ps, pe)| para_formula_kind(&ctx.doc_xml, ps, pe, h))
            .unwrap_or(ParaKind::Mixed);
        let can_align = !inline_tag && matches!(kind, ParaKind::PlainExclusive | ParaKind::NumberedLayout);
        // 编号显示文本：\tag{1} → (1)，\tag*{A} → A（星号版不加圆括号）
        let num_text = if tag_star {
            tag_text.clone()
        } else if zh_paren {
            format!("（{}）", tag_text)
        } else {
            format!("({})", tag_text)
        };
        // 图内编号版 LaTeX（alt 元数据始终保留 \tag，便于再编辑与 refs）；
        // 命名编号的 alt 始终保留原始 \tag{名字}（即使 --force 也不改写名字）
        let tagged_latex = if is_named {
            h.latex.clone()
        } else if need_render {
            format!("{}\\tag{{{}}}", base.trim_end(), auto_num)
        } else {
            h.latex.clone()
        };
        let mut layout = "unchanged";
        if need_render || can_align {
            // 外置编号：图片只画公式本体（去掉顶层 \tag），编号作为段落文本用制表位右对齐；
            // 命名编号回退图内编号时，图里画自动编号（图内才能显示数字），alt 仍存名字。
            let render_latex = if can_align {
                base.trim_end().to_string()
            } else if is_named {
                format!("{}\\tag{{{}}}", base.trim_end(), auto_num)
            } else {
                tagged_latex.clone()
            };
            match render_formula(&render_latex, size as f32, h.display) {
                Ok(mut r) => {
                    // 外置编号版式：公式图不做基线位移（w:position 省略），编号按「图高/2 − 0.3em」上移到公式中心；
                    // 不受宿主是否支持图片 run 的 w:position 影响（1.6.9）
                    let num_pos_half = if can_align {
                        r.pos_half_pt = 0;
                        number_position_half_pt(&r, size as f32)
                    } else {
                        0
                    };
                    if can_align {
                        aligned += 1;
                        layout = "aligned";
                    } else if inline_tag {
                        inline_tagged += 1;
                        layout = "inlineTag";
                    } else {
                        inline_fallback += 1;
                        layout = "inlineFallback";
                    }
                    if need_render {
                        numbered += 1;
                    } else {
                        kept += 1;
                    }
                    plan[i] = Some(NumPlan {
                        alt_latex: tagged_latex,
                        r,
                        para: if can_align { para_span } else { None },
                        number_text: num_text,
                        num_pos_half,
                    });
                }
                Err(e) => skipped.push(json!({"index": i, "latex": h.latex, "error": e})),
            }
        } else {
            kept += 1;
        }
        numbers.push(json!({
            "index": i, "number": auto_num, "displayNumber": num_ref,
            "named": is_named, "name": named_tag.clone(), "layout": layout
        }));
    }
    if !dry_run {
        for i in (0..hits.len()).rev() {
            let Some(p) = plan[i].take() else { continue };
            let h = &hits[i];
            let size = h.size.clamp(5, 96);
            let (rid, _m) = ctx.alloc_image(&p.r.png);
            let id = ctx.next_docpr();
            let alt = encode_alt(&p.alt_latex, size, h.display);
            let new_run = build_run_xml(&rid, id, &p.r, &alt);
            let old_rid = h.rid.clone().unwrap_or_default();
            if let Some((ps, pe)) = p.para {
                let orig = ctx.doc_xml[ps..pe].to_string();
                let para_xml = build_numbered_paragraph(
                    &orig,
                    &new_run,
                    &p.number_text,
                    size,
                    p.num_pos_half,
                    center,
                    right,
                );
                ctx.doc_xml.replace_range(ps..pe, &para_xml);
            } else {
                ctx.doc_xml.replace_range(h.run_start..h.run_end, &new_run);
            }
            ctx.release_rid_if_unused(&old_rid);
        }
    }
    let mut refs_updated = 0usize;
    let mut unresolved: Vec<String> = Vec::new();
    if update_refs {
        let (xml2, n, unr) = update_ref_tokens(&ctx.doc_xml, &refmap, zh_paren);
        ctx.doc_xml = xml2;
        refs_updated = n;
        unresolved = unr;
    }
    let written = if dry_run {
        None
    } else {
        Some(ctx.save(input, out.map(Path::new), in_place)?.display().to_string())
    };
    Ok(json!({
        "ok": true,
        "action": "number",
        "docx": written,
        "dryRun": dry_run,
        "style": style,
        "sep": sep,
        "start": start,
        "force": force,
        "inlineTag": inline_tag,
        "paren": paren,
        "number": numbered,
        "kept": kept,
        "aligned": aligned,
        "inlineTagCount": inline_tagged,
        "inlineFallback": inline_fallback,
        "skippedCount": skipped.len(),
        "skipped": skipped,
        "refsUpdated": refs_updated,
        "unresolved": unresolved,
        "numbers": numbers,
    }))
}

/// 仅刷新引用：按文档里公式现有的 \tag{编号} 与 \label{name} 更新正文 {ref:name}/{eqref:name}
fn cmd_refs(a: &Args) -> Result<Value, String> {
    let docx_in = a.need("docx")?;
    let (in_place, out) = require_out_or_inplace(a)?;
    let dry_run = a.has("dry-run");
    let paren = a.get("paren").unwrap_or("en").to_string();
    if !matches!(paren.as_str(), "en" | "zh") {
        return Err(format!("--paren 只支持 en / zh，收到：{paren}"));
    }
    let input = Path::new(docx_in);
    let mut ctx = Ctx::load(input)?;
    let hits = scan_formulas(&ctx.doc_xml);
    let mut map: BTreeMap<String, String> = BTreeMap::new();
    let mut labels_without_number = 0usize;
    let mut seq = 0usize;
    for h in &hits {
        if !h.display {
            continue;
        }
        let (base, old_tag) = split_top_tag_ex(&h.latex);
        let labels = find_labels(&base);
        let Some((t, star)) = old_tag else {
            if !labels.is_empty() {
                labels_without_number += 1;
            }
            continue;
        };
        if star {
            // \tag*{...} 字面标记：不参与顺序编号，只按原值刷新 label
            let num = norm_ref_num(&t);
            for lbl in labels {
                map.insert(lbl, num.clone());
            }
            continue;
        }
        seq += 1;
        let named = !is_numeric_tag(&t);
        // 命名 \tag{名字} 显示顺序号；纯数字 \tag{3} 显示 3（但同样占一个顺序位）
        let num = if named { seq.to_string() } else { norm_ref_num(&t) };
        for lbl in labels {
            map.insert(lbl, num.clone());
        }
        if named {
            map.insert(t, num);
        }
    }
    let (xml2, n, unresolved) = update_ref_tokens(&ctx.doc_xml, &map, paren == "zh");
    ctx.doc_xml = xml2;
    let written = if dry_run {
        None
    } else {
        Some(ctx.save(input, out.map(Path::new), in_place)?.display().to_string())
    };
    Ok(json!({
        "ok": true,
        "action": "refs",
        "docx": written,
        "dryRun": dry_run,
        "labels": map.len(),
        "paren": paren,
        "updated": n,
        "unresolved": unresolved,
        "labelsWithoutNumber": labels_without_number,
    }))
}

// ---------------- 文档公式基线自检（doctor --docx / list 共用，纯 XML 不渲染） ----------------

#[derive(Default)]
struct BaselineCheck {
    formulas: usize,
    display_total: usize,
    display_missing: usize,
    display_positive: usize,
    inline_total: usize,
    inline_missing: usize,
    inline_positive: usize,
    /// 需要 fix-baseline 的行间公式样例：(公式序号, 说明, 当前 position)
    samples: Vec<(usize, &'static str, Option<i64>)>,
}

impl BaselineCheck {
    /// 需要修复的公式数：行间缺 w:position / position=0 / position 为正，以及行内 position 为正
    fn needs_fix(&self) -> usize {
        self.display_missing + self.display_positive + self.inline_positive
    }
}

/// 检查文档里公式 run 的 w:position 是否符合 1.5.7 起的约定：
/// - 行间公式（display）应带负值 w:position（缺省 / 0 / 正值都算未按约定写，同段手写编号会掉到公式下沿）；
/// - 行内公式 position 为正值视为异常；行内缺 position 多为 --no-baseline 或更早文档，只做提示不计入 needs_fix；
/// - 数值是否过期（负值但偏小）需渲染才能判断，统一交给 fix-baseline 重算。
fn check_document_baseline(xml: &str) -> BaselineCheck {
    let mut c = BaselineCheck::default();
    let hits = scan_formulas(xml);
    c.formulas = hits.len();
    for (i, h) in hits.iter().enumerate() {
        if h.display {
            c.display_total += 1;
        } else {
            c.inline_total += 1;
        }
        let numbered = h.display && hit_in_numbered_paragraph(xml, h);
        match h.pos_half_pt {
            Some(v) if v < 0 => {
                if numbered {
                    // 外置编号段：图不做基线位移，出现负值属于旧版/异常，计入可修复
                    c.display_positive += 1;
                    c.samples.push((i, "外置编号公式不应有基线位移", h.pos_half_pt));
                }
            }
            None | Some(0) => {
                if h.display {
                    if !numbered {
                        c.display_missing += 1;
                        c.samples.push((i, "行间缺 position", h.pos_half_pt));
                    }
                } else {
                    c.inline_missing += 1;
                }
            }
            Some(_) => {
                // 余下只可能是正值：position 为正会把公式上移，不符合基线补偿（应为负值）
                if h.display {
                    c.display_positive += 1;
                    c.samples.push((i, if numbered { "外置编号公式不应有基线位移" } else { "行间 position 为正" }, h.pos_half_pt));
                } else {
                    c.inline_positive += 1;
                }
            }
        }
    }
    c
}

// ---------------- fix-baseline：清理被旧版编辑器误写的字符位置，重写公式 run 的基线 ----------------

#[derive(Default)]
struct FixStats {
    formulas: usize,
    formula_fixed: usize,
    formula_cleared: usize,
    /// 本次补写位置的行间/行内公式数（旧值无 position 或为 0，期望有负值）
    display_added: usize,
    inline_added: usize,
    text_runs_cleaned: usize,
    paragraph_marks_cleaned: usize,
    removed_positions: usize,
}

/// 删除 XML 片段里所有 `<w:position .../>` 标签（仅匹配标签名后的空白/斜杠/'>'，不误伤近似名）
fn remove_positions_in(s: &str) -> (String, usize) {
    if !s.contains("<w:position") {
        return (s.to_string(), 0);
    }
    let mut out = String::with_capacity(s.len());
    let mut i = 0usize;
    let mut n = 0usize;
    while let Some(p) = find_from(s, i, "<w:position") {
        let after = s.as_bytes().get(p + "<w:position".len()).copied().unwrap_or(b'>');
        if !matches!(after, b' ' | b'/' | b'>') {
            let keep_end = p + "<w:position".len();
            out.push_str(&s[i..keep_end]);
            i = keep_end;
            continue;
        }
        out.push_str(&s[i..p]);
        match tag_end(s.as_bytes(), p + 1) {
            Some(te) => {
                i = te + 1;
                n += 1;
            }
            None => {
                i = p + 1;
            }
        }
    }
    out.push_str(&s[i..]);
    (out, n)
}

/// 重写一个公式 run：保留其它 rPr 属性，只把 `<w:position>` 换成 expected（None 则删掉）
fn fix_formula_run(run: &str, expected: Option<i64>) -> Result<(String, usize), String> {
    if !run.starts_with("<w:r") || !run.ends_with("</w:r>") {
        return Err("公式 run 结构异常（不是 <w:r>…</w:r>）".into());
    }
    let open_end = tag_end(run.as_bytes(), 1).ok_or("公式 run 起始标签不完整")? + 1;
    let head = &run[..open_end];
    let body = &run[open_end..run.len() - "</w:r>".len()];
    let (rpr_part, rest) = if body.starts_with("<w:rPr") {
        let te = tag_end(body.as_bytes(), 1).ok_or("公式 rPr 标签不完整")?;
        let is_self = body[..=te].trim_end().ends_with("/>");
        let rpr_end = if is_self {
            te + 1
        } else {
            let p = find_from(body, te + 1, "</w:rPr>").ok_or("公式 rPr 缺少结束标签")?;
            p + "</w:rPr>".len()
        };
        (&body[..rpr_end], &body[rpr_end..])
    } else {
        ("", body)
    };
    let (clean, removed) = remove_positions_in(rpr_part);
    let pos_tag = expected
        .map(|v| format!("<w:position w:val=\"{}\"/>", v))
        .unwrap_or_default();
    let new_rpr = if rpr_part.is_empty() {
        if pos_tag.is_empty() {
            String::new()
        } else {
            format!("<w:rPr>{}</w:rPr>", pos_tag)
        }
    } else if clean.trim_end().ends_with("/>") {
        if pos_tag.is_empty() {
            String::new()
        } else {
            let t = clean.trim_end();
            let cut = t.len() - 2;
            format!("{}>{}{}</w:rPr>", t[..cut].trim_end(), pos_tag, "")
        }
    } else if clean == "<w:rPr></w:rPr>" {
        if pos_tag.is_empty() {
            String::new()
        } else {
            format!("<w:rPr>{}</w:rPr>", pos_tag)
        }
    } else {
        // 放在 rPr 末尾（rFonts 等之后，符合 w:rPr 子元素顺序；无其它属性时即唯一子元素）
        let close_at = clean.rfind("</w:rPr>").ok_or("公式 rPr 结构异常")?;
        format!("{}{}{}", &clean[..close_at], pos_tag, &clean[close_at..])
    };
    Ok((format!("{}{}{}</w:r>", head, new_rpr, rest), removed))
}

/// 扫描 `<w:r>` 文本 run（不匹配 `<w:rPr` / `<w:rFonts` 等）
fn scan_runs(xml: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while let Some(p) = find_from(xml, i, "<w:r") {
        let after = xml.as_bytes().get(p + 4).copied().unwrap_or(0);
        if !matches!(after, b'>' | b' ' | b'\t' | b'\r' | b'\n' | b'/') {
            i = p + 4;
            continue;
        }
        let open_end = match tag_end(xml.as_bytes(), p + 1) {
            Some(t) => t + 1,
            None => break,
        };
        let end = match find_from(xml, open_end, "</w:r>") {
            Some(e) => e + "</w:r>".len(),
            None => break,
        };
        out.push((p, end));
        i = end;
    }
    out
}

/// 扫描 `<w:pPr>…</w:pPr>` 块（段落标记的 rPr 在其中）
fn scan_ppr_blocks(xml: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while let Some(p) = find_from(xml, i, "<w:pPr") {
        let after = xml.as_bytes().get(p + 6).copied().unwrap_or(0);
        if !matches!(after, b'>' | b' ') {
            i = p + 6;
            continue;
        }
        let open_end = match tag_end(xml.as_bytes(), p + 1) {
            Some(t) => t + 1,
            None => break,
        };
        let end = match find_from(xml, open_end, "</w:pPr>") {
            Some(e) => e + "</w:pPr>".len(),
            None => break,
        };
        out.push((p, end));
        i = end;
    }
    out
}

/// 修复文档 XML：
/// - 每个 MathCraft 公式 run 按实际渲染深度重写基线（行内 `-2*round(belowBaselinePt)`，行间无）；
/// - 其它文本 run 与段落标记 `w:pPr/w:rPr` 里被旧版错误扩散写入的 `<w:position>` 全部删除。
fn fix_baseline_xml(xml: &str) -> Result<(String, FixStats), String> {
    let mut stats = FixStats::default();
    let hits = scan_formulas(xml);
    stats.formulas = hits.len();
    let mut edits: Vec<(usize, usize, String)> = Vec::new();
    let mut protected: Vec<(usize, usize)> = Vec::new();
    for h in &hits {
        if h.run_start >= h.run_end || h.run_end > xml.len() {
            return Err("公式 run 范围异常".into());
        }
        // 外置编号段（tab+公式+tab+编号文本）：图不做基线位移，编号文本的 w:position 归编号功能维护，整段保护
        let numbered = h.display && hit_in_numbered_paragraph(xml, h);
        let expected = if numbered {
            if let Some((ps, pe)) = enclosing_paragraph(xml, h.draw_start) {
                protected.push((ps, pe));
            }
            None
        } else {
            let size = h.size.clamp(5, 96) as f32;
            let r = render_formula(&h.latex, size, h.display)?;
            // 行内与行间都按 belowBaselinePt 写 w:position（行间用于与同段手写编号对齐基线）
            if r.pos_half_pt == 0 { None } else { Some(r.pos_half_pt) }
        };
        let run = &xml[h.run_start..h.run_end];
        let old_pos = find_position(run);
        // 只有「旧值 ≠ 期望值」才改公式 run：本来已经正确的（如 -10 对 -10）原样保留，
        // 不重写、不计入 formulaRunsFixed / removedPositions —— 让统计口径与输出文件一致。
        if old_pos != expected {
            if expected.is_some() && old_pos.unwrap_or(0) == 0 {
                if h.display {
                    stats.display_added += 1;
                } else {
                    stats.inline_added += 1;
                }
            }
            let (new_run, removed) = fix_formula_run(run, expected)?;
            stats.removed_positions += removed;
            if expected.is_some() {
                stats.formula_fixed += 1;
            } else {
                stats.formula_cleared += 1;
            }
            edits.push((h.run_start, h.run_end, new_run));
        }
        protected.push((h.run_start, h.run_end));
    }
    for (rs, re) in scan_runs(xml) {
        if protected.iter().any(|&(a, b)| rs < b && re > a) {
            continue;
        }
        let run = &xml[rs..re];
        // 非公式的图形/对象 run（文本框、图片等）不碰；只清理纯文字 run 上被误写的字符位置
        if run.contains("<w:drawing") || run.contains("<w:pict") || run.contains("<w:object") {
            continue;
        }
        let (new_run, removed) = remove_positions_in(run);
        if removed > 0 {
            stats.text_runs_cleaned += 1;
            stats.removed_positions += removed;
            edits.push((rs, re, new_run));
        }
    }
    for (ps, pe) in scan_ppr_blocks(xml) {
        let ppr = &xml[ps..pe];
        let (new_ppr, removed) = remove_positions_in(ppr);
        if removed > 0 {
            stats.paragraph_marks_cleaned += 1;
            stats.removed_positions += removed;
            edits.push((ps, pe, new_ppr));
        }
    }
    edits.sort_by_key(|e| e.0);
    let mut out = xml.to_string();
    for (s, e, repl) in edits.into_iter().rev() {
        if s > e || e > out.len() {
            return Err("内部错误：XML 编辑区间越界".into());
        }
        out.replace_range(s..e, &repl);
    }
    Ok((out, stats))
}

fn cmd_fix_baseline(a: &Args) -> Result<Value, String> {
    let docx_in = a.need("docx")?;
    let in_place = a.has("in-place");
    let out = a.get("out");
    if !in_place && out.is_none() {
        return Err("需要 --out OUT.docx（或 --in-place 原地修改）".into());
    }
    let input = Path::new(docx_in);
    let mut ctx = Ctx::load(input)?;
    let (xml, stats) = fix_baseline_xml(&ctx.doc_xml)?;
    ctx.doc_xml = xml;
    let written = ctx.save(input, out.map(Path::new), in_place)?;
    Ok(json!({
        "ok": true,
        "action": "fix-baseline",
        "docx": written.display().to_string(),
        "formulas": stats.formulas,
        "formulaRunsFixed": stats.formula_fixed,
        "formulaRunsCleared": stats.formula_cleared,
        "displayPositionAdded": stats.display_added,
        "inlinePositionAdded": stats.inline_added,
        "textRunsCleaned": stats.text_runs_cleaned,
        "paragraphMarksCleaned": stats.paragraph_marks_cleaned,
        "removedPositions": stats.removed_positions,
        "message": format!(
            "共 {} 条公式：改正 {} 条（其中补齐位置：行间 {} 条、行内 {} 条），清除位置 {} 条；清理文字 run {} 个、段落标记 {} 个、旧 position 标签 {} 处",
            stats.formulas,
            stats.formula_fixed,
            stats.display_added,
            stats.inline_added,
            stats.formula_cleared,
            stats.text_runs_cleaned,
            stats.paragraph_marks_cleaned,
            stats.removed_positions
        ),
    }))
}

fn round2(v: f32) -> f64 {
    ((v as f64) * 100.0).round() / 100.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remove_positions_basic() {
        let s = r#"<w:rPr><w:rFonts w:ascii="宋体"/><w:position w:val="-10"/><w:sz w:val="24"/></w:rPr>"#;
        let (out, n) = remove_positions_in(s);
        assert_eq!(n, 1);
        assert!(!out.contains("w:position"));
        assert!(out.contains(r#"<w:rFonts w:ascii="宋体"/>"#));
        assert!(out.contains(r#"<w:sz w:val="24"/>"#));
        // 不被近似名误伤
        let s2 = r#"<w:rPr><w:positionX w:val="1"/></w:rPr>"#;
        let (out2, n2) = remove_positions_in(s2);
        assert_eq!(n2, 0);
        assert_eq!(out2, s2);
    }

    #[test]
    fn fix_formula_run_shapes() {
        let body = r#"<w:drawing><x/></w:drawing>"#;
        // 无 rPr → 新建 rPr
        let (r, n) = fix_formula_run(&format!("<w:r>{}</w:r>", body), Some(-10)).unwrap();
        assert_eq!(n, 0);
        assert!(r.starts_with(r#"<w:r><w:rPr><w:position w:val="-10"/></w:rPr><w:drawing>"#));
        // 旧 position 被替换，其它 rPr 属性保留
        let old = format!(
            r#"<w:r><w:rPr><w:rFonts w:ascii="宋体"/><w:position w:val="-4"/></w:rPr>{}</w:r>"#,
            body
        );
        let (r2, n2) = fix_formula_run(&old, Some(-10)).unwrap();
        assert_eq!(n2, 1);
        assert!(r2.contains(r#"<w:rFonts w:ascii="宋体"/><w:position w:val="-10"/>"#));
        assert!(!r2.contains(r#"w:val="-4""#));
        // expected=None → 删除 position
        let (r3, n3) = fix_formula_run(&old, None).unwrap();
        assert_eq!(n3, 1);
        assert!(!r3.contains("w:position"));
        assert!(r3.contains(r#"<w:rFonts w:ascii="宋体"/></w:rPr>"#));
        // 只有 position 的 rPr → 清空后整段 rPr 移除
        let only = format!(r#"<w:r><w:rPr><w:position w:val="-4"/></w:rPr>{}</w:r>"#, body);
        let (r4, _) = fix_formula_run(&only, None).unwrap();
        assert_eq!(r4, format!("<w:r>{}</w:r>", body));
        // 自闭合空 rPr → 展开后放 position
        let sc = format!(r#"<w:r><w:rPr w:rsidR="1"/>{}</w:r>"#, body);
        let (r5, _) = fix_formula_run(&sc, Some(-4)).unwrap();
        assert!(r5.starts_with(r#"<w:r><w:rPr w:rsidR="1"><w:position w:val="-4"/></w:rPr>"#));
    }

    fn polluted_doc(formula: &str, size: i64, display: bool) -> String {
        let alt = encode_alt(formula, size, display);
        format!(
            r#"<w:document><w:body><w:p><w:pPr><w:rPr><w:position w:val="-10"/></w:rPr></w:pPr><w:r><w:rPr><w:rFonts w:ascii="宋体"/><w:position w:val="-10"/></w:rPr><w:t>你好</w:t></w:r><w:r><w:drawing><wp:inline><wp:docPr id="1" name="MathCraft Formula 1" descr="{alt}"/><a:graphic/></wp:inline></w:drawing></w:r></w:p><w:p><w:r><w:rPr><w:position w:val="-10"/></w:rPr><w:t>第二行</w:t></w:r></w:p></w:body></w:document>"#,
            alt = alt
        )
    }

    #[test]
    fn fix_baseline_repairs_pollution() {
        let xml = polluted_doc("c = a + b", 12, false);
        let (fixed, st) = fix_baseline_xml(&xml).unwrap();
        assert_eq!(st.formulas, 1);
        assert_eq!(st.formula_fixed, 1);
        assert_eq!(st.text_runs_cleaned, 2);
        assert_eq!(st.paragraph_marks_cleaned, 1);
        assert_eq!(st.removed_positions, 3);
        // 正文文字与段落标记都不再有 w:position
        assert!(fixed.contains(r#"<w:pPr><w:rPr></w:rPr></w:pPr>"#));
        assert!(fixed.contains(r#"<w:rFonts w:ascii="宋体"/></w:rPr><w:t>你好</w:t>"#));
        assert!(fixed.contains(r#"<w:rPr></w:rPr><w:t>第二行</w:t>"#));
        // 公式 run 写回正确深度（c = a + b @12pt：belowBaselinePt=1.51 → -2pt → -4 半磅）
        assert!(fixed.contains(r#"<w:r><w:rPr><w:position w:val="-4"/></w:rPr><w:drawing>"#));
        // 幂等：再修一遍不再变化
        let (again, st2) = fix_baseline_xml(&fixed).unwrap();
        assert_eq!(again, fixed);
        assert_eq!(st2.text_runs_cleaned, 0);
        assert_eq!(st2.paragraph_marks_cleaned, 0);
        assert_eq!(st2.formula_fixed, 0);
    }

    #[test]
    fn fix_baseline_display_formula_gets_position() {
        // 行间公式同样按 belowBaselinePt 写 w:position（1.5.7 起）：让同段右侧手写编号等文字与公式基线对齐
        // \frac{a}{b}+\sqrt{x}+1 @12pt display：belowBaselinePt=8.91 → -9pt → -18 半磅
        let xml = polluted_doc(r"\frac{a}{b}+\sqrt{x}+1", 12, true);
        let (fixed, st) = fix_baseline_xml(&xml).unwrap();
        assert_eq!(st.formulas, 1);
        assert_eq!(st.formula_fixed, 1);
        assert_eq!(st.formula_cleared, 0);
        // 原先没有 w:position → 计入「补齐位置的行间公式」
        assert_eq!(st.display_added, 1);
        assert_eq!(st.inline_added, 0);
        assert!(fixed.contains(r#"<w:r><w:rPr><w:position w:val="-18"/></w:rPr><w:drawing>"#));
        assert_eq!(fixed.matches("w:position").count(), 1);
        // 幂等
        let (again, st2) = fix_baseline_xml(&fixed).unwrap();
        assert_eq!(again, fixed);
        assert_eq!(st2.formula_fixed, 0);
        assert_eq!(st2.display_added, 0);
        assert_eq!(st2.inline_added, 0);
        assert_eq!(st2.removed_positions, 0);
    }

    fn bare_run(latex: &str, size: i64, display: bool, id: i64, pos: Option<i64>) -> String {
        let alt = encode_alt(latex, size, display);
        let rpr = pos.map(|v| format!(r#"<w:rPr><w:position w:val="{}"/></w:rPr>"#, v)).unwrap_or_default();
        format!(
            r#"<w:r>{}<w:drawing><wp:inline><wp:docPr id="{}" name="F" descr="{}"/></wp:inline></w:drawing></w:r>"#,
            rpr, id, alt
        )
    }

    #[test]
    fn check_baseline_flags_old_display_and_positive() {
        // 3 条公式：行内正常 -4、行间缺 position（旧版/第三方旧约定）、行间 position 为正 +6（异常）
        let xml = format!(
            r#"<w:document><w:body><w:p>{}{}{}</w:p></w:body></w:document>"#,
            bare_run("c = a + b", 12, false, 1, Some(-4)),
            bare_run(r"\frac{a}{b}+\sqrt{x}+1", 12, true, 2, None),
            bare_run(r"\frac{a}{b}+\sqrt{x}+1", 12, true, 3, Some(6)),
        );
        let chk = check_document_baseline(&xml);
        assert_eq!(chk.formulas, 3);
        assert_eq!(chk.inline_total, 1);
        assert_eq!(chk.inline_missing, 0);
        assert_eq!(chk.inline_positive, 0);
        assert_eq!(chk.display_total, 2);
        assert_eq!(chk.display_missing, 1);
        assert_eq!(chk.display_positive, 1);
        assert_eq!(chk.needs_fix(), 2);
        assert_eq!(chk.samples.len(), 2);
        // 行内缺 position（如 --no-baseline）只算提示，不计入 needs_fix
        let xml_inline = format!(
            r#"<w:document><w:body><w:p>{}</w:p></w:body></w:document>"#,
            bare_run("c = a + b", 12, false, 1, None)
        );
        let c2 = check_document_baseline(&xml_inline);
        assert_eq!(c2.inline_missing, 1);
        assert_eq!(c2.needs_fix(), 0);
        // fix-baseline 修完后两项都补齐为负值；仅缺 position 的那条计入 displayPositionAdded
        let (fixed, st) = fix_baseline_xml(&xml).unwrap();
        assert_eq!(st.formula_fixed, 2);
        assert_eq!(st.display_added, 1);
        assert_eq!(st.inline_added, 0);
        let chk2 = check_document_baseline(&fixed);
        assert_eq!(chk2.needs_fix(), 0);
        assert!(chk2.samples.is_empty());
    }

    #[test]
    fn fix_baseline_big_formula_gets_minus_ten() {
        let xml = polluted_doc(r"\frac{a}{b}+\sqrt{x}+1", 12, false);
        let (fixed, st) = fix_baseline_xml(&xml).unwrap();
        assert_eq!(st.formula_fixed, 1);
        // \frac{a}{b}+\sqrt{x}+1 @12pt：belowBaselinePt=5.43 → -5pt → -10 半磅
        assert!(fixed.contains(r#"<w:r><w:rPr><w:position w:val="-10"/></w:rPr><w:drawing>"#));
        assert_eq!(fixed.matches("w:position").count(), 1);
    }

    #[test]
    fn fix_baseline_keeps_correct_formula_untouched() {
        // 模拟用户 mc_accept.docx：公式图片 run 本来就有正确的 -10，污染只在文字 run 与段落标记
        let base = polluted_doc(r"\frac{a}{b}+\sqrt{x}+1", 12, false);
        let xml = base.replace(
            r#"<w:r><w:drawing>"#,
            r#"<w:r><w:rPr><w:position w:val="-10"/></w:rPr><w:drawing>"#,
        );
        let (fixed, st) = fix_baseline_xml(&xml).unwrap();
        assert_eq!(st.formulas, 1);
        assert_eq!(st.formula_fixed, 0); // 公式本来正确：不重写、不计 fixed
        assert_eq!(st.formula_cleared, 0);
        assert_eq!(st.text_runs_cleaned, 2);
        assert_eq!(st.paragraph_marks_cleaned, 1);
        assert_eq!(st.removed_positions, 3); // 仅文字 run(2) + 段落标记(1)，不再多算公式旧值
        assert_eq!(fixed.matches("w:position").count(), 1);
        assert!(fixed.contains(r#"<w:r><w:rPr><w:position w:val="-10"/></w:rPr><w:drawing>"#));
        // 幂等：再跑全 0
        let (again, st2) = fix_baseline_xml(&fixed).unwrap();
        assert_eq!(again, fixed);
        assert_eq!(st2.removed_positions, 0);
        assert_eq!(st2.formula_fixed, 0);
        assert_eq!(st2.text_runs_cleaned, 0);
        assert_eq!(st2.paragraph_marks_cleaned, 0);
    }

    #[test]
    fn build_run_writes_alt_to_docpr_and_cnvpr() {
        // 与 WPS 编辑器插入的 drawing 一致：wp:docPr 与 pic:cNvPr 的 descr/title 四处都要有同一份 alt
        let r = Rendered {
            png: vec![],
            width_px: 340,
            height_px: 299,
            width_pt: 14.17,
            height_pt: 12.46,
            below_pt: 3.5,
            pos_half_pt: -6,
            warnings: vec![],
            unknown_commands: vec![],
        };
        let alt = encode_alt("C_1", 12, false);
        let run = build_run_xml("rId9", 7, &r, &alt);
        assert!(alt.starts_with("formula:v1:"));
        assert!(run.contains(&format!("<wp:docPr id=\"7\" name=\"MathCraft Formula 7\" descr=\"{alt}\" title=\"{alt}\"/>")));
        assert!(run.contains(&format!("<pic:cNvPr id=\"0\" name=\"formula.png\" descr=\"{alt}\" title=\"{alt}\"/>")));
        assert_eq!(run.matches(&format!("descr=\"{alt}\"")).count(), 2);
        assert_eq!(run.matches(&format!("title=\"{alt}\"")).count(), 2);
        assert!(run.contains(r#"<w:rPr><w:position w:val="-6"/></w:rPr>"#));
    }

    #[test]
    fn tex_segments_find_basic() {
        let s = "前 $a+b$ 中 $$x^2$$ 后 \\(y\\) 和 \\[z\\]";
        let segs = find_tex_segments(s);
        assert_eq!(segs.len(), 4, "{:?}", segs);
        assert_eq!(segs[0].2, "a+b");
        assert!(!segs[0].3);
        assert_eq!(segs[1].2, "x^2");
        assert!(segs[1].3);
        assert_eq!(segs[2].2, "y");
        assert!(!segs[2].3);
        assert_eq!(segs[3].2, "z");
        assert!(segs[3].3);
        // 未闭合不产生片段
        assert!(find_tex_segments("$abc").is_empty());
        assert!(find_tex_segments("无公式").is_empty());
    }

    #[test]
    fn scan_text_runs_only_plain_text() {
        let xml = r#"<w:body><w:p><w:r><w:rPr><w:sz w:val="24"/></w:rPr><w:t>前 $x$ 后</w:t></w:r><w:r><w:drawing/></w:r></w:p></w:body>"#;
        let runs = scan_text_runs(xml);
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].text, "前 $x$ 后");
        assert!(runs[0].rpr.contains("w:sz"));
        // 含 drawing 的 run 与多 w:t 的 run 跳过
        let xml2 = r#"<w:r><w:t>a</w:t><w:t>b</w:t></w:r>"#;
        assert_eq!(scan_text_runs(xml2).len(), 0);
    }

    #[test]
    fn xml_escape_text_escapes_markup() {
        assert_eq!(xml_escape_text("a<b & c>d"), "a&lt;b &amp; c&gt;d");
    }

    #[test]
    fn split_top_tag_and_labels() {
        // 顶层 \tag 被摘出；\label 留在正文里
        let (base, tag) = split_top_tag("E=mc^2 \\label{energy} \\tag{1.2}");
        assert_eq!(base, "E=mc^2 \\label{energy}");
        assert_eq!(tag.as_deref(), Some("1.2"));
        // \tag* 星号形式
        let (b2, t2) = split_top_tag("x^2 \\tag*{A}");
        assert_eq!(b2, "x^2");
        assert_eq!(t2.as_deref(), Some("A"));
        // 花括号/环境内部的 \tag 不算顶层，不摘
        let (b3, t3) = split_top_tag("\\frac{\\tag{x}}{b}");
        assert!(t3.is_none(), "内部 tag 不应被摘: {t3:?}");
        assert_eq!(b3, "\\frac{\\tag{x}}{b}");
        // 没有 tag
        let (b4, t4) = split_top_tag("a+b");
        assert_eq!(b4, "a+b");
        assert!(t4.is_none());
        // labels
        assert_eq!(find_labels("x \\label{a} + y \\label{b}"), vec!["a", "b"]);
        assert!(find_labels("x+y").is_empty());
        // 引用编号规范化（英文/中文括号都剥）
        assert_eq!(norm_ref_num("(2.3)"), "2.3");
        assert_eq!(norm_ref_num("（2.3）"), "2.3");
        assert_eq!(norm_ref_num("2.3"), "2.3");
    }

    #[test]
    fn ref_tokens_update_and_unresolved() {
        let mut map = BTreeMap::new();
        map.insert("energy".to_string(), "1.2".to_string());
        let xml = r#"<w:p><w:r><w:t xml:space="preserve">见式 {eqref:energy} 与 {ref:energy}，以及 {eqref:missing}。</w:t></w:r></w:p>"#;
        let (out, n, unresolved) = update_ref_tokens(xml, &map, false);
        assert_eq!(n, 2);
        assert_eq!(unresolved, vec!["missing".to_string()]);
        assert!(out.contains("见式 (1.2) 与 1.2，以及 {eqref:missing}。"), "{out}");
        // 中文括号
        let (out_zh, n2, _) = update_ref_tokens(xml, &map, true);
        assert_eq!(n2, 2);
        assert!(out_zh.contains("见式 （1.2） 与 1.2，以及 {eqref:missing}。"), "{out_zh}");
    }

    #[test]
    fn scan_headings_reads_style_and_number() {
        let xml = r#"<w:body><w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>第3章 方法</w:t></w:r></w:p><w:p><w:r><w:t>正文</w:t></w:r></w:p><w:p><w:pPr><w:pStyle w:val="2"/></w:pPr><w:r><w:t>2.1 小节</w:t></w:r></w:p></w:body>"#;
        let hs = scan_headings(xml);
        assert_eq!(hs.len(), 2, "{hs:?}");
        assert_eq!(hs[0].1, 1);
        assert_eq!(hs[0].2, Some(3));
        assert_eq!(hs[1].1, 2);
        assert_eq!(hs[1].2, Some(2)); // 取第一个整数 2
        // 普通段落不算标题
        let plain = r#"<w:p><w:r><w:t>第1章 不是标题</w:t></w:r></w:p>"#;
        assert!(scan_headings(plain).is_empty());
    }

    #[test]
    fn split_top_tag_ex_reports_star() {
        let (b, t) = split_top_tag_ex("x \\tag*{A}");
        assert_eq!(b, "x");
        assert_eq!(t, Some(("A".to_string(), true)));
        let (b2, t2) = split_top_tag_ex("x \\tag{1.2}");
        assert_eq!(b2, "x");
        assert_eq!(t2, Some(("1.2".to_string(), false)));
        let (_, t3) = split_top_tag_ex("x");
        assert!(t3.is_none());
    }

    #[test]
    fn named_tag_is_not_numeric_and_split_keeps_name() {
        // 1.7.0：\tag{名字} 是命名编号（纯数字才是手动固定编号），判定口径与任务窗格一致
        assert!(is_numeric_tag("12"));
        assert!(is_numeric_tag("1-1"));
        assert!(is_numeric_tag("1.2"));
        assert!(is_numeric_tag("（3）") == false);
        assert!(!is_numeric_tag("energy"));
        assert!(!is_numeric_tag("eq:energy"));
        assert!(!is_numeric_tag("12a"));
        assert!(!is_numeric_tag(""));
        let (base, t) = split_top_tag_ex("E=mc^2 \\tag{energy}");
        assert_eq!(base, "E=mc^2");
        assert_eq!(t, Some(("energy".to_string(), false)));
        let (_, t2) = split_top_tag_ex("x=1 \\tag*{A}");
        assert_eq!(t2, Some(("A".to_string(), true)));
        let (_, t3) = split_top_tag_ex("x=1 \\tag{1-2}");
        assert_eq!(t3, Some(("1-2".to_string(), false)));
    }

    #[test]
    fn doc_text_tabs_from_sectpr() {
        let xml = r#"<w:document><w:body><w:p><w:r><w:t>x</w:t></w:r></w:p><w:sectPr><w:pgSz w:w="12240" w:h="15840"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="720" w:footer="720" w:gutter="0"/></w:sectPr></w:body></w:document>"#;
        assert_eq!(doc_text_tabs(xml), (9360, 4680, 9360));
        // 缺省：A4 + 1800 边距
        assert_eq!(doc_text_tabs("<w:body></w:body>"), (8306, 4153, 8306));
        // gutter 扣减
        let xml2 = r#"<w:sectPr><w:pgSz w:w="11906"/><w:pgMar w:left="1800" w:right="1800" w:gutter="200"/></w:sectPr>"#;
        assert_eq!(doc_text_tabs(xml2), (8106, 4053, 8106));
    }

    #[test]
    fn build_numbered_paragraph_has_tabs_and_number() {
        let orig = r#"<w:p w14:paraId="1"><w:pPr><w:pStyle w:val="a5"/><w:jc w:val="center"/><w:rPr><w:rFonts w:eastAsia="宋体"/></w:rPr></w:pPr><w:r><w:rPr><w:position w:val="-6"/></w:rPr><w:drawing/></w:r></w:p>"#;
        let run = r#"<w:r><w:rPr><w:position w:val="-6"/></w:rPr><w:drawing/></w:r>"#;
        let out = build_numbered_paragraph(orig, run, "(1.2)", 12, 5, 4680, 9360);
        assert!(out.contains(r#"<w:tabs><w:tab w:val="center" w:pos="4680"/><w:tab w:val="right" w:pos="9360"/></w:tabs>"#), "{out}");
        assert!(out.contains(r#"<w:ind w:left="0" w:leftChars="0" w:firstLine="0" w:firstLineChars="0"/>"#));
        assert!(out.contains(r#"<w:jc w:val="left"/>"#));
        assert!(out.contains(r#"<w:pStyle w:val="a5"/>"#), "应保留 pStyle");
        assert!(!out.contains(r#"<w:jc w:val="center"/>"#), "居中应被替换为左对齐");
        // pPr 子元素顺序：pStyle < tabs < ind < jc < rPr
        let ps = out.find("w:pStyle").unwrap();
        let tb = out.find("<w:tabs>").unwrap();
        let ind = out.find("<w:ind ").unwrap();
        let jc = out.find("<w:jc").unwrap();
        let rpr = out.find("<w:rPr>").unwrap();
        assert!(ps < tb && tb < ind && ind < jc && jc < rpr, "pPr 顺序: {out}");
        // run 顺序：tab → 公式 → tab → 编号文本
        let t1 = out.find("<w:r><w:tab/></w:r>").unwrap();
        let f = out.find("<w:drawing/>").unwrap();
        let t2 = out.rfind("<w:r><w:tab/></w:r>").unwrap();
        let num = out.find(r#"<w:t xml:space="preserve">(1.2)</w:t>"#).unwrap();
        assert!(t1 < f && f < t2 && t2 < num, "run 顺序: {out}");
        // 编号 run：垂直微调 + 字号（半磅）
        assert!(out.contains(r#"<w:position w:val="5"/><w:sz w:val="24"/><w:szCs w:val="24"/>"#), "{out}");
        // 零位置不写 position；编号文本做 XML 转义
        let out2 = build_numbered_paragraph(orig, run, "A&B", 10, 0, 4000, 8000);
        assert!(!out2.contains("<w:position w:val=\"0\"/>"));
        assert!(out2.contains("A&amp;B"));
        assert!(out2.contains(r#"<w:sz w:val="20"/>"#));
        // 起始段落无 pPr 也能生成
        let bare = r#"<w:p><w:r><w:drawing/></w:r></w:p>"#;
        let out3 = build_numbered_paragraph(bare, run, "(3)", 12, 0, 4680, 9360);
        assert!(out3.contains("<w:tabs>") && out3.contains(r#"<w:t xml:space="preserve">(3)</w:t>"#), "{out3}");
    }

    #[test]
    fn para_formula_kind_detects_plain_numbered_mixed() {
        const RUN: &str = "<w:r><w:drawing/></w:r>";
        let mk = |pos: usize| FormulaHit {
            draw_start: pos + 5,
            draw_end: pos + 16,
            run_start: pos,
            run_end: pos + RUN.len(),
            latex: String::new(),
            size: 12,
            display: true,
            pos_half_pt: None,
            rid: None,
        };
        // 1) 只含公式（带 pStyle 与基线 position）
        let xml = r#"<w:body><w:p><w:pPr><w:pStyle w:val="a"/></w:pPr><w:r><w:drawing/></w:r></w:p><w:p><w:r><w:t>正文</w:t></w:r><w:r><w:drawing/></w:r></w:p><w:sectPr/></w:body>"#;
        let rs = xml.find(RUN).unwrap();
        let ps = xml.find("<w:p>").unwrap();
        let pe = xml.find("</w:p>").unwrap() + "</w:p>".len();
        assert_eq!(para_formula_kind(xml, ps, pe, &mk(rs)), ParaKind::PlainExclusive);
        // 2) 段内有正文 → Mixed
        let rs2 = xml.rfind(RUN).unwrap();
        let ps2 = xml[pe..].find("<w:p>").unwrap() + pe;
        let pe2 = xml.rfind("</w:p>").unwrap() + "</w:p>".len();
        assert_eq!(para_formula_kind(xml, ps2, pe2, &mk(rs2)), ParaKind::Mixed);
        // 3) 已是外置编号版式 → NumberedLayout（可重复编号重排）
        let nump = r#"<w:body><w:p><w:pPr><w:tabs><w:tab w:val="center" w:pos="4680"/><w:tab w:val="right" w:pos="9360"/></w:tabs><w:ind w:left="0"/></w:pPr><w:r><w:tab/></w:r><w:r><w:drawing/></w:r><w:r><w:tab/></w:r><w:r><w:rPr><w:sz w:val="24"/></w:rPr><w:t xml:space="preserve">(1.2)</w:t></w:r></w:p><w:sectPr/></w:body>"#;
        let rs3 = nump.find(RUN).unwrap();
        let ps3 = nump.find("<w:p>").unwrap();
        let pe3 = nump.find("</w:p>").unwrap() + "</w:p>".len();
        assert_eq!(para_formula_kind(nump, ps3, pe3, &mk(rs3)), ParaKind::NumberedLayout);
        // 4) 编号文本不像编号（后面跟着正文词）→ Mixed
        let wordp = nump.replace("(1.2)", "the value");
        let rs4 = wordp.find(RUN).unwrap();
        assert_eq!(para_formula_kind(&wordp, ps3, pe3, &mk(rs4)), ParaKind::Mixed);
        // 5) 段落里有两个公式 → Mixed（不整段重排）
        let two = r#"<w:p><w:r><w:drawing/></w:r><w:r><w:drawing/></w:r></w:p>"#;
        let r_a = two.find(RUN).unwrap();
        assert_eq!(para_formula_kind(two, 0, two.len(), &mk(r_a)), ParaKind::Mixed);
    }

    #[test]
    fn number_position_half_pt_centers_on_formula() {
        // 图不位移方案：上移 = 图高/2 − 0.30×字号（12pt → 3.6pt）
        // 分式 rac{dx}{dy} 高 28.17pt：14.085 − 3.6 = 10.485pt → 20.97 → 21 半磅
        let frac = Rendered { png: vec![], width_px: 0, height_px: 0, width_pt: 10.0, height_pt: 28.17, below_pt: 11.21, pos_half_pt: 0, warnings: vec![], unknown_commands: vec![] };
        assert_eq!(number_position_half_pt(&frac, 12.0), 21);
        // 小公式 x=a+b 高 10.33pt：5.165 − 3.6 = 1.565pt → 3 半磅
        let flat = Rendered { png: vec![], width_px: 0, height_px: 0, width_pt: 10.0, height_pt: 10.33, below_pt: 1.51, pos_half_pt: 0, warnings: vec![], unknown_commands: vec![] };
        assert_eq!(number_position_half_pt(&flat, 12.0), 3);
        // 很扁的公式（上移很小）取 0
        let tiny = Rendered { png: vec![], width_px: 0, height_px: 0, width_pt: 10.0, height_pt: 6.0, below_pt: 1.0, pos_half_pt: 0, warnings: vec![], unknown_commands: vec![] };
        assert_eq!(number_position_half_pt(&tiny, 12.0), 0);
    }

    #[test]
    fn vector_run_embeds_svg_blip_and_content_types_after_types_tag() {
        let r = Rendered {
            png: vec![],
            width_px: 100,
            height_px: 50,
            width_pt: 20.0,
            height_pt: 10.0,
            below_pt: 2.0,
            pos_half_pt: 0,
            warnings: vec![],
            unknown_commands: vec![],
        };
        let alt = encode_alt("a\\otimes b", 12, false);
        // 1) run XML 带 asvg:svgBlip 扩展，PNG 仍是 r:embed 兜底
        let plain = build_run_xml("rId1", 1, &r, &alt);
        assert!(!plain.contains("svgBlip"));
        let vecrun = build_run_xml_ex("rId1", Some("rId2"), 2, &r, &alt);
        assert!(vecrun.contains(r#"<a:blip r:embed="rId1"><a:extLst><a:ext uri="{96DAC541-7B7A-43D3-8B79-37D633B846F1}">"#), "{vecrun}");
        assert!(vecrun.contains(r#"<asvg:svgBlip xmlns:asvg="http://schemas.microsoft.com/office/drawing/2016/SVG/main" r:embed="rId2"/>"#));
        assert!(vecrun.ends_with("</w:r>"));
        // 2) [Content_Types].xml 没有 png/svg Default 时，必须插到 <Types ...> 之后，而不是 XML 声明 ?> 后
        let mut ctx = Ctx {
            docx: Docx { entries: vec![] },
            doc_xml: String::new(),
            rels: r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"></Relationships>"#.into(),
            ct: "<?xml version=\"1.0\" encoding=\"UTF-8\"?><Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"></Types>".into(),
            docpr_next: 1,
            rel_next: 1,
            media_next: 1,
        };
        let (png_rid, png_media, svg_rid, svg_media) = ctx.alloc_vector(b"PNGDATA", "<svg/>");
        assert_eq!(png_media, "image1.png");
        assert_eq!(svg_media, "image1.svg");
        assert_ne!(png_rid, svg_rid);
        let types_pos = ctx.ct.find("<Types ").unwrap();
        let png_pos = ctx.ct.find("<Default Extension=\"png\"").unwrap();
        let svg_pos = ctx.ct.find("<Default Extension=\"svg\"").unwrap();
        assert!(png_pos > types_pos && svg_pos > types_pos, "Default 必须在 <Types> 内: {}", ctx.ct);
        assert!(!ctx.ct.contains("?><Default"), "不能插在 XML 声明后: {}", ctx.ct);
        assert!(ctx.rels.contains(&format!("Target=\"media/{}\"", png_media)));
        assert!(ctx.rels.contains(&format!("Target=\"media/{}\"", svg_media)));
        assert!(ctx.docx.get("word/media/image1.png").is_some());
        assert!(ctx.docx.get("word/media/image1.svg").is_some());
    }

    /// 最小可写 docx 夹具：两段正文（含一个 $…$ 片段），无图片。
    fn make_cli_test_docx(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("mc_cli_test_{}_{}", std::process::id(), tag));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("in.docx");
        let docx = Docx {
            entries: vec![
                (
                    "[Content_Types].xml".to_string(),
                    br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>"#.to_vec(),
                ),
                (
                    "_rels/.rels".to_string(),
                    br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#.to_vec(),
                ),
                (
                    "word/document.xml".to_string(),
                    r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing"><w:body><w:p><w:r><w:t>前文</w:t></w:r></w:p><w:p><w:r><w:t>公式 $\frac{a}{b}$ 结束</w:t></w:r></w:p><w:sectPr/></w:body></w:document>"#.as_bytes().to_vec(),
                ),
                (
                    "word/_rels/document.xml.rels".to_string(),
                    br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"></Relationships>"#.to_vec(),
                ),
            ],
        };
        docx.write_to(&path).unwrap();
        path
    }

    fn cli_args(parts: &[&str]) -> Args {
        Args::parse(&parts.iter().map(|s| s.to_string()).collect::<Vec<_>>()).unwrap()
    }

    fn png_only(z: &Docx) -> bool {
        z.entries.iter().all(|(n, _)| !n.ends_with(".svg"))
    }

    #[test]
    fn vector_is_default_and_no_vector_opts_out() {
        let parse = |extra: &[&str]| {
            let mut v: Vec<String> = ["--docx", "in.docx", "--out", "out.docx", "--latex", "x^2"]
                .iter()
                .map(|s| s.to_string())
                .collect();
            v.extend(extra.iter().map(|s| s.to_string()));
            vector_enabled(&Args::parse(&v).unwrap())
        };
        assert!(parse(&[]), "写入类命令默认应写矢量");
        assert!(parse(&["--vector"]), "--vector 保留兼容");
        assert!(!parse(&["--no-vector"]), "--no-vector 退回只写 PNG");
        assert!(!parse(&["--vector", "--no-vector"]), "两者同时出现时 --no-vector 优先");
        // --no-vector 是开关（不会被当成带值参数）
        let a = cli_args(&["--docx", "in.docx", "--no-vector"]);
        assert!(a.has("no-vector"));
        assert!(!a.has("vector"));
    }

    #[test]
    fn insert_defaults_to_svg_with_png_fallback_and_no_vector_writes_png_only() {
        let input = make_cli_test_docx("insert");
        let dir = input.parent().unwrap().to_path_buf();
        let latex = r"\frac{a}{b}";
        let ins = |out_name: &str, extra: &[&str]| -> Value {
            let out = dir.join(out_name);
            let mut parts: Vec<String> = vec![
                "--docx".into(),
                input.display().to_string(),
                "--out".into(),
                out.display().to_string(),
                "--latex".into(),
                latex.into(),
            ];
            parts.extend(extra.iter().map(|s| s.to_string()));
            let refs: Vec<&str> = parts.iter().map(|s| s.as_str()).collect();
            cmd_insert(&cli_args(&refs)).unwrap()
        };

        // 默认：SVG 矢量（asvg:svgBlip）+ 同名 PNG 兜底
        let v = ins("default.docx", &[]);
        assert_eq!(v["vector"], true);
        assert!(v["svgRelationship"].is_string());
        assert!(v["svgBytes"].as_u64().unwrap() > 0);
        assert_eq!(v["media"], "word/media/image1.png");
        let z = Docx::read(&dir.join("default.docx")).unwrap();
        let names: Vec<&str> = z.entries.iter().map(|(n, _)| n.as_str()).collect();
        assert!(
            names.contains(&"word/media/image1.png") && names.contains(&"word/media/image1.svg"),
            "{:?}",
            names
        );
        let doc = z.get_str("word/document.xml").unwrap();
        assert!(doc.contains("<asvg:svgBlip"));
        assert!(doc.contains(r#"<a:blip r:embed="rId1">"#), "PNG 仍是 a:blip 的兜底图: {}", doc);
        assert!(doc.contains(r#"<asvg:svgBlip xmlns:asvg="http://schemas.microsoft.com/office/drawing/2016/SVG/main" r:embed="rId2"/>"#));
        assert_eq!(doc.matches("formula:v1:").count(), 4, "alt 四处同写: {}", doc);
        assert!(doc.contains("<w:position w:val=\"-"), "应写基线 w:position: {}", doc);
        let rels = z.get_str("word/_rels/document.xml.rels").unwrap();
        assert!(rels.contains(r#"Target="media/image1.png""#) && rels.contains(r#"Target="media/image1.svg""#), "{}", rels);
        let ct = z.get_str("[Content_Types].xml").unwrap();
        assert!(ct.contains(r#"Extension="png""#) && ct.contains(r#"Extension="svg""#), "{}", ct);

        // --no-vector：只写 PNG（旧行为）
        let v2 = ins("png.docx", &["--no-vector"]);
        assert_eq!(v2["vector"], false);
        assert!(v2["svgRelationship"].is_null());
        assert!(v2["svgBytes"].is_null());
        let z2 = Docx::read(&dir.join("png.docx")).unwrap();
        assert!(png_only(&z2), "不应有 SVG 媒体");
        let doc2 = z2.get_str("word/document.xml").unwrap();
        assert!(!doc2.contains("asvg:svgBlip"));
        assert_eq!(doc2.matches("formula:v1:").count(), 4);
        assert!(doc2.contains("<w:position w:val=\"-"));
        assert!(!z2.get_str("[Content_Types].xml").unwrap().contains(r#"Extension="svg""#));

        // --vector 兼容：与默认输出一致
        let v3 = ins("compat.docx", &["--vector"]);
        assert_eq!(v3["vector"], true);
        let z3 = Docx::read(&dir.join("compat.docx")).unwrap();
        assert_eq!(z3.get_str("word/document.xml").unwrap(), doc);
        assert_eq!(z3.get("word/media/image1.svg").unwrap(), z.get("word/media/image1.svg").unwrap());
        assert_eq!(z3.get("word/media/image1.png").unwrap(), z.get("word/media/image1.png").unwrap());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn replace_redraw_retex_and_tex2formula_default_vector_with_no_vector_fallback() {
        let input = make_cli_test_docx("batch");
        let dir = input.parent().unwrap().to_path_buf();
        let p = |s: &str| dir.join(s).display().to_string();
        let png_doc = dir.join("png.docx");
        // 先插入一个 PNG 公式作为替换 / 重绘 / 改字的目标
        let v = cmd_insert(&cli_args(&[
            "--docx", &input.display().to_string(), "--out", &png_doc.display().to_string(),
            "--latex", r"\frac{a}{b}", "--no-vector",
        ]))
        .unwrap();
        assert_eq!(v["vector"], false);

        // replace 默认 → SVG + PNG；旧的 PNG 关系与媒体被释放
        let v = cmd_replace(&cli_args(&[
            "--docx", &png_doc.display().to_string(), "--out", &p("rep_vec.docx"), "--index", "0", "--latex", "x^2",
        ]))
        .unwrap();
        assert_eq!(v["vector"], true);
        assert!(v["svgRelationship"].is_string());
        assert_eq!(v["releasedRelationship"], "rId1");
        let z = Docx::read(&dir.join("rep_vec.docx")).unwrap();
        let names: Vec<&str> = z.entries.iter().map(|(n, _)| n.as_str()).collect();
        assert!(
            names.contains(&"word/media/image2.png") && names.contains(&"word/media/image2.svg"),
            "{:?}",
            names
        );
        assert!(!names.contains(&"word/media/image1.png"), "旧 PNG 应释放: {:?}", names);
        assert!(z.get_str("word/document.xml").unwrap().contains("asvg:svgBlip"));
        // replace --no-vector：从矢量退回 PNG，旧 svgBlip 关系与媒体同样释放
        let v = cmd_replace(&cli_args(&[
            "--docx", &dir.join("rep_vec.docx").display().to_string(), "--out", &p("rep_png.docx"), "--index", "0",
            "--latex", "y^2", "--no-vector",
        ]))
        .unwrap();
        assert_eq!(v["vector"], false);
        let z = Docx::read(&dir.join("rep_png.docx")).unwrap();
        assert!(png_only(&z), "旧 SVG 媒体应释放: {:?}", z.entries.iter().map(|(n, _)| n.as_str()).collect::<Vec<_>>());
        assert!(!z.get_str("word/document.xml").unwrap().contains("asvg:svgBlip"));
        assert!(z.get_str("word/document.xml").unwrap().contains("formula:v1:"));

        // redraw 默认 → 把旧 PNG 公式整篇换成 SVG；--no-vector 保持 PNG
        let v = cmd_batch_redraw(&cli_args(&[
            "--docx", &png_doc.display().to_string(), "--out", &p("redraw_vec.docx"),
        ]))
        .unwrap();
        assert_eq!(v["vector"], true);
        assert_eq!(v["redrawn"], 1);
        let z = Docx::read(&dir.join("redraw_vec.docx")).unwrap();
        assert!(z.entries.iter().any(|(n, _)| n.ends_with(".svg")));
        assert!(z.get_str("word/document.xml").unwrap().contains("asvg:svgBlip"));
        let v = cmd_batch_redraw(&cli_args(&[
            "--docx", &png_doc.display().to_string(), "--out", &p("redraw_png.docx"), "--no-vector",
        ]))
        .unwrap();
        assert_eq!(v["vector"], false);
        assert!(png_only(&Docx::read(&dir.join("redraw_png.docx")).unwrap()));

        // retex 默认 → SVG；--no-vector → PNG
        let v = cmd_batch_retex(&cli_args(&[
            "--docx", &png_doc.display().to_string(), "--out", &p("retex_vec.docx"), "--find", "a", "--replace", "c",
        ]))
        .unwrap();
        assert_eq!(v["vector"], true);
        assert_eq!(v["replaced"], 1);
        let z = Docx::read(&dir.join("retex_vec.docx")).unwrap();
        assert!(z.entries.iter().any(|(n, _)| n.ends_with(".svg")));
        assert!(z.get_str("word/document.xml").unwrap().contains("asvg:svgBlip"));
        let v = cmd_batch_retex(&cli_args(&[
            "--docx", &png_doc.display().to_string(), "--out", &p("retex_png.docx"), "--find", "a", "--replace", "c",
            "--no-vector",
        ]))
        .unwrap();
        assert_eq!(v["vector"], false);
        assert!(png_only(&Docx::read(&dir.join("retex_png.docx")).unwrap()));

        // tex2formula 默认 → SVG + PNG 兜底，alt/基线照旧；--no-vector → PNG only
        let v = cmd_tex2formula(&cli_args(&[
            "--docx", &input.display().to_string(), "--out", &p("t2f_vec.docx"),
        ]))
        .unwrap();
        assert_eq!(v["vector"], true);
        assert_eq!(v["converted"], 1);
        let z = Docx::read(&dir.join("t2f_vec.docx")).unwrap();
        let names: Vec<&str> = z.entries.iter().map(|(n, _)| n.as_str()).collect();
        assert!(
            names.iter().any(|n| n.starts_with("word/media/") && n.ends_with(".svg"))
                && names.iter().any(|n| n.starts_with("word/media/") && n.ends_with(".png")),
            "{:?}",
            names
        );
        let doc = z.get_str("word/document.xml").unwrap();
        assert!(doc.contains("asvg:svgBlip"));
        assert_eq!(doc.matches("formula:v1:").count(), 4);
        assert!(doc.contains("<w:position w:val=\"-"), "{}", doc);
        let v = cmd_tex2formula(&cli_args(&[
            "--docx", &input.display().to_string(), "--out", &p("t2f_png.docx"), "--no-vector",
        ]))
        .unwrap();
        assert_eq!(v["vector"], false);
        let z = Docx::read(&dir.join("t2f_png.docx")).unwrap();
        assert!(png_only(&z));
        assert!(!z.get_str("word/document.xml").unwrap().contains("asvg:svgBlip"));
        let _ = fs::remove_dir_all(&dir);
    }
}
