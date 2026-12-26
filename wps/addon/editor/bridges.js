// 宿主适配器实现（WPS 文字加载项 WpsBridge / 本地模拟 MockBridge）
// 元数据编解码已抽到宿主无关的公共内核 core/formula-meta.js（FormulaMeta）；这里只做兼容导出。
// 适配器契约与能力声明见 core/host-api.js 与 docs/host-adapter.md。
(function () {
  "use strict";

  const encodeFormulaAlt = (meta) => FormulaMeta.encode(meta);
  const decodeFormulaAlt = (alt) => FormulaMeta.decode(alt);

  /** 本地模拟文档（浏览器直接打开 taskpane.html 时用） */
  class MockBridge {
    constructor(onChange) {
      this.name = "mock";
      // 能力声明：本地模拟文档（无真实宿主文档 API；无基线对齐）
      this.capabilities = { insert: true, replace: true, readSelection: false, baseline: false, contextFontSize: true };
      this.isMock = true;
      this.items = [];
      this.nextId = 1;
      this.onChange = onChange || function () {};
    }
    async getSelectedFormula() { return null; }
    async getContextFontSize() { return { size: 12, caret: 0, docKey: "mock" }; }
    async insertFormula(f) {
      const id = this.nextId++;
      this.items.push({ id, ...f });
      this.onChange();
      return { ok: true, id };
    }
    async replaceFormula(id, f) {
      const i = this.items.findIndex((x) => x.id === id);
      if (i < 0) return { ok: false, message: "未找到要更新的公式" };
      this.items[i] = { id, ...f };
      this.onChange();
      return { ok: true, id };
    }
    remove(id) {
      this.items = this.items.filter((x) => x.id !== id);
      this.onChange();
    }
  }

  /**
   * WPS 文字加载项桥（运行在 WPS 任务窗格里时用）。
   * 已在 WPS 个人版 12.1.0.30321 实测：InlineShapes.AddPicture（dataURL 或 http URL）、
   * 替代文字写 descr/title、替换=选中旧图→AddPicture→Delete 旧图、Selection.InlineShapes 读选区公式。
   */
  class WpsBridge {
    constructor() {
      this.name = "wps";
      // 能力声明：WPS 文字（InlineShapes/AlternativeText/Font.Position 均已实测）
      this.capabilities = { insert: true, replace: true, readSelection: true, baseline: true, contextFontSize: true };
      this.isMock = false;
      this.editingShape = null;
      let app = null;
      try {
        if (typeof window.Application !== "undefined" && window.Application) app = window.Application;
        else if (typeof window.wps !== "undefined" && window.wps && typeof window.wps.WpsApplication === "function") app = window.wps.WpsApplication();
      } catch (e) { app = null; }
      this.app = app;
      // 注意：不缓存 Document / Selection —— 同一 WPS 窗口切换多个文档标签时
      // ActiveDocument / Selection 都会变；缓存旧文档会出现「窗格读的是 B 文档、
      // 点确定却写进 A 文档」或文档对象为空时报 AddPicture 错。
    }

    /** 实时取当前活动文档（ActiveDocument，取不到再退 ActiveWindow.Document） */
    _activeDoc() {
      try {
        const d = this.app && this.app.ActiveDocument;
        if (d) return d;
      } catch (e) {}
      try {
        const w = this.app && this.app.ActiveWindow;
        if (w && w.Document) return w.Document;
      } catch (e) {}
      return null;
    }

    /** 取与当前活动文档对应的选区（app.Selection 优先，退 ActiveWindow.Selection） */
    _activeSelection(doc) {
      try {
        const s = this.app && this.app.Selection;
        if (s) return s;
      } catch (e) {}
      try {
        const aw = doc && doc.ActiveWindow;
        if (aw && aw.Selection) return aw.Selection;
      } catch (e) {}
      return null;
    }

    /** 文档标识（FullName 优先，其次 Name）：用于识别当前活动文档是否已切换 */
    _docKey(doc) {
      try {
        return String((doc && (doc.FullName || doc.Name)) || "");
      } catch (e) {
        return "";
      }
    }

    /** 当前活动文档标识（空串表示没有活动文档）；供编辑器判断是否切换了文档标签 */
    getActiveDocKey() {
      const d = this._activeDoc();
      return d ? this._docKey(d) : "";
    }

    _readAlt(shape) {
      const cands = ["AlternativeText", "AltText", "Title", "Description", "Descr"];
      for (const k of cands) {
        try {
          const v = shape[k];
          if (typeof v === "string" && v) return v;
        } catch (e) {}
      }
      return "";
    }

    _writeAlt(shape, alt) {
      const cands = ["AlternativeText", "AltText", "Title", "Description", "Descr"];
      const tried = [];
      for (const k of cands) {
        try {
          shape[k] = alt;
          tried.push(k);
        } catch (e) {}
      }
      return tried;
    }

    /** 读取当前选区里的公式图片（InlineShape）；只读，不设 editingShape。
     *  返回 { ...meta, id, shape, selCount }，selCount=选区内带 formula:v1 的图片数量（0 个/多个时调用方决定是否载入） */
    async getSelectedFormula() {
      try {
        const doc = this._activeDoc();
        if (!doc) return null;
        const sel = this._activeSelection(doc);
        if (!sel) return null;
        const shapes = sel.InlineShapes;
        if (!shapes) return null;
        const count = Number(await shapes.Count) || 0;
        if (!count) return null;
        const n = Math.min(count, 12);
        let found = null;
        let formulaCount = 0;
        for (let i = 1; i <= n; i++) {
          const sh = await shapes.Item(i);
          const meta = decodeFormulaAlt(this._readAlt(sh));
          if (meta) {
            formulaCount++;
            if (!found) found = { ...meta, shape: sh };
          }
        }
        if (!found) return null;
        return { ...found, id: "wps-selection", selCount: formulaCount, docKey: this._docKey(doc) };
      } catch (e) {
        // 选区切换瞬间偶尔会抛错，忽略即可
        return null;
      }
    }

    /** 读取当前光标/选中文字的字号（磅），供「跟随段落字号」使用。
     *  返回 { size, caret, docKey }；取不到（无文档/空段/混合字号）时 size=0。
     *  注意：混合选区 / 空段时 Range.Font.Size 可能是 wdUndefined(9999999) 或读不到，
     *  依次回退到「选区首字符 → 光标前后相邻字符 → 所在段落 / 段落样式」。 */
    async getContextFontSize() {
      try {
        const doc = this._activeDoc();
        if (!doc) return null;
        const sel = this._activeSelection(doc);
        const r = sel && sel.Range;
        if (!r) return null;
        const okNum = (v) => {
          const n = Number(v);
          return isFinite(n) && n >= 4 && n <= 200;
        };
        const sizeOfFont = (font) => {
          try {
            const n = Number(font.Size);
            return okNum(n) ? n : 0;
          } catch (e) { return 0; }
        };
        const sizeOf = (rr) => {
          try { return sizeOfFont(rr.Font); } catch (e) { return 0; }
        };
        let s = -1;
        let e = -1;
        let docEnd = 0;
        try { s = Number(r.Start); e = Number(r.End); } catch (e) {}
        try { docEnd = Number(doc.Content.End); } catch (e) {}
        let size = 0;
        // 1) 选区本身（光标/选中文字字号一致时直接可得）
        size = sizeOf(r);
        // 2) 选区首字符 / 光标前后相邻字符（混合选区时 Range.Font.Size 常返回 wdUndefined）
        if (!size && isFinite(s) && s >= 0 && (!docEnd || s <= docEnd)) {
          const probes = [];
          if (isFinite(e) && e > s) probes.push([s, Math.min(e, s + 1)]);
          if (s > 0 && (!docEnd || s - 1 < docEnd)) probes.push([s - 1, s]);
          if (!docEnd || s < docEnd) probes.push([s, s + 1]);
          for (const p of probes) {
            try { size = sizeOf(doc.Range(p[0], p[1])); } catch (ex) { size = 0; }
            if (size) break;
          }
        }
        // 3) 所在段落 / 段落样式
        if (!size) {
          try {
            const paras = r.Paragraphs;
            if (paras && Number(paras.Count) >= 1) {
              size = sizeOf(paras.Item(1).Range);
              if (!size) {
                try { size = sizeOfFont(paras.Item(1).Style.Font); } catch (ex) {}
              }
            }
          } catch (ex) {}
        }
        size = Math.round(size * 10) / 10;
        return { size: size || 0, caret: isFinite(s) ? s : 0, docKey: this._docKey(doc) };
      } catch (e) {
        return null;
      }
    }

    /** 把 PNG 上传到同源开发服务器（/upload-png），拿一个 WPS AddPicture 可用的 http URL */
    async _uploadPng(f) {
      try {
        const b64 = String(f.dataUrl || "").split(",")[1] || "";
        if (!b64) return null;
        const resp = await fetch("/upload-png", { method: "POST", headers: { "Content-Type": "text/plain" }, body: b64 });
        if (!resp.ok) return null;
        const j = await resp.json();
        return j && j.url ? j.url : null;
      } catch (e) {
        console.warn("uploadPng failed:", e);
        return null;
      }
    }

    /** 提前把 PNG 传到本地服务（/upload-png），这样写回文档时只剩插图和元数据操作，先找图再动文档，减少卡顿 */
    async prepareFormula(f) {
      if (!f || f.remoteUrl) return f;
      const url = await this._uploadPng(f);
      if (url) f.remoteUrl = url;
      return f;
    }

    async _addPicture(f) {
      // 每次写入都实时取当前活动文档与选区（多标签切换后绝不能再用构造时缓存的旧文档）
      const doc = this._activeDoc();
      if (!doc) throw new Error("当前没有活动的 WPS 文档（可能已关闭或切换了文档标签）");
      let shapes = null;
      try {
        shapes = doc.InlineShapes;
      } catch (e) {
        shapes = null;
      }
      if (!shapes || typeof shapes.AddPicture !== "function") {
        throw new Error("当前文档取不到 InlineShapes.AddPicture（可能已关闭或切换了文档标签）");
      }
      // 目标位置：当前文档选区。WPS 12.1 实测 AddPicture 省略 Range 会插到文档开头，
      // 且旧选区可能属于另一个文档；带 Range 失败时直接报错，不退回「无 Range」插入，
      // 避免把公式插进错误的文档/错误的位置。
      let range = null;
      try {
        const sel = this._activeSelection(doc);
        if (sel && sel.Range) range = sel.Range;
      } catch (e) { range = null; }
      if (!range) throw new Error("取不到当前文档选区（请先在文档正文中定位光标再点「确定」）");
      let caret = -1;
      try {
        const n = Number(range.Start);
        if (isFinite(n)) caret = n;
      } catch (e) {}
      const tryAdd = async (fileName, link, save) =>
        await shapes.AddPicture({ FileName: fileName, LinkToFile: link, SaveWithDocument: save, Range: range });

      let sh = null;
      let lastErr = null;
      // 1) 已预上传好的 http URL（正常路径，只调一次 AddPicture）
      if (f.remoteUrl) {
        try {
          sh = await tryAdd(f.remoteUrl, false, false);
        } catch (e) {
          lastErr = e;
        }
      }
      // 2) 未预上传时的兜底：先试 dataURL，再上传回退
      if (!sh) {
        try {
          sh = await tryAdd(f.dataUrl, false, true);
        } catch (e) {
          lastErr = e;
        }
        if (!sh) {
          const url = await this._uploadPng(f);
          if (url) {
            try {
              sh = await tryAdd(url, false, false);
            } catch (e) {
              lastErr = e;
            }
          }
        }
      }
      if (!sh) throw lastErr || new Error("AddPicture 失败");
      try {
        const nw = Number(sh.Width);
        const nh = Number(sh.Height);
        // 若 PNG 的 pHYs(DPI) 已让 WPS 按目标磅值插入，就不必再改宽高（避免触发重排/页面跳动）
        if (!isFinite(nw) || Math.abs(nw - f.widthPt) > 0.08) sh.Width = f.widthPt;
        if (!isFinite(nh) || Math.abs(nh - f.heightPt) > 0.08) sh.Height = f.heightPt;
      } catch (e) {
        try {
          sh.Width = f.widthPt;
          sh.Height = f.heightPt;
        } catch (e2) {}
      }
      const altTried = this._writeAlt(sh, encodeFormulaAlt({ latex: f.latex, fontSize: f.fontSize, display: f.display }));
      // 外置编号（numberTag）：公式图贴基线、不做基线位移；编号文本靠自身 Font.Position 上移居中，
      // 与 CLI 输出口径一致（图 pos=0、编号上移≈图高/2 − 0.30×字号；1.6.10 起）
      if (!f.numberTag) await this._applyBaseline(sh, f, caret);
      console.info("MathCraft: inserted shape, alt fields:", altTried.join(","));
      return sh;
    }

    /** 公式基线对齐（行内/行间）：只给「插图所在的那一个字符」设 Font.Position（磅，负值=下移），
     *  即 -round(belowBaselinePt)；行间同样处理，便于同段手写编号与公式基线对齐。
     *
     * 兼容性（1.4.2 起）：部分 WPS 环境里直接改 sh.Range.Font.Position（或 sh.Select() 后改
     * Selection.Font.Position）会把字符位置应用到整篇正文和段落标记上，导致正文文字整体下沉、
     * 且残留在正文 run / w:pPr 里很难清。这里改为：
     *   1) 只接受「恰好 1 个字符且是插图占位符 \uFFFC」的范围（绝不使用整篇/多字符范围）；
     *   2) 优先用插入前记录的光标位置构造 doc.Range(caret, caret+1)，再校验；
     *   3) 设置前后对比相邻正文文字的 Font.Position，并检查整篇是否都变成该值（扩散检测）；
     *      一旦发现扩散，立刻把整篇字符位置回滚为 0 并放弃本次下移（公式略高好过把文档改坏）。 */
    async _applyBaseline(sh, f, caret) {
      const pt = Number(f.belowBaselinePt);
      if (!isFinite(pt) || pt < 0.5) return false;
      const lower = -Math.round(pt);
      const doc = this._activeDoc();
      if (!doc) return false;
      let docEnd = 0;
      try { docEnd = Number(doc.Content.End); } catch (e) { docEnd = 0; }
      const textOf = (r) => {
        try {
          const t = r && r.Text;
          return typeof t === "string" ? t : null;
        } catch (e) { return null; }
      };
      const isObjChar = (r) => {
        // WPS 12.1 实测：Range.Text 对嵌入图片返回 "/"（不是 \uFFFC），不能靠文本判断；
        // Range.InlineShapes.Count 才是可靠判据（插图范围 = 1）。
        try {
          if (r && r.InlineShapes) {
            const n = Number(r.InlineShapes.Count);
            if (isFinite(n)) return n === 1;
          }
        } catch (e) {}
        const t = textOf(r);
        if (t === null || t.length === 0) return false;
        return t.replace(/[\uFFFC\r\n\s]/g, "") === "";
      };
      const mk = (tag, a, b) => {
        if (!isFinite(a) || !isFinite(b) || b - a !== 1 || a < 0 || (docEnd > 0 && b > docEnd + 1)) return null;
        try {
          const r = doc.Range(a, b);
          return isObjChar(r) ? { tag, r } : null;
        } catch (e) { return null; }
      };
      const pos = Number(caret);
      const cands = [];
      const seen = {};
      const add = (c) => {
        if (!c) return;
        try {
          const k = Number(c.r.Start) + ":" + Number(c.r.End);
          if (seen[k]) return;
          seen[k] = 1;
          cands.push(c);
        } catch (e) {}
      };
      // 图形自身 Range 的起止位置优先（1.6.9）：TypeText("\t") 之后 caret 可能过期/差 1，
      // 用图形范围的 Start/End 构造候选；shRange 仅作兜底（个别 WPS 版本它的 InlineShapes 判据不成立）
      let shapeA = NaN;
      try {
        const r = sh && sh.Range;
        if (r) {
          shapeA = Number(r.Start);
          const shapeB = Number(r.End);
          if (isFinite(shapeA)) add(mk("docRange@shapeA", shapeA, shapeA + 1));
          if (isFinite(shapeB)) add(mk("docRange@shapeB-1", shapeB - 1, shapeB));
          add(mk("shRange", shapeA, shapeB));
        }
      } catch (e) {}
      if (isFinite(pos) && pos >= 0) {
        add(mk("docRange@" + pos, pos, pos + 1));
        add(mk("docRange@" + (pos - 1), pos - 1, pos));
      }
      if (!cands.length) {
        console.warn("MathCraft: 公式基线未下移（找不到单字符插图范围）", pt);
        return false;
      }
      // 防扩散探针：插入点左侧正文文字的字符位置（设置前后应保持不变）
      let probe = null, probeBefore = null;
      const ppos = isFinite(shapeA) && shapeA > 0 ? shapeA : pos;
      try {
        if (isFinite(ppos) && ppos > 0) {
          const p0 = doc.Range(ppos - 1, ppos);
          if (!isObjChar(p0)) {
            const v = Number(p0.Font.Position);
            if (isFinite(v)) { probe = p0; probeBefore = v; }
          }
        }
      } catch (e) {}
      const rollback = (why) => {
        try { doc.Content.Font.Position = 0; } catch (e) {}
        console.warn("MathCraft: 公式基线对齐被 WPS 扩散到正文，已回滚字符位置（" + why + "）", pt);
      };
      for (const c of cands) {
        let back = null;
        try {
          c.r.Font.Position = lower;
          back = Number(c.r.Font.Position);
        } catch (e) {}
        // 无论设置/读回是否成功，都先做扩散检查：有些 WPS 环境把范围设成图片却把整篇正文改了，
        // 且图片自身读回仍是 0 —— 只看读回值会漏掉这种污染。
        let polluted = null;
        if (probe && probeBefore !== null) {
          try {
            const after = Number(probe.Font.Position);
            if (isFinite(after) && after !== probeBefore) {
              polluted = c.tag + " probe " + probeBefore + "→" + after;
            }
          } catch (e) {}
        }
        if (!polluted) {
          try {
            const all = Number(doc.Content.Font.Position);
            if (all === lower) polluted = c.tag + " whole=" + all;
          } catch (e) {}
        }
        if (polluted) {
          rollback(polluted);
          return false;
        }
        if (back === lower) return true;
      }
      console.warn("MathCraft: 公式基线未下移（Font.Position 不可用或未生效）", pt);
      return false;
    }

    /** 关掉文档重绘，避免插图→改尺寸→删旧图 过程中间态在页面上闪动（顿挫感来源） */
    _screenOff() {
      try {
        const prev = this.app.ScreenUpdating;
        this.app.ScreenUpdating = false;
        return prev;
      } catch (e) {
        return null;
      }
    }
    _screenRestore(prev) {
      if (prev === null) return;
      try {
        this.app.ScreenUpdating = prev;
      } catch (e) {}
    }

    /** 页面文本区宽度（points）= 页宽 - 左右边距；取不到返回 0 */
    _textWidth(doc) {
      try {
        let pg = null;
        try { pg = doc.PageSetup; } catch (e) {}
        if (!pg || !(Number(pg.PageWidth) > 0)) {
          try { pg = doc.Sections.Item(1).PageSetup; } catch (e) {}
        }
        const pw = Number(pg && pg.PageWidth), lm = Number(pg && pg.LeftMargin), rm = Number(pg && pg.RightMargin);
        if (isFinite(pw) && isFinite(lm) && isFinite(rm) && pw - lm - rm > 72) return pw - lm - rm;
      } catch (e) {}
      return 0;
    }

    /** 段落是否已设「居中 tab(≈文本区中点) + 右对齐 tab(≈文本区右缘)」的外置编号版式 */
    _hasNumberTabs(para, textW) {
      try {
        const pf = para.Format || para.ParagraphFormat;
        const ts = pf && pf.TabStops;
        const cnt = Number(ts && ts.Count) || 0;
        let hasC = false, hasR = false;
        for (let i = 1; i <= Math.min(cnt, 8); i++) {
          const t = ts.Item(i);
          const pos = Number(t.Position), al = Number(t.Alignment);
          if (!isFinite(pos)) continue;
          if (al === 1 && Math.abs(pos - textW / 2) <= 2.5) hasC = true;
          if (al === 2 && Math.abs(pos - textW) <= 2.5) hasR = true;
        }
        return hasC && hasR;
      } catch (e) { return false; }
    }

    /** 当前选区所在段落 */
    _paraOfSelection(doc) {
      try {
        const sel = this._activeSelection(doc);
        const ps = sel && sel.Paragraphs;
        if (ps && Number(ps.Count) >= 1) return ps.Item(1);
      } catch (e) {}
      return null;
    }

    /** 当前选区所在段落是否外置编号版式 */
    async _canKeepNumberLayout() {
      const doc = this._activeDoc();
      if (!doc) return false;
      const tw = this._textWidth(doc);
      if (!tw) return false;
      const para = this._paraOfSelection(doc);
      return !!(para && this._hasNumberTabs(para, tw));
    }

    /** 把外置编号段的公式图字符位移清零（图贴基线），返回读回的实际位移。
     *  外置编号版式要求公式图 pos=0（与 CLI 一致），编号文本再靠自身 Font.Position 上移居中。 */
    async _zeroShapePos(sh) {
      const doc = this._activeDoc();
      if (!doc || !sh) return 0;
      let sa = NaN;
      let cur = NaN;
      try { sa = Number(sh.Range && sh.Range.Start); } catch (e) { sa = NaN; }
      try { cur = Number(sh.Range.Font.Position); } catch (e) { cur = NaN; }
      if (!isFinite(cur) && isFinite(sa)) {
        try { cur = Number(doc.Range(sa, sa + 1).Font.Position); } catch (e) { cur = NaN; }
      }
      if (isFinite(sa) && sa >= 0 && !(isFinite(cur) && Math.abs(cur) < 0.01)) {
        try {
          doc.Range(sa, sa + 1).Font.Position = 0;
          cur = Number(doc.Range(sa, sa + 1).Font.Position);
        } catch (e) {}
      }
      return isFinite(cur) ? cur : 0;
    }

    /** 外置编号文本：设字号 + 按垂直中心上移。t0 = 编号首字符位置（图后 \t 之后）。
     *  上移量 = 图高/2 + 图位移 − 0.30×字号。WPS 实测：Font.Position 只存整磅（10.5→10、11.5→12，.5 取偶），
     *  所以这里必须传整数，读回按 ±0.51 容差校验；没落位逐字符重试，扩散到 tab/正文则回滚。 */
    async _styleNumberRange(doc, t0, numText, f, imgPos) {
      const len = String(numText || "").length;
      if (!doc || !(len > 0) || !isFinite(t0) || t0 < 1) return false;
      const size = Number(f && f.fontSize) || 12;
      const hgt = Number(f && f.heightPt) || 0;
      const shift = Math.round(hgt / 2 + (Number(imgPos) || 0) - 0.30 * size);
      const readRange = () => {
        try { return Number(doc.Range(t0, t0 + len).Font.Position); } catch (e) { return NaN; }
      };
      try { doc.Range(t0, t0 + len).Font.Size = size; } catch (e) {}
      if (!isFinite(shift) || shift === 0) {
        // 无需上移：替换旧公式时清掉可能残留的旧位移
        try { doc.Range(t0, t0 + len).Font.Position = 0; } catch (e) {}
        return true;
      }
      try { doc.Range(t0, t0 + len).Font.Position = shift; } catch (e) {}
      let back = readRange();
      if (!(isFinite(back) && Math.abs(back - shift) <= 0.51)) {
        // 整段范围没落位时逐字符重试（编号通常 2–6 个字符）
        for (let i = 0; i < len; i++) {
          try { doc.Range(t0 + i, t0 + i + 1).Font.Position = shift; } catch (e) {}
        }
        back = readRange();
      }
      // 扩散探针：编号前的 tab 字符（t0-1）应保持 0
      let tabPos = 0;
      try { tabPos = Number(doc.Range(t0 - 1, t0).Font.Position) || 0; } catch (e) { tabPos = 0; }
      if (isFinite(back) && Math.abs(back - shift) <= 0.51 && Math.abs(tabPos) <= 0.01) return true;
      // 没生效或扩散到 tab：回滚编号位移（宁可不居中也不把文档弄乱）
      try { doc.Range(t0, t0 + len).Font.Position = 0; } catch (e) {}
      if (Math.abs(tabPos) > 0.01) { try { doc.Content.Font.Position = 0; } catch (e) {} }
      console.warn("MathCraft: 编号垂直居中未生效（目标 " + shift + "pt，读回 " + back + "，tab " + tabPos + "）");
      return false;
    }

    /** 行间 + \tag 外置编号：空段落 → 设制表位、tab、插图、tab、编号文本（公式居中、编号右对齐页边距）。
     *  段落非空 / 宿主缺能力时返回 { fallbackInline: true }，由上层退回图内编号。 */
    async _insertNumbered(f) {
      const doc = this._activeDoc();
      if (!doc) return { fallbackInline: true };
      let sel = null;
      try { sel = this._activeSelection(doc); } catch (e) { sel = null; }
      if (!sel || !sel.Range) return { fallbackInline: true };
      const para = this._paraOfSelection(doc);
      if (!para) return { fallbackInline: true };
      // 只在「真正的空段落」里整行排版，避免改写用户正文：
      // Range.Text 必须只剩段落标记/空白，且段落跨度（End−Start）只能是段落标记本身的 1 个字符
      let ptext = null;
      try { ptext = String(para.Range.Text || ""); } catch (e) { ptext = null; }
      let pspan = NaN;
      try { pspan = Number(para.Range.End) - Number(para.Range.Start); } catch (e) { pspan = NaN; }
      const textOk = ptext !== null ? ptext.replace(/[\r\n\f\v\u000b\u000c\x07]/g, "").trim() === "" : null;
      const spanOk = isFinite(pspan) ? pspan <= 1 : null;
      let isEmpty = false;
      if (textOk !== null && spanOk !== null) isEmpty = textOk && spanOk;
      else if (textOk !== null) isEmpty = textOk;
      else if (spanOk !== null) isEmpty = spanOk;
      if (!isEmpty) return { fallbackInline: true };
      const textW = this._textWidth(doc);
      if (!textW) return { fallbackInline: true };
      let pf = null;
      try { pf = para.Format || para.ParagraphFormat; } catch (e) {}
      let ts = null;
      try { ts = pf && pf.TabStops; } catch (e) {}
      if (!ts || typeof ts.Add !== "function") return { fallbackInline: true };
      if (typeof sel.TypeText !== "function") return { fallbackInline: true };
      const su = this._screenOff();
      try {
        try { pf.Alignment = 0; } catch (e) {}
        try { if (typeof ts.ClearAll === "function") await ts.ClearAll(); } catch (e) {}
        try {
          await ts.Add(textW / 2, 1); // wdAlignTabCenter
          await ts.Add(textW, 2);     // wdAlignTabRight
        } catch (e) {
          return { fallbackInline: true };
        }
        // 行首 tab → 公式图
        await sel.TypeText("\t");
        let sh = null;
        try {
          sh = await this._addPicture(f);
        } catch (e) {
          try { if (typeof sel.TypeBackspace === "function") await sel.TypeBackspace(); } catch (e2) {}
          return { fallbackInline: true, message: e && e.message ? e.message : String(e) };
        }
        // 外置编号版式：公式图必须贴基线（pos=0，与 CLI number 一致）；若继承/残留了位移则清零
        let imgPos = 0;
        try { imgPos = await this._zeroShapePos(sh); } catch (e) { imgPos = 0; }
        // 图后 tab + 编号文本（1.6.8）：优先用 Range.InsertAfter 直接写（不依赖 Selection.Collapse/Start，
        // WPS 12.1 里选中图后 Collapse/Start 取不到会把编号吞掉）；失败再用选中图→Collapse→TypeText 兜底
        const numText = String(f.numberTag.text || "");
        const ins = "\t" + numText;
        let placed = false;
        let errTxt = "";
        try {
          const sr = sh && sh.Range;
          const after = Number(sr && sr.End);
          if (isFinite(after) && after > 0) {
            try {
              const tr = doc.Range(after, after);
              if (tr && typeof tr.InsertAfter === "function") {
                await tr.InsertAfter(ins);
                placed = true;
              } else if (tr) {
                tr.Text = ins;
                placed = true;
              } else {
                errTxt += "Range 不可用 ";
              }
            } catch (e) {
              errTxt += "RangeInsert:" + (e && e.message ? e.message : e) + " ";
            }
            if (placed && numText) {
              // 编号字号 + 垂直居中（范围为图后的编号文本，跳过 \t）；失败不影响编号本身
              try {
                await this._styleNumberRange(doc, after + 1, numText, f, imgPos);
              } catch (e) { console.warn("MathCraft: 编号字号/垂直居中微调失败（不影响编号文本）", e); }
            }
          } else {
            errTxt += "ShapeRangeEnd 不可用 ";
          }
        } catch (e) {
          errTxt += "Range:" + (e && e.message ? e.message : e) + " ";
        }
        if (!placed) {
          // 兜底：选中图 → Collapse(0) → TypeText（不读 Selection.Start，先写文本再算位置）
          try {
            if (sh && sh.Select) await sh.Select();
            const sel2 = this._activeSelection(doc);
            if (sel2 && typeof sel2.Collapse === "function" && typeof sel2.TypeText === "function") {
              await sel2.Collapse(0);
              try { sel2.Font.Size = f.fontSize; } catch (e) {}
              await sel2.TypeText(ins);
              placed = true;
            } else {
              errTxt += "Selection 不可用 ";
            }
          } catch (e) {
            errTxt += "Sel:" + (e && e.message ? e.message : e) + " ";
          }
        }
        try { if (sh && sh.Select) await sh.Select(); } catch (e) {}
        this.editingShape = sh;
        if (!placed) {
          const msg = "已插入公式，但编号文字未写入（" + (errTxt.trim() || "未知原因") + "）；请在公式后手动补编号，或把这段提示发我";
          console.warn("MathCraft: " + msg);
          return { ok: true, id: "wps-selection", warning: msg };
        }
        return { ok: true, id: "wps-selection" };
      } finally {
        this._screenRestore(su);
      }
    }

    /** 换图后同步图后的「\t编号」文本（同编号则不动） */
    async _syncTrailingNumber(sh, text) {
      const doc = this._activeDoc();
      if (!doc || !sh) return false;
      let sel = null, para = null;
      try {
        sel = this._activeSelection(doc);
        const ps = sel && sel.Paragraphs;
        para = ps && Number(ps.Count) >= 1 ? ps.Item(1) : null;
      } catch (e) { para = null; }
      if (!sel || !para) return false;
      let sEnd = -1, pEnd = -1;
      try { sEnd = Number(sel.Range.End); } catch (e) {}
      try { pEnd = Number(para.Range.End); } catch (e) {}
      if (!(sEnd >= 0 && pEnd > sEnd)) return false;
      try {
        const tail = doc.Range(sEnd, pEnd - 1); // 不含段落标记
        const cur = String(tail.Text || "");
        const want = "\t" + text;
        if (cur === want) return true;
        if (cur.charAt(0) === "\t") {
          tail.Text = want;
          return true;
        }
      } catch (e) {}
      return false;
    }

    async insertFormula(f) {
      try {
        if (!this.app) return { ok: false, message: "未连接 WPS（window.Application 不可用）" };
        if (!this._activeDoc()) return { ok: false, message: "当前没有活动的 WPS 文档，请先激活要写入的文档再点「确定」" };
        // 行间 + \tag：优先外置编号（段落制表位右对齐）；不可用时交回上层退回图内编号
        if (f && f.numberTag) {
          const r = await this._insertNumbered(f);
          if (r && r.ok) return r;
          if (r && r.fallbackInline) {
            return { ok: false, fallbackInline: true, message: r.message || "" };
          }
          return { ok: false, message: (r && r.message) || "写入编号公式失败" };
        }
        const su = this._screenOff();
        try {
          const sh = await this._addPicture(f);
          this.editingShape = sh;
          // 写回后保持新图处于选中态：任务窗格据此知道「正在编辑的就是这条」，源码不被复位清空
          try {
            if (sh && sh.Select) await sh.Select();
          } catch (e) {}
          return { ok: true, id: "wps-selection" };
        } finally {
          this._screenRestore(su);
        }
      } catch (e) {
        return { ok: false, message: "WPS 插图失败：" + (e && e.message ? e.message : e) };
      }
    }

    async replaceFormula(id, f) {
      if (!this._activeDoc()) return { ok: false, message: "当前没有活动的 WPS 文档，请先激活要写入的文档再点「确定」" };
      // 外置编号公式：仅当旧公式所在段落已是「制表位 + 编号文本」整行版式时才原地换图；
      // 否则（旧式图内编号/普通段落）交回上层退回图内编号，避免出现无编号图或破坏段落
      if (f && f.numberTag) {
        if (!(await this._canKeepNumberLayout())) {
          return { ok: false, fallbackInline: true, message: "当前公式段落不是外置编号版式" };
        }
      }
      const su = this._screenOff();
      try {
        let old = this.editingShape;
        if (!old) {
          const cur = await this.getSelectedFormula();
          old = cur && cur.shape ? cur.shape : null;
        }
        if (!old) {
          this._screenRestore(su);
          return await this.insertFormula(f);
        }
        let replaced = false;
        try {
          if (old.Select) await old.Select();
          const sh = await this._addPicture(f);
          if (old.Delete) {
            try {
              await old.Delete();
              replaced = true;
              this.editingShape = sh;
            } catch (e) {}
          }
        } catch (e) {
          console.warn("replace via add/delete failed:", e);
        }
        if (!replaced) {
          try {
            old.Width = f.widthPt;
            old.Height = f.heightPt;
            this._writeAlt(old, encodeFormulaAlt({ latex: f.latex, fontSize: f.fontSize, display: f.display }));
            try {
              if (old.Select) await old.Select();
            } catch (e) {}
            return { ok: true, id: "wps-selection", warning: "仅更新了尺寸与源码标记，图片内容替换需实测" };
          } catch (e) {
            return { ok: false, message: "WPS 替换公式失败：" + (e && e.message ? e.message : e) };
          }
        }
        // 替换完成后选中新图，保持「正在编辑这条公式」的状态，源码/预览不被复位清空
        try {
          if (this.editingShape && this.editingShape.Select) await this.editingShape.Select();
        } catch (e) {}
        // 外置编号：同步图后的「\t编号」文本（编号改了才更新），并按新图高重新设字号/垂直居中
        // （tail.Text 整体重写会丢掉编号 run 上的 w:position，这里必须补设）
        if (f && f.numberTag) {
          let synced = false;
          try { synced = await this._syncTrailingNumber(this.editingShape, String(f.numberTag.text || "")); } catch (e) { synced = false; }
          if (synced) {
            try {
              const doc = this._activeDoc();
              const after = Number(this.editingShape && this.editingShape.Range && this.editingShape.Range.End);
              if (doc && isFinite(after) && after > 0) {
                let imgPos = 0;
                try { imgPos = await this._zeroShapePos(this.editingShape); } catch (e) { imgPos = 0; }
                await this._styleNumberRange(doc, after + 1, String(f.numberTag.text || ""), f, imgPos);
              }
            } catch (e) {}
          }
        }
        return { ok: true, id: "wps-selection" };
      } catch (e) {
        return { ok: false, message: "WPS 替换公式失败：" + (e && e.message ? e.message : e) };
      } finally {
        this._screenRestore(su);
      }
    }
  }

  window.FormulaBridges = { MockBridge, WpsBridge, encodeFormulaAlt, decodeFormulaAlt };
})();
