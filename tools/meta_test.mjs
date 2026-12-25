// 公式元数据规范（formula:v1）与宿主适配层探测的单测（Node，无浏览器依赖）
// 运行：node tools/meta_test.mjs
import { createRequire } from "module";
import { fileURLToPath } from "url";
import path from "path";

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.resolve(__dirname, "..");
const require = createRequire(import.meta.url);

function fail(msg) {
  console.error("FAIL: " + msg);
  process.exit(1);
}
function ok(name) {
  console.log("ok: " + name);
}

const FormulaMeta = require(path.join(ROOT, "wps/addon/core/formula-meta.js"));
// host-api 是 UMD：require 时 root=globalThis；先用替身验证 detect/create
const MathCraftHost = require(path.join(ROOT, "wps/addon/core/host-api.js"));

// 1) 基本编码：前缀 + base64(UTF-8 JSON{latex,fontSize,display})，字段顺序固定
const sample = { latex: "\\frac{a}{b}+\\sqrt{x}", fontSize: 12, display: false };
const alt = FormulaMeta.encode(sample);
if (!alt.startsWith("formula:v1:")) fail("prefix: " + alt);
const raw = Buffer.from(alt.slice("formula:v1:".length), "base64").toString("utf8");
if (raw !== '{"latex":"\\\\frac{a}{b}+\\\\sqrt{x}","fontSize":12,"display":false}') fail("raw json/order: " + raw);
ok("encode: prefix + base64 + 字段顺序 latex→fontSize→display");

// 2) 往返
for (const m of [
  { latex: "x^2+y^2=z^2", fontSize: 10.5, display: true },
  { latex: "\\text{速度 }v=\\frac{s}{t}", fontSize: 14, display: false }, // 中文/UTF-8
  { latex: "\\begin{pmatrix}a&b\\\\c&d\\end{pmatrix}", fontSize: 12, display: true },
]) {
  const d = FormulaMeta.decode(FormulaMeta.encode(m));
  if (JSON.stringify(d) !== JSON.stringify(m)) fail("roundtrip: " + JSON.stringify(m) + " -> " + JSON.stringify(d));
}
ok("roundtrip: 含中文/矩阵/小数/行间往返一致");

// 3) 缺省值：fontSize 非法/缺失 → 12；display 缺失 → false
const d3 = FormulaMeta.decode(FormulaMeta.encode({ latex: "a", fontSize: 0, display: 1 }));
if (d3.fontSize !== 12 || d3.display !== true) fail("defaults: " + JSON.stringify(d3));
const d4 = FormulaMeta.decode(FormulaMeta.encode({ latex: "a" }));
if (d4.fontSize !== 12 || d4.display !== false) fail("defaults2: " + JSON.stringify(d4));
ok("defaults: fontSize 缺省 12、display 缺省 false");

// 4) 兼容：缺 fontSize/display 字段（旧数据/其它宿主所写）→ 默认值；未知字段忽略
const oldAlt = "formula:v1:" + Buffer.from(JSON.stringify({ latex: "x", future: { n: 1 } }), "utf8").toString("base64");
const d5 = FormulaMeta.decode(oldAlt);
if (!d5 || d5.latex !== "x" || d5.fontSize !== 12 || d5.display !== false) fail("compat old: " + JSON.stringify(d5));
ok("兼容：缺省字段补默认、未知字段忽略（向前兼容）");

// 5) 非法输入 → null
for (const bad of ["", null, undefined, 123, "formula:v2:AAAA", "formula:v1:!!!notbase64", "formula:v1:" + Buffer.from("{bad json").toString("base64"), "formula:v1:" + Buffer.from('{"fontSize":12}').toString("base64")]) {
  if (FormulaMeta.decode(bad) !== null) fail("invalid should be null: " + String(bad));
}
if (FormulaMeta.isFormulaAlt("plain alt") || !FormulaMeta.isFormulaAlt(alt)) fail("isFormulaAlt");
ok("非法输入（坏前缀/坏 base64/坏 JSON/缺 latex）→ null");

// 6) 与旧实现（bridges.js 里原来的“prefix + btoa(utf8)”）逐字节一致
function legacyEncode(meta) {
  return "formula:v1:" + Buffer.from(JSON.stringify(meta), "utf8").toString("base64");
}
for (const m of [{ latex: "a^2", fontSize: 12, display: false }, { latex: "\\alpha", fontSize: 9.5, display: true }]) {
  if (legacyEncode(m) !== FormulaMeta.encode(m)) fail("legacy mismatch: " + m.latex);
}
ok("与旧实现字节级一致（存量文档 formula:v1 照常可读）");

// 7) 宿主探测（各种 window 替身）
const host = MathCraftHost;
if (host.detect({ wps: { WpsApplication: () => ({}) } }) !== "wps") fail("detect wps(wpsapi)");
if (host.detect({ Application: {} }) !== "wps") fail("detect wps(Application)");
if (host.detect({ Word: { run: () => {} } }) !== "word") fail("detect word");
if (host.detect({ WordCraft: {} }) !== "wordcraft") fail("detect wordcraft");
if (host.detect({}) !== "mock") fail("detect mock");
ok("detect: wps（WpsApplication/Application）、word（Office.js Word.run）、wordcraft、mock");

// 8) create：未实现宿主抛错（含指引）；mock 用替身适配器可创建
try {
  host.create("word");
  fail("create('word') 应抛错");
} catch (e) {
  if (!String(e.message).includes("尚未实现")) fail("create word err msg: " + e.message);
}
MathCraftHost; // host-api 的 root 是模块内 root（globalThis）
globalThis.FormulaBridges = {
  MockBridge: class {
    constructor(cb) { this.name = "mock"; this.cb = cb; this.isMock = true; }
  },
};
const mock = host.create("mock", { onChange: () => {} });
if (!mock || mock.name !== "mock" || typeof mock.cb !== "function") fail("create mock");
ok("create: mock 可创建；未实现宿主（word/wordcraft）抛带指引的错误");

console.log("META/HOST TEST PASSED");
