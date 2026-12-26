// 行间外置编号：假 WPS 验证制表位 / tab / 编号文本插入流程与回退条件（1.6.7 起；1.6.8 改 Range.InsertAfter）
// 运行：node tools/number_layout_test.mjs
import fs from "node:fs";
import vm from "node:vm";
import assert from "node:assert/strict";

const metaCode = fs.readFileSync(new URL("../wps/addon/core/formula-meta.js", import.meta.url), "utf8");
const numCode = fs.readFileSync(new URL("../wps/addon/core/equation-number.js", import.meta.url), "utf8");
const code = fs.readFileSync(new URL("../wps/addon/editor/bridges.js", import.meta.url), "utf8");

function makeEnv(opts = {}) {
  const log = [];
  const fontLog = [];
  const state = { paraText: opts.paraText != null ? opts.paraText : "\r", pos: 0 };
  let tailSetter = opts.tail || null;
  // 模拟 WPS 的 Font.Position 存储：按范围 [a,b] 记值；整磅取整（.5 银行家取整：10.5→10、11.5→12）
  const positions = new Map();
  const posLog = [];
  const shapeStarts = new Set();
  const wpsRound = (v) => {
    const n = Number(v);
    const s = n < 0 ? -1 : 1;
    const a = Math.abs(n);
    const fl = Math.floor(a);
    const d = a - fl;
    const r = Math.abs(d - 0.5) < 1e-9 ? (fl % 2 === 0 ? fl : fl + 1) : Math.round(a);
    return s * r;
  };
  const getPos = (a, b) => positions.get(a + ":" + b) || 0;
  const setPos = (a, b, v) => {
    const rv = wpsRound(v);
    positions.set(a + ":" + b, rv);
    posLog.push(a + ":" + b + ":" + rv);
    return rv;
  };
  const tabStops = opts.noTabs ? null : {
    stops: [],
    get Count() { return this.stops.length; },
    async ClearAll() { this.stops = []; log.push("tabStops.clearAll"); },
    async Add(pos, al) { this.stops.push({ Position: pos, Alignment: al }); log.push("tabStop.add:" + Number(pos).toFixed(2) + ":" + al); return { Position: pos, Alignment: al }; },
    Item(i) { return this.stops[i - 1]; },
  };
  const fmt = { Alignment: 3, TabStops: tabStops };
  const para = {
    Format: fmt,
    ParagraphFormat: fmt,
    Range: { get Text() { return state.paraText; }, Start: 0, get End() { return state.paraText.length; } },
  };
  const sel = {
    Range: { get Start() { return state.pos; }, get End() { return state.pos; }, Font: { Position: 0 } },
    Paragraphs: { Count: 1, Item: () => para },
    Font: { Size: 0 },
    async TypeText(txt) {
      if (opts.typeTextThrowsAfterFirst && state.pos > 0) throw new Error("TypeText rejected");
      log.push("typeText:" + JSON.stringify(txt));
      state.paraText = state.paraText.slice(0, state.paraText.length - 1) + txt + "\r";
      state.pos += txt.length;
    },
    async TypeBackspace() {
      log.push("typeBackspace");
      state.paraText = state.paraText.slice(0, -2) + "\r";
      state.pos = Math.max(0, state.pos - 1);
    },
    async Collapse() { log.push("collapse"); },
  };
  const mkRange = (a, b) => {
    const isShape = b - a === 1 && shapeStarts.has(a);
    const r = {
      a, b, _t: "",
      get Text() { return isShape ? "/" : this._t; },
      InlineShapes: { get Count() { return isShape ? 1 : 0; } },
      set Text(v) {
        if (opts.rangeTextThrows) throw new Error("Text setter unsupported");
        this._t = v;
        log.push("rangeTextSet:" + v);
      },
      Font: {
        get Position() { return getPos(a, b); },
        set Position(v) { setPos(a, b, v); },
        set Size(v) { fontLog.push([a, b, v]); },
        get Size() { return 0; },
      },
    };
    if (!opts.noRangeInsert) {
      r.InsertAfter = async (txt) => {
        if (opts.insertAfterThrows) throw new Error("InsertAfter failed");
        log.push("rangeInsertAfter:" + JSON.stringify(txt));
      };
    }
    return r;
  };
  const doc = {
    Name: "num.docx",
    FullName: "C:\\docs\\num.docx",
    PageSetup: opts.noPage ? null : { PageWidth: 595.3, LeftMargin: 72, RightMargin: 72 },
    Sections: { Item: () => ({ PageSetup: { PageWidth: 595.3, LeftMargin: 72, RightMargin: 72 } }) },
    Content: { End: 999, Font: { Position: 0 } },
    Range(a, b) {
      if (tailSetter && a === 5 && b === 8) return tailSetter;
      return mkRange(a, b);
    },
  };
  doc.InlineShapes = {
    async AddPicture(opt) {
      log.push("addPicture");
      if (opts.addThrows) throw new Error("AddPicture 失败");
      const start = state.pos;
      shapeStarts.add(start);
      return {
        Width: 20,
        Height: 30,
        Range: {
          Start: start, End: start + 1,
          Font: {
            get Position() { return getPos(start, start + 1); },
            set Position(v) { setPos(start, start + 1, v); },
          },
        },
        async Select() { log.push("select-shape"); },
        async Delete() { log.push("delete-shape"); shapeStarts.delete(start); },
      };
    },
  };
  const app = {
    ScreenUpdating: true,
    ActiveDocument: doc,
    Selection: sel,
  };
  return { app, doc, log, fontLog, state, tabStops, fmt, sel, positions, posLog, shapeStarts };
}

function makeBridge(env) {
  const ctx = {
    window: { wps: { WpsApplication: () => env.app } },
    console: { log: () => {}, info: () => {}, warn: () => {}, error: () => {} },
    TextEncoder, TextDecoder, btoa, atob,
    fetch: async () => ({ ok: false }),
  };
  vm.createContext(ctx);
  vm.runInContext(metaCode, ctx);
  vm.runInContext(numCode, ctx);
  vm.runInContext(code, ctx);
  return new ctx.window.FormulaBridges.WpsBridge();
}

const baseF = {
  latex: "x=a+b \\tag{1}",
  fontSize: 12,
  display: true,
  widthPt: 20,
  heightPt: 30,
  belowBaselinePt: 4,
  remoteUrl: "http://127.0.0.1:8799/tmp/x.png",
  numberTag: { text: "(1)", raw: "1", star: false },
};

// 1) 空段落 + 行间编号 → 制表位（居中/右对齐）+ tab + 图 + Range.InsertAfter 写 tab+编号
{
  const env = makeEnv();
  const bridge = makeBridge(env);
  const r = await bridge.insertFormula({ ...baseF });
  assert.equal(r.ok, true, "应插入成功: " + JSON.stringify(r));
  assert.equal(r.warning, undefined, "不应有 warning: " + JSON.stringify(r));
  const stops = env.tabStops.stops;
  assert.equal(stops.length, 2, "两个制表位");
  assert.equal(stops[0].Alignment, 1);
  assert.ok(Math.abs(stops[0].Position - (595.3 - 72 - 72) / 2) < 0.01, "居中 tab 位置: " + stops[0].Position);
  assert.equal(stops[1].Alignment, 2);
  assert.ok(Math.abs(stops[1].Position - (595.3 - 72 - 72)) < 0.01, "右对齐 tab 位置: " + stops[1].Position);
  assert.equal(env.fmt.Alignment, 0, "段落左对齐（让 tab 决定位置）");
  const seq = env.log.filter((x) => x.startsWith("tabStop.add") || x.startsWith("typeText") || x === "addPicture" || x.startsWith("rangeInsertAfter"));
  assert.deepEqual(seq, [
    "tabStop.add:225.65:1",
    "tabStop.add:451.30:2",
    'typeText:"\\t"',
    "addPicture",
    'rangeInsertAfter:"\\t(1)"',
  ], "调用序列: " + JSON.stringify(seq));
  // 编号字号按公式字号设置（范围=图后 (1)）；上移整磅：round(30/2 − 0.30×12) = 11pt（WPS 只存整磅）
  assert.deepEqual(env.fontLog, [[3, 6, 12]], "编号字号范围: " + JSON.stringify(env.fontLog));
  assert.deepEqual(env.posLog, ["3:6:11"], "编号上移应写 11pt 整磅、图不做基线位移: " + JSON.stringify(env.posLog));
  console.log("1) 空段落行间编号：制表位(225.65 居中 / 451.30 右对齐) + tab + 图(贴基线) + Range.InsertAfter(\\t(1)) + 字号 + 编号上移 11pt");
}

// 2) 段落非空 → 不改文档，回退图内编号
{
  const env = makeEnv({ paraText: "正文\r" });
  const bridge = makeBridge(env);
  const r = await bridge.insertFormula({ ...baseF });
  assert.equal(r.ok, false);
  assert.equal(r.fallbackInline, true);
  assert.equal(env.log.length, 0, "非空段落不应有任何改动: " + JSON.stringify(env.log));
  console.log("2) 段落非空：回退图内编号，未改动文档");
}

// 3) 取不到页面宽度 → 回退
{
  const env = makeEnv({ noPage: true });
  env.doc.Sections = { Item: () => ({ PageSetup: {} }) };
  const bridge = makeBridge(env);
  const r = await bridge.insertFormula({ ...baseF });
  assert.equal(r.ok, false);
  assert.equal(r.fallbackInline, true);
  assert.equal(env.log.length, 0);
  console.log("3) 取不到页面宽度：回退图内编号");
}

// 4) 无 TabStops 能力 → 回退
{
  const env = makeEnv({ noTabs: true });
  const bridge = makeBridge(env);
  const r = await bridge.insertFormula({ ...baseF });
  assert.equal(r.ok, false);
  assert.equal(r.fallbackInline, true);
  assert.equal(env.log.length, 0);
  console.log("4) 宿主无 TabStops：回退图内编号");
}

// 5) AddPicture 失败 → 回滚已插入的 tab 并回退
{
  const env = makeEnv({ addThrows: true });
  const bridge = makeBridge(env);
  const r = await bridge.insertFormula({ ...baseF });
  assert.equal(r.ok, false);
  assert.equal(r.fallbackInline, true);
  assert.ok(env.log.includes("typeBackspace"), "应回滚 tab: " + JSON.stringify(env.log));
  assert.equal(env.state.paraText, "\r", "段落应恢复为空");
  console.log("5) AddPicture 失败：回滚 tab、段落恢复为空并回退图内编号");
}

// 6) 普通公式（无 numberTag）仍走原插图流程
{
  const env = makeEnv();
  const bridge = makeBridge(env);
  const r = await bridge.insertFormula({ ...baseF, numberTag: null });
  assert.equal(r.ok, true);
  assert.ok(env.log.includes("addPicture") && !env.log.some((x) => x.startsWith("tabStop")));
  console.log("6) 无编号（numberTag=null）：仍走普通插图流程");
}

// 7) 替换：段落已有外置编号制表位 → 允许原地换图；否则回退图内编号
{
  const env = makeEnv();
  const bridge = makeBridge(env);
  await bridge._insertNumbered({ ...baseF });
  assert.equal(await bridge._canKeepNumberLayout(), true, "有制表位应识别为外置编号版式");
  console.log("7) 识别外置编号版式（居中+右对齐制表位）");

  const env2 = makeEnv();
  const bridge2 = makeBridge(env2);
  assert.equal(await bridge2._canKeepNumberLayout(), false, "无制表位不算编号版式");
  const rr = await bridge2.replaceFormula("wps-selection", { ...baseF, numberTag: { text: "(2)", raw: "2", star: false } });
  assert.equal(rr.ok, false);
  assert.equal(rr.fallbackInline, true);
  assert.equal(env2.log.length, 0, "回退时不应动文档");
  console.log("8) 旧式段落替换：回退图内编号，未改动文档");
}

// 9) 换图后同步图后编号文本
{
  const box = { _t: "\t(1)", get Text() { return this._t; }, set Text(v) { this._t = v; }, a: 5, b: 8, Font: { Position: 0 } };
  const env = makeEnv({ tail: box });
  const bridge = makeBridge(env);
  env.sel.Range = { Start: 5, End: 5, Font: { Position: 0 } };
  env.sel.Paragraphs = { Count: 1, Item: () => ({ Range: { Text: "\r", End: 9 } }) };
  const ok = await bridge._syncTrailingNumber({}, "(2)");
  assert.equal(ok, true);
  assert.equal(box.Text, "\t(2)", "编号文本应更新");
  const ok2 = await bridge._syncTrailingNumber({}, "(2)");
  assert.equal(ok2, true);
  assert.equal(box.Text, "\t(2)");
  console.log("9) 换图后图尾编号文本同步为 \\t(2)（同编号幂等）");
}

// 10) 段落文本空白但跨度>1（有空格/残留）→ 不当作空段落，回退
{
  const env = makeEnv({ paraText: " \r" });
  const bridge = makeBridge(env);
  const r = await bridge.insertFormula({ ...baseF });
  assert.equal(r.ok, false);
  assert.equal(r.fallbackInline, true);
  assert.equal(env.log.length, 0);
  console.log("10) 文本空白但段落跨度>1：回退图内编号（只认真正空段落）");
}

// 11) Range.InsertAfter 失败（Text 设置也不可用）→ 兜底走 Selection.Collapse+TypeText 仍写入编号
{
  const env = makeEnv({ insertAfterThrows: true, rangeTextThrows: true });
  const bridge = makeBridge(env);
  const r = await bridge.insertFormula({ ...baseF });
  assert.equal(r.ok, true, "应通过兜底成功: " + JSON.stringify(r));
  assert.equal(r.warning, undefined, "兜底成功不应 warning: " + JSON.stringify(r));
  assert.ok(env.log.includes('typeText:"\\t(1)"'), "兜底应 TypeText \\t(1): " + JSON.stringify(env.log));
  console.log("11) Range.InsertAfter 失败：兜底 Selection.Collapse+TypeText 写入 \\t(1) 成功");
}

// 12) Range 与 Selection 两条路都失败 → 明确 warning（含原因），不再静默
{
  const env = makeEnv({ insertAfterThrows: true, rangeTextThrows: true, typeTextThrowsAfterFirst: true });
  const bridge = makeBridge(env);
  const r = await bridge.insertFormula({ ...baseF });
  assert.equal(r.ok, true, "图已插入");
  assert.ok(r.warning && r.warning.includes("编号文字未写入") && r.warning.includes("RangeInsert") && r.warning.includes("Sel:"), "warning 应含原因: " + JSON.stringify(r));
  console.log("12) 两条路都失败：返回 warning 并带失败原因（方便用户反馈/排查）");
}

// 13) WPS 只存整磅：分式高 28.17pt → round(14.085−3.6)=10pt（不可写 10.5，否则 WPS 存 10 会被误判失败回滚）
{
  const env = makeEnv();
  const bridge = makeBridge(env);
  const r = await bridge.insertFormula({ ...baseF, heightPt: 28.17, belowBaselinePt: 11.21, numberTag: { text: "（12）", raw: "12", star: false } });
  assert.equal(r.ok, true);
  assert.deepEqual(env.posLog, ["3:7:10"], "28.17pt 图编号上移应为整磅 10: " + JSON.stringify(env.posLog));
  console.log("13) 中文括号 4 字符 + 分式图高 28.17pt：编号上移写整磅 10pt（4 字符范围 3..7，不写 10.5）");
}

// 14) 替换外置编号公式：新图贴基线；图后编号文本重写后必须补设字号与上移（tail.Text 会清掉旧 w:position）
{
  const env = makeEnv();
  const bridge = makeBridge(env);
  await bridge._insertNumbered({ ...baseF });
  assert.deepEqual(env.posLog, ["3:6:11"]);
  bridge._syncTrailingNumber = async () => true;
  const rr = await bridge.replaceFormula("wps-selection", { ...baseF, heightPt: 28.17, belowBaselinePt: 11.21, numberTag: { text: "(2)", raw: "2", star: false } });
  assert.equal(rr.ok, true, "替换应成功: " + JSON.stringify(rr));
  assert.equal(env.posLog[env.posLog.length - 1], "3:6:10", "替换后编号应按新图高重新上移 10pt: " + JSON.stringify(env.posLog));
  assert.ok(env.posLog.every((x) => !x.startsWith("1:2:")), "外置编号公式图不应做基线位移: " + JSON.stringify(env.posLog));
  console.log("14) 替换外置编号公式：新图不位移，编号按新图高重新上移 10pt");
}

console.log("NUMBER LAYOUT TEST PASSED");
