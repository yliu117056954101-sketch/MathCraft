// 「跟随段落字号」取字号逻辑测试（纯 Node，假 WPS 对象；不需要浏览器/WPS）
// 覆盖 bridges.js.WpsBridge.getContextFontSize：
//   1) 光标/选区文字字号统一 → 直接返回（支持 10.5pt 五号带小数）
//   2) 混合选区 Range.Font.Size = wdUndefined(9999999) → 取选区首字符字号
//   3) 光标前是图片/读不到 → 退到光标后字符
//   4) 字符都读不到 → 退到所在段落范围字号
//   5) 段落范围也混合 → 退到段落样式字号
//   6) 无文档/无选区 → null
import fs from 'node:fs';

const SRC = 'E:/_workspace/_workspace/MathCraft/wps/addon/editor/bridges.js';
const fn = new Function('window', fs.readFileSync(SRC, 'utf8'));
const win = {};
fn(win);
const { WpsBridge } = win.FormulaBridges;

let failed = 0;
function check(cond, msg) {
  if (!cond) { failed++; console.log('FAIL:', msg); } else console.log('ok:', msg);
}

function mkRange(start, end, fontSize, extra = {}) {
  const r = {
    Start: start,
    End: end,
    Font: { Size: fontSize },
    Paragraphs: extra.paragraphs || { Count: 0 },
  };
  return r;
}

function mkBridge(opts) {
  const doc = opts.doc === null ? null : opts.doc;
  const sel = opts.sel === null ? null : { Range: opts.sel };
  const app = {
    ActiveDocument: doc,
    ActiveWindow: doc ? { Document: doc, Selection: sel } : null,
    Selection: sel,
  };
  return new WpsBridge({ ActiveDocument: doc, ActiveWindow: { Document: doc }, Selection: sel });
}

async function run() {
  // 1) 统一字号（含 10.5pt）
  {
    const sel = mkRange(5, 5, 14);
    const doc = { Name: 'a.docx', FullName: 'C:\\a.docx', Content: { End: 50 }, Range: () => mkRange(0, 0, 0) };
    const b = mkBridge({ doc, sel });
    b.app = { ActiveDocument: doc, ActiveWindow: { Document: doc }, Selection: { Range: sel } };
    const r = await b.getContextFontSize();
    check(r && r.size === 14 && r.docKey === 'C:\\a.docx', '光标处 14pt → 返回 14');
  }
  {
    const sel = mkRange(3, 8, 10.5);
    const doc = { Name: 'b.docx', FullName: 'C:\\b.docx', Content: { End: 50 }, Range: () => mkRange(0, 0, 0) };
    const b = mkBridge({ doc, sel });
    b.app = { ActiveDocument: doc, ActiveWindow: { Document: doc }, Selection: { Range: sel } };
    const r = await b.getContextFontSize();
    check(r && r.size === 10.5, '选中五号文字 10.5pt → 保留 1 位小数 10.5');
  }

  // 2) 混合选区：Range.Font.Size=9999999 → 取首字符
  {
    const sel = mkRange(10, 20, 9999999);
    const doc = {
      Name: 'c.docx', FullName: 'C:\\c.docx', Content: { End: 60 },
      Range(a, b) { return a === 10 && b === 11 ? mkRange(a, b, 16) : mkRange(a, b, 0); },
    };
    const b = mkBridge({ doc, sel });
    b.app = { ActiveDocument: doc, ActiveWindow: { Document: doc }, Selection: { Range: sel } };
    const r = await b.getContextFontSize();
    check(r && r.size === 16, '混合选区退到选区首字符字号 16');
  }

  // 3) 光标前是图片读不到 → 光标后字符
  {
    const sel = mkRange(8, 8, 0);
    const doc = {
      Name: 'd.docx', FullName: 'C:\\d.docx', Content: { End: 60 },
      Range(a, b) { return a === 8 && b === 9 ? mkRange(a, b, 12) : mkRange(a, b, 9999999); },
    };
    const b = mkBridge({ doc, sel });
    b.app = { ActiveDocument: doc, ActiveWindow: { Document: doc }, Selection: { Range: sel } };
    const r = await b.getContextFontSize();
    check(r && r.size === 12, '光标前读不到 → 退到光标后字符 12');
  }

  // 4) 字符读不到 → 所在段落字号
  {
    const sel = mkRange(8, 8, 9999999);
    const para = { Range: mkRange(0, 30, 18), Style: { Font: { Size: 22 } } };
    sel.Paragraphs = { Count: 1, Item: () => para };
    const doc = {
      Name: 'e.docx', FullName: 'C:\\e.docx', Content: { End: 60 },
      Range(a, b) { return mkRange(a, b, 9999999); },
    };
    const b = mkBridge({ doc, sel });
    b.app = { ActiveDocument: doc, ActiveWindow: { Document: doc }, Selection: { Range: sel } };
    const r = await b.getContextFontSize();
    check(r && r.size === 18, '字符都读不到 → 退到段落的字号 18');
  }

  // 5) 段落也混合 → 段落样式字号
  {
    const sel = mkRange(8, 8, 9999999);
    const para = { Range: mkRange(0, 30, 9999999), Style: { Font: { Size: 22 } } };
    sel.Paragraphs = { Count: 1, Item: () => para };
    const doc = {
      Name: 'f.docx', FullName: 'C:\\f.docx', Content: { End: 60 },
      Range(a, b) { return mkRange(a, b, 0); },
    };
    const b = mkBridge({ doc, sel });
    b.app = { ActiveDocument: doc, ActiveWindow: { Document: doc }, Selection: { Range: sel } };
    const r = await b.getContextFontSize();
    check(r && r.size === 22, '段落混合 → 退到段落样式字号 22');
  }

  // 6) 无文档/无选区 → null
  {
    const b = mkBridge({ doc: null, sel: null });
    b.app = { ActiveDocument: null, Selection: null, ActiveWindow: null };
    const r = await b.getContextFontSize();
    check(r === null, '无文档 → null');
  }
  {
    const doc = { Name: 'g.docx', FullName: 'C:\\g.docx', Content: { End: 10 }, Range: () => mkRange(0, 0, 0) };
    const b = mkBridge({ doc, sel: null });
    b.app = { ActiveDocument: doc, Selection: null, ActiveWindow: null };
    const r = await b.getContextFontSize();
    check(r === null, '无选区 → null');
  }

  if (failed) {
    console.log(`FONT FOLLOW TEST FAILED (${failed})`);
    process.exit(1);
  }
  console.log('FONT FOLLOW TEST PASSED');
}

run();
