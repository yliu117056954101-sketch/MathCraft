// eqx WASM 加载与薄封装（无 wasm-bindgen；直接 alloc/读写线性内存）
(function () {
  "use strict";

  class EqxCore {
    constructor(exports) {
      this.x = exports;
      this.enc = new TextEncoder();
      this.dec = new TextDecoder();
    }

    _writeStr(s) {
      const bytes = this.enc.encode(s);
      const ptr = this.x.alloc(bytes.length);
      if (bytes.length) new Uint8Array(this.x.memory.buffer, ptr, bytes.length).set(bytes);
      return [ptr, bytes.length];
    }

    _free(ptr, len) {
      if (ptr && len) this.x.free_buf(ptr, len);
    }

    _takeBytes(ptr) {
      const len = this.x.last_len();
      let out = new Uint8Array(0);
      if (ptr && len) {
        out = new Uint8Array(this.x.memory.buffer, ptr, len).slice();
        this.x.free_buf(ptr, len);
      }
      return out;
    }

    _takeStr(ptr) {
      return this.dec.decode(this._takeBytes(ptr));
    }

    _withStr(s, fn) {
      const [p, l] = this._writeStr(s);
      try {
        return fn(p, l);
      } finally {
        this._free(p, l);
      }
    }

    meta() {
      return JSON.parse(this._takeStr(this.x.meta_json()));
    }

    tplIcon(id, px) {
      return this._withStr(id, (p, l) => this._takeBytes(this.x.tpl_icon(p, l, px)));
    }

    symIcon(ch, px) {
      return this._withStr(ch, (p, l) => this._takeBytes(this.x.sym_icon(p, l, px)));
    }

    renderLatex(latex, px, display) {
      return this._withStr(latex, (p, l) => this._takeBytes(this.x.render_latex(p, l, px, display ? 1 : 0)));
    }

    /** LaTeX → SVG 矢量图文本（透明底，字形已转 path） */
    renderSvg(latex, px, display) {
      return this._withStr(latex, (p, l) => this._takeStr(this.x.render_svg(p, l, px, display ? 1 : 0)));
    }

    /** 与 renderLatex 同参数渲染后的尺寸/基线信息：{ width, height, belowBaselinePx } */
    renderMetrics(latex, px, display) {
      return this._withStr(latex, (p, l) => {
        const txt = this._takeStr(this.x.render_metrics(p, l, px, display ? 1 : 0));
        try { return JSON.parse(txt || "{}"); } catch (e) { return {}; }
      });
    }

    // ---- 编辑器状态 ----
    reset() { this.x.ed_reset(); }
    setLatex(s) { this._withStr(s, (p, l) => this.x.ed_set_latex(p, l)); }
    setDisplay(b) { this.x.ed_set_display(b ? 1 : 0); }
    getDisplay() { return !!this.x.ed_get_display(); }
    latex() { return this._takeStr(this.x.ed_latex()); }
    insertTemplate(id) { return this._withStr(id, (p, l) => this.x.ed_insert_template(p, l)) === 1; }
    insertSymbol(s) { return this._withStr(s, (p, l) => this.x.ed_insert_symbol(p, l)) === 1; }
    backspace() { return this.x.ed_backspace() === 1; }
    del() { return this.x.ed_delete() === 1; }
    move(dir) { return this.x.ed_move(dir) === 1; }
    undo() { return this.x.ed_undo() === 1; }
    redo() { return this.x.ed_redo() === 1; }
    hit(x, y) { return this.x.ed_hit(x, y) === 1; }
    metrics() { return JSON.parse(this._takeStr(this.x.ed_metrics())); }
    emptySlots() { return JSON.parse(this._takeStr(this.x.ed_empty_slots())); }
    cursor() { return JSON.parse(this._takeStr(this.x.ed_cursor())); }
  }

  async function load(url) {
    const resp = await fetch(url);
    if (!resp.ok) throw new Error("wasm fetch failed: " + resp.status);
    const bytes = await resp.arrayBuffer();
    const { instance } = await WebAssembly.instantiate(bytes, {});
    return new EqxCore(instance.exports);
  }

  window.Eqx = { load };
})();
