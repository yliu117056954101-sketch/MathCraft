// 多文档标签回归测试：不依赖 WPS/浏览器，用假 Application 验证 WpsBridge 不缓存旧文档
// 运行：node tools/bridge_multidoc_test.mjs
import fs from "node:fs";
import vm from "node:vm";
import assert from "node:assert/strict";

const metaCode = fs.readFileSync(new URL("../wps/addon/core/formula-meta.js", import.meta.url), "utf8");
const code = fs.readFileSync(new URL("../wps/addon/editor/bridges.js", import.meta.url), "utf8");

function makeShape(doc, latex, size = 12, display = false) {
  const alt = "formula:v1:" + Buffer.from(JSON.stringify({ latex, fontSize: size, display }), "utf8").toString("base64");
  const sh = {
    AlternativeText: alt,
    Width: 20,
    Height: 10,
    Range: { Font: { Position: 0 } },
    _doc: doc,
    async Select() { doc.log.push("select-shape:" + latex); },
    async Delete() { doc.log.push("delete-shape:" + latex); },
  };
  return sh;
}

function makeDoc(name, shape) {
  const doc = {
    Name: name,
    FullName: "C:\\docs\\" + name,
    log: [],
    addCalls: [],
  };
  const selection = {
    Range: { _doc: name },
    InlineShapes: {
      Count: shape ? 1 : 0,
      async Item(i) { return i === 1 ? shape : null; },
    },
  };
  doc.selection = selection;
  doc.ActiveWindow = { Selection: selection };
  doc.InlineShapes = {
    async AddPicture(opt) {
      doc.addCalls.push(opt);
      const s = makeShape(doc, "inserted");
      s.Width = opt.Width;
      return s;
    },
  };
  if (name === "throwNoShape.docx") {
    doc.InlineShapes = null;
  }
  if (shape) shape._doc = doc;
  return doc;
}

const docA = makeDoc("A.docx", makeShape(null, "a_old"));
const docB = makeDoc("B.docx", makeShape(null, "b_live"));
docA.log = []; docB.log = [];

let active = docA;
const app = {
  ScreenUpdating: true,
  get ActiveDocument() { return active; },
  get Selection() { return active ? active.selection : null; },
};

const ctx = {
  window: { wps: { WpsApplication: () => app } },
  console,
  TextEncoder,
  TextDecoder,
  btoa,
  atob,
  fetch: async () => ({ ok: false }),
};
vm.createContext(ctx);
vm.runInContext(metaCode, ctx); // 宿主无关公共内核：FormulaMeta（bridges.js 依赖）
vm.runInContext(code, ctx);
const { WpsBridge } = ctx.window.FormulaBridges;

const f = {
  latex: "\\frac{a}{b}",
  fontSize: 12,
  display: false,
  widthPt: 30,
  heightPt: 12,
  belowBaselinePt: 2.2,
  remoteUrl: "http://127.0.0.1:8799/tmp/x.png",
};

const bridge = new WpsBridge();
assert.equal(bridge.getActiveDocKey(), docA.FullName, "初始活动文档应为 A");

// 1) 切到 B：读取选区必须实时取 B（而不是构造时缓存的 A）
active = docB;
const selB = await bridge.getSelectedFormula();
assert.equal(selB.latex, "b_live");
assert.equal(selB.docKey, docB.FullName);
assert.equal(bridge.getActiveDocKey(), docB.FullName);

// 2) 在 B 下插入：必须写进 B 且带 B 的 Range，A 完全不受影响
const r1 = await bridge.insertFormula(f);
assert.equal(r1.ok, true);
assert.equal(docB.addCalls.length, 1, "应只调用 B 的 AddPicture 一次");
assert.equal(docA.addCalls.length, 0, "A 不能被写入");
assert.equal(docB.addCalls[0].Range._doc, "B.docx", "Range 必须来自 B 文档选区");

// 3) ActiveDocument 变空：返回明确错误，不抛 Cannot read properties of null
active = null;
const r2 = await bridge.insertFormula(f);
assert.equal(r2.ok, false);
assert.match(r2.message, /没有活动的 WPS 文档/);
const r3 = await bridge.replaceFormula("wps-selection", f);
assert.equal(r3.ok, false);
assert.match(r3.message, /没有活动的 WPS 文档/);
assert.equal(await bridge.getSelectedFormula(), null);
assert.equal(bridge.getActiveDocKey(), "");

// 4) 活动文档 InlineShapes 取不到（null）：明确报错，不是 reading 'AddPicture'
const bad = makeDoc("throwNoShape.docx", null);
active = bad;
const r4 = await bridge.insertFormula(f);
assert.equal(r4.ok, false);
assert.match(r4.message, /InlineShapes\.AddPicture/);

// 5) AddPicture 带 Range 失败时不得退回不带 Range 的插入（否则会插到文档开头/错文档）
const docC = makeDoc("C.docx", null);
let calls = 0;
let callsWithoutRange = 0;
docC.InlineShapes = {
  async AddPicture(opt) {
    calls++;
    if (!opt.Range) callsWithoutRange++;
    throw new Error("simulated AddPicture failure");
  },
};
active = docC;
const r5 = await bridge.insertFormula(f);
assert.equal(r5.ok, false);
assert.match(r5.message, /simulated AddPicture failure/);
assert.ok(calls >= 1, "应尝试过 AddPicture");
assert.equal(callsWithoutRange, 0, "带 Range 失败后不得退回不带 Range 的插入");

// 6) 选区没有 Range：直接报清楚，不调用 AddPicture
const docD = makeDoc("D.docx", null);
docD.selection.Range = null;
docD.ActiveWindow.Selection = docD.selection;
active = docD;
const r6 = await bridge.insertFormula(f);
assert.equal(r6.ok, false);
assert.match(r6.message, /取不到当前文档选区/);
assert.equal(docD.addCalls.length, 0);

console.log("MULTI-DOC BRIDGE TESTS PASSED (6 cases)");
