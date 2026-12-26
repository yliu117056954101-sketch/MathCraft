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
      this.refs = []; // 正文引用（模拟）：{id,type,name,text,bookmark}
      this.nextId = 1;
      this.nextRefId = 1;
      this.onChange = onChange || function () {};
    }
    async getSelectedFormula() { return null; }
    async getContextFontSize() { return { size: 12, caret: 0, docKey: "mock" }; }
    async insertFormula(f) {
      const id = this.nextId++;
      const item = { id, ...f };
      // 外置编号的当前编号文本（模拟文档；真机以段落里实际编号 run 为准）
      item.numberText = f && f.numberTag ? String(f.numberTag.text || "") : "";
      this.items.push(item);
      this.onChange();
      return { ok: true, id };
    }
    async replaceFormula(id, f) {
      const i = this.items.findIndex((x) => x.id === id);
      if (i < 0) return { ok: false, message: "未找到要更新的公式" };
      const item = { id, ...f };
      item.numberText = f && f.numberTag ? String(f.numberTag.text || "") : "";
      this.items[i] = item;
      this.onChange();
      return { ok: true, id };
    }
    remove(id) {
      this.items = this.items.filter((x) => x.id !== id);
      this.onChange();
    }

    /** 模拟文档的编号计划：只统计「行间 + 非星号 \tag」的条目（等同外置编号） */
    async planNumbering(opts) {
      const bracket = opts && opts.bracket === "zh" ? "zh" : "en";
      const items = [];
      const byKey = {};
      for (const it of this.items) {
        if (!it || !it.display) continue;
        // 只有「外置编号」条目参与自动编号；图内编号（行内回退，numberTag=null）不参与、不动
        if (!it.numberTag) continue;
        const tt = MathCraftNumber.splitTopTag(String(it.latex || ""));
        if (!tt.tag || tt.star) continue;
        const key = String(it.id);
        items.push({
          key: key, latex: it.latex, text: it.numberText != null ? String(it.numberText) : "",
          heightPt: Number(it.heightPt) || 0, fontSize: Number(it.fontSize) || 12,
        });
        byKey[key] = it;
      }
      const p = MathCraftNumber.planExternal(items, { bracket: bracket });
      return {
        ok: true, total: p.total, numbered: p.numbered, changes: p.changes,
        names: p.names, duplicates: p.duplicates, nonExternal: 0, skippedCount: 0, skipped: [],
        _items: byKey,
      };
    }
    async applyNumbering(plan) {
      if (!plan || !Array.isArray(plan.changes)) return { ok: false, message: "编号计划无效" };
      const byKey = plan._items || {};
      let applied = 0, skipped = 0;
      const warnings = [];
      for (const c of plan.changes) {
        const it = byKey[c.key];
        if (!it) { skipped++; continue; }
        const cur = String(it.numberText != null ? it.numberText : "");
        if (cur !== c.oldText) { skipped++; warnings.push("编号已变化，跳过：" + cur); continue; }
        it.numberText = c.newText;
        it.numberTag = Object.assign({}, it.numberTag || {}, { text: c.newText, raw: c.tag, named: !!c.named, name: c.name || "" });
        applied++;
      }
      if (applied) this.onChange();
      return {
        ok: true, applied: applied, skipped: skipped, warnings: warnings,
        total: plan.total, names: plan.names || {}, duplicates: plan.duplicates || [],
      };
    }
    async renumberAll(opts) {
      const plan = await this.planNumbering(opts);
      if (!plan.ok) return plan;
      if (!plan.changes.length) {
        return { ok: true, applied: 0, skipped: 0, warnings: [], total: plan.total, names: plan.names || {}, duplicates: plan.duplicates || [] };
      }
      const r = await this.applyNumbering(plan);
      return Object.assign({}, r, { plan: { total: plan.total, names: plan.names || {}, duplicates: plan.duplicates || [] } });
    }

    /** 只给「当前刚插入/替换的公式」取号（自动更新编号关闭时用）：不写其它公式的编号，返回 totalChanges 供提示可能重号 */
    async renumberCurrent(opts) {
      const plan = await this.planNumbering(opts);
      if (!plan.ok) return plan;
      const meta = { total: plan.total, names: plan.names || {}, duplicates: plan.duplicates || [] };
      const all = plan.changes || [];
      const key = opts && opts.currentId != null ? String(opts.currentId) : null;
      const rec = key != null ? all.find((c) => c.key === key) : null;
      const base = Object.assign({ ok: true, applied: 0, skipped: 0, warnings: [], totalChanges: all.length, plan: meta }, meta);
      if (!rec) return base;
      const single = { ok: true, total: plan.total, changes: [rec], names: plan.names, duplicates: plan.duplicates, _items: plan._items, skippedCount: 0 };
      const r = await this.applyNumbering(single);
      return Object.assign({}, base, r, { totalChanges: all.length, plan: meta });
    }

    /** 模拟：在“正文光标处”插入引用（真实 WPS 里是正文文本 + 书签；这里记在 refs 数组） */
    async insertReference(f) {
      const type = f && f.type === "ref" ? "ref" : "eq";
      const name = String((f && f.name) || "").trim();
      const text = String((f && f.text) || "");
      if (!name || !text) return { ok: false, message: "引用内容为空" };
      let seq = 1;
      let bm = MathCraftNumber.encodeRefBookmark(type, name, seq);
      if (!bm) return { ok: false, message: "引用名太长或含特殊字符（建议 16 个字符以内）" };
      while (this.refs.some((r) => r.bookmark === bm)) {
        seq += 1;
        bm = MathCraftNumber.encodeRefBookmark(type, name, seq);
        if (!bm) return { ok: false, message: "同名引用过多或名字太长" };
      }
      const id = "r" + this.nextRefId++;
      this.refs.push({ id, type, name, text, bookmark: bm });
      this.onChange();
      return { ok: true, id, bookmark: bm, text };
    }

    async planReferences(opts) {
      const bracket = opts && opts.bracket === "zh" ? "zh" : "en";
      // 1.7.6：可传入「编号更新后」的 names（来自 planNumbering），这样编号+引用一起更新时引用预览按新编号算
      let names;
      if (opts && opts.names && typeof opts.names === "object") {
        names = opts.names;
      } else {
        const plan = await this.planNumbering({ bracket });
        if (!plan.ok) return plan;
        names = plan.names || {};
      }
      const changes = [];
      const unresolved = [];
      let total = 0;
      for (const r of this.refs) {
        total++;
        if (names[r.name] == null) { unresolved.push({ name: r.name, bookmark: r.bookmark, text: r.text }); continue; }
        const want = MathCraftNumber.refText(r.type, names[r.name], bracket);
        if (want !== r.text) changes.push({ key: r.id, bookmark: r.bookmark, name: r.name, type: r.type, oldText: r.text, newText: want });
      }
      return { ok: true, total, changes, unresolved, names };
    }

    async applyReferences(plan) {
      if (!plan || !Array.isArray(plan.changes)) return { ok: false, message: "引用计划无效" };
      let applied = 0, skipped = 0;
      const warnings = [];
      for (const c of plan.changes) {
        const r = this.refs.find((x) => x.id === c.key);
        if (!r) { skipped++; continue; }
        if (r.text !== c.oldText) { skipped++; warnings.push("引用文本已变化，已跳过"); continue; }
        r.text = c.newText;
        applied++;
      }
      if (applied) this.onChange();
      return { ok: true, applied, skipped, warnings, total: plan.total, unresolved: plan.unresolved || [] };
    }

    async refreshReferences(opts) {
      const plan = await this.planReferences(opts);
      if (!plan.ok) return plan;
      const meta = { total: plan.total, names: plan.names || {}, unresolved: plan.unresolved || [] };
      if (!plan.changes.length) return Object.assign({ ok: true, applied: 0, skipped: 0, warnings: [] }, meta);
      const r = await this.applyReferences(plan);
      return Object.assign({}, r, meta);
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
        let numberText = "";
        try { numberText = this._numberTailText(doc, found.shape); } catch (e) { numberText = ""; }
        return { ...found, numberText: numberText, id: "wps-selection", selCount: formulaCount, docKey: this._docKey(doc) };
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

    /** 图形所在段落（先试 Shape.Range.Paragraphs，再按图形起点取 doc.Range(...).Paragraphs） */
    _paraOfShape(doc, sh) {
      if (!sh) return null;
      try {
        const ps = sh.Range && sh.Range.Paragraphs;
        if (ps && Number(ps.Count) >= 1) return ps.Item(1);
      } catch (e) {}
      try {
        const st = Number(sh.Range && sh.Range.Start);
        if (isFinite(st) && st >= 0) {
          const ps = doc.Range(st, st + 1).Paragraphs;
          if (ps && Number(ps.Count) >= 1) return ps.Item(1);
        }
      } catch (e) {}
      return null;
    }

    /** 外置编号公式段落里「图后 tab 之后的编号文本」；不是外置编号版式 / 读不到返回 ""（只读，不改文档） */
    _numberTailText(doc, sh) {
      try {
        const tw = this._textWidth(doc);
        if (!tw) return "";
        const para = this._paraOfShape(doc, sh);
        if (!para || !this._hasNumberTabs(para, tw)) return "";
        const after = Number(sh && sh.Range && sh.Range.End);
        const pEnd = Number(para.Range && para.Range.End);
        if (!(isFinite(after) && isFinite(pEnd) && pEnd - after >= 2 && pEnd - after <= 20)) return "";
        return String(doc.Range(after + 1, pEnd - 1).Text || "");
      } catch (e) { return ""; }
    }

    /** 扫描整篇文档，生成外置编号计划（只读）：
     *  只认「行间 + 有非星号 \tag + 段落是外置编号版式（居中/右对齐制表位）+ 图后紧跟短编号文本」的公式；
     *  行内公式 / 图内编号 / 非外置版式 / \tag* 一律跳过（非外置的数量记在 nonExternal）。
     *  bracket 为当前括号样式（命名/自动编号按它生成显示文本）；\tag{数字} 保持字面值。
     *  返回值里的 _items 仅供 applyNumbering 内存使用。 */
    async planNumbering(opts) {
      const Num = typeof MathCraftNumber !== "undefined" ? MathCraftNumber : null;
      if (!Num) return { ok: false, message: "编号模块（equation-number.js）未加载", total: 0, changes: [] };
      const doc = this._activeDoc();
      if (!doc) return { ok: false, message: "当前没有活动的 WPS 文档，请先激活要编号的文档", total: 0, changes: [] };
      const bracket = opts && opts.bracket === "zh" ? "zh" : "en";
      let shapes = null;
      try { shapes = doc.InlineShapes; } catch (e) { shapes = null; }
      const count = shapes ? Math.max(0, Number(shapes.Count) || 0) : 0;
      const limit = Math.min(count, 2000);
      const textW = this._textWidth(doc);
      const items = [];
      const byKey = {};
      const skipped = [];
      let nonExternal = 0;
      for (let i = 1; i <= limit; i++) {
        let sh = null;
        try { sh = shapes.Item(i); } catch (e) { continue; }
        if (!sh) continue;
        let meta = null;
        try { meta = decodeFormulaAlt(this._readAlt(sh)); } catch (e) { meta = null; }
        if (!meta || !meta.display) continue;
        const tt = Num.splitTopTag(String(meta.latex || ""));
        if (!tt.tag || tt.star) continue;
        let para = null;
        try { para = this._paraOfShape(doc, sh); } catch (e) { para = null; }
        if (!textW || !para || !this._hasNumberTabs(para, textW)) { nonExternal++; continue; }
        let after = NaN, pEnd = NaN, start = NaN;
        try { after = Number(sh.Range.End); } catch (e) {}
        try { pEnd = Number(para.Range.End); } catch (e) {}
        try { start = Number(sh.Range.Start); } catch (e) {}
        if (!(isFinite(after) && isFinite(pEnd) && isFinite(start) && pEnd - after >= 2 && pEnd - after <= 20)) {
          skipped.push({ key: "s" + i, reason: "编号范围不可读" });
          continue;
        }
        let oldText = "";
        try { oldText = String(doc.Range(after + 1, pEnd - 1).Text || ""); } catch (e) { oldText = ""; }
        const key = "s" + i;
        const item = {
          key: key, latex: String(meta.latex || ""), text: oldText,
          heightPt: Number(sh.Height) || 0, fontSize: Number(meta.fontSize) || 12,
          start: start, shape: sh,
        };
        items.push(item);
        byKey[key] = item;
      }
      items.sort((a, b) => a.start - b.start);
      const p = Num.planExternal(items, { bracket: bracket });
      return {
        ok: true, total: p.total, numbered: p.numbered, changes: p.changes,
        names: p.names, duplicates: p.duplicates,
        nonExternal: nonExternal, skippedCount: skipped.length, skipped: skipped,
        truncated: count > limit, _items: byKey,
      };
    }

    /** 应用编号计划：只改外置编号段落里「图后 tab 之后的编号文本」，并按新文本设字号与垂直居中；
     *  按文档位置倒序写入（编号长度可能变化）；写入前校对该位置当前编号仍等于计划时的旧值，不等则跳过并告警。 */
    async applyNumbering(plan) {
      if (!plan || !Array.isArray(plan.changes)) return { ok: false, message: "编号计划无效" };
      const doc = this._activeDoc();
      if (!doc) return { ok: false, message: "当前没有活动的 WPS 文档" };
      const byKey = plan._items || {};
      const recByKey = {};
      for (const c of plan.changes) recByKey[c.key] = c;
      const list = plan.changes.map((c) => byKey[c.key]).filter((x) => !!x);
      list.sort((a, b) => b.start - a.start);
      let applied = 0, skipped = 0;
      const warnings = [];
      const su = this._screenOff();
      try {
        for (const it of list) {
          const c = recByKey[it.key];
          try {
            const sh = it.shape;
            if (!sh || !c) { skipped++; continue; }
            const after = Number(sh.Range && sh.Range.End);
            const para = this._paraOfShape(doc, sh);
            if (!(isFinite(after) && after > 0) || !para) { skipped++; warnings.push("找不到编号位置，已跳过一处"); continue; }
            const pEnd = Number(para.Range && para.Range.End);
            if (!(isFinite(pEnd) && pEnd - after >= 2 && pEnd - after <= 20)) { skipped++; warnings.push("编号范围不可用，已跳过一处"); continue; }
            const nStart = after + 1;
            let cur = "";
            try { cur = String(doc.Range(nStart, pEnd - 1).Text || ""); } catch (e) { cur = ""; }
            if (cur !== "" && cur !== c.oldText) { skipped++; warnings.push("该处编号已变化（" + cur + "），已跳过"); continue; }
            const nr = doc.Range(nStart, pEnd - 1);
            if (!nr || typeof nr.Text === "undefined") { skipped++; warnings.push("编号范围不可写，已跳过一处"); continue; }
            nr.Text = c.newText;
            try {
              await this._styleNumberRange(
                doc, nStart, c.newText,
                { fontSize: c.fontSize, heightPt: Number(sh.Height) || c.heightPt }, 0
              );
            } catch (e) {}
            applied++;
          } catch (e) {
            skipped++;
            warnings.push("写入编号失败：" + (e && e.message ? e.message : e));
          }
        }
      } finally { this._screenRestore(su); }
      return {
        ok: true, applied: applied, skipped: skipped, warnings: warnings,
        total: plan.total, names: plan.names || {}, duplicates: plan.duplicates || [],
      };
    }

    /** 扫描并重排（plan + apply 一步）；供插入/替换后自动顺延与测试使用 */
    async renumberAll(opts) {
      const plan = await this.planNumbering(opts);
      if (!plan.ok) return plan;
      const meta = { total: plan.total, names: plan.names || {}, duplicates: plan.duplicates || [] };
      if (!plan.changes.length) {
        return Object.assign({ ok: true, applied: 0, skipped: 0, warnings: [], plan: meta }, meta);
      }
      const r = await this.applyNumbering(plan);
      return Object.assign({}, r, { plan: meta });
    }

    /** 只给「当前刚插入/替换的公式」（editingShape）取号：自动更新编号关闭时用，不写其它公式的编号。
     *  totalChanges = 全篇按新顺序应改的编号处数（用于提示「另有 N 个编号未调整，可能重号」）。 */
    async renumberCurrent(opts) {
      const plan = await this.planNumbering(opts);
      if (!plan.ok) return plan;
      const meta = { total: plan.total, names: plan.names || {}, duplicates: plan.duplicates || [] };
      const all = plan.changes || [];
      const cur = this.editingShape;
      let rec = null;
      if (cur) {
        const items = plan._items || {};
        for (const k of Object.keys(items)) {
          if (items[k].shape === cur) {
            const key = items[k].key;
            rec = all.find((c) => c.key === key) || null;
            break;
          }
        }
      }
      const base = Object.assign({ ok: true, applied: 0, skipped: 0, warnings: [], totalChanges: all.length, plan: meta }, meta);
      if (!rec) return base;
      const single = { ok: true, total: plan.total, changes: [rec], names: plan.names, duplicates: plan.duplicates, _items: plan._items, skippedCount: 0 };
      const r = await this.applyNumbering(single);
      return Object.assign({}, base, r, { totalChanges: all.length, plan: meta });
    }

    /** 列出文档里 MathCraft 的引用书签（只读）：名以 mc_e_ / mc_r_ 开头（格式见 core/equation-number.js） */
    _listRefBookmarks(doc) {
      const out = [];
      if (!doc) return out;
      let bms = null, count = 0;
      try { bms = doc.Bookmarks; count = Number(bms && bms.Count) || 0; } catch (e) { bms = null; count = 0; }
      if (!bms) return out;
      for (let i = 1; i <= count; i++) {
        let bm = null;
        try { bm = bms.Item(i); } catch (e) { continue; }
        if (!bm) continue;
        let name = "";
        try { name = String(bm.Name || ""); } catch (e) { name = ""; }
        if (!/^mc_[er]_/.test(name)) continue;
        let st = NaN, en = NaN, text = "";
        try {
          st = Number(bm.Range.Start);
          en = Number(bm.Range.End);
          text = String(bm.Range.Text || "");
        } catch (e) { continue; }
        if (!isFinite(st) || !isFinite(en)) continue;
        out.push({ name: name, start: st, end: en, text: text });
      }
      return out;
    }

    /** 在文档当前光标处插入引用：真实文本 + 书签（形如 (1) / 1），后续刷新只改这些书签范围。
     *  有选区时先折叠到选区末尾（不覆盖用户选中的正文）。书签创建失败仍插入文本，但返回 warning。 */
    async insertReference(f) {
      const Num = typeof MathCraftNumber !== "undefined" ? MathCraftNumber : null;
      if (!Num) return { ok: false, message: "引用模块（equation-number.js）未加载" };
      try {
        const doc = this._activeDoc();
        if (!doc) return { ok: false, message: "当前没有活动的 WPS 文档，请先在正文里点一下定位光标" };
        const type = f && f.type === "ref" ? "ref" : "eq";
        const name = String((f && f.name) || "").trim();
        const text = String((f && f.text) || "");
        if (!name || !text) return { ok: false, message: "引用内容为空" };
        const sel = this._activeSelection(doc);
        if (!sel || typeof sel.TypeText !== "function") return { ok: false, message: "取不到文档光标，请先在正文里点一下定位" };
        // 有选区先折叠到末尾，避免把选中的正文替换掉
        try {
          const sr = sel.Range;
          if (sr && Number(sr.End) > Number(sr.Start) && typeof sel.Collapse === "function") await sel.Collapse(0);
        } catch (e) {}
        // 选一个未占用的书签名（同名引用多次插入用序号区分）
        let bmName = null;
        for (let seq = 1; seq <= 200; seq++) {
          const cand = Num.encodeRefBookmark(type, name, seq);
          if (!cand) return { ok: false, message: "引用名太长或含特殊字符（建议 16 个字符以内，字母数字为主）" };
          let exists = false;
          try { exists = !!(doc.Bookmarks && doc.Bookmarks.Item(cand)); } catch (e) { exists = false; }
          if (!exists) { bmName = cand; break; }
        }
        if (!bmName) return { ok: false, message: "同名引用过多，无法再插入" };
        let start = NaN;
        try { start = Number(sel.Range && sel.Range.Start); } catch (e) { start = NaN; }
        await sel.TypeText(text);
        let endPos = NaN;
        try { endPos = Number(sel.Range && sel.Range.End); } catch (e) { endPos = NaN; }
        let range = null;
        if (isFinite(start)) { try { range = doc.Range(start, start + text.length); } catch (e) { range = null; } }
        if (!range && isFinite(endPos)) { try { range = doc.Range(endPos - text.length, endPos); } catch (e) { range = null; } }
        if (!range) {
          return { ok: true, text: text, warning: "已插入引用「" + text + "」，但无法定位书签范围（后续不会自动更新）" };
        }
        try {
          if (!doc.Bookmarks || typeof doc.Bookmarks.Add !== "function") throw new Error("宿主不支持 Bookmarks.Add");
          doc.Bookmarks.Add(bmName, range);
          return { ok: true, text: text, bookmark: bmName };
        } catch (e) {
          return {
            ok: true, text: text,
            warning: "已插入引用「" + text + "」，但当前 WPS 环境无法创建引用书签（后续不会自动更新）：" + (e && e.message ? e.message : e),
          };
        }
      } catch (e) {
        return { ok: false, message: "插入引用失败：" + (e && e.message ? e.message : e) };
      }
    }

    /** 扫描正文里的引用书签，计算新显示文本（只读）：eq → (1)/（1），ref → 1；
     *  名字解析用当前外置编号计划的 names（\tag{名字} 与 \label{名字}）；找不到的名字列入 unresolved，不改动。 */
    async planReferences(opts) {
      const Num = typeof MathCraftNumber !== "undefined" ? MathCraftNumber : null;
      if (!Num) return { ok: false, message: "引用模块（equation-number.js）未加载", changes: [] };
      const doc = this._activeDoc();
      if (!doc) return { ok: false, message: "当前没有活动的 WPS 文档", changes: [] };
      if (!doc.Bookmarks) return { ok: false, message: "当前 WPS 环境不支持书签，无法刷新引用", changes: [] };
      const bracket = opts && opts.bracket === "zh" ? "zh" : "en";
      // 1.7.6：可传入「编号更新后」的 names（来自 planNumbering）；否则按文档当前编号计划
      let names;
      if (opts && opts.names && typeof opts.names === "object") {
        names = opts.names;
      } else {
        const plan = await this.planNumbering({ bracket: bracket });
        if (!plan.ok) return plan;
        names = plan.names || {};
      }
      const raw = this._listRefBookmarks(doc);
      const changes = [];
      const unresolved = [];
      let total = 0;
      for (const bm of raw) {
        const dec = Num.decodeRefBookmark(bm.name);
        if (!dec) continue;
        total++;
        const disp = names[dec.name];
        if (disp == null) { unresolved.push({ name: dec.name, bookmark: bm.name, text: bm.text }); continue; }
        const want = Num.refText(dec.type, disp, bracket);
        if (bm.text !== want) {
          changes.push({ bookmark: bm.name, name: dec.name, type: dec.type, oldText: bm.text, newText: want, start: bm.start });
        }
      }
      changes.sort((a, b) => b.start - a.start);
      return { ok: true, total: total, changes: changes, unresolved: unresolved, names: names };
    }

    /** 应用引用刷新计划：只改每个引用书签范围内的文本（倒序），写后在同位置重建同名书签；
     *  写入前校对当前文本==计划 oldText，不一致/找不到书签则跳过告警。 */
    async applyReferences(plan) {
      if (!plan || !Array.isArray(plan.changes)) return { ok: false, message: "引用计划无效" };
      const doc = this._activeDoc();
      if (!doc) return { ok: false, message: "当前没有活动的 WPS 文档" };
      const bms = doc.Bookmarks;
      if (!bms) return { ok: false, message: "当前 WPS 环境不支持书签，无法刷新引用" };
      const list = plan.changes.slice().sort((a, b) => b.start - a.start);
      let applied = 0, skipped = 0;
      const warnings = [];
      const su = this._screenOff();
      try {
        for (const c of list) {
          try {
            let bm = null;
            try { bm = bms.Item(c.bookmark); } catch (e) { bm = null; }
            if (!bm) { skipped++; warnings.push("找不到引用书签（" + c.name + "），已跳过"); continue; }
            const cur = String(bm.Range && bm.Range.Text || "");
            if (cur !== c.oldText) { skipped++; warnings.push("引用内容已变化（" + cur + "），已跳过"); continue; }
            const st = Number(bm.Range.Start);
            if (!isFinite(st) || st < 0) { skipped++; continue; }
            const rr = doc.Range(st, st + cur.length);
            if (!rr || typeof rr.Text === "undefined") { skipped++; warnings.push("引用范围不可写，已跳过"); continue; }
            rr.Text = c.newText; // 替换文本会删掉范围里的旧书签
            let readdOk = true;
            try {
              if (typeof bms.Add !== "function") throw new Error("无 Bookmarks.Add");
              bms.Add(c.bookmark, doc.Range(st, st + c.newText.length));
            } catch (e) {
              readdOk = false;
              warnings.push("引用已更新但书签重建失败：" + (e && e.message ? e.message : e));
            }
            applied++;
            if (!readdOk) skipped++;
          } catch (e) {
            skipped++;
            warnings.push("刷新引用失败：" + (e && e.message ? e.message : e));
          }
        }
      } finally { this._screenRestore(su); }
      return { ok: true, applied: applied, skipped: skipped, warnings: warnings, total: plan.total, unresolved: plan.unresolved || [] };
    }

    /** 扫描并刷新引用（plan + apply 一步）；供保存/重排后自动刷新与测试使用 */
    async refreshReferences(opts) {
      const plan = await this.planReferences(opts);
      if (!plan.ok) return plan;
      const meta = { total: plan.total, names: plan.names || {}, unresolved: plan.unresolved || [] };
      if (!plan.changes.length) return Object.assign({ ok: true, applied: 0, skipped: 0, warnings: [] }, meta);
      const r = await this.applyReferences(plan);
      return Object.assign({}, r, meta);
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
