// 公式元数据编解码（与 WordCraft fork 的 FormulaMeta/alt 兼容）+ WPS / 本地模拟两种桥
(function () {
  "use strict";

  const enc = new TextEncoder();
  const dec = new TextDecoder();

  function b64Utf8(str) {
    const bytes = enc.encode(str);
    let bin = "";
    for (let i = 0; i < bytes.length; i++) bin += String.fromCharCode(bytes[i]);
    return btoa(bin);
  }
  function unb64Utf8(b64) {
    const bin = atob(b64);
    const bytes = new Uint8Array(bin.length);
    for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
    return dec.decode(bytes);
  }

  /** alt 文本：formula:v1:<base64(JSON{latex,fontSize,display})>，与 WordCraft 版一致 */
  function encodeFormulaAlt(meta) {
    return "formula:v1:" + b64Utf8(JSON.stringify(meta));
  }
  function decodeFormulaAlt(alt) {
    if (!alt || typeof alt !== "string" || !alt.startsWith("formula:v1:")) return null;
    try {
      const v = JSON.parse(unb64Utf8(alt.slice("formula:v1:".length)));
      if (typeof v.latex !== "string") return null;
      return { latex: v.latex, fontSize: Number(v.fontSize) || 12, display: !!v.display };
    } catch (e) {
      return null;
    }
  }

  /** 本地模拟文档（浏览器直接打开 taskpane.html 时用） */
  class MockBridge {
    constructor(onChange) {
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
      await this._applyBaseline(sh, f, caret);
      console.info("MathCraft: inserted shape, alt fields:", altTried.join(","));
      return sh;
    }

    /** 行内公式基线对齐：只给「插图所在的那一个字符」设 Font.Position（磅，负值=下移），
     *  即 -round(belowBaselinePt)；display 行间公式不处理。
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
      if (f.display || !isFinite(pt) || pt < 0.5) return false;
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
      if (isFinite(pos) && pos >= 0) {
        add(mk("docRange@" + pos, pos, pos + 1));
        add(mk("docRange@" + (pos - 1), pos - 1, pos));
      }
      try {
        const r = sh && sh.Range;
        if (r) add(mk("shRange", Number(r.Start), Number(r.End)));
      } catch (e) {}
      if (!cands.length) {
        console.warn("MathCraft: 行内公式基线未下移（找不到单字符插图范围）", pt);
        return false;
      }
      // 防扩散探针：插入点左侧正文文字的字符位置（设置前后应保持不变）
      let probe = null, probeBefore = null;
      try {
        if (isFinite(pos) && pos > 0) {
          const p0 = doc.Range(pos - 1, pos);
          if (!isObjChar(p0)) {
            const v = Number(p0.Font.Position);
            if (isFinite(v)) { probe = p0; probeBefore = v; }
          }
        }
      } catch (e) {}
      const rollback = (why) => {
        try { doc.Content.Font.Position = 0; } catch (e) {}
        console.warn("MathCraft: 行内公式基线对齐被 WPS 扩散到正文，已回滚字符位置（" + why + "）", pt);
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
      console.warn("MathCraft: 行内公式基线未下移（Font.Position 不可用或未生效）", pt);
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

    async insertFormula(f) {
      try {
        if (!this.app) return { ok: false, message: "未连接 WPS（window.Application 不可用）" };
        if (!this._activeDoc()) return { ok: false, message: "当前没有活动的 WPS 文档，请先激活要写入的文档再点「确定」" };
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
