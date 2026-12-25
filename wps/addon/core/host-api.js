// MathCraft 公共内核 · 宿主适配层（宿主无关的接口契约 + 探测 + 实例化）
//
// 目标：编辑器前端（editor/*.js）与宿主文档 API（WPS JSAPI / Office.js / WordCraft 接口）解耦，
// 未来接入 Word、WordCraft 时只新增一个适配器，不动编辑器逻辑。详见 docs/host-adapter.md。
//
// 适配器契约（都挂在 `state.bridge` 上，编辑器只依赖下面这些成员）：
//   name            "wps" | "mock" | "word" | "wordcraft"
//   capabilities    能力声明对象：{ insert, replace, readSelection, baseline, contextFontSize }
//   getSelectedFormula()      -> { id, shape?, latex, fontSize, display } | null
//   insertFormula(f)          -> { ok, id?, message? }        f = { latex, fontSize, display, png, widthPt, heightPt, ... }
//   replaceFormula(id, f)     -> { ok, message? }
//   getContextFontSize()      -> { size, caret, docKey? } | { size } （可选：没有则编辑器退化为固定字号）
//   getActiveDocKey()         -> string（可选：用于检测切换了文档标签）
//   prepareFormula?(f)        -> Promise（可选：写入前的宿主准备，如字体/选择区校正）
//   editingShape              可选：当前正在编辑的宿主对象句柄（适配器内部用）
// 元数据统一使用 core/formula-meta.js 的 `formula:v1:<base64(JSON)>`（docs/host-adapter.md 有字段表）。
(function (root, factory) {
  if (typeof module === "object" && module.exports) module.exports = factory(root);
  else root.MathCraftHost = factory(root);
})(typeof globalThis !== "undefined" ? globalThis : (typeof self !== "undefined" ? self : this), function (root) {
  "use strict";

  var CONTRACT_VERSION = 1;
  // 能力键（编辑器可据此隐藏/降级特性）
  var CAPS = {
    insert: "insert", // 在光标处插入公式（图片/对象）
    replace: "replace", // 原地替换已有公式
    readSelection: "readSelection", // 读选区里的公式源码
    baseline: "baseline", // 行内公式基线对齐（w:position / Font.Position）
    contextFontSize: "contextFontSize", // 读光标处字号（跟随段落字号）
  };

  function defaultWindow() {
    if (root && root.window) return root.window;
    return root || {};
  }

  /**
   * 探测当前运行宿主：
   *   "wps"       WPS 加载项（window.wps.WpsApplication 或旧版 window.Application）
   *   "word"      Office Word（Office.js：window.Word.run 存在）
   *   "wordcraft" WordCraft（window.WordCraft 注入）
   *   "mock"      以上都不是（浏览器本地模拟/测试）
   */
  function detect(win) {
    var w = win || defaultWindow();
    try {
      if (w.wps && typeof w.wps.WpsApplication === "function") return "wps";
      if (typeof w.Application !== "undefined" && w.Application) return "wps";
    } catch (e) {}
    try {
      if (w.Word && typeof w.Word.run === "function") return "word";
    } catch (e) {}
    try {
      if (w.WordCraft) return "wordcraft";
    } catch (e) {}
    return "mock";
  }

  /**
   * 按宿主 id 创建适配器。
   * opts: { onChange?, host? }
   * 目前实现了 "wps"（editor/bridges.js 的 WpsBridge）与 "mock"（MockBridge）；
   * "word" / "wordcraft" 尚未实现，会抛出带指引的错误（见 docs/host-adapter.md）。
   */
  function create(id, opts) {
    var o = opts || {};
    var lib = root.FormulaBridges || {};
    if (id === "wps") {
      if (typeof lib.WpsBridge !== "function") throw new Error("WPS 宿主适配器未加载（editor/bridges.js）");
      return new lib.WpsBridge();
    }
    if (id === "mock") {
      if (typeof lib.MockBridge !== "function") throw new Error("Mock 宿主适配器未加载（editor/bridges.js）");
      return new lib.MockBridge(o.onChange);
    }
    throw new Error("宿主「" + id + "」的适配器尚未实现；请按 docs/host-adapter.md 实现后再接入（当前仅 wps / mock）");
  }

  return {
    CONTRACT_VERSION: CONTRACT_VERSION,
    CAPS: CAPS,
    detect: detect,
    create: create,
  };
});
