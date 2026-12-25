// MathCraft 公共内核 · 公式元数据规范 v1（宿主无关：WPS 加载项 / 未来 Word、WordCraft 外壳 / CLI 共用）
//
// 公式图片的替代文字（WPS: AlternativeText/descr/title；Word: alt text；docx: wp:docPr/@descr）写：
//   formula:v1:<base64(UTF-8 JSON)>
//
// JSON 字段（v1）：
//   latex    string   必填 —— 公式的 LaTeX 源码（规范化后的源码；解码端要求 typeof === "string"）
//   fontSize number   可选 —— 公式字号（pt，保留 1 位小数；缺省 12）
//   display  boolean  可选 —— true=行间公式，false=行内公式（缺省 false）
//
// 约定：
//   - base64 为标准 base64（含 '=' 填充），内容为 UTF-8 JSON；JSON 用紧凑格式（无空格）。
//   - 写入端字段顺序固定为 latex → fontSize → display（与 CLI `formula_alt` 一致，旧 bridges.js 也是如此）。
//   - 读取端必须忽略未知字段（向前兼容）；未来新增字段（如编号/引用）只增不改，仍可用 v1 前缀。
//   - 兼容：alt 不是 formula:v1: 开头、base64/JSON 解析失败、缺 latex 时 decode 返回 null。
//   - CLI（cli/src/main.rs 的 formula_alt / parse_formula_alt）与本文件保持同一格式；
//     tools/meta_test.mjs 对编解码与兼容性做单测。
(function (root, factory) {
  if (typeof module === "object" && module.exports) module.exports = factory();
  else root.FormulaMeta = factory();
})(typeof globalThis !== "undefined" ? globalThis : (typeof self !== "undefined" ? self : this), function () {
  "use strict";

  var PREFIX = "formula:v1:";
  var DEFAULT_FONT_SIZE = 12;
  var enc = typeof TextEncoder !== "undefined" ? new TextEncoder() : null;
  var dec = typeof TextDecoder !== "undefined" ? new TextDecoder() : null;

  function b64Utf8(str) {
    var bytes = enc.encode(str);
    var bin = "";
    for (var i = 0; i < bytes.length; i++) bin += String.fromCharCode(bytes[i]);
    return btoa(bin);
  }
  function unb64Utf8(b64) {
    var bin = atob(b64);
    var bytes = new Uint8Array(bin.length);
    for (var i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
    return dec.decode(bytes);
  }

  /** 规范化：缺省值与容错（fontSize 非正/非法按 12；不合法 latex 变空串） */
  function normalize(meta) {
    var m = meta || {};
    var fontSize = Math.round((Number(m.fontSize) || DEFAULT_FONT_SIZE) * 10) / 10;
    if (!(fontSize > 0)) fontSize = DEFAULT_FONT_SIZE;
    return {
      latex: typeof m.latex === "string" ? m.latex : "",
      fontSize: fontSize,
      display: !!m.display,
    };
  }

  /** 写入：meta → `formula:v1:<base64>` */
  function encode(meta) {
    var m = normalize(meta);
    return PREFIX + b64Utf8(JSON.stringify({ latex: m.latex, fontSize: m.fontSize, display: m.display }));
  }

  /** 读取：alt → {latex, fontSize, display}；不是公式元数据/损坏时返回 null */
  function decode(alt) {
    if (!alt || typeof alt !== "string") return null;
    var s = alt.trim();
    if (s.indexOf(PREFIX) !== 0) return null;
    try {
      var v = JSON.parse(unb64Utf8(s.slice(PREFIX.length)));
      if (!v || typeof v.latex !== "string") return null;
      var fontSize = Number(v.fontSize) || DEFAULT_FONT_SIZE;
      if (!(fontSize > 0)) fontSize = DEFAULT_FONT_SIZE;
      return { latex: v.latex, fontSize: fontSize, display: !!v.display };
    } catch (e) {
      return null;
    }
  }

  function isFormulaAlt(alt) {
    return decode(alt) !== null;
  }

  return {
    VERSION: 1,
    PREFIX: PREFIX,
    DEFAULT_FONT_SIZE: DEFAULT_FONT_SIZE,
    normalize: normalize,
    encode: encode,
    decode: decode,
    isFormulaAlt: isFormulaAlt,
  };
});
