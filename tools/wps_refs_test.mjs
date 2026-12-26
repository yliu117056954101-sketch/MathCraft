// 正文引用书签（1.7.1）：简化假 WPS 文档验证 WpsBridge.insertReference / planReferences / applyReferences
// 只依赖 bridges.js + core（无需浏览器/真 WPS）。运行：node tools/wps_refs_test.mjs
import fs from "node:fs";
import vm from "node:vm";
import assert from "node:assert/strict";

const metaCode = fs.readFileSync(new URL("../wps/addon/core/formula-meta.js", import.meta.url), "utf8");
const numCode = fs.readFileSync(new URL("../wps/addon/core/equation-number.js", import.meta.url), "utf8");
const bridgeCode = fs.readFileSync(new URL("../wps/addon/editor/bridges.js", import.meta.url), "utf8");

function makeTextDoc(initial, opts = {}) {
  let content = String(initial || "");
  let caret = content.length;
  const bms = new Map();
  const log = [];
  function mkRange(a, b) {
    return {
      get Start() { return a; },
      get End() { return b; },
      get Text() { return content.slice(a, b); },
      set Text(v) {
        v = String(v);
        const delta = v.length - (b - a);
        for (const [nm, bm] of Array.from(bms.entries())) {
          if (bm.start >= a && bm.end <= b) bms.delete(nm);
          else if (bm.start >= b) { bm.start += delta; bm.end += delta; }
          else if (bm.end > a) {
            if (bm.start < a) bm.end = Math.max(bm.start, a);
            else { bm.start = a; bm.end = a + v.length; }
          }
        }
        content = content.slice(0, a) + v + content.slice(b);
        log.push(["setText", a, b, v]);
      },
    };
  }
  function wrapBm(name) {
    return {
      get Name() { return name; },
      get Range() {
        const b = bms.get(name);
        if (!b) throw new Error("bookmark deleted");
        return mkRange(b.start, b.end);
      },
      Delete() { bms.delete(name); },
    };
  }
  const Bookmarks = {
    get Count() { return bms.size; },
    Item(k) {
      if (typeof k === "number") {
        const arr = Array.from(bms.keys());
        if (k < 1 || k > arr.length) throw new Error("bad index");
        return wrapBm(arr[k - 1]);
      }
      if (!bms.has(k)) throw new Error("no bookmark");
      return wrapBm(k);
    },
    Add(name, range) {
      if (!/^[A-Za-z][A-Za-z0-9_]*$/.test(name)) throw new Error("bad bookmark name: " + name);
      if (bms.has(name)) throw new Error("duplicate bookmark: " + name);
      bms.set(name, { start: range.Start, end: range.End });
      log.push(["addBm", name, range.Start, range.End]);
      return wrapBm(name);
    },
  };
  const sel = {
    get Range() { return { Start: caret, End: caret }; },
    async TypeText(txt) {
      txt = String(txt);
      content = content.slice(0, caret) + txt + content.slice(caret);
      for (const bm of bms.values()) {
        if (bm.start >= caret) { bm.start += txt.length; bm.end += txt.length; }
      }
      caret += txt.length;
      log.push(["typeText", txt, caret]);
    },
    async Collapse(flag) { log.push(["collapse", flag]); },
  };
  const doc = {
    Name: "refs.docx", FullName: "C:\\docs\\refs.docx",
    Range: (a, b) => mkRange(a, b),
    get Content() { return { Text: content, End: content.length }; },
  };
  if (!opts.noBookmarks) doc.Bookmarks = Bookmarks;
  const app = { ScreenUpdating: true, ActiveDocument: doc, Selection: sel };
  return {
    app, doc,
    get content() { return content; },
    get caret() { return caret; },
    setCaret(p) { caret = p; },
    get bmNames() { return Array.from(bms.keys()); },
    bmText(name) { const b = bms.get(name); return b ? content.slice(b.start, b.end) : null; },
    bmPos(name) { const b = bms.get(name); return b ? [b.start, b.end] : null; },
    deleteBm(name) { bms.delete(name); },
    log,
  };
}

function makeBridge(doc) {
  const app = doc.app;
  const ctx = {
    window: { wps: { WpsApplication: () => app } },
    console: { log() {}, info() {}, warn() {}, error() {} },
    TextEncoder, TextDecoder, btoa, atob,
    fetch: async () => ({ ok: false }),
  };
  vm.createContext(ctx);
  vm.runInContext(metaCode, ctx);
  vm.runInContext(numCode, ctx);
  vm.runInContext(bridgeCode, ctx);
  const bridge = new ctx.window.FormulaBridges.WpsBridge();
  let names = {};
  bridge.planNumbering = async () => ({ ok: true, total: Object.keys(names).length, names: Object.assign({}, names), changes: [], duplicates: [] });
  bridge.setNames = (n) => { names = n; };
  return bridge;
}

// 1) 插入引用：正文文本 + 书签；同名重复插入用序号区分；有选区折叠到末尾不覆盖
{
  const env = makeTextDoc("由式 可得");
  env.setCaret(3); // "由式 |可得"
  const bridge = makeBridge(env);
  bridge.setNames({ energy: "1", force: "2" });
  let r = await bridge.insertReference({ type: "eq", name: "energy", text: "(1)" });
  assert.equal(r.ok, true, JSON.stringify(r));
  assert.equal(r.bookmark, "mc_e_1_energy");
  assert.equal(env.content, "由式 (1)可得");
  assert.equal(env.bmText("mc_e_1_energy"), "(1)");
  r = await bridge.insertReference({ type: "eq", name: "energy", text: "(1)" });
  assert.equal(r.bookmark, "mc_e_2_energy");
  r = await bridge.insertReference({ type: "ref", name: "force", text: "2" });
  assert.equal(r.bookmark, "mc_r_1_force");
  assert.equal(env.content, "由式 (1)(1)2可得");
  assert.deepEqual(env.bmNames.sort(), ["mc_e_1_energy", "mc_e_2_energy", "mc_r_1_force"].sort());
  assert.equal(env.bmText("mc_r_1_force"), "2");
  // 超长名字拒绝
  r = await bridge.insertReference({ type: "eq", name: "x".repeat(50), text: "(9)" });
  assert.equal(r.ok, false);
  assert.ok(r.message.includes("太长"), JSON.stringify(r));
  console.log("1) 插入引用：正文得到 (1)/(1)/2 + 三个书签（同名序号 mc_e_1_/mc_e_2_），超长名字拒绝");
}

// 2) 刷新引用：eq→(N)/(N)、ref→N；中文括号；倒序改写；书签重建并保持范围；旧值/缺失书签跳过
{
  const env = makeTextDoc("由式 可得");
  env.setCaret(3);
  const bridge = makeBridge(env);
  bridge.setNames({ energy: "1", force: "2" });
  await bridge.insertReference({ type: "eq", name: "energy", text: "(1)" });
  await bridge.insertReference({ type: "eq", name: "energy", text: "(1)" });
  await bridge.insertReference({ type: "ref", name: "force", text: "2" });
  bridge.setNames({ energy: "2", force: "3" });
  const plan = await bridge.planReferences({ bracket: "zh" });
  assert.equal(plan.ok, true);
  assert.equal(plan.total, 3);
  assert.equal(plan.unresolved.length, 0);
  assert.deepEqual(JSON.parse(JSON.stringify(plan.changes.map((c) => [c.name, c.type, c.oldText, c.newText]))), [
    ["force", "ref", "2", "3"],
    ["energy", "eq", "(1)", "（2）"],
    ["energy", "eq", "(1)", "（2）"],
  ]);
  const r = await bridge.applyReferences(plan);
  assert.equal(r.ok, true);
  assert.equal(r.applied, 3, JSON.stringify(r));
  assert.equal(r.skipped, 0);
  assert.equal(env.content, "由式 （2）（2）3可得");
  assert.equal(env.bmText("mc_e_1_energy"), "（2）");
  assert.equal(env.bmText("mc_e_2_energy"), "（2）");
  assert.equal(env.bmText("mc_r_1_force"), "3");
  assert.deepEqual(env.bmPos("mc_e_1_energy"), [3, 6]);
  assert.deepEqual(env.bmPos("mc_e_2_energy"), [6, 9]);
  assert.deepEqual(env.bmPos("mc_r_1_force"), [9, 10]);
  const sets = env.log.filter((x) => x[0] === "setText").map((x) => x[1]);
  assert.deepEqual(sets, [9, 6, 3], "倒序写入（9→6→3 字符位置）: " + JSON.stringify(sets));
  console.log("2) 刷新引用（中文括号）：(1)→（2）×2、2→3，倒序写入并重建书签范围");
}

// 3) 幂等 + 未解析名字 + 缺失书签跳过
{
  const env = makeTextDoc("见 与 及 ");
  env.setCaret(env.content.length);
  const bridge = makeBridge(env);
  bridge.setNames({ energy: "1" });
  await bridge.insertReference({ type: "eq", name: "energy", text: "(1)" });
  await bridge.insertReference({ type: "eq", name: "ghost", text: "(9)" });
  bridge.setNames({ energy: "5" });
  const plan = await bridge.planReferences({ bracket: "en" });
  assert.equal(plan.total, 2);
  assert.deepEqual(JSON.parse(JSON.stringify(plan.unresolved.map((u) => u.name))), ["ghost"]);
  assert.equal(plan.changes.length, 1, "只改可解析的 energy: " + JSON.stringify(plan.changes));
  env.deleteBm("mc_e_1_energy"); // 模拟应用前书签被删
  const r = await bridge.applyReferences(plan);
  assert.equal(r.applied, 0);
  assert.equal(r.skipped, 1);
  assert.ok(r.warnings.some((w) => w.includes("找不到引用书签")), JSON.stringify(r.warnings));
  assert.equal(env.content, "见 与 及 (1)(9)", "找不到书签不改正文");
  console.log("3) 未解析名字进 unresolved；应用前书签缺失→跳过并告警、不动正文");
}

// 4) refreshReferences 一步完成；无变化 applied=0
{
  const env = makeTextDoc("值 ");
  env.setCaret(env.content.length);
  const bridge = makeBridge(env);
  bridge.setNames({ energy: "1" });
  await bridge.insertReference({ type: "ref", name: "energy", text: "1" });
  bridge.setNames({ energy: "4" });
  const r1 = await bridge.refreshReferences({ bracket: "en" });
  assert.equal(r1.ok, true);
  assert.equal(r1.applied, 1);
  assert.equal(env.content, "值 4");
  const r2 = await bridge.refreshReferences({ bracket: "en" });
  assert.equal(r2.ok, true);
  assert.equal(r2.applied, 0);
  console.log("4) refreshReferences：1→4 一次完成，再刷 applied=0（幂等）");
}

// 5) 宿主无书签能力：文本仍插入但 warning；刷新返回不支持
{
  const env = makeTextDoc("文 ", { noBookmarks: true });
  env.setCaret(env.content.length);
  const bridge = makeBridge(env);
  const r = await bridge.insertReference({ type: "eq", name: "energy", text: "(1)" });
  assert.equal(r.ok, true, JSON.stringify(r));
  assert.ok(r.warning && r.warning.includes("书签"), JSON.stringify(r));
  assert.equal(env.content, "文 (1)");
  const p = await bridge.planReferences({ bracket: "en" });
  assert.equal(p.ok, false);
  assert.ok(p.message.includes("不支持书签"), JSON.stringify(p));
  console.log("5) 无书签环境：插入文本并提示不会自动更新；刷新返回「不支持书签」");
}

// 6) planReferences 可传入编号更新后的 names（1.7.6 合并更新预览用）
{
  const env = makeTextDoc("见 ");
  env.setCaret(env.content.length);
  const bridge = makeBridge(env);
  bridge.setNames({ energy: "1" });
  await bridge.insertReference({ type: "eq", name: "energy", text: "(1)" });
  const pNew = await bridge.planReferences({ bracket: "zh", names: { energy: "2" } });
  assert.equal(pNew.ok, true);
  assert.equal(pNew.changes.length, 1);
  assert.equal(pNew.changes[0].newText, "（2）");
  const pCur = await bridge.planReferences({ bracket: "zh" });
  assert.equal(pCur.changes.length, 1);
  assert.equal(pCur.changes[0].newText, "（1）", "不传 names 按当前编号");
  console.log("6) planReferences 支持传入编号更新后的 names：按新编号预览（（2）），不传则按当前编号（（1））");
}

console.log("WPS REFS TEST PASSED");
