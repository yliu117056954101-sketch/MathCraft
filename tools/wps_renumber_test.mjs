// 外置编号扫描与重排（1.7.0）：用简化假文档验证 WpsBridge.planNumbering / applyNumbering 的
// 只动目标段落、按文档顺序编号、倒序写入、旧值校验与括号样式（不依赖真 WPS，不需要浏览器）
// 运行：node tools/wps_renumber_test.mjs
import fs from "node:fs";
import vm from "node:vm";
import assert from "node:assert/strict";

const metaCode = fs.readFileSync(new URL("../wps/addon/core/formula-meta.js", import.meta.url), "utf8");
const numCode = fs.readFileSync(new URL("../wps/addon/core/equation-number.js", import.meta.url), "utf8");
const bridgeCode = fs.readFileSync(new URL("../wps/addon/editor/bridges.js", import.meta.url), "utf8");

const TEXT_W = 595.3 - 72 - 72;

function makeFakeDoc(paras) {
  const list = paras.map((p, i) => ({
    id: i + 1, latex: p.latex, display: p.display !== false, fontSize: p.fontSize || 12,
    heightPt: p.heightPt || 30, external: p.external !== false,
    numText: p.numText != null ? p.numText : "", numPos: 0, numSize: 12,
  }));
  const posLog = [];
  const wpsRound = (v) => {
    const n = Number(v), s = n < 0 ? -1 : 1, a = Math.abs(n), fl = Math.floor(a), d = a - fl;
    const r = Math.abs(d - 0.5) < 1e-9 ? (fl % 2 === 0 ? fl : fl + 1) : Math.round(a);
    return s * r;
  };
  function layout() {
    let pos = 0;
    for (const p of list) {
      p._start = pos;
      if (p.external) {
        p._shapePos = pos + 1;
        p._tab2Pos = pos + 2;
        p._numStart = pos + 3;
        p._numEnd = pos + 3 + String(p.numText).length;
        p._end = p._numEnd + 1; // 段落标记
      } else {
        p._shapePos = pos;
        p._numStart = -1;
        p._numEnd = -1;
        p._end = pos + 2;
      }
      pos = p._end;
    }
    return pos;
  }
  let total = layout();
  function tabStops(p) {
    if (!p.external) return { Count: 0, Item() { return null; } };
    const stops = [
      { Position: TEXT_W / 2, Alignment: 1 },
      { Position: TEXT_W, Alignment: 2 },
    ];
    return { Count: stops.length, Item(i) { return stops[i - 1]; } };
  }
  function paraObj(p) {
    return {
      Format: { TabStops: tabStops(p) },
      ParagraphFormat: { TabStops: tabStops(p) },
      Range: {
        get Start() { return p._start; },
        get End() { return p._end; },
        get Text() { return p.external ? "\t\t" + p.numText + "\r" : "\r"; },
      },
    };
  }
  function rangeFor(a, b) {
    const p = list.find((x) => a >= x._start && b <= x._end) || null;
    const len = b - a;
    const isNum = !!p && p.external && a === p._numStart && b === p._numEnd;
    return {
      Start: a, End: b,
      get Text() {
        if (isNum) return p.numText;
        if (!p) return "";
        const off = a - p._start;
        if (len === 1) {
          if (p.external) {
            if (off === 0 || off === 2) return "\t";
            if (off === 1) return "/";
            if (off === p._end - p._start - 1) return "\r";
            return "?";
          }
          return off === 0 ? "/" : "\r";
        }
        // 非编号多字符范围（测试用不到精确文本）
        return "";
      },
      set Text(v) {
        if (isNum) {
          p.numText = String(v);
          total = layout();
        }
      },
      Font: {
        get Position() { return isNum ? p.numPos : 0; },
        set Position(v) {
          if (isNum) { const rv = wpsRound(v); p.numPos = rv; posLog.push(p.id + ":" + rv); }
        },
        get Size() { return isNum ? p.numSize : 12; },
        set Size(v) { if (isNum) p.numSize = v; },
      },
    };
  }
  const doc = {
    Name: "renum.docx", FullName: "C:\\docs\\renum.docx",
    PageSetup: { PageWidth: 595.3, LeftMargin: 72, RightMargin: 72 },
    Sections: { Item: () => ({ PageSetup: { PageWidth: 595.3, LeftMargin: 72, RightMargin: 72 } }) },
    get Content() { return { End: total, Font: { Position: 0 } }; },
    Range: rangeFor,
  };
  const shapes = list.map((p) => ({
    get Height() { return p.heightPt; },
    get AlternativeText() { return null; },
    get Descr() { return null; },
    get Range() {
      const para = paraObj(p);
      return {
        get Start() { return p._shapePos; },
        get End() { return p._shapePos + 1; },
        Font: { Position: 0 },
        Paragraphs: { Count: 1, Item: () => para },
      };
    },
  }));
  // alt 用公式元数据编码（shapeAlternativeText getter 需要运行时 FormulaMeta，用闭包写入）
  let FM = null;
  doc.InlineShapes = {
    get Count() { return list.length; },
    Item(i) { return shapes[i - 1] || null; },
  };
  return {
    doc, list, posLog,
    bindMeta(meta) {
      FM = meta;
      list.forEach((p, i) => {
        Object.defineProperty(shapes[i], "AlternativeText", {
          get() { return FM.encode({ latex: p.latex, fontSize: p.fontSize, display: p.display }); },
        });
      });
    },
    setNum(id, text) {
      const p = list.find((x) => x.id === id);
      p.numText = text;
      total = layout();
    },
  };
}

function makeBridge(doc) {
  const app = { ScreenUpdating: true, ActiveDocument: doc, Selection: null };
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
  return { bridge: new ctx.window.FormulaBridges.WpsBridge(), FormulaMeta: ctx.FormulaMeta };
}

const base = (key, latex, extra = {}) => ({ latex, display: true, heightPt: 30, fontSize: 12, ...extra });

// 1) 扫描与计划：命名按顺序、数字占位固定、非外置不参与、星号不参与
{
  const env = makeFakeDoc([
    base("a", "E=mc^2 \\tag{energy}", { numText: "(1)" }),
    base("b", "G=mg \\tag{8}", { numText: "(8)" }),
    base("c", "F=ma \\tag{force}", { numText: "(5)" }),
    base("d", "x=y \\tag{inlineOnly}", { external: false, numText: "" }),
    base("e", "z=w \\tag*{A}", { numText: "A" }),
    base("f", "P=UI \\tag{work}", { numText: "(自动)" }),
  ]);
  const { bridge, FormulaMeta } = makeBridge(env.doc);
  env.bindMeta(FormulaMeta);
  const plan = await bridge.planNumbering({ bracket: "en" });
  assert.equal(plan.ok, true, JSON.stringify(plan));
  assert.equal(plan.total, 4, "非星号且外置的 tag 共 4 个: " + JSON.stringify(plan.numbered));
  assert.equal(plan.nonExternal, 1, "行内/非外置的命名公式不参与");
  assert.deepEqual(JSON.parse(JSON.stringify(plan.changes.map((c) => [c.oldText, c.newText]))), [
    ["(5)", "(3)"],
    ["(自动)", "(4)"],
  ]);
  assert.equal(plan.names.energy, "1");
  assert.equal(plan.names.force, "3");
  assert.equal(plan.names.work, "4");
  console.log("1) 扫描：命名 (1)(3)(4)、数字 (8) 固定占位、非外置/星号不参与");

  const r = await bridge.applyNumbering(plan);
  assert.equal(r.ok, true);
  assert.equal(r.applied, 2, "只改 2 处变化: " + JSON.stringify(r));
  assert.equal(r.skipped, 0);
  assert.deepEqual(env.list.map((p) => p.numText), ["(1)", "(8)", "(3)", "", "A", "(4)"]);
  // 高度 30 → round(15−3.6)=11pt（整磅）
  assert.equal(env.list[2].numPos, 11);
  assert.equal(env.list[5].numPos, 11);
  assert.equal(env.list[0].numPos, 0, "已正确的编号不重写/不改位置");
  console.log("2) 应用：倒序只改 2 处编号文本，数字/非外置/星号原样，编号上移整磅 11pt");
}

// 3) 旧值校验：应用前该处编号被别人改了 → 跳过并给 warning，不覆盖
{
  const env = makeFakeDoc([
    base("a", "a \\tag{one}", { numText: "(1)" }),
    base("b", "b \\tag{two}", { numText: "(1)" }),
  ]);
  const { bridge, FormulaMeta } = makeBridge(env.doc);
  env.bindMeta(FormulaMeta);
  const plan = await bridge.planNumbering({ bracket: "en" });
  assert.equal(plan.changes.length, 1);
  env.setNum(2, "(77)");
  const r = await bridge.applyNumbering(plan);
  assert.equal(r.applied, 0);
  assert.equal(r.skipped, 1);
  assert.ok(r.warnings.some((w) => w.includes("已变化")), JSON.stringify(r.warnings));
  assert.equal(env.list[1].numText, "(77)", "不覆盖已变化的编号");
  console.log("3) 旧值校验：应用前编号变为 (77) → 跳过并告警，不覆盖");
}

// 4) 中文括号重排 + 重名提示
{
  const env = makeFakeDoc([
    base("a", "a \\tag{eq}", { numText: "(1)" }),
    base("b", "b \\tag{other}", { numText: "(2)" }),
    base("c", "c \\tag{eq}", { numText: "(3)" }),
  ]);
  const { bridge, FormulaMeta } = makeBridge(env.doc);
  env.bindMeta(FormulaMeta);
  const plan = await bridge.planNumbering({ bracket: "zh" });
  assert.equal(plan.total, 3);
  assert.ok(plan.duplicates.includes("eq"), "重名应提示: " + JSON.stringify(plan.duplicates));
  assert.equal(plan.changes.length, 3, "英文→中文括号全部改写");
  const r = await bridge.applyNumbering(plan);
  assert.equal(r.applied, 3);
  assert.deepEqual(env.list.map((p) => p.numText), ["（1）", "（2）", "（3）"]);
  console.log("4) 中文括号：全部改全角括号，重名 eq 被记录提示");
}

// 5) 没有编号公式 / 已是正确编号 → changes 为空（按钮显示「已是最新」）
{
  const env = makeFakeDoc([
    base("a", "a=1", { numText: "" }),
    base("b", "b=2 \\tag{one}", { numText: "(1)" }),
  ]);
  const { bridge, FormulaMeta } = makeBridge(env.doc);
  env.bindMeta(FormulaMeta);
  const plan = await bridge.planNumbering({ bracket: "en" });
  assert.equal(plan.total, 1);
  assert.equal(plan.changes.length, 0);
  console.log("5) 无 \\tag 的公式不计数；编号已是 (1) 时无变化");
}

console.log("WPS RENUMBER TEST PASSED");
