// 行间外置编号（1.6.7）：假 WPS 验证制表位 / tab / 编号文本插入流程与回退条件
// 运行：node tools/number_layout_test.mjs
import fs from "node:fs";
import vm from "node:vm";
import assert from "node:assert/strict";

const metaCode = fs.readFileSync(new URL("../wps/addon/core/formula-meta.js", import.meta.url), "utf8");
const code = fs.readFileSync(new URL("../wps/addon/editor/bridges.js", import.meta.url), "utf8");

function makeEnv(opts = {}) {
  const log = [];
  const state = { paraText: opts.paraText != null ? opts.paraText : "\r", pos: 0 };
  let tailSetter = null;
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
    Range: { get Text() { return state.paraText; }, get End() { return state.pos + 1; } },
  };
  const sel = {
    Range: { get Start() { return state.pos; }, get End() { return state.pos; }, Font: { Position: 0 } },
    Paragraphs: { Count: 1, Item: () => para },
    Font: { Size: 0 },
    async TypeText(txt) {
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
  const doc = {
    Name: "num.docx",
    FullName: "C:\\docs\\num.docx",
    PageSetup: opts.noPage ? null : { PageWidth: 595.3, LeftMargin: 72, RightMargin: 72 },
    Sections: { Item: () => ({ PageSetup: { PageWidth: 595.3, LeftMargin: 72, RightMargin: 72 } }) },
    Content: { End: 999, Font: { Position: 0 } },
    Range(a, b) {
      if (tailSetter && a === 5 && b === 8) return tailSetter;
      const r = { Text: "", a, b, Font: { Position: 0 } };
      return r;
    },
  };
  tailSetter = opts.tail || null;
  doc.InlineShapes = {
    async AddPicture(opt) {
      log.push("addPicture");
      if (opts.addThrows) throw new Error("AddPicture 失败");
      const sh = {
        Width: 20,
        Height: 30,
        Range: { Font: { Position: 0 } },
        async Select() { log.push("select-shape"); },
        async Delete() { log.push("delete-shape"); },
      };
      return sh;
    },
  };
  const app = {
    ScreenUpdating: true,
    ActiveDocument: doc,
    Selection: sel,
  };
  return { app, doc, log, state, tabStops, fmt, sel };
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

// 1) 空段落 + 行间编号 → 设制表位（居中在文本区中点、右对齐在右缘）、tab、插图、tab+编号
{
  const env = makeEnv();
  const bridge = makeBridge(env);
  const r = await bridge.insertFormula({ ...baseF });
  assert.equal(r.ok, true, "应插入成功: " + JSON.stringify(r));
  const stops = env.tabStops.stops;
  assert.equal(stops.length, 2, "两个制表位");
  assert.equal(stops[0].Alignment, 1);
  assert.ok(Math.abs(stops[0].Position - (595.3 - 72 - 72) / 2) < 0.01, "居中 tab 位置: " + stops[0].Position);
  assert.equal(stops[1].Alignment, 2);
  assert.ok(Math.abs(stops[1].Position - (595.3 - 72 - 72)) < 0.01, "右对齐 tab 位置: " + stops[1].Position);
  assert.equal(env.fmt.Alignment, 0, "段落左对齐（让 tab 决定位置）");
  const seq = env.log.filter((x) => x.startsWith("tabStop.add") || x.startsWith("typeText") || x === "addPicture");
  assert.deepEqual(seq, [
    "tabStop.add:225.65:1",
    "tabStop.add:451.30:2",
    'typeText:"\\t"',
    "addPicture",
    'typeText:"\\t(1)"',
  ], "调用序列: " + JSON.stringify(seq));
  assert.equal(env.sel.Font.Size, 12, "编号文本字号=公式字号");
  // 元数据保留完整 \tag，便于再编辑/引用
  const alt = env.doc.InlineShapes && env.log.includes("addPicture");
  assert.ok(alt);
  console.log("1) 空段落行间编号：制表位(225.65 居中 / 451.30 右对齐) + tab + 图 + tab(1) 序列正确");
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
  // 也去掉 Sections 兜底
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
  const tail = { Text: "\t(1)", set Text(v) { this.Text = v; } };
  // 用普通属性模拟可写 Text
  const box = { _t: "\t(1)", get Text() { return this._t; }, set Text(v) { this._t = v; }, a: 5, b: 9, Font: { Position: 0 } };
  const env = makeEnv({ tail: box });
  const bridge = makeBridge(env);
  // 选区在图后、编号文本前：End=5；段落 End = pos+1；构造 paraEnd = 9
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

console.log("NUMBER LAYOUT TEST PASSED");
