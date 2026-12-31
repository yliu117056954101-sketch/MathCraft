// MathCraft MCP server 端到端测试（1.8.0）：启动 `mathcraft-cli.exe mcp`，按 MCP stdio 协议走
// initialize → notifications/initialized → tools/list → tools/call。
// 运行：node tools/mcp_test.mjs（需先 cargo build --offline -p mathcraft-cli；可用环境变量 MATHCRAFT_CLI 指定 exe）
import { spawn } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import crypto from "node:crypto";
import zlib from "node:zlib";
import { fileURLToPath } from "node:url";

const HERE = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.resolve(HERE, "..");
const EXE = process.env.MATHCRAFT_CLI || path.join(ROOT, "target", "debug", "mathcraft-cli.exe");
const WORK = fs.mkdtempSync(path.join(os.tmpdir(), "mc-mcp-"));
const PNG_SIG = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);

function fail(msg) {
  console.error("FAIL: " + msg);
  try { proc.kill(); } catch (e) {}
  try { fs.rmSync(WORK, { recursive: true, force: true }); } catch (e) {}
  process.exit(1);
}
const sha = (p) => crypto.createHash("sha256").update(fs.readFileSync(p)).digest("hex");
const eqPath = (a, b) => path.resolve(String(a)).toLowerCase() === path.resolve(String(b)).toLowerCase();

// 读取 docx（zip）条目：解析中央目录，支持 store/deflate，用于核对 SVG 矢量与 PNG 兜底
function zipEntries(buf) {
  let eocd = -1;
  for (let i = buf.length - 22; i >= Math.max(0, buf.length - 65557); i--) {
    if (buf.readUInt32LE(i) === 0x06054b50) { eocd = i; break; }
  }
  if (eocd < 0) throw new Error("zip 缺少 EOCD");
  const count = buf.readUInt16LE(eocd + 10);
  let p = buf.readUInt32LE(eocd + 16);
  const out = {};
  for (let k = 0; k < count; k++) {
    if (buf.readUInt32LE(p) !== 0x02014b50) throw new Error("zip 中央目录损坏");
    const method = buf.readUInt16LE(p + 10);
    const csize = buf.readUInt32LE(p + 20);
    const nlen = buf.readUInt16LE(p + 28);
    const elen = buf.readUInt16LE(p + 30);
    const clen = buf.readUInt16LE(p + 32);
    const lho = buf.readUInt32LE(p + 42);
    const name = buf.subarray(p + 46, p + 46 + nlen).toString("utf8");
    const lnlen = buf.readUInt16LE(lho + 26);
    const lelen = buf.readUInt16LE(lho + 28);
    const start = lho + 30 + lnlen + lelen;
    const data = buf.subarray(start, start + csize);
    out[name] = method === 0 ? Buffer.from(data) : zlib.inflateRawSync(data);
    p += 46 + nlen + elen + clen;
  }
  return out;
}
const hasSvgMedia = (z) => Object.keys(z).some((n) => n.startsWith("word/media/") && n.endsWith(".svg"));
const hasPngMedia = (z) => Object.keys(z).some((n) => n.startsWith("word/media/") && n.endsWith(".png"));

if (!fs.existsSync(EXE)) {
  console.error(`找不到 mathcraft-cli.exe（${EXE}）。先运行： cargo build --offline -p mathcraft-cli（或设置 MATHCRAFT_CLI）`);
  process.exit(2);
}

const proc = spawn(EXE, ["mcp"], { stdio: ["pipe", "pipe", "pipe"], windowsHide: true });
const stderrLog = [];
let outBuf = "";
let nextId = 1;
const pending = new Map();
const unexpected = [];

proc.stderr.setEncoding("utf8");
proc.stderr.on("data", (d) => stderrLog.push(String(d)));
proc.stdout.setEncoding("utf8");
proc.stdout.on("data", (chunk) => {
  outBuf += chunk;
  let idx;
  while ((idx = outBuf.indexOf("\n")) >= 0) {
    const line = outBuf.slice(0, idx).trim();
    outBuf = outBuf.slice(idx + 1);
    if (!line) continue;
    let msg;
    try { msg = JSON.parse(line); } catch (e) { unexpected.push({ badJson: line.slice(0, 200) }); continue; }
    if (msg.id != null && pending.has(msg.id)) {
      const p = pending.get(msg.id);
      pending.delete(msg.id);
      clearTimeout(p.timer);
      p.resolve(msg);
    } else {
      unexpected.push(msg);
    }
  }
});
proc.on("exit", (code, sig) => {
  for (const [, p] of pending) { clearTimeout(p.timer); p.reject(new Error(`mcp 进程提前退出 code=${code} sig=${sig} stderr=${stderrLog.join("")}`)); }
  pending.clear();
});

function rpc(method, params, timeoutMs = 30000) {
  const id = nextId++;
  return new Promise((resolve, reject) => {
    const timer = setTimeout(() => { pending.delete(id); reject(new Error(`MCP 响应超时：${method}`)); }, timeoutMs);
    pending.set(id, { resolve, reject, timer });
    proc.stdin.write(JSON.stringify({ jsonrpc: "2.0", id, method, params: params || {} }) + "\n");
  });
}
function notify(method, params) {
  proc.stdin.write(JSON.stringify({ jsonrpc: "2.0", method, params: params || {} }) + "\n");
}
function toolOk(resp, hint) {
  if (resp.error) fail(`${hint}: JSON-RPC 错误 ${JSON.stringify(resp.error)}`);
  if (!resp.result || resp.result.isError !== false) fail(`${hint}: 工具报错 ${JSON.stringify(resp.result)}`);
  const textItem = (resp.result.content || []).find((c) => c.type === "text");
  if (!textItem) fail(`${hint}: 缺少 text 内容`);
  try { return { json: JSON.parse(textItem.text), content: resp.result.content }; }
  catch (e) { fail(`${hint}: text 不是 JSON：${textItem.text.slice(0, 200)}`); }
}
function toolErr(resp, hint, needle) {
  if (resp.error) fail(`${hint}: 应为工具结果 isError=true，却返回 JSON-RPC 错误 ${JSON.stringify(resp.error)}`);
  if (!resp.result || resp.result.isError !== true) fail(`${hint}: 应报错 isError=true: ${JSON.stringify(resp.result)}`);
  const text = (resp.result.content || []).map((c) => c.text || "").join(" ");
  if (needle && !text.includes(needle)) fail(`${hint}: 错误信息应包含「${needle}」，实际：${text}`);
  return text;
}

try {
  // 1) initialize
  const init = await rpc("initialize", { protocolVersion: "2024-11-05", capabilities: {}, clientInfo: { name: "mcp-test", version: "1.0" } });
  if (init.error) fail("initialize 报错: " + JSON.stringify(init.error));
  if (init.result.serverInfo.name !== "mathcraft") fail("serverInfo.name 应为 mathcraft: " + JSON.stringify(init.result));
  if (init.result.protocolVersion !== "2024-11-05") fail("协议版本应回显 2024-11-05: " + JSON.stringify(init.result));
  if (!init.result.capabilities.tools) fail("capabilities.tools 缺失: " + JSON.stringify(init.result));
  notify("notifications/initialized");
  const ping = await rpc("ping", {});
  if (ping.error || !ping.result) fail("ping 失败: " + JSON.stringify(ping));
  if (unexpected.length) fail("通知不应有响应/不应有意外消息: " + JSON.stringify(unexpected));
  console.log("1) initialize → serverInfo=mathcraft/ping 正常；notifications/initialized 无响应");

  // 2) tools/list
  const tl = await rpc("tools/list", {});
  const tools = tl.result && tl.result.tools;
  if (!Array.isArray(tools)) fail("tools/list 无 tools 数组");
  const names = tools.map((t) => t.name);
  const wantNames = ["mathcraft_list", "mathcraft_check", "mathcraft_render", "mathcraft_number", "mathcraft_refs", "mathcraft_tex2formula"];
  if (JSON.stringify(names) !== JSON.stringify(wantNames)) fail("工具清单不符: " + JSON.stringify(names));
  for (const t of tools) {
    if (t.inputSchema.type !== "object" || !t.inputSchema.properties || t.inputSchema.additionalProperties !== false) fail("schema 不完整: " + t.name);
    if (!t.description || !t.description.length) fail("缺少描述: " + t.name);
  }
  const byName = Object.fromEntries(tools.map((t) => [t.name, t]));
  for (const n of ["mathcraft_list", "mathcraft_check", "mathcraft_number", "mathcraft_refs", "mathcraft_tex2formula"]) {
    if (!byName[n].inputSchema.required.includes("docx")) fail(`${n} 应要求 docx: ${JSON.stringify(byName[n].inputSchema.required)}`);
  }
  if (!byName.mathcraft_render.inputSchema.required.includes("latex")) fail("mathcraft_render 应要求 latex");
  for (const n of ["mathcraft_list", "mathcraft_check", "mathcraft_render"]) {
    if (byName[n].annotations?.readOnlyHint !== true) fail(`${n} 应标 readOnlyHint`);
  }
  for (const n of ["mathcraft_number", "mathcraft_refs", "mathcraft_tex2formula"]) {
    if (byName[n].annotations) fail(`${n} 是写入类，不应标 readOnlyHint`);
  }
  const vecProp = byName.mathcraft_tex2formula.inputSchema.properties.vector;
  if (!vecProp || vecProp.type !== "boolean" || vecProp.default !== true) fail("mathcraft_tex2formula.vector 应为 boolean/default true: " + JSON.stringify(vecProp));
  if (!byName.mathcraft_tex2formula.description.includes("SVG")) fail("tex2formula 描述应说明默认 SVG 矢量");
  console.log("2) tools/list：6 个工具与 schema（只读 3 个标 readOnlyHint；写入 3 个要求 docx、inPlace/out 明确；tex2formula.vector 默认 true）");

  // 3) render（PNG 写文件）
  const pngOut = path.join(WORK, "f1.png");
  let r = toolOk(await rpc("tools/call", { name: "mathcraft_render", arguments: { latex: "x^2+\\frac{1}{2}", display: true, out: pngOut } }), "render png");
  if (!r.json.ok || !eqPath(r.json.out, pngOut)) fail("render 返回路径不对: " + JSON.stringify(r.json));
  if (!(r.json.widthPx > 0 && r.json.heightPx > 0)) fail("render 尺寸异常: " + JSON.stringify(r.json));
  if (!fs.existsSync(pngOut)) fail("render 未写出文件");
  const pngBytes = fs.readFileSync(pngOut);
  if (!pngBytes.subarray(0, 8).equals(PNG_SIG)) fail("输出不是 PNG");
  console.log("3) mathcraft_render（PNG 到 out）：ok，PNG 文件已写出，尺寸 " + r.json.widthPx + "x" + r.json.heightPx);

  // 4) render（不带 out + returnImage：自动落临时目录并附带图片内容）
  const imgResp = await rpc("tools/call", { name: "mathcraft_render", arguments: { latex: "\\sqrt{a}", returnImage: true } });
  const imgOk = toolOk(imgResp, "render returnImage");
  const imgItem = imgOk.content.find((c) => c.type === "image");
  if (!imgItem || imgItem.mimeType !== "image/png" || !imgItem.data) fail("returnImage 未返回 image 内容: " + JSON.stringify(imgOk.content.map((c) => c.type)));
  const imgBuf = Buffer.from(imgItem.data, "base64");
  if (!imgBuf.subarray(0, 8).equals(PNG_SIG)) fail("image base64 不是 PNG");
  if (!fs.existsSync(imgOk.json.out)) fail("自动输出路径不存在: " + imgOk.json.out);
  try { fs.unlinkSync(imgOk.json.out); } catch (e) {}
  console.log("4) mathcraft_render（省略 out + returnImage=true）：临时文件 + image/png base64（" + imgBuf.length + " B）");

  // 5) render SVG
  const svgOut = path.join(WORK, "f2.svg");
  r = toolOk(await rpc("tools/call", { name: "mathcraft_render", arguments: { latex: "y=\\frac{1}{x}", format: "svg", out: svgOut } }), "render svg");
  if (!r.json.ok || !String(fs.readFileSync(svgOut, "utf8")).includes("<svg")) fail("SVG 内容不对");
  console.log("5) mathcraft_render（SVG）：ok，输出含 <svg>");

  // 6) 文档只读工具：list / check（用仓库夹具 base.docx 副本）
  const base = path.join(ROOT, "shots", "cli_test", "base.docx");
  if (!fs.existsSync(base)) fail("缺少夹具 " + base);
  const workDoc = path.join(WORK, "work.docx");
  fs.copyFileSync(base, workDoc);
  const workHash0 = sha(workDoc);
  r = toolOk(await rpc("tools/call", { name: "mathcraft_list", arguments: { docx: workDoc } }), "list");
  if (r.json.count !== 10 || !Array.isArray(r.json.formulas) || r.json.formulas[0].latex !== "x") fail("list 结果不符: count=" + r.json.count);
  const chk = toolOk(await rpc("tools/call", { name: "mathcraft_check", arguments: { docx: workDoc } }), "check");
  if (chk.json.formulaCount !== 10 || !chk.json.baseline || typeof chk.json.baseline.needsFix !== "number") fail("check 汇总不符: " + JSON.stringify(chk.json));
  if (chk.content.some((c) => c.type !== "text")) fail("check 应只返回文本汇总");
  console.log("6) mathcraft_list / mathcraft_check：10 个公式，baseline.needsFix=" + chk.json.baseline.needsFix);

  // 7) 写入保护：不给 out/inPlace 且非 dryRun → 工具报错；out 写副本不改原文件
  toolErr(await rpc("tools/call", { name: "mathcraft_number", arguments: { docx: workDoc } }), "number 无目标", "out");
  const numOut = path.join(WORK, "numbered.docx");
  r = toolOk(await rpc("tools/call", { name: "mathcraft_number", arguments: { docx: workDoc, out: numOut, paren: "zh", style: "continuous" } }), "number out");
  if (!r.json.ok || !fs.existsSync(numOut)) fail("number 未写出: " + JSON.stringify(r.json).slice(0, 300));
  if (typeof r.json.number !== "number") fail("number 返回缺少数量字段: " + JSON.stringify(r.json).slice(0, 300));
  if (!String(r.json.docx).toLowerCase().endsWith("numbered.docx")) fail("number 返回 docx 路径不对: " + JSON.stringify(r.json.docx));
  if (sha(workDoc) !== workHash0) fail("out 模式不应修改原文件");
  const lst2 = toolOk(await rpc("tools/call", { name: "mathcraft_list", arguments: { docx: numOut } }), "list numbered");
  if (lst2.json.count !== 10) fail("number 后公式数变化: " + lst2.json.count);
  console.log("7) mathcraft_number：未指定 out/inPlace 被拒绝并提示；out 写副本成功（原文件哈希未变，编号数 " + r.json.number + "）");

  // 8) dryRun 预检（不写盘）
  r = toolOk(await rpc("tools/call", { name: "mathcraft_number", arguments: { docx: workDoc, dryRun: true } }), "number dryRun");
  if (r.json.ok !== true || r.json.dryRun !== true) fail("dryRun 返回异常: " + JSON.stringify(r.json).slice(0, 200));
  console.log("8) mathcraft_number dryRun=true：仅预检，未写盘");

  // 9) inPlace=true 才覆盖原文档
  const ipDoc = path.join(WORK, "inplace.docx");
  fs.copyFileSync(workDoc, ipDoc);
  r = toolOk(await rpc("tools/call", { name: "mathcraft_number", arguments: { docx: ipDoc, inPlace: true } }), "number inPlace");
  if (!r.json.ok || !String(r.json.docx).toLowerCase().endsWith("inplace.docx")) fail("inPlace 返回异常: " + JSON.stringify(r.json).slice(0, 200));
  console.log("9) mathcraft_number inPlace=true：显式覆盖副本成功");

  // 10) refs + tex2formula（写副本 / dryRun）
  const refsOut = path.join(WORK, "refs.docx");
  r = toolOk(await rpc("tools/call", { name: "mathcraft_refs", arguments: { docx: workDoc, out: refsOut, paren: "zh" } }), "refs");
  if (!r.json.ok || !fs.existsSync(refsOut) || r.json.action !== "refs") fail("refs 结果异常: " + JSON.stringify(r.json).slice(0, 200));
  const t2f = toolOk(await rpc("tools/call", { name: "mathcraft_tex2formula", arguments: { docx: workDoc, dryRun: true } }), "tex2formula");
  if (!t2f.json.ok || t2f.json.action !== "tex2formula") fail("tex2formula 结果异常: " + JSON.stringify(t2f.json).slice(0, 200));
  if (t2f.json.vector !== true) fail("dryRun 也应报告默认 vector=true: " + JSON.stringify(t2f.json).slice(0, 200));
  if (sha(workDoc) !== workHash0) fail("只读/写副本操作后原文件被改了");
  console.log("10) mathcraft_refs（out 副本）与 mathcraft_tex2formula（dryRun，vector 默认 true）正常；原文件仍未被改");

  // 10b) 1.8.6：tex2formula 默认写 SVG + PNG 兜底；vector=false 只写 PNG；vector=true 兼容走 --vector
  const texIn = path.join(ROOT, "shots", "cli_test", "batch_texin.docx");
  if (!fs.existsSync(texIn)) fail("缺少夹具 " + texIn);
  const texVecOut = path.join(WORK, "t2f-vec.docx");
  const t2v = toolOk(await rpc("tools/call", { name: "mathcraft_tex2formula", arguments: { docx: texIn, out: texVecOut } }), "tex2formula default vector");
  if (t2v.json.vector !== true || t2v.json.converted !== 3) fail("tex2formula 默认应为矢量且转换 3 处: " + JSON.stringify(t2v.json).slice(0, 300));
  const zv = zipEntries(fs.readFileSync(texVecOut));
  const docV = zv["word/document.xml"].toString("utf8");
  if (!hasSvgMedia(zv)) fail("默认 tex2formula 未写入 SVG 媒体: " + Object.keys(zv).join(","));
  if (!hasPngMedia(zv)) fail("默认 tex2formula 缺少同名 PNG 兜底");
  if (!docV.includes("asvg:svgBlip") || !docV.includes("formula:v1:")) fail("默认 tex2formula 的 run 缺 svgBlip 或 formula:v1 alt");
  const texPngOut = path.join(WORK, "t2f-png.docx");
  const t2p = toolOk(await rpc("tools/call", { name: "mathcraft_tex2formula", arguments: { docx: texIn, out: texPngOut, vector: false } }), "tex2formula vector=false");
  if (t2p.json.vector !== false) fail("vector=false 应报告 vector=false: " + JSON.stringify(t2p.json).slice(0, 300));
  const zp = zipEntries(fs.readFileSync(texPngOut));
  const docP = zp["word/document.xml"].toString("utf8");
  if (hasSvgMedia(zp) || docP.includes("asvg:svgBlip")) fail("vector=false 不应写 SVG 媒体/svgBlip");
  if (!hasPngMedia(zp) || !docP.includes("formula:v1:")) fail("vector=false 仍应写 PNG 与 formula:v1 alt");
  const t2v2 = toolOk(await rpc("tools/call", { name: "mathcraft_tex2formula", arguments: { docx: texIn, out: path.join(WORK, "t2f-vec2.docx"), vector: true } }), "tex2formula vector=true");
  if (t2v2.json.vector !== true) fail("vector=true 应写矢量: " + JSON.stringify(t2v2.json).slice(0, 300));
  if (!hasSvgMedia(zipEntries(fs.readFileSync(path.join(WORK, "t2f-vec2.docx"))))) fail("vector=true 输出应有 SVG 媒体");
  console.log("10b) tex2formula：默认写 SVG+PNG（3 处）、vector=false 只写 PNG、vector=true 与默认一致");

  // 11) 错误路径：未知工具 → JSON-RPC -32602；缺文件/非法参数 → isError=true
  const unk = await rpc("tools/call", { name: "nope", arguments: {} });
  if (!unk.error || unk.error.code !== -32602) fail("未知工具应返回 -32602: " + JSON.stringify(unk));
  toolErr(await rpc("tools/call", { name: "mathcraft_list", arguments: { docx: path.join(WORK, "missing.docx") } }), "list 缺文件");
  toolErr(await rpc("tools/call", { name: "mathcraft_number", arguments: { docx: workDoc, out: path.join(WORK, "x.docx"), paren: "fr" } }), "非法 paren", "paren");
  console.log("11) 错误路径：未知工具 -32602；缺文件/非法枚举 isError=true 且信息可读");

  if (unexpected.length) fail("出现意外/多余消息: " + JSON.stringify(unexpected));
  proc.stdin.end();
  const code = await new Promise((resolve) => { proc.on("exit", resolve); setTimeout(() => resolve("timeout"), 5000); });
  if (code !== 0) fail("stdin 关闭后 mcp 应正常退出 0，实际: " + code);
  fs.rmSync(WORK, { recursive: true, force: true });
  console.log("MCP TEST PASSED");
} catch (e) {
  fail(e && e.stack ? e.stack : String(e));
}
