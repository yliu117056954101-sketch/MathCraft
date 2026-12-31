//! MathCraft MCP server（1.8.0 起）：`mathcraft-cli mcp` 子命令。
//!
//! 通过 stdio 收发换行分隔的 JSON-RPC 2.0（MCP 规范，支持 initialize / tools/list / tools/call / ping）。
//! stdout 只写协议消息；日志/错误信息一律走 stderr。工具实现复用现有 mathcraft-cli 子命令（子进程调用），
//! 不重写渲染/编号/引用算法，也不改变原有 CLI 行为。

use base64::engine::general_purpose::STANDARD as B64;
use base64::Engine as _;
use serde_json::{json, Value};
use std::io::{self, BufRead, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

const PROTOCOL_VERSION: &str = "2024-11-05";
const SERVER_NAME: &str = "mathcraft";

/// 运行 MCP stdio 服务：逐行读取请求，返回响应；stdin 结束即退出。
pub fn serve() -> i32 {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut out = stdout.lock();
    for line in stdin.lock().lines() {
        let line = match line {
            Ok(l) => l,
            Err(_) => break,
        };
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let req: Value = match serde_json::from_str(trimmed) {
            Ok(v) => v,
            Err(e) => {
                let resp = err_resp(Value::Null, -32700, &format!("JSON 解析失败：{}", e));
                if write_msg(&mut out, &resp).is_err() {
                    break;
                }
                continue;
            }
        };
        if let Some(resp) = handle_request(&req) {
            if write_msg(&mut out, &resp).is_err() {
                break;
            }
        }
    }
    0
}

fn write_msg<W: Write>(w: &mut W, v: &Value) -> io::Result<()> {
    let s = serde_json::to_string(v).unwrap_or_else(|_| "{\"jsonrpc\":\"2.0\",\"error\":{\"code\":-32603,\"message\":\"序列化失败\"}}".to_string());
    w.write_all(s.as_bytes())?;
    w.write_all(b"\n")?;
    w.flush()
}

fn ok_resp(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

fn err_resp(id: Value, code: i64, msg: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": msg } })
}

/// 处理单条 JSON-RPC 消息：请求返回 Some(响应)，通知（无 id / notifications/*）返回 None。
pub fn handle_request(req: &Value) -> Option<Value> {
    let method = req.get("method").and_then(|m| m.as_str()).unwrap_or("");
    let id = req.get("id").cloned();
    if method.is_empty() {
        return id.map(|i| err_resp(i, -32600, "无效请求：缺少 method"));
    }
    if id.is_none() || method.starts_with("notifications/") {
        // 通知（notifications/initialized 等）：无需回复
        return None;
    }
    let id = id.unwrap();
    match method {
        "initialize" => {
            let requested = req
                .get("params")
                .and_then(|p| p.get("protocolVersion"))
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty())
                .unwrap_or(PROTOCOL_VERSION);
            Some(ok_resp(
                id,
                json!({
                    "protocolVersion": requested,
                    "capabilities": { "tools": { "listChanged": false } },
                    "serverInfo": { "name": SERVER_NAME, "version": env!("CARGO_PKG_VERSION") },
                    "instructions": "MathCraft 无窗口公式工具（直接读写 .docx，不启动 WPS）。只读工具：mathcraft_list / mathcraft_check / mathcraft_render；写入工具：mathcraft_number（编号重排）/ mathcraft_refs（刷新引用）/ mathcraft_tex2formula（正文 LaTeX 定界符转公式，默认写 SVG 矢量 + PNG 兜底，vector=false 只写 PNG）。写入工具默认只写 out 指定的新文件，只有显式 inPlace=true 才覆盖原文档；建议先对副本或先 dryRun=true 预检。"
                }),
            ))
        }
        "ping" => Some(ok_resp(id, json!({}))),
        "tools/list" => Some(ok_resp(id, json!({ "tools": tool_defs() }))),
        "tools/call" => {
            let name = req
                .get("params")
                .and_then(|p| p.get("name"))
                .and_then(|v| v.as_str())
                .unwrap_or("");
            if name.is_empty() {
                return Some(err_resp(id, -32602, "tools/call 缺少工具名"));
            }
            let args = req
                .get("params")
                .and_then(|p| p.get("arguments"))
                .cloned()
                .unwrap_or_else(|| json!({}));
            if !args.is_object() {
                return Some(err_resp(id, -32602, "tools/call 的 arguments 需为对象"));
            }
            let known = tool_defs().iter().any(|t| t.get("name").and_then(|v| v.as_str()) == Some(name));
            if !known {
                return Some(err_resp(id, -32602, &format!("未知工具：{}", name)));
            }
            let result = match call_tool(name, &args) {
                Ok(contents) => json!({ "content": contents, "isError": false }),
                Err(e) => json!({ "content": [{ "type": "text", "text": e }], "isError": true }),
            };
            Some(ok_resp(id, result))
        }
        other => Some(err_resp(id, -32601, &format!("不支持的方法：{}", other))),
    }
}

fn tool_schema(name: &str, desc: &str, props: Value, required: &[&str], read_only: bool) -> Value {
    let mut t = json!({
        "name": name,
        "description": desc,
        "inputSchema": {
            "type": "object",
            "properties": props,
            "required": required,
            "additionalProperties": false
        }
    });
    if read_only {
        t["annotations"] = json!({ "readOnlyHint": true });
    }
    t
}

/// 暴露给 MCP 客户端的工具清单（保持少而稳；都对应现有 CLI 子命令）。
pub fn tool_defs() -> Vec<Value> {
    let docx_prop = json!({ "type": "string", "description": ".docx 文件路径" });
    let out_prop = json!({ "type": "string", "description": "输出到的新 .docx 路径（与 inPlace 二选一；不填且非 inPlace 时仅 dryRun 可省略）" });
    let inplace_prop = json!({ "type": "boolean", "default": false, "description": "true=覆盖原文档（显式确认才写入原文件；建议先写 out 副本）" });
    let dry_prop = json!({ "type": "boolean", "default": false, "description": "true=仅预检不写盘" });
    vec![
        tool_schema(
            "mathcraft_list",
            "列出 .docx 里的 MathCraft 公式（LaTeX、字号、行内/行间、基线位置、是否外置编号段）并返回基线检查汇总。只读，不改文件。",
            json!({ "docx": docx_prop }),
            &["docx"],
            true,
        ),
        tool_schema(
            "mathcraft_check",
            "检查 .docx 的公式基线与结构（只读）：返回公式数量与 baseline 是否需要修复（缺/多 w:position 等）。",
            json!({ "docx": docx_prop }),
            &["docx"],
            true,
        ),
        tool_schema(
            "mathcraft_render",
            "把 LaTeX 渲染成公式图片（PNG 或 SVG），返回输出路径和尺寸。不填 out 时写到系统临时目录并返回路径；returnImage=true 时额外附带 PNG 的 base64 图片内容。",
            json!({
                "latex": { "type": "string", "description": "LaTeX 公式源码（不含外层定界符）" },
                "out": { "type": "string", "description": "输出图片路径（.png 或 .svg）；不填则自动写到临时目录" },
                "format": { "type": "string", "enum": ["png", "svg"], "default": "png" },
                "display": { "type": "boolean", "default": false, "description": "true=行间公式；false=行内公式" },
                "size": { "type": "number", "default": 12, "description": "字号（磅，5~96）" },
                "maxWidthEm": { "type": "number", "description": "可选：仅行间，按宽度（em）自动断行" },
                "returnImage": { "type": "boolean", "default": false, "description": "仅 PNG：在结果里附带 image/png base64 内容" }
            }),
            &["latex"],
            true,
        ),
        tool_schema(
            "mathcraft_number",
            "按文档顺序重排/写入行间公式编号（\\tag{名字} 自动取顺序号、\\tag{数字} 固定占位；默认外置编号并可中文/英文括号；可同时刷新正文引用）。写入类：默认写 out 新文件，只有 inPlace=true 才覆盖原文档；dryRun=true 仅预检。",
            json!({
                "docx": docx_prop,
                "out": out_prop,
                "inPlace": inplace_prop,
                "style": { "type": "string", "enum": ["continuous", "chapter", "section"], "default": "continuous", "description": "编号方式：连续 / 按章 / 按节（按 1/2 级标题数字）" },
                "sep": { "type": "string", "default": ".", "description": "分章编号分隔符（如 1.2 的 .）" },
                "start": { "type": "integer", "default": 1, "description": "起始编号" },
                "paren": { "type": "string", "enum": ["en", "zh"], "default": "en", "description": "编号括号：en=() / zh=（）" },
                "force": { "type": "boolean", "default": false, "description": "强制重排已有纯数字编号" },
                "updateRefs": { "type": "boolean", "default": false, "description": "同时刷新正文里 {ref:name}/{eqref:name} 引用" },
                "dryRun": dry_prop
            }),
            &["docx"],
            false,
        ),
        tool_schema(
            "mathcraft_refs",
            "按公式当前的 \\tag{编号/名字} 与 \\label{name} 刷新正文里的 {ref:name}/{eqref:name} 引用（只改正文引用文本）。写入类：默认写 out 新文件，inPlace=true 才覆盖；dryRun=true 仅预检。",
            json!({
                "docx": docx_prop,
                "out": out_prop,
                "inPlace": inplace_prop,
                "paren": { "type": "string", "enum": ["en", "zh"], "default": "en", "description": "eqref 括号：en=() / zh=（）" },
                "dryRun": dry_prop
            }),
            &["docx"],
            false,
        ),
        tool_schema(
            "mathcraft_tex2formula",
            "扫描 .docx 正文文本里的 LaTeX 定界符（$…$ / $$…$$ / \\(…\\) / \\[…\\]）批量转成公式图片。默认写 SVG 矢量（a:blip 内 asvg:svgBlip）+ 同名 PNG 兜底；vector=false 只写 PNG。写入类：默认写 out 新文件，inPlace=true 才覆盖；dryRun=true 仅预检。",
            json!({
                "docx": docx_prop,
                "out": out_prop,
                "inPlace": inplace_prop,
                "size": { "type": "number", "default": 12, "description": "字号（磅，5~96）" },
                "vector": { "type": "boolean", "default": true, "description": "true（默认）=写入 SVG 矢量 + PNG 兜底；false=只写 PNG（等价 CLI --no-vector）" },
                "dryRun": dry_prop
            }),
            &["docx"],
            false,
        ),
    ]
}

// ---------------- 参数读取 ----------------

fn get_str(args: &Value, key: &str) -> Option<String> {
    match args.get(key) {
        Some(Value::String(s)) if !s.trim().is_empty() => Some(s.trim().to_string()),
        _ => None,
    }
}

fn get_bool(args: &Value, key: &str) -> bool {
    match args.get(key) {
        Some(Value::Bool(b)) => *b,
        Some(Value::String(s)) => matches!(s.trim().to_ascii_lowercase().as_str(), "true" | "1" | "yes" | "on"),
        Some(Value::Number(n)) => n.as_f64().map(|v| v != 0.0).unwrap_or(false),
        _ => false,
    }
}

fn get_num_str(args: &Value, key: &str) -> Option<String> {
    match args.get(key) {
        Some(Value::Number(n)) => Some(n.to_string()),
        Some(Value::String(s)) if !s.trim().is_empty() => Some(s.trim().to_string()),
        _ => None,
    }
}

fn need_str(args: &Value, key: &str) -> Result<String, String> {
    get_str(args, key).ok_or_else(|| format!("缺少参数 {}（字符串）", key))
}

fn enum_arg(args: &Value, key: &str, allowed: &[&str], default: &str) -> Result<String, String> {
    match get_str(args, key) {
        None => Ok(default.to_string()),
        Some(v) => {
            if allowed.iter().any(|x| *x == v) {
                Ok(v)
            } else {
                Err(format!("参数 {} 只支持 {}，收到：{}", key, allowed.join(" / "), v))
            }
        }
    }
}

fn write_target_args(args: &Value, cli_args: &mut Vec<String>) -> Result<(), String> {
    let out = get_str(args, "out");
    let in_place = get_bool(args, "inPlace");
    let dry = get_bool(args, "dryRun");
    if out.is_some() && in_place {
        return Err("out 与 inPlace 只能二选一：写新文件用 out，覆盖原文档才用 inPlace=true".to_string());
    }
    if let Some(o) = out {
        cli_args.push("--out".to_string());
        cli_args.push(o);
    } else if in_place {
        cli_args.push("--in-place".to_string());
    } else if !dry {
        return Err("写入类工具需指定 out（输出到新文件）或 inPlace=true（覆盖原文档）；也可先 dryRun=true 预检".to_string());
    }
    if dry {
        cli_args.push("--dry-run".to_string());
    }
    Ok(())
}

/// 把 MCP 工具调用参数映射为现有 CLI 子命令参数（纯函数，便于单测）。
pub fn build_cli_args(name: &str, args: &Value) -> Result<Vec<String>, String> {
    let mut a: Vec<String> = Vec::new();
    match name {
        "mathcraft_list" | "mathcraft_check" => {
            a.push("list".into());
            a.push("--docx".into());
            a.push(need_str(args, "docx")?);
        }
        "mathcraft_render" => {
            let latex = need_str(args, "latex")?;
            let fmt = enum_arg(args, "format", &["png", "svg"], "png")?;
            let out = get_str(args, "out").unwrap_or_else(|| default_render_out(&fmt));
            a.push("render".into());
            a.push("--latex".into());
            a.push(latex);
            a.push("--out".into());
            a.push(out);
            if get_bool(args, "display") {
                a.push("--display".into());
            }
            if let Some(sz) = get_num_str(args, "size") {
                a.push("--size".into());
                a.push(sz);
            }
            if let Some(mw) = get_num_str(args, "maxWidthEm") {
                a.push("--max-width".into());
                a.push(mw);
            }
            if fmt == "svg" {
                a.push("--svg".into());
            }
        }
        "mathcraft_number" => {
            a.push("number".into());
            a.push("--docx".into());
            a.push(need_str(args, "docx")?);
            write_target_args(args, &mut a)?;
            a.push("--style".into());
            a.push(enum_arg(args, "style", &["continuous", "chapter", "section"], "continuous")?);
            if let Some(sep) = get_str(args, "sep") {
                a.push("--sep".into());
                a.push(sep);
            }
            if let Some(st) = get_num_str(args, "start") {
                a.push("--start".into());
                a.push(st);
            }
            a.push("--paren".into());
            a.push(enum_arg(args, "paren", &["en", "zh"], "en")?);
            if get_bool(args, "force") {
                a.push("--force".into());
            }
            if get_bool(args, "updateRefs") {
                a.push("--update-refs".into());
            }
        }
        "mathcraft_refs" => {
            a.push("refs".into());
            a.push("--docx".into());
            a.push(need_str(args, "docx")?);
            write_target_args(args, &mut a)?;
            a.push("--paren".into());
            a.push(enum_arg(args, "paren", &["en", "zh"], "en")?);
        }
        "mathcraft_tex2formula" => {
            a.push("tex2formula".into());
            a.push("--docx".into());
            a.push(need_str(args, "docx")?);
            write_target_args(args, &mut a)?;
            if let Some(sz) = get_num_str(args, "size") {
                a.push("--size".into());
                a.push(sz);
            }
            // 1.8.6 起 CLI 默认写 SVG + PNG 兜底；显式 vector=true/false 映射为 --vector / --no-vector
            if args.get("vector").is_some() {
                if get_bool(args, "vector") {
                    a.push("--vector".into());
                } else {
                    a.push("--no-vector".into());
                }
            }
        }
        _ => return Err(format!("未知工具：{}", name)),
    }
    Ok(a)
}

fn default_render_out(ext: &str) -> String {
    let ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join("mathcraft-mcp");
    let _ = std::fs::create_dir_all(&dir);
    dir.join(format!("render-{}-{}.{}", std::process::id(), ms, ext))
        .to_string_lossy()
        .to_string()
}

fn tool_text(s: &str) -> Value {
    json!({ "type": "text", "text": s })
}

fn pretty(v: &Value) -> String {
    serde_json::to_string_pretty(v).unwrap_or_else(|_| v.to_string())
}

/// 调用当前可执行文件的 CLI 子命令并解析 JSON 输出。
fn run_cli(args: &[String]) -> Result<Value, String> {
    let exe = std::env::current_exe().map_err(|e| format!("找不到当前程序路径：{}", e))?;
    let out = Command::new(&exe)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .map_err(|e| format!("调用 mathcraft-cli 失败：{}", e))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        let stdout = String::from_utf8_lossy(&out.stdout).trim().to_string();
        let msg = if !err.is_empty() {
            err
        } else if !stdout.is_empty() {
            stdout
        } else {
            format!("mathcraft-cli 退出码 {:?}", out.status.code())
        };
        return Err(msg);
    }
    let s = String::from_utf8_lossy(&out.stdout);
    serde_json::from_str(s.trim()).map_err(|e| format!("解析 CLI 输出失败：{}；原始输出：{}", e, s.trim()))
}

/// 执行工具调用，返回 MCP content 数组（text / image）。
fn call_tool(name: &str, args: &Value) -> Result<Vec<Value>, String> {
    let cli_args = build_cli_args(name, args)?;
    let v = run_cli(&cli_args)?;
    match name {
        "mathcraft_check" => {
            let summary = json!({
                "ok": true,
                "action": "check",
                "docx": v.get("docx").cloned().unwrap_or(Value::Null),
                "formulaCount": v.get("count").cloned().unwrap_or(Value::Null),
                "baseline": v.get("baseline").cloned().unwrap_or(Value::Null),
            });
            Ok(vec![tool_text(&pretty(&summary))])
        }
        "mathcraft_render" => {
            let mut contents = vec![tool_text(&pretty(&v))];
            let fmt = get_str(args, "format").unwrap_or_else(|| "png".to_string());
            if fmt != "svg" && get_bool(args, "returnImage") {
                let out = get_str(args, "out")
                    .or_else(|| v.get("out").and_then(|x| x.as_str()).map(|s| s.to_string()))
                    .ok_or_else(|| "CLI 未返回输出路径".to_string())?;
                let bytes = std::fs::read(Path::new(&out)).map_err(|e| format!("读取渲染结果 {} 失败：{}", out, e))?;
                contents.push(json!({
                    "type": "image",
                    "data": B64.encode(&bytes),
                    "mimeType": "image/png"
                }));
            }
            Ok(contents)
        }
        _ => Ok(vec![tool_text(&pretty(&v))]),
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    fn req(v: Value) -> Option<Value> {
        handle_request(&v)
    }

    #[test]
    fn mcp_initialize_and_protocol() {
        let r = req(json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26","clientInfo":{"name":"t","version":"0"}}})).unwrap();
        assert_eq!(r["jsonrpc"], "2.0");
        assert_eq!(r["id"], 1);
        assert_eq!(r["result"]["serverInfo"]["name"], "mathcraft");
        assert_eq!(r["result"]["protocolVersion"], "2025-03-26", "回显客户端请求的协议版本");
        assert!(r["result"]["capabilities"]["tools"].is_object());
        let d = req(json!({"jsonrpc":"2.0","id":2,"method":"initialize","params":{}})).unwrap();
        assert_eq!(d["result"]["protocolVersion"], PROTOCOL_VERSION);
        // 通知不回复
        assert!(req(json!({"jsonrpc":"2.0","method":"notifications/initialized"})).is_none());
        // ping
        let p = req(json!({"jsonrpc":"2.0","id":3,"method":"ping"})).unwrap();
        assert_eq!(p["result"], json!({}));
        // 未知方法
        let u = req(json!({"jsonrpc":"2.0","id":4,"method":"resources/list"})).unwrap();
        assert_eq!(u["error"]["code"], -32601);
    }

    #[test]
    fn mcp_tools_list_has_six_stable_tools() {
        let r = req(json!({"jsonrpc":"2.0","id":1,"method":"tools/list"})).unwrap();
        let tools = r["result"]["tools"].as_array().expect("tools array");
        let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
        assert_eq!(
            names,
            vec![
                "mathcraft_list", "mathcraft_check", "mathcraft_render",
                "mathcraft_number", "mathcraft_refs", "mathcraft_tex2formula"
            ]
        );
        for t in tools {
            assert!(t["description"].as_str().map(|s| !s.is_empty()).unwrap_or(false), "描述为空: {}", t["name"]);
            assert_eq!(t["inputSchema"]["type"], "object");
            assert_eq!(t["inputSchema"]["additionalProperties"], false);
            assert!(t["inputSchema"]["required"].is_array());
        }
        let render = tools.iter().find(|t| t["name"] == "mathcraft_render").unwrap();
        assert_eq!(render["annotations"]["readOnlyHint"], true);
        let num = tools.iter().find(|t| t["name"] == "mathcraft_number").unwrap();
        assert!(num["annotations"].is_null(), "写入工具不标 readOnlyHint");
        assert!(num["inputSchema"]["properties"]["inPlace"].is_object());
        // 1.8.6：tex2formula 默认写矢量；MCP Schema 暴露 vector（默认 true）
        let t2f = tools.iter().find(|t| t["name"] == "mathcraft_tex2formula").unwrap();
        assert_eq!(t2f["inputSchema"]["properties"]["vector"]["type"], "boolean");
        assert_eq!(t2f["inputSchema"]["properties"]["vector"]["default"], true);
        assert!(t2f["description"].as_str().unwrap().contains("SVG"));
    }

    #[test]
    fn mcp_tools_call_validation() {
        // 未知工具 → JSON-RPC -32602
        let r = req(json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"nope","arguments":{}}})).unwrap();
        assert_eq!(r["error"]["code"], -32602);
        // 缺工具名
        let r = req(json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"arguments":{}}})).unwrap();
        assert_eq!(r["error"]["code"], -32602);
        // arguments 非对象
        let r = req(json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"mathcraft_list","arguments":[]}})).unwrap();
        assert_eq!(r["error"]["code"], -32602);
    }

    #[test]
    fn mcp_build_args_render() {
        let a = build_cli_args("mathcraft_render", &json!({"latex":"x^2","out":"o.png"})).unwrap();
        assert_eq!(a, vec!["render", "--latex", "x^2", "--out", "o.png"]);
        let a = build_cli_args("mathcraft_render", &json!({"latex":"x","out":"o.svg","format":"svg","display":true,"size":14,"maxWidthEm":16})).unwrap();
        assert!(a.contains(&"--svg".to_string()));
        assert!(a.contains(&"--display".to_string()));
        assert!(a.contains(&"--max-width".to_string()));
        assert!(a.windows(2).any(|w| w == ["--size", "14"]));
        assert!(a.windows(2).any(|w| w == ["--max-width", "16"]));
        // 不填 out → 临时目录
        let a = build_cli_args("mathcraft_render", &json!({"latex":"x","format":"svg"})).unwrap();
        let oi = a.iter().position(|x| x == "--out").unwrap();
        assert!(a[oi + 1].ends_with(".svg"), "默认输出扩展名应随 format: {}", a[oi + 1]);
        // 非法 format
        let e = build_cli_args("mathcraft_render", &json!({"latex":"x","format":"gif"})).unwrap_err();
        assert!(e.contains("format"), "{}", e);
        // 缺 latex
        let e = build_cli_args("mathcraft_render", &json!({})).unwrap_err();
        assert!(e.contains("latex"), "{}", e);
    }

    #[test]
    fn mcp_build_args_write_guard_and_options() {
        // 写入类未指定 out/inPlace → 拒绝并说明
        let e = build_cli_args("mathcraft_number", &json!({"docx":"a.docx"})).unwrap_err();
        assert!(e.contains("out") && e.contains("inPlace"), "{}", e);
        // 明确 out → 只写新文件
        let a = build_cli_args("mathcraft_number", &json!({"docx":"a.docx","out":"b.docx"})).unwrap();
        assert_eq!(&a[..4], &["number", "--docx", "a.docx", "--out"]);
        assert!(a.contains(&"b.docx".to_string()));
        assert!(!a.contains(&"--in-place".to_string()));
        assert!(a.windows(2).any(|w| w == ["--paren", "en"]));
        assert!(a.windows(2).any(|w| w == ["--style", "continuous"]));
        // inPlace=true → 才允许覆盖原文档
        let a = build_cli_args("mathcraft_number", &json!({"docx":"a.docx","inPlace":true,"paren":"zh","style":"chapter","sep":"-","start":3,"force":true,"updateRefs":true})).unwrap();
        assert!(a.contains(&"--in-place".to_string()));
        assert!(!a.contains(&"--out".to_string()));
        assert!(a.windows(2).any(|w| w == ["--paren", "zh"]));
        assert!(a.windows(2).any(|w| w == ["--style", "chapter"]));
        assert!(a.windows(2).any(|w| w == ["--sep", "-"]));
        assert!(a.windows(2).any(|w| w == ["--start", "3"]));
        assert!(a.contains(&"--force".to_string()));
        assert!(a.contains(&"--update-refs".to_string()));
        // out 与 inPlace 冲突
        let e = build_cli_args("mathcraft_number", &json!({"docx":"a.docx","out":"b.docx","inPlace":true})).unwrap_err();
        assert!(e.contains("只能二选一"), "{}", e);
        // dryRun 可省略 out/inPlace
        let a = build_cli_args("mathcraft_number", &json!({"docx":"a.docx","dryRun":true})).unwrap();
        assert!(a.contains(&"--dry-run".to_string()));
        assert!(!a.contains(&"--out".to_string()) && !a.contains(&"--in-place".to_string()));
        // refs / tex2formula 默认参数
        let a = build_cli_args("mathcraft_refs", &json!({"docx":"a.docx","out":"b.docx","paren":"zh"})).unwrap();
        assert_eq!(&a[..4], &["refs", "--docx", "a.docx", "--out"]);
        assert!(a.windows(2).any(|w| w == ["--paren", "zh"]));
        let a = build_cli_args("mathcraft_tex2formula", &json!({"docx":"a.docx","out":"b.docx","size":11})).unwrap();
        assert_eq!(&a[..4], &["tex2formula", "--docx", "a.docx", "--out"]);
        assert!(a.windows(2).any(|w| w == ["--size", "11"]));
        // 1.8.6：不传 vector 时沿用 CLI 默认（不追加任何开关）；vector=true → --vector；false → --no-vector
        assert!(!a.contains(&"--vector".to_string()) && !a.contains(&"--no-vector".to_string()));
        let av = build_cli_args("mathcraft_tex2formula", &json!({"docx":"a.docx","out":"b.docx","vector":true})).unwrap();
        assert!(av.contains(&"--vector".to_string()) && !av.contains(&"--no-vector".to_string()));
        let ap = build_cli_args("mathcraft_tex2formula", &json!({"docx":"a.docx","out":"b.docx","vector":false})).unwrap();
        assert!(ap.contains(&"--no-vector".to_string()) && !ap.contains(&"--vector".to_string()));
        // list / check
        let a = build_cli_args("mathcraft_check", &json!({"docx":"a.docx"})).unwrap();
        assert_eq!(a, vec!["list", "--docx", "a.docx"]);
        // 非法枚举
        let e = build_cli_args("mathcraft_number", &json!({"docx":"a.docx","out":"b.docx","paren":"fr"})).unwrap_err();
        assert!(e.contains("paren"), "{}", e);
        let e = build_cli_args("mathcraft_number", &json!({"docx":"a.docx","out":"b.docx","style":"foo"})).unwrap_err();
        assert!(e.contains("style"), "{}", e);
    }
}
