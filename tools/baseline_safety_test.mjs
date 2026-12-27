// 行内基线安全逻辑测试（纯 Node，假 WPS 文档对象；不需要浏览器）
// 覆盖 bridges.js._applyBaseline：
//   1) 正常 WPS：只把公式所在单字符范围设成 -round(belowBaselinePt)，返回 true；
//   2) 异常 WPS（设图片范围却把整篇正文一起下沉）：探测到扩散 → 回滚正文为 0、返回 false；
//   3) sh.Range 异常（指向整篇）时忽略它，改用插入前光标位置的单字符范围；
//   4) 找不到单字符插图范围时啥也不设、返回 false；
//   5) 关闭基线（belowBaselinePt=0）直接跳过；行间公式同样按 belowBaselinePt 下移；
//   6) 整篇全变成 lower（Content 读回不是混合值）也能识别为扩散并回滚。
import fs from 'fs';

const SRC = 'E:/_workspace/_workspace/MathCraft/wps/addon/editor/bridges.js';
const fn = new Function('window', fs.readFileSync(SRC, 'utf8'));
const win = {};
fn(win);
const { WpsBridge } = win.FormulaBridges;

let failed = 0;
function check(cond, msg) {
  if (!cond) { failed++; console.log('FAIL:', msg); } else console.log('ok:', msg);
}

const IMG_START = 2, IMG_END = 3, DOC_END = 13;

/**
 * mode:
 *   clean      — 正常：设图片范围只改图片
 *   spill      — 设图片范围却把整篇正文一起改了，图片本身没被改（用户遇到的 WPS 行为）
 *   spillBoth  — 图片与正文一起改
 *   wholeOnly  — 假象：Content 读回永远等于 lower（验证 whole 检测分支）
 */
function makeEnv(mode, opts = {}) {
  const st = { globalPos: 0, imagePos: null };
  const isImg = (a, b) => a === IMG_START && b === IMG_END;
  const textPos = () => (st.imagePos !== null && st.imagePos === st.globalPos ? st.globalPos : st.globalPos);
  const contentPos = () => {
    if (mode === 'wholeOnly') return st.globalPos || 9999999;
    if (st.imagePos === null) return st.globalPos;
    return st.imagePos === st.globalPos ? st.globalPos : 9999999;
  };
  function range(a, b) {
    let len = b - a;
    const obj = {
      Start: a, End: b,
      get Text() { return len === 1 && isImg(a, b) ? '/' : '文'; }, // WPS 对图片 Range.Text 返回 "/"
      get InlineShapes() { return { Count: isImg(a, b) ? 1 : 0 }; },
    };
    obj.Font = {
      get Position() { return isImg(a, b) ? (st.imagePos === null ? 0 : st.imagePos) : textPos(); },
      set Position(v) {
        if (mode === 'denyImg' && isImg(a, b)) throw new Error('denied');
        if (isImg(a, b)) {
          if (mode === 'spill') { st.globalPos = v; return; }
          if (mode === 'spillBoth') { st.imagePos = v; st.globalPos = v; return; }
          st.imagePos = v;
        } else {
          st.globalPos = v;
        }
      },
    };
    return obj;
  }
  const doc = {
    Content: {
      End: DOC_END,
      Font: {
        get Position() { return contentPos(); },
        set Position(v) { st.globalPos = v; },
      },
    },
    Range(a, b) {
      if (opts.rangeThrows) throw new Error('range failed');
      if (opts.noObj && isImg(a, b)) {
        const r = range(a, b);
        // 模拟无法识别插图（InlineShapes 取不到、Text 是普通字符）
        r.InlineShapes = undefined;
        Object.defineProperty(r, 'Text', { get: () => 'x' });
        return r;
      }
      return range(a, b);
    },
  };
  const app = { ActiveDocument: doc, Selection: null };
  const bridge = new WpsBridge();
  bridge.app = app;
  const sh = { Range: opts.shRangeSpansAll ? { Start: 0, End: DOC_END } : { Start: IMG_START, End: IMG_END } };
  return { st, bridge, sh };
}

const f = { display: false, belowBaselinePt: 1.51 }; // -2
const fBig = { display: false, belowBaselinePt: 5.43 }; // -5
const origWarn = console.warn;
console.warn = () => {};
try {
  // 1) 正常
  let e = makeEnv('clean');
  let ok = await e.bridge._applyBaseline(e.sh, f, IMG_START);
  check(ok === true && e.st.imagePos === -2 && e.st.globalPos === 0, '正常 WPS：只下移公式(-2)，正文保持 0');

  // 2) 扩散（正文被下沉、图片没动）→ 应回滚并返回 false
  e = makeEnv('spill');
  ok = await e.bridge._applyBaseline(e.sh, fBig, IMG_START);
  check(ok === false && e.st.globalPos === 0 && e.st.imagePos === null, '异常 WPS 扩散：正文回滚为 0，放弃下移');

  // 3) sh.Range 指向整篇 → 忽略它，用 doc.Range(caret, caret+1)
  e = makeEnv('clean', { shRangeSpansAll: true });
  ok = await e.bridge._applyBaseline(e.sh, f, IMG_START);
  check(ok === true && e.st.imagePos === -2 && e.st.globalPos === 0, 'sh.Range 异常时改用插入点单字符范围');

  // 4) 识别不出插图 → 不动任何文字
  e = makeEnv('clean', { noObj: true, shRangeSpansAll: true });
  ok = await e.bridge._applyBaseline(e.sh, f, IMG_START);
  check(ok === false && e.st.imagePos === null && e.st.globalPos === 0, '找不到单字符插图范围：啥也不设');

  // 5) 关闭/跳过
  e = makeEnv('clean');
  check((await e.bridge._applyBaseline(e.sh, { display: false, belowBaselinePt: 0 }, IMG_START)) === false, 'belowBaselinePt=0 跳过');
  ok = await e.bridge._applyBaseline(e.sh, { display: true, belowBaselinePt: 5 }, IMG_START);
  check(ok === true && e.st.imagePos === -5 && e.st.globalPos === 0, 'display 行间同样按 below 下移（编号基线对齐）');

  // 6) 图片与正文一起被改（spillBoth）→ 探针/整篇检测到并回滚正文
  e = makeEnv('spillBoth');
  ok = await e.bridge._applyBaseline(e.sh, fBig, IMG_START);
  check(ok === false && e.st.globalPos === 0, '图片+正文一起被改：回滚正文为 0');

  // 7) 大公式 -5（-10 半磅）
  e = makeEnv('clean');
  ok = await e.bridge._applyBaseline(e.sh, fBig, IMG_START);
  check(ok === true && e.st.imagePos === -5 && e.st.globalPos === 0, '大公式：图片下移 -5pt');

  // 8) part-16 插入点不在 2 但 sh.Range=2-3 仍可用
  e = makeEnv('clean');
  ok = await e.bridge._applyBaseline(e.sh, f, 4);
  check(ok === true && e.st.imagePos === -2 && e.st.globalPos === 0, 'caret 不匹配时仍能通过 sh.Range(单字符插图) 落点');
} finally {
  console.warn = origWarn;
}
if (failed) { console.log('BASELINE SAFETY TEST FAILED:', failed); process.exit(1); }
console.log('BASELINE SAFETY TEST PASSED');
