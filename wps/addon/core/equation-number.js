// MathCraft 公共内核 · 公式编号规则（1.7.0 起；宿主无关：任务窗格 / 模拟文档 / 测试共用）
//
// 规则（稳妥版）：
//   - 行间公式 + 顶层 \tag{...} 且使用「外置编号」版式（公式居中、编号在右侧、制表位排版）时：
//       · \tag{energy}（非纯数字）= 命名编号：源码/alt 始终保留 \tag{energy}，文档里显示按顺序自动生成的编号；
//       · \tag{3}（纯数字）= 手动编号：显示 3（保持旧行为），仍占一个顺序位置；
//       · \tag*{...} = 字面标记（不加括号、不参与自动编号、不改写）；旧行为完全不变。
//   - 自动编号序号 = 文档顺序中所有「非星号 \tag」外置编号公式的位次（从 1 开始，连续）。
//   - 本模块只做纯计算（扫描结果 → 新编号文本），不碰文档、不碰源码。
(function (root, factory) {
  if (typeof module === "object" && module.exports) module.exports = factory();
  else root.MathCraftNumber = factory();
})(typeof globalThis !== "undefined" ? globalThis : this, function () {
  "use strict";

  /** 拆出顶层 \tag{...} / \tag*{...}：返回 { base, tag, star }（tag=null 表示无编号）。
   *  跳过花括号/环境内部的 \tag；逻辑与 1.6.7 起的编辑器实现一致。 */
  function splitTopTag(src) {
    src = String(src == null ? "" : src);
    let depth = 0, env = 0, i = 0;
    const n = src.length;
    const cuts = [];
    let tag = null, star = false;
    while (i < n) {
      const ch = src[i];
      if (ch === "\\" && i + 1 < n) {
        let j = i + 1;
        if (/[A-Za-z]/.test(src[j])) {
          while (j < n && /[A-Za-z]/.test(src[j])) j++;
          const name = src.slice(i + 1, j);
          if (name === "begin" && depth === 0) env++;
          else if (name === "end" && depth === 0 && env > 0) env--;
          else if (name === "tag" && depth === 0 && env === 0) {
            let k = j;
            let st = false;
            if (k < n && src[k] === "*") { st = true; k++; }
            while (k < n && (src[k] === " " || src[k] === "\t")) k++;
            if (k < n && src[k] === "{") {
              const start = k;
              let d = 0;
              while (k < n) {
                if (src[k] === "{") d++;
                else if (src[k] === "}") { d--; if (d === 0) { k++; break; } }
                k++;
              }
              if (k > start + 1 && src[k - 1] === "}") {
                const txt = src.slice(start + 1, k - 1).trim();
                if (txt) { tag = txt; star = st; }
                cuts.push([i, k]);
              }
            }
            i = k;
            continue;
          }
          i = j;
          continue;
        }
        i += 2;
        continue;
      }
      if (ch === "{") depth++;
      else if (ch === "}") depth--;
      i++;
    }
    if (!cuts.length) return { base: src, tag: null, star: false };
    let base = "";
    let pos = 0;
    for (const c of cuts) { base += src.slice(pos, c[0]); pos = c[1]; }
    base += src.slice(pos);
    return { base: base.trim(), tag: tag, star: star };
  }

  /** 纯数字（手动）编号：允许 3、1-1、1.2、1–1 这类；只要含一位数字且其余为数字或分隔符即算。
   *  与 CLI 的 is_numeric_tag 保持同一口径。 */
  function isNumericTag(tag) {
    const t = String(tag == null ? "" : tag).trim();
    if (!t) return false;
    let hasDigit = false;
    for (const ch of t) {
      if (ch >= "0" && ch <= "9") { hasDigit = true; continue; }
      if (".-_–—".indexOf(ch) >= 0) continue;
      return false;
    }
    return hasDigit;
  }

  /** 命名编号：非星号、非纯数字的 \tag{名字} */
  function isNamedTag(tag, star) {
    return !!tag && !star && !isNumericTag(tag);
  }

  function wrapNumber(text, bracket, star) {
    if (star) return String(text);
    return bracket === "zh" ? "（" + text + "）" : "(" + text + ")";
  }

  /** 从当前显示的编号文本里取出原始编号（去掉外层 () / （）），用于编辑已有命名编号公式时预览。 */
  function rawNumberText(display) {
    let t = String(display == null ? "" : display).trim();
    if (t.length >= 2) {
      const a = t[0], b = t[t.length - 1];
      if ((a === "(" && b === ")") || (a === "（" && b === "）")) t = t.slice(1, -1).trim();
    }
    return t;
  }

  /** 从公式 LaTeX 里找出所有 \label{name} */
  function parseLabels(latex) {
    const out = [];
    const src = String(latex == null ? "" : latex);
    const re = /\\label\{([^{}]+)\}/g;
    let m;
    while ((m = re.exec(src))) {
      const nm = m[1].trim();
      if (nm) out.push(nm);
    }
    return out;
  }

  // ---------- 引用书签（1.7.1 起）：用 WPS/Word 书签标记正文里的引用文本，刷新时只改这些书签范围 ----------
  // 书签名格式：mc_e_<编码> = (编号) 形式（eqref）、mc_r_<编码> = 纯编号（ref）；<编码> 把 [A-Za-z0-9] 直接保留，
  // 其余字符（含 _、:、中文等）写成 _x<十六进制>_；书签名总长上限 40。
  function encodeRefName(s) {
    let out = "";
    for (const ch of String(s == null ? "" : s)) {
      if (/[A-Za-z0-9]/.test(ch)) out += ch;
      else out += "_x" + ch.codePointAt(0).toString(16) + "_";
    }
    return out;
  }
  function encodeRefBookmark(type, name, seq) {
    const nm = String(name == null ? "" : name).trim();
    if (!nm) return null;
    const t = type === "ref" ? "r" : "e";
    const n = Math.max(1, Math.floor(Number(seq) || 1));
    const bm = "mc_" + t + "_" + n + "_" + encodeRefName(nm);
    return bm.length <= 40 ? bm : null;
  }
  function decodeRefBookmark(bmName) {
    const m = /^mc_([er])_(\d{1,4})_([A-Za-z0-9_x]+)$/.exec(String(bmName == null ? "" : bmName));
    if (!m) return null;
    const body = m[3];
    let out = "";
    let i = 0;
    while (i < body.length) {
      if (body[i] === "_") {
        const mm = /^_x([0-9a-fA-F]+)_/.exec(body.slice(i));
        if (!mm) return null;
        const cp = parseInt(mm[1], 16);
        if (!isFinite(cp) || cp <= 0 || cp > 0x10ffff) return null;
        try { out += String.fromCodePoint(cp); } catch (e) { return null; }
        i += mm[0].length;
      } else {
        out += body[i++];
      }
    }
    if (!out) return null;
    return { type: m[1] === "e" ? "eq" : "ref", name: out, seq: parseInt(m[2], 10) || 1 };
  }
  /** 引用的显示文本：eq → (编号) / （编号）；ref → 编号 */
  function refText(type, numberText, bracket) {
    if (type === "ref") return String(numberText);
    return wrapNumber(numberText, bracket, false);
  }

  /** 计算外置编号计划（纯函数）。
   *  @param items [{key, latex, text, heightPt, fontSize}]，必须按文档顺序排列，且只包含「外置编号版式」的公式；
   *  @param opts {bracket:"en"|"zh"}
   *  @returns {changes, numbered, total, names, duplicates}
   *    changes: [{key,index,oldText,newText,tag,named,name,display,heightPt,fontSize}]
   *    numbered: 全部非星号 \tag 记录（含未变化的）
   *    names: {名字: 当前显示编号字符串}（重名取第一个）
   *    duplicates: 重名列表
   */
  function planExternal(items, opts) {
    const bracket = opts && opts.bracket === "zh" ? "zh" : "en";
    const names = Object.create(null);
    const dupSeen = Object.create(null);
    const duplicates = [];
    const changes = [];
    const numbered = [];
    const addName = (nm, disp) => {
      if (Object.prototype.hasOwnProperty.call(names, nm)) {
        if (names[nm] !== disp && !dupSeen[nm]) { dupSeen[nm] = true; duplicates.push(nm); }
      } else {
        names[nm] = disp;
      }
    };
    let idx = 0;
    for (const it of items || []) {
      const tt = splitTopTag(String((it && it.latex) || ""));
      if (!tt.tag) continue;
      if (tt.star) continue; // 字面标记：不改、不计数
      idx += 1;
      const named = !isNumericTag(tt.tag);
      let display = tt.tag;
      if (named) {
        display = String(idx);
        addName(tt.tag, display);
      }
      // \label{name} 也可作引用名：与公式当前显示的编号绑定
      for (const lbl of parseLabels(tt.base)) addName(lbl, display);
      const newText = wrapNumber(display, bracket, false);
      const oldText = String(it.text == null ? "" : it.text);
      const rec = {
        key: it.key,
        index: idx,
        oldText: oldText,
        newText: newText,
        tag: tt.tag,
        named: named,
        name: named ? tt.tag : "",
        display: display,
        heightPt: Number(it.heightPt) || 0,
        fontSize: Number(it.fontSize) || 12,
      };
      numbered.push(rec);
      if (newText !== oldText) changes.push(rec);
    }
    return { changes: changes, numbered: numbered, total: idx, names: names, duplicates: duplicates };
  }

  return {
    splitTopTag: splitTopTag,
    isNumericTag: isNumericTag,
    isNamedTag: isNamedTag,
    wrapNumber: wrapNumber,
    rawNumberText: rawNumberText,
    parseLabels: parseLabels,
    encodeRefBookmark: encodeRefBookmark,
    decodeRefBookmark: decodeRefBookmark,
    refText: refText,
    planExternal: planExternal,
  };
});
