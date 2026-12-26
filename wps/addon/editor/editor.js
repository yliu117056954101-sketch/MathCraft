// 公式编辑器（LaTeX 源码版）：源码输入 → 实时预览 → 定稿写入 WPS。
// WASM 只负责 LaTeX → PNG 渲染与调色板图标；不再维护二维光标/画布命中/空槽框。
// 交互：单击文档里的公式 → 源码回填 → 改完点「确定」原地替换；点正文（选区无公式）→ 复位新建，确定即插入。
(function () {
  "use strict";

  const $ = (id) => document.getElementById(id);

  const state = {
    eqx: null,
    meta: null,
    bridge: null,
    mock: null,
    tplCat: 0,
    symCat: 0,
    palTab: "tpl",
    display: false,
    numBracket: "en", // 编号括号：en=() / zh=（）（localStorage 持久化 mathcraft.numberBracket）
    refBracket: "en", // 引用括号：en=() / zh=（）（localStorage: mathcraft.refBracket，与编号分开）
    refKind: "eq", // 引用类型：eq=带括号 (1) / ref=纯数字 1（localStorage: mathcraft.refKind）
    autoNumber: true, // 自动更新编号：插入/替换公式后自动顺延全篇编号（mathcraft.autoNumber，默认开）
    autoRefs: true, // 自动更新引用：编号变化后自动刷新正文引用（mathcraft.autoRefs，默认开）
    fontSize: 12,
    fontFollow: true, // 新建公式时跟随光标/选区文字的字号；点 A−/A+ 或载入已有公式则切为手动
    ctxBusy: false,
    zoom: 1,
    editingId: null,
    editingShape: null,
    editingDocKey: null,
    previewUrl: null,
    valid: false,
    norm: "",
    iconCache: { tpl: {}, sym: {} },
    tplToken: 0,
    baselineKey: null,
    ignoreKey: null,
    suppressPoll: false,
    committing: false,
    pollBusy: false,
    // 自动编号（1.7.0）：文档当前编号快照 { names:{名字:编号}, total:N } 与正在编辑公式的现有编号文本
    numberCache: { names: {}, total: 0 },
    currentNumberText: "",
  };
  window.__formulaEditor = state;

  function toast(msg) {
    const el = $("toast");
    el.textContent = msg;
    el.classList.add("show");
    clearTimeout(toast._t);
    toast._t = setTimeout(() => el.classList.remove("show"), 2200);
  }

  /** 括号样式：en=英文圆括号 ( ) / zh=中文全角括号（ ）。
   *  1.7.2 起编号与引用分开配置（localStorage: mathcraft.numberBracket / mathcraft.refBracket）；
   *  旧版只有 numberBracket：迁移时引用默认跟随旧值。 */
  function loadAutoFlag(key) {
    try {
      const v = localStorage.getItem(key);
      return !(v === "0" || v === "off" || v === "false");
    } catch (e) { return true; }
  }
  function loadFormats() {
    let num = "en", ref = "en", refKind = "eq";
    try {
      const old = localStorage.getItem("mathcraft.numberBracket");
      num = old === "zh" ? "zh" : "en";
      const rv = localStorage.getItem("mathcraft.refBracket");
      ref = rv === "zh" ? "zh" : rv === "en" ? "en" : num;
      refKind = localStorage.getItem("mathcraft.refKind") === "ref" ? "ref" : "eq";
    } catch (e) {}
    return { num: num, ref: ref, refKind: refKind, autoNumber: loadAutoFlag("mathcraft.autoNumber"), autoRefs: loadAutoFlag("mathcraft.autoRefs") };
  }
  function fmtNumber(tag, style) {
    return style === "zh" ? "（" + tag + "）" : "(" + tag + ")";
  }

  // ---------- 自动编号（1.7.0 起：\tag{名字} 按文档顺序自动取号；\tag{数字} 保持固定） ----------
  function numOfName(name) {
    const cache = state.numberCache || { names: {}, total: 0 };
    if (cache.names && cache.names[name] != null) return String(cache.names[name]);
    if (state.editingId != null && state.currentNumberText) {
      const raw = MathCraftNumber.rawNumberText(state.currentNumberText);
      if (/^[0-9]+$/.test(raw)) return raw;
    }
    return "自动";
  }
  function previewNumberFor(tt) {
    if (tt.star) return tt.tag;
    if (MathCraftNumber.isNamedTag(tt.tag, tt.star)) return fmtNumber(numOfName(tt.tag), state.numBracket);
    return fmtNumber(tt.tag, state.numBracket);
  }
  function applyNumberCache(src) {
    const names = (src && src.names) || (src && src.plan && src.plan.names) || {};
    const total = Number(src && (src.total != null ? src.total : src.plan && src.plan.total)) || 0;
    state.numberCache = { names: Object.assign({}, names), total: total };
    updateRefSelect();
  }
  function updateRefSelect() {
    const sel = $("selRefName");
    if (!sel) return;
    const names = (state.numberCache && state.numberCache.names) || {};
    const keys = Object.keys(names).sort();
    const prev = sel.value;
    sel.innerHTML = "";
    if (!keys.length) {
      const o = document.createElement("option");
      o.value = "";
      o.textContent = "（先给公式起名）";
      sel.appendChild(o);
      sel.disabled = true;
    } else {
      sel.disabled = false;
      for (const k of keys) {
        const o = document.createElement("option");
        o.value = k;
        o.textContent = k + "（" + names[k] + "）";
        sel.appendChild(o);
      }
      if (prev && names[prev] != null) sel.value = prev;
      else sel.value = keys[0];
    }
    updateRefButtons();
  }
  function updateRefButtons() {
    const sel = $("selRefName");
    const hasTarget = !!(sel && !sel.disabled && sel.value);
    const canInsert = !!(state.bridge && typeof state.bridge.insertReference === "function");
    const ib = $("btnInsertRef");
    if (ib) ib.disabled = !(canInsert && hasTarget);
  }
  async function insertReference() {
    const sel = $("selRefName");
    const name = sel ? sel.value : "";
    if (!name) {
      showError("还没有可引用的公式名字：先给行间公式写 \\tag{名字}（或 \\label{名字}）并插入", false);
      return;
    }
    if (!state.bridge || typeof state.bridge.insertReference !== "function") {
      showError("当前模式不支持在文档里插入引用", false);
      return;
    }
    // 用当前文档编号（必要时重新扫描一次，避免缓存过期）
    let plan = null;
    try { plan = await state.bridge.planNumbering({ bracket: state.numBracket }); } catch (e) { plan = null; }
    if (plan && plan.ok) applyNumberCache(plan);
    const num = state.numberCache.names[name];
    if (num == null) {
      showError("找不到名字「" + name + "」对应的编号公式（确认公式已插入，且带 \\tag{" + name + "} 或 \\label{" + name + "}）", false);
      return;
    }
    const type = state.refKind === "ref" ? "ref" : "eq";
    const text = MathCraftNumber.refText(type, num, state.refBracket);
    let res = null;
    try { res = await state.bridge.insertReference({ type: type, name: name, text: text }); }
    catch (e) { res = { ok: false, message: e && e.message ? e.message : e }; }
    if (res && res.ok) {
      if (res.warning) { showError(res.warning, false); toast(res.warning); }
      else { showError("", false); toast("已在正文光标处插入引用 " + text + (type === "ref" ? "（纯编号）" : "") + "，编号变化时会自动更新"); }
    } else {
      const m = (res && res.message) || "未知原因";
      showError("插入引用失败：" + m, false);
      toast("插入引用失败：" + m);
    }
  }
  async function scanNumberCache() {
    if (!state.bridge || typeof state.bridge.planNumbering !== "function") return null;
    try {
      const plan = await state.bridge.planNumbering({ bracket: state.numBracket });
      if (plan && plan.ok) applyNumberCache(plan);
      return plan;
    } catch (e) { return null; }
  }
  let pendingUpdPlan = null; // { num: 编号计划|null, ref: 引用计划|null }：待确认的更新计划
  function hideRenumConfirm() {
    pendingUpdPlan = null;
    const box = $("renumConfirm");
    if (box) box.hidden = true;
  }
  function setUpdChk(id, on, ok) {
    const lbl = $(id === "chkUpdNum" ? "lblUpdNum" : "lblUpdRef");
    const cb = $(id);
    if (!cb) return;
    cb.disabled = !ok;
    cb.checked = !!ok && !!on;
    if (lbl) lbl.classList.toggle("off", !ok);
  }
  // 1.7.6：合并更新入口——扫描编号（按顺序计划）与引用（按编号更新后的名字表预览），
  // 确认条里可分别勾选「编号」「引用」，应用前不写入；默认都勾（自动更新引用关闭且编号有变化时引用默认不勾）
  async function startUpdateAll() {
    const bridge = state.bridge;
    const canNum = !!(bridge && typeof bridge.planNumbering === "function");
    const canRef = !!(bridge && typeof bridge.planReferences === "function");
    if (!canNum && !canRef) { toast("当前模式不支持更新编号与引用"); return; }
    let numPlan = null;
    if (canNum) {
      try { numPlan = await bridge.planNumbering({ bracket: state.numBracket }); }
      catch (e) { showError("扫描编号失败：" + (e && e.message ? e.message : e), false); return; }
      if (!numPlan || !numPlan.ok) { showError((numPlan && numPlan.message) || "扫描编号失败", false); return; }
      applyNumberCache(numPlan);
    }
    const numChanges = numPlan ? (numPlan.changes || []) : [];
    const numAvail = numChanges.length > 0;
    let refPlan = null, refErr = null;
    if (canRef) {
      try { refPlan = await bridge.planReferences({ bracket: state.refBracket, names: (numPlan && numPlan.names) || undefined }); }
      catch (e) { refErr = e && e.message ? e.message : String(e); refPlan = null; }
      if (refPlan && refPlan.ok && refPlan.names) applyNumberCache({ names: refPlan.names });
    } else {
      refErr = "当前模式不支持";
    }
    const refOk = !!(refPlan && refPlan.ok);
    const refChanges = refOk ? (refPlan.changes || []) : [];
    const refUnresolved = refOk ? (refPlan.unresolved || []) : [];
    const refAvail = refChanges.length > 0;
    if (!numAvail && !refAvail) {
      // 先 refresh 再写提示：refresh 可能清空错误条
      await refresh();
      if (refUnresolved.length) {
        showError("有引用找不到对应公式名字：" + refUnresolved.slice(0, 3).map((u) => u.name).join("、") + "（未改动）", false);
        toast("编号与引用都已是最新，但有 " + refUnresolved.length + " 处找不到名字");
      } else if (numPlan && !numPlan.total && (!refOk || !refPlan.total)) {
        showError("", false);
        toast("文档里还没有带 \\tag 的外置编号公式或书签引用");
      } else if (refErr) {
        showError("编号已是最新；引用无法扫描：" + refErr, false);
        toast("编号已是最新；引用无法扫描");
      } else {
        showError("", false);
        toast("编号与引用都已是最新");
      }
      return;
    }
    pendingUpdPlan = { num: numAvail ? numPlan : null, ref: refAvail ? refPlan : null };
    // 默认勾选：编号有变化就勾；引用有变化且（没关「自动更新引用」或编号本身无变化）就勾
    const refDefault = refAvail && (state.autoRefs || !numAvail);
    setUpdChk("chkUpdNum", numAvail, numAvail);
    setUpdChk("chkUpdRef", refDefault, refAvail);
    const numTxt = numPlan ? (numPlan.total || 0) : 0;
    const parts = [];
    if (numAvail) {
      const pv = numChanges.slice(0, 3).map((c) => (c.oldText || "(空)") + " → " + c.newText).join("、");
      let s = "将更新 " + numChanges.length + " / " + numTxt + " 个编号（" + pv + (numChanges.length > 3 ? " 等" : "") + "）";
      if (numPlan.duplicates && numPlan.duplicates.length) s += "，名字重复：" + numPlan.duplicates.slice(0, 3).join("、");
      if (numPlan.skippedCount) s += "，另有 " + numPlan.skippedCount + " 处无法识别，将跳过";
      parts.push(s);
    } else {
      parts.push("编号已是最新（" + numTxt + " 个）");
    }
    if (refAvail) {
      const pv = refChanges.slice(0, 3).map((c) => (c.oldText || "(空)") + " → " + c.newText).join("、");
      let s = "将更新 " + refChanges.length + " / " + (refPlan.total || 0) + " 处引用（" + pv + (refChanges.length > 3 ? " 等" : "") + "）";
      parts.push(s);
    } else if (!refOk) {
      parts.push("引用无法扫描（" + ((refPlan && refPlan.message) || refErr || "不支持") + "）");
    } else if (refPlan.total) {
      parts.push("引用已是最新（" + refPlan.total + " 处）");
    } else {
      parts.push("还没有书签引用");
    }
    if (refUnresolved.length) parts.push(refUnresolved.length + " 处引用找不到名字（不改）");
    let msg = parts.join("；");
    msg += "。只改编号与书签引用文本，不动源码与其他正文。";
    if (numAvail && !state.autoRefs) msg += "（自动更新引用已关闭：引用默认不勾选）";
    const box = $("renumConfirm"), txt = $("renumText");
    txt.textContent = msg;
    box.hidden = false;
  }
  // 1.7.6：应用合并更新计划——勾选「编号」先改外置编号；勾选「引用」再改带书签引用（按新编号）；
  // 只勾「引用」未更新编号时按文档当前编号重新计算引用，避免引用拿到未落地的新编号
  async function applyUpdateAll() {
    const plan = pendingUpdPlan;
    if (!plan) { hideRenumConfirm(); return; }
    const cn = $("chkUpdNum"), cr = $("chkUpdRef");
    const wantNum = !!(plan.num && cn && !cn.disabled && cn.checked);
    const wantRef = !!(plan.ref && cr && !cr.disabled && cr.checked);
    if (!wantNum && !wantRef) {
      toast("未勾选任何更新项：请勾选「编号」或「引用」后再点应用");
      return;
    }
    hideRenumConfirm();
    const bridge = state.bridge;
    if (!bridge) return;
    const warns = [];
    try {
      let numRes = null;
      if (wantNum) {
        if (typeof bridge.applyNumbering !== "function") {
          showError("更新编号失败：当前模式不支持", false);
          return;
        }
        numRes = await bridge.applyNumbering(plan.num);
        if (!numRes || !numRes.ok) {
          showError("更新编号失败：" + ((numRes && numRes.message) || "未知原因"), false);
          return;
        }
        applyNumberCache(plan.num);
        if (numRes.skipped > 0) {
          warns.push("编号跳过 " + numRes.skipped + " 处：" + ((numRes.warnings || []).slice(0, 2).join("；") || "位置已变化"));
        }
      }
      let refPlan = plan.ref;
      let refNote = null;
      if (wantRef) {
        if (wantNum && numRes && numRes.skipped > 0) {
          refNote = "因编号有跳过，本次未更新引用（修复后可再点「更新编号和引用」）";
          refPlan = null;
        } else if (!wantNum && plan.num) {
          // 取消勾选编号：引用改按当前（未重排）编号重新扫描
          try {
            refPlan = await bridge.planReferences({ bracket: state.refBracket });
            if (!refPlan || !refPlan.ok) {
              refNote = "引用更新失败：" + ((refPlan && refPlan.message) || "扫描失败");
              refPlan = null;
            } else if (!refPlan.changes || !refPlan.changes.length) {
              refNote = "按当前编号，引用已是最新（编号未更新）";
              refPlan = null;
            }
          } catch (e) {
            refPlan = null;
            refNote = "引用更新失败：" + (e && e.message ? e.message : e);
          }
        }
      }
      let refRes = null;
      if (wantRef && refPlan) {
        if (typeof bridge.applyReferences !== "function") {
          refNote = "引用更新失败：当前模式不支持";
        } else {
          try {
            refRes = await bridge.applyReferences(refPlan);
            if (!refRes || !refRes.ok) {
              refNote = "引用更新失败：" + ((refRes && refRes.message) || "未知原因");
              refRes = null;
            } else if (refRes.skipped > 0) {
              warns.push("引用跳过 " + refRes.skipped + " 处：" + ((refRes.warnings || []).slice(0, 2).join("；") || "内容已变化"));
            }
          } catch (e) {
            refRes = null;
            refNote = "引用更新失败：" + (e && e.message ? e.message : e);
          }
        }
      }
      const parts = [];
      if (wantNum && numRes) parts.push("编号 " + (numRes.applied || 0) + " 个");
      if (wantRef && refRes) parts.push("引用 " + (refRes.applied || 0) + " 处");
      let leftNote = null;
      if (wantNum && numRes && plan.ref && plan.ref.changes && plan.ref.changes.length > 0 && !wantRef) {
        leftNote = (state.autoRefs ? "" : "自动更新引用已关闭，") + "引用未勾选（仍为旧编号）；可再点「更新编号和引用」刷新引用";
      }
      if (refNote) warns.push(refNote);
      if (leftNote) warns.push(leftNote);
      if (state.mock) renderMockDoc();
      await refresh();
      // 注意：refresh() 成功会清掉错误条，所以提示要在 refresh 之后再写，才能常驻
      if (warns.length) {
        showError("已更新" + (parts.length ? "：" + parts.join("、") : "完成") + "；" + warns.join("；"), !!leftNote && !refNote);
      } else {
        showError("", false);
      }
      toast("已更新" + (parts.length ? "：" + parts.join("、") : "完成") + (warns.length ? "（有跳过或未更新提示，见下方）" : ""));
    } catch (e) {
      showError("更新失败：" + (e && e.message ? e.message : e), false);
    }
  }
  async function silentRefreshRefs() {
    if (!state.bridge || typeof state.bridge.refreshReferences !== "function") return null;
    try {
      const rr = await state.bridge.refreshReferences({ bracket: state.refBracket });
      return rr && rr.ok ? rr : null;
    } catch (e) { return null; }
  }
  // ---------- 格式设置（1.7.2 起）：编号括号、引用括号、引用类型（带括号/纯数字）在单独设置界面配置 ----------
  let draftFormat = { num: "en", ref: "en", refKind: "eq", autoNumber: true, autoRefs: true };
  function refPreviewText(kind, bracket) {
    return kind === "ref" ? "1" : fmtNumber("1", bracket);
  }
  function renderSettings() {
    const n = draftFormat.num === "zh" ? "zh" : "en";
    const r = draftFormat.ref === "zh" ? "zh" : "en";
    const k = draftFormat.refKind === "ref" ? "ref" : "eq";
    const ne = $("setNumEn"), nz = $("setNumZh"), re = $("setRefEn"), rz = $("setRefZh");
    if (ne) ne.classList.toggle("active", n !== "zh");
    if (nz) nz.classList.toggle("active", n === "zh");
    if (re) re.classList.toggle("active", r !== "zh");
    if (rz) rz.classList.toggle("active", r === "zh");
    const ke = $("setRefKindEq"), kn = $("setRefKindNum");
    if (ke) ke.classList.toggle("active", k !== "ref");
    if (kn) kn.classList.toggle("active", k === "ref");
    const pn = $("setPvNum"), pr = $("setPvRef");
    if (pn) pn.textContent = fmtNumber("1", n);
    if (pr) pr.textContent = refPreviewText(k, r);
    const an = $("setAutoNumber"), ar = $("setAutoRefs");
    if (an) an.checked = !!draftFormat.autoNumber;
    if (ar) ar.checked = !!draftFormat.autoRefs;
  }
  function openSettings() {
    draftFormat = {
      num: state.numBracket, ref: state.refBracket, refKind: state.refKind,
      autoNumber: !!state.autoNumber, autoRefs: !!state.autoRefs,
    };
    renderSettings();
    const mask = $("settingsMask");
    if (mask) mask.hidden = false;
  }
  function closeSettings() {
    const mask = $("settingsMask");
    if (mask) mask.hidden = true;
  }
  function saveSettings() {
    const n = draftFormat.num === "zh" ? "zh" : "en";
    const r = draftFormat.ref === "zh" ? "zh" : "en";
    const k = draftFormat.refKind === "ref" ? "ref" : "eq";
    const an = !!draftFormat.autoNumber;
    const ar = !!draftFormat.autoRefs;
    state.numBracket = n;
    state.refBracket = r;
    state.refKind = k;
    state.autoNumber = an;
    state.autoRefs = ar;
    try {
      localStorage.setItem("mathcraft.numberBracket", n);
      localStorage.setItem("mathcraft.refBracket", r);
      localStorage.setItem("mathcraft.refKind", k);
      localStorage.setItem("mathcraft.autoNumber", an ? "1" : "0");
      localStorage.setItem("mathcraft.autoRefs", ar ? "1" : "0");
    } catch (e) {}
    closeSettings();
    updateChrome();
    refresh();
    toast("已保存：编号 " + fmtNumber("1", n) + " · 引用 " + refPreviewText(k, r) + "（" + (k === "ref" ? "纯数字" : "带括号") + "）" + " · 自动更新" + (an ? "开" : "关") + "/" + (ar ? "开" : "关"));
  }
  function setDraftFormat(which, val) {
    if (which === "num") draftFormat.num = val === "zh" ? "zh" : "en";
    else if (which === "ref") draftFormat.ref = val === "zh" ? "zh" : "en";
    else if (which === "refKind") draftFormat.refKind = val === "ref" ? "ref" : "eq";
    else if (which === "autoNumber") draftFormat.autoNumber = !!val;
    else if (which === "autoRefs") draftFormat.autoRefs = !!val;
    renderSettings();
  }

  // ---------- 源码读写 / 规范化 ----------

  function getSource() {
    const el = $("src");
    return el ? el.value : "";
  }
  function setSource(s) {
    const el = $("src");
    if (el && el.value !== s) el.value = s;
    hlErrPos = -1;
    updateHighlight();
    acUpdate();
  }

  /** 去掉用户从别处粘贴时常见的数学定界符：$$...$$、$...$、\[...\]、\(...\) */
  function normalizeSource(src) {
    let s = String(src == null ? "" : src).trim();
    let changed = true;
    while (changed && s.length >= 2) {
      changed = false;
      const pairs = [["$$", "$$"], ["$", "$"], ["\\[", "\\]"], ["\\(", "\\)"]];
      for (const [a, b] of pairs) {
        if (s.length >= a.length + b.length && s.startsWith(a) && s.endsWith(b)) {
          s = s.slice(a.length, s.length - b.length).trim();
          changed = true;
          break;
        }
      }
    }
    return s;
  }

  // ---------- 源码编辑器增强：语法高亮 / 括号配对 / 命令补全 / 错误定位（1.6.3 起） ----------

  const HL_CMD_DESC = {
    frac: "分式", sqrt: "根号", sum: "求和", prod: "连乘", int: "积分", lim: "极限", left: "自适应左定界符", right: "自适应右定界符",
    begin: "环境开始", end: "环境结束", text: "正体文本", mathrm: "正体", mathbf: "粗体", mathbb: "双线体", mathcal: "花体",
    mathfrak: "哥特体", mathsf: "无衬线", mathtt: "等宽", boldsymbol: "粗斜体", hat: "尖帽", bar: "上横线", vec: "向量箭头",
    tilde: "波浪", dot: "点", ddot: "双点", overline: "上划线", underline: "下划线", overbrace: "上花括号", underbrace: "下花括号",
    overset: "上方标注", underset: "下方标注", stackrel: "上方标注", boxed: "方框", phantom: "占位", textcolor: "文字颜色", color: "颜色",
    alpha: "α", beta: "β", gamma: "γ", delta: "δ", epsilon: "ϵ", theta: "θ", lambda: "λ", mu: "μ", pi: "π", sigma: "σ",
    phi: "ϕ", omega: "ω", Gamma: "Γ", Delta: "Δ", Theta: "Θ", Lambda: "Λ", Pi: "Π", Sigma: "Σ", Phi: "Φ", Omega: "Ω",
    to: "→", infty: "∞", partial: "∂", nabla: "∇", pm: "±", times: "×", cdot: "·", le: "≤", ge: "≥", ne: "≠", approx: "≈",
    in: "∈", subset: "⊂", cup: "∪", cap: "∩", forall: "∀", exists: "∃", quad: "空格 1em", qquad: "空格 2em",
    big: "大定界符", Big: "更大定界符", bigg: "特大定界符", Bigg: "最大定界符", substack: "多行下标", hspace: "水平空白",
    pmatrix: "圆括号矩阵", bmatrix: "方括号矩阵", cases: "分段函数", aligned: "对齐多行", gather: "居中多行", multline: "多行对齐", split: "拆分对齐", array: "数组",
  };

  function escHtml(s) {
    return String(s).replace(/&/g, "&amp;").replace(/</g, "&lt;").replace(/>/g, "&gt;");
  }

  /** 该位置的字符是否被奇数个反斜杠转义（\{ \} \\ 等） */
  function isEscapedAt(src, idx) {
    let n = 0;
    for (let k = idx - 1; k >= 0 && src[k] === "\\"; k--) n++;
    return n % 2 === 1;
  }

  /** 找 { } 的配对位置（跳过转义）；没有配对返回 -1 */
  function findBraceMatch(src, idx) {
    const ch = src[idx];
    if (ch !== "{" && ch !== "}") return -1;
    if (isEscapedAt(src, idx)) return -1;
    const dir = ch === "{" ? 1 : -1;
    let depth = 0;
    for (let i = idx; i >= 0 && i < src.length; i += dir) {
      const c = src[i];
      if ((c === "{" || c === "}") && !isEscapedAt(src, i)) {
        if (c === ch) depth++;
        else {
          depth--;
          if (depth === 0) return i;
        }
      }
    }
    return -1;
  }

  /** 生成源码高亮 HTML：命令/花括号/上下标/数字/注释；errPos 标红，pairA/pairB 配对高亮 */
  function buildHighlight(src, errPos, pairA, pairB) {
    const out = [];
    const n = src.length;
    let i = 0;
    const wrap = (cls, text) => '<span class="' + cls + '">' + escHtml(text) + "</span>";
    while (i < n) {
      const ch = src[i];
      if (ch === "\\") {
        let j = i + 1;
        if (j < n && /[A-Za-z]/.test(src[j])) {
          while (j < n && /[A-Za-z]/.test(src[j])) j++;
        } else if (j < n) {
          j++;
        }
        const cls = "hl-cmd" + (errPos >= i && errPos < j ? " hl-err" : "");
        out.push(wrap(cls, src.slice(i, j)));
        i = j;
        continue;
      }
      if (ch === "%") {
        let j = src.indexOf("\n", i);
        if (j < 0) j = n;
        out.push(wrap("hl-comment", src.slice(i, j)));
        i = j;
        continue;
      }
      if (ch === "{" || ch === "}") {
        let cls = "hl-brace";
        if (i === pairA || i === pairB) cls += " hl-brace-match";
        if (i === errPos) cls += " hl-err";
        out.push(wrap(cls, ch));
        i++;
        continue;
      }
      if (ch === "^" || ch === "_") {
        out.push(wrap("hl-script", ch));
        i++;
        continue;
      }
      if (/[0-9]/.test(ch)) {
        let j = i + 1;
        while (j < n && /[0-9.]/.test(src[j])) j++;
        out.push(wrap("hl-num" + (errPos >= i && errPos < j ? " hl-err" : ""), src.slice(i, j)));
        i = j;
        continue;
      }
      if (i === errPos) {
        out.push(wrap("hl-err", ch));
        i++;
        continue;
      }
      out.push(escHtml(ch));
      i++;
    }
    return out.join("");
  }

  let hlErrPos = -1;

  /** 重绘高亮层（与 textarea 同步滚动）；errPos 传入时记录为当前错误位置 */
  function updateHighlight(errPos) {
    const el = $("src");
    const pre = $("hl");
    if (!el || !pre) return;
    if (errPos !== undefined) hlErrPos = errPos;
    const src = el.value;
    let pairA = -1, pairB = -1;
    if (document.activeElement === el && el.selectionStart === el.selectionEnd) {
      const c = el.selectionStart;
      let idx = -1;
      if (src[c] === "{" || src[c] === "}") idx = c;
      else if (c > 0 && (src[c - 1] === "{" || src[c - 1] === "}")) idx = c - 1;
      if (idx >= 0) {
        const other = findBraceMatch(src, idx);
        if (other >= 0) {
          pairA = idx;
          pairB = other;
        }
      }
    }
    pre.innerHTML = buildHighlight(src, hlErrPos, pairA, pairB) + "\n";
    pre.scrollTop = el.scrollTop;
    pre.scrollLeft = el.scrollLeft;
  }

  // ---- 命令 / 环境自动补全 ----
  let acState = null;

  function acContext(src, caret) {
    const before = src.slice(0, caret);
    let m = /\\(?:begin|end)\{([A-Za-z*]*)$/.exec(before);
    if (m) {
      const prefix = m[1];
      const items = Array.from(KNOWN_ENVS)
        .filter((e) => e.indexOf(prefix) === 0)
        .sort((a, b) => a.length - b.length || a.localeCompare(b))
        .map((e) => ({ label: e, value: e, desc: HL_CMD_DESC[e] || "" }));
      if (items.length) return { type: "env", start: caret - prefix.length, prefix: prefix, items: items };
      return null;
    }
    m = /\\([A-Za-z]+)$/.exec(before);
    if (!m) return null;
    const prefix = m[1];
    const start = caret - prefix.length - 1; // 指向反斜杠本身
    // 排除 "\\alpha"（换行符）里第二个反斜杠的误触发：反斜杠前紧邻单个反斜杠（不是双反斜杠）时不当命令补全
    if (start >= 1 && before[start - 1] === "\\" && (start < 2 || before[start - 2] !== "\\")) return null;
    const items = Array.from(KNOWN_CMDS)
      .filter((c) => c.length > 1 && c.indexOf(prefix) === 0)
      .sort((a, b) => a.length - b.length || a.localeCompare(b))
      .slice(0, 12)
      .map((c) => ({ label: "\\" + c, value: c, desc: HL_CMD_DESC[c] || "" }));
    if (!items.length) return null;
    return { type: "cmd", start: start, prefix: prefix, items: items };
  }

  function acClose() {
    acState = null;
    const l = $("acList");
    if (l) l.hidden = true;
  }

  function acRender() {
    const l = $("acList");
    if (!l) return;
    if (!acState || !acState.items.length) {
      l.hidden = true;
      return;
    }
    l.innerHTML = acState.items
      .map(
        (it, i) =>
          '<div class="ac-item' + (i === acState.idx ? " active" : "") + '" data-i="' + i + '">' +
          '<span class="ac-cmd">' + escHtml(it.label) + "</span>" +
          (it.desc ? '<span class="ac-desc">' + escHtml(it.desc) + "</span>" : "") +
          "</div>"
      )
      .join("");
    l.hidden = false;
    const el = $("src");
    const r = el.getBoundingClientRect();
    const h = Math.min(176, l.scrollHeight + 8);
    l.style.position = "fixed";
    l.style.left = Math.max(4, r.left + 8) + "px";
    l.style.width = Math.max(120, r.width - 16) + "px";
    if (r.bottom + h + 6 <= window.innerHeight) l.style.top = r.bottom + 4 + "px";
    else l.style.top = Math.max(4, r.top - h - 4) + "px";
  }

  function acUpdate() {
    const el = $("src");
    if (!el || document.activeElement !== el) {
      acClose();
      return;
    }
    if (el.selectionStart !== el.selectionEnd) {
      acClose();
      return;
    }
    const ctx = acContext(el.value, el.selectionStart);
    if (!ctx) {
      acClose();
      return;
    }
    if (acState && acState.type === ctx.type && acState.start === ctx.start && acState.prefix === ctx.prefix) {
      acState.items = ctx.items;
      if (acState.idx >= ctx.items.length) acState.idx = 0;
    } else {
      acState = { type: ctx.type, start: ctx.start, prefix: ctx.prefix, items: ctx.items, idx: 0 };
    }
    acRender();
  }

  function acAccept(i) {
    if (!acState) return false;
    const el = $("src");
    const it = acState.items[i];
    if (!it) return false;
    const src = el.value;
    const before = src.slice(0, acState.start);
    const after = src.slice(el.selectionStart);
    // 命令补全：start 指向反斜杠本身，替换为 "\命令名 "；环境补全：start 在 { 之后，补 "名字}"
    const ins = acState.type === "env" ? it.value + "}" : "\\" + it.value + " ";
    el.value = before + ins + after;
    const caret = before.length + ins.length;
    el.setSelectionRange(caret, caret);
    acClose();
    hlErrPos = -1;
    updateHighlight();
    updateChrome();
    scheduleRefresh(0);
    return true;
  }

  // ---------- 源码校验（与 eqx latex.rs 支持的 LaTeX 子集保持一致） ----------

  const KNOWN_CMDS = new Set(
    (
      // 结构 / 环境 / 文本 / 间距 / 定界符名
      "frac dfrac tfrac binom dbinom tbinom overrightarrow overleftarrow overleftrightarrow xrightarrow xleftarrow sqrt left right begin end text mathrm operatorname textrm , : > ; ! quad qquad limits nolimits displaystyle textstyle overline underline overbrace underbrace " +
      "lfloor rfloor lceil rceil lbrace rbrace langle rangle vert Vert " +
      // 字体变体 / 堆叠标注 / 边框 / 占位 / 手动定界符 / 颜色 / 多行
      "mathbf mathit mathbb mathcal mathfrak mathsf mathtt boldsymbol bm overset underset stackrel boxed phantom hphantom vphantom big bigl bigr bigm Big Bigl Bigr Bigm bigg biggl biggr biggm Bigg Biggl Biggr Biggm textcolor color substack notag nonumber tag label " +
      // 重音
      "hat bar vec tilde dot ddot check breve acute grave widehat widetilde " +
      // 正体函数名
      "sin cos tan cot sec csc arcsin arccos arctan sinh cosh tanh log ln lg exp lim max min sup inf det gcd bmod mod deg dim ker Pr " +
      // 希腊字母
      "alpha beta gamma delta epsilon varepsilon zeta eta theta vartheta iota kappa lambda mu nu xi pi varpi rho varrho sigma varsigma tau upsilon phi varphi chi psi omega Gamma Delta Theta Lambda Xi Pi Sigma Upsilon Phi Psi Omega " +
      // 运算符 / 关系 / 箭头 / 逻辑 / 集合 / 其他符号
      "pm mp times div cdot circ le leq ge geq ne neq approx equiv sim propto infty partial nabla to rightarrow leftarrow Rightarrow Leftarrow Leftrightarrow leftrightarrow in notin subset subseteq cup cap emptyset forall exists cdotp ast prime ldots dots cdots vdots ddots angle perp parallel mid langle rangle sum prod coprod int iint iiint oint bigcup bigcap bigvee bigwedge"
    ).split(/\s+/)
  );
  // 单字符命令：\{ \} \| \\ \, \; \: \> \! 以及反斜杠+空格
  ["{", "}", "|", "\\", ",", ":", ">", ";", "!", " "].forEach((c) => KNOWN_CMDS.add(c));

  const KNOWN_ENVS = new Set(["pmatrix", "bmatrix", "Bmatrix", "vmatrix", "Vmatrix", "cases", "aligned", "align", "align*", "array", "split", "gather", "gather*", "multline", "multline*", "eqnarray", "eqnarray*"]);

  /** 返回 { ok, norm, error }：空源码时 ok=false 且 error 为空（未输入不是错误） */
  /** 拆出顶层 \tag{...} / \tag*{...}：返回 { base, tag, star }（tag=null 表示无编号）。
   *  规则统一放在 core/equation-number.js（宿主无关、可单测）；这里直接复用。 */
  function splitTopTag(src) {
    return MathCraftNumber.splitTopTag(src);
  }

  function validateSource(src) {
    const norm = normalizeSource(src);
    if (!norm) return { ok: false, norm: "", error: "", pos: -1 };
    const s = norm;
    const n = s.length;
    let depth = 0;
    let leftCnt = 0;
    let rightCnt = 0;
    let lastLeft = 0;
    let lastRight = 0;
    const envStack = [];
    let i = 0;
    while (i < n) {
      const ch = s[i];
      if (ch === "\\") {
        let j = i + 1;
        if (j >= n) return { ok: false, norm, error: "源码末尾多了一个反斜杠 \\", pos: i };
        if (/[A-Za-z]/.test(s[j])) {
          while (j < n && /[A-Za-z]/.test(s[j])) j++;
          const cmd = s.slice(i + 1, j);
          if (!KNOWN_CMDS.has(cmd)) {
            return { ok: false, norm, error: "不支持的命令：\\" + cmd + "（检查拼写，或用下方模板/符号面板插入）", pos: i };
          }
          if (cmd === "left") { leftCnt++; lastLeft = i; }
          else if (cmd === "right") { rightCnt++; lastRight = i; }
          else if (cmd === "begin" || cmd === "end") {
            let k = j;
            while (k < n && /\s/.test(s[k])) k++;
            if (s[k] !== "{") return { ok: false, norm, error: "\\" + cmd + " 后面缺少 {环境名}", pos: i };
            const close = s.indexOf("}", k);
            if (close < 0) return { ok: false, norm, error: "\\" + cmd + " 后的 {环境名} 没有闭合", pos: i };
            const env = s.slice(k + 1, close);
            if (cmd === "begin") {
              if (!KNOWN_ENVS.has(env)) return { ok: false, norm, error: "不支持的环境：" + env, pos: k };
              envStack.push(env);
            } else {
              if (!envStack.length) return { ok: false, norm, error: "\\end{" + env + "} 没有对应的 \\begin", pos: i };
              const top = envStack.pop();
              if (top !== env) return { ok: false, norm, error: "\\begin{" + top + "} 与 \\end{" + env + "} 不匹配", pos: i };
            }
            j = close + 1;
          }
          i = j;
          continue;
        }
        i += 2; // 单字符命令（\{ \} \\ \, 等）
        continue;
      }
      if (ch === "{") depth++;
      else if (ch === "}") {
        depth--;
        if (depth < 0) return { ok: false, norm, error: "多了一个右花括号 }", pos: i };
      }
      i++;
    }
    if (depth > 0) return { ok: false, norm, error: "缺少 " + depth + " 个右花括号 }", pos: n };
    if (envStack.length) return { ok: false, norm, error: "\\begin{" + envStack[envStack.length - 1] + "} 缺少对应的 \\end", pos: n };
    if (leftCnt > rightCnt) return { ok: false, norm, error: "\\left 缺少配对的 \\right", pos: lastLeft };
    if (rightCnt > leftCnt) return { ok: false, norm, error: "\\right 缺少配对的 \\left", pos: lastRight };
    return { ok: true, norm, error: "", pos: -1 };
  }

  // ---------- 模板片段 / 符号命令 ----------

  const CURSOR_MARK = "‸";

  /** 模板 id（与 WASM meta 的 tplCats[].items[].id 一致）→ 插入源码框的 LaTeX 片段，‸ 标记插入后光标位置 */
  const TPL_SNIPPETS = {
    Frac: "\\frac{‸}{}",
    Binom: "\\binom{‸}{}",
    Sqrt: "\\sqrt{‸}",
    SqrtDeg: "\\sqrt[‸]{}",
    Sup: "^{‸}",
    Sub: "_{‸}",
    SupSub: "{‸}_{}^{}",
    Prescript: "{}_{}^{}‸",
    Sum: "\\sum_{‸}^{}",
    Prod: "\\prod_{‸}^{}",
    Coprod: "\\coprod_{‸}^{}",
    Union: "\\bigcup_{‸}^{}",
    Intersect: "\\bigcap_{‸}^{}",
    Wedge: "\\bigwedge_{‸}^{}",
    Vee: "\\bigvee_{‸}^{}",
    Int: "\\int_{‸}^{}",
    Iint: "\\iint_{‸}^{}",
    Iiint: "\\iiint_{‸}^{}",
    Oint: "\\oint_{‸}^{}",
    Limit: "\\lim_{‸}",
    FnLog: "\\log_{‸}",
    FnLn: "\\ln‸",
    FnMax: "\\max_{‸}",
    FnMin: "\\min_{‸}",
    FnSup: "\\sup_{‸}",
    FnInf: "\\inf_{‸}",
    Paren: "\\left(‸\\right)",
    Bracket: "\\left[‸\\right]",
    Brace: "\\left\\{‸\\right\\}",
    Angle: "\\left\\langle‸\\right\\rangle",
    Norm: "\\left\\|‸\\right\\|",
    Abs: "\\left|‸\\right|",
    Floor: "\\left\\lfloor‸\\right\\rfloor",
    Ceil: "\\left\\lceil‸\\right\\rceil",
    LeftOnly: "\\left(‸\\right.",
    Matrix2: "\\begin{pmatrix} ‸ & \\\\ & \\end{pmatrix}",
    Mat12: "\\begin{pmatrix} ‸ & \\end{pmatrix}",
    Mat21: "\\begin{pmatrix} ‸ \\\\ \\\\ \\end{pmatrix}",
    Mat13: "\\begin{pmatrix} ‸ & & \\end{pmatrix}",
    Mat31: "\\begin{pmatrix} ‸ \\\\ \\\\ \\\\ \\end{pmatrix}",
    Mat33: "\\begin{pmatrix} ‸ & & \\\\ & & \\\\ & & \\end{pmatrix}",
    MatBracket2: "\\begin{bmatrix} ‸ & \\\\ & \\end{bmatrix}",
    MatDet2: "\\begin{vmatrix} ‸ & \\\\ & \\end{vmatrix}",
    Cases: "\\begin{cases} ‸ & \\\\ & \\end{cases}",
    Aligned: "\\begin{aligned} ‸ & \\\\ & \\end{aligned}",
    OverRight: "\\overrightarrow{‸}",
    OverLeft: "\\overleftarrow{‸}",
    XRight: "\\xrightarrow[]{‸}",
    XLeft: "\\xleftarrow[]{‸}",
    Overline: "\\overline{‸}",
    Underline: "\\underline{‸}",
    Overbrace: "\\overbrace{‸}^{}",
    Underbrace: "\\underbrace{‸}_{}",
    Hat: "\\hat{‸}",
    Bar: "\\bar{‸}",
    Vec: "\\vec{‸}",
    Tilde: "\\tilde{‸}",
    Dot: "\\dot{‸}",
    Ddot: "\\ddot{‸}",
    Check: "\\check{‸}",
    Breve: "\\breve{‸}",
    Acute: "\\acute{‸}",
    Grave: "\\grave{‸}",
    WideHat: "\\widehat{‸}",
    WideTilde: "\\widetilde{‸}",
  };

  /** 调色板符号（Unicode）→ 插入源码框的 LaTeX；没有对应命令的符号直接插原字符 */
  const SYM_LATEX = {
    // 关系
    "=": "=", "≠": "\\ne", "<": "<", ">": ">", "≤": "\\le", "≥": "\\ge", "≈": "\\approx", "≡": "\\equiv",
    "∼": "\\sim", "∝": "\\propto",
    // 运算
    "+": "+", "−": "−", "±": "\\pm", "∓": "\\mp", "×": "\\times", "÷": "\\div", "·": "\\cdot", "∘": "\\circ",
    "∗": "\\ast", "√": "\\sqrt{}", "∂": "\\partial", "∇": "\\nabla", "∑": "\\sum", "∏": "\\prod",
    "∫": "\\int", "∬": "\\iint", "∭": "\\iiint", "∮": "\\oint",
    // 箭头
    "→": "\\to", "←": "\\leftarrow", "↔": "\\leftrightarrow", "⇒": "\\Rightarrow", "⇐": "\\Leftarrow", "⇔": "\\Leftrightarrow",
    // 逻辑
    "∀": "\\forall", "∃": "\\exists",
    // 集合
    "∈": "\\in", "∉": "\\notin", "∅": "\\emptyset", "∪": "\\cup", "∩": "\\cap", "⊂": "\\subset", "⊆": "\\subseteq",
    // 希腊小写
    "α": "\\alpha", "β": "\\beta", "γ": "\\gamma", "δ": "\\delta", "ε": "\\varepsilon", "ζ": "\\zeta", "η": "\\eta",
    "θ": "\\theta", "ι": "\\iota", "κ": "\\kappa", "λ": "\\lambda", "μ": "\\mu", "ν": "\\nu", "ξ": "\\xi",
    "π": "\\pi", "ρ": "\\rho", "σ": "\\sigma", "τ": "\\tau", "υ": "\\upsilon", "φ": "\\varphi", "χ": "\\chi",
    "ψ": "\\psi", "ω": "\\omega",
    // 希腊大写
    "Γ": "\\Gamma", "Δ": "\\Delta", "Θ": "\\Theta", "Λ": "\\Lambda", "Ξ": "\\Xi", "Π": "\\Pi", "Σ": "\\Sigma",
    "Υ": "\\Upsilon", "Φ": "\\Phi", "Ψ": "\\Psi", "Ω": "\\Omega",
    // 杂项
    "∞": "\\infty", "∠": "\\angle", "′": "\\prime", "⊥": "\\perp", "∥": "\\parallel", "⋯": "\\cdots", "…": "\\ldots",
  };

  function tplSnippet(id) {
    const s = TPL_SNIPPETS[id];
    if (!s) return null;
    const i = s.indexOf(CURSOR_MARK);
    if (i < 0) return { text: s, caret: s.length };
    return { text: s.slice(0, i) + s.slice(i + CURSOR_MARK.length), caret: i };
  }

  /** 把文本插到源码框当前光标/选区处；caret 为插入文本内的光标偏移（缺省在末尾） */
  function insertIntoSource(text, caret) {
    const el = $("src");
    const start = el.selectionStart != null ? el.selectionStart : el.value.length;
    const end = el.selectionEnd != null ? el.selectionEnd : el.value.length;
    let ins = text;
    // \cmd 末尾补一个空格，避免 \alphax 这种粘连（LaTeX 源码里空格不参与排版）
    if (/\\[A-Za-z]+$/.test(ins)) ins += " ";
    el.focus();
    if (typeof el.setRangeText === "function") {
      el.setRangeText(ins, start, end, "end");
    } else {
      el.value = el.value.slice(0, start) + ins + el.value.slice(end);
      el.setSelectionRange(start + ins.length, start + ins.length);
    }
    const pos = start + (caret == null ? ins.length : caret);
    el.setSelectionRange(pos, pos);
    updateChrome();
    scheduleRefresh(0);
  }

  // ---------- 当前内容 key（判断是否改动过 / 是否与选中文档公式一致） ----------

  function keyOfMeta(m) {
    return JSON.stringify({
      latex: normalizeSource(m.latex),
      fontSize: Math.round((Number(m.fontSize) || 12) * 10) / 10,
      display: !!m.display,
    });
  }
  function currentKey() {
    return keyOfMeta({ latex: normalizeSource(getSource()), fontSize: state.fontSize, display: state.display });
  }
  function isDirty() {
    if (state.baselineKey === null) return false;
    return currentKey() !== state.baselineKey;
  }

  // ---- PNG DPI：给导出的 PNG 写入 pHYs（像素/米），让 WPS 按目标磅值自然尺寸插图，避免先撑大再缩回的页面闪动 ----
  let _crcTable = null;
  function crc32(bytes) {
    if (!_crcTable) {
      _crcTable = new Uint32Array(256);
      for (let n = 0; n < 256; n++) {
        let c = n;
        for (let k = 0; k < 8; k++) c = (c & 1) ? (0xedb88320 ^ (c >>> 1)) : (c >>> 1);
        _crcTable[n] = c >>> 0;
      }
    }
    let c = 0xffffffff;
    for (let i = 0; i < bytes.length; i++) c = _crcTable[(c ^ bytes[i]) & 0xff] ^ (c >>> 8);
    return (c ^ 0xffffffff) >>> 0;
  }

  /** 返回带 pHYs 的新 PNG 字节（在 IHDR 之后插入 pHYs 块） */
  function pngWithDpi(png, dpi) {
    try {
      if (dpi <= 0 || png.length < 33) return png;
      const dv = new DataView(png.buffer, png.byteOffset, png.byteLength);
      const ihdrLen = dv.getUint32(8);
      const insertAt = 8 + 12 + ihdrLen; // 8 签名 + IHDR(12+len)
      const ppm = Math.max(1, Math.round(dpi / 0.0254));
      const chunk = new Uint8Array(21);
      const cv = new DataView(chunk.buffer);
      cv.setUint32(0, 9); // data length
      chunk.set([0x70, 0x48, 0x59, 0x73], 4); // 'pHYs'
      cv.setUint32(8, ppm);
      cv.setUint32(12, ppm);
      chunk[16] = 1; // unit = meter
      const c = crc32(chunk.subarray(4, 17));
      cv.setUint32(17, c);
      const out = new Uint8Array(png.length + 21);
      out.set(png.subarray(0, insertAt), 0);
      out.set(chunk, insertAt);
      out.set(png.subarray(insertAt), insertAt + 21);
      return out;
    } catch (e) {
      return png;
    }
  }

  function blobToDataUrl(blob) {
    return new Promise((resolve, reject) => {
      const fr = new FileReader();
      fr.onload = () => resolve(fr.result);
      fr.onerror = reject;
      fr.readAsDataURL(blob);
    });
  }

  function loadImageBytes(bytes) {
    return new Promise((resolve, reject) => {
      const blob = new Blob([bytes], { type: "image/png" });
      const url = URL.createObjectURL(blob);
      const img = new Image();
      img.onload = () => resolve({ img, url, w: img.naturalWidth, h: img.naturalHeight });
      img.onerror = () => reject(new Error("PNG 解码失败"));
      img.src = url;
    });
  }

  // ---------- 调色板（模板/符号均只往源码框插片段） ----------

  function iconUrl(kind, key, px) {
    const cache = state.iconCache[kind];
    if (cache[key]) return Promise.resolve(cache[key]);
    const eqx = state.eqx;
    const bytes = kind === "tpl" ? eqx.tplIcon(key, px) : eqx.symIcon(key, px);
    if (!bytes || !bytes.length) return Promise.resolve("");
    const blob = new Blob([bytes], { type: "image/png" });
    const url = URL.createObjectURL(blob);
    cache[key] = url;
    return Promise.resolve(url);
  }

  function buildSelects() {
    const tplSel = $("selTpl");
    const symSel = $("selSym");
    tplSel.innerHTML = "";
    symSel.innerHTML = "";
    state.meta.tplCats.forEach((c, i) => {
      const o = document.createElement("option");
      o.value = String(i);
      o.textContent = c.name;
      tplSel.appendChild(o);
    });
    state.meta.symCats.forEach((c, i) => {
      const o = document.createElement("option");
      o.value = String(i);
      o.textContent = c.name;
      symSel.appendChild(o);
    });
    tplSel.value = String(state.tplCat);
    symSel.value = String(state.symCat);
    tplSel.addEventListener("change", () => {
      state.tplCat = Number(tplSel.value);
      tplSel.blur();
      renderTplPalette();
    });
    symSel.addEventListener("change", () => {
      state.symCat = Number(symSel.value);
      symSel.blur();
      renderSymPalette();
    });
  }

  function renderTplPalette() {
    const box = $("tplPal");
    box.innerHTML = "";
    const token = ++state.tplToken;
    for (const item of state.meta.tplCats[state.tplCat].items) {
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = "icon-btn tpl";
      btn.title = item.tip + "：" + (TPL_SNIPPETS[item.id] || "").replace(CURSOR_MARK, "");
      btn.dataset.tpl = item.id;
      btn.addEventListener("click", () => {
        const sn = tplSnippet(item.id);
        if (!sn) return;
        insertIntoSource(sn.text, sn.caret);
      });
      box.appendChild(btn);
      iconUrl("tpl", item.id, 34).then((url) => {
        if (!url || token !== state.tplToken) return;
        const im = document.createElement("img");
        im.src = url;
        im.alt = item.tip;
        btn.appendChild(im);
      });
    }
  }

  function renderSymPalette() {
    const box = $("symPal");
    box.innerHTML = "";
    for (const ch of Array.from(state.meta.symCats[state.symCat].symbols)) {
      const btn = document.createElement("button");
      btn.type = "button";
      btn.className = "icon-btn sym";
      const cmd = SYM_LATEX[ch] || ch;
      btn.title = "插入 " + cmd + "（" + ch + "）";
      btn.dataset.sym = ch;
      btn.addEventListener("click", () => {
        insertIntoSource(cmd);
      });
      box.appendChild(btn);
      iconUrl("sym", ch, 26).then((url) => {
        if (!url) return;
        const im = document.createElement("img");
        im.src = url;
        im.alt = ch;
        btn.appendChild(im);
      });
    }
  }

  // ---------- 预览 ----------

  /** 字号文本：整数不带小数，10.5 这类保留一位（中文五号=10.5pt） */
  function fmtPt(v) {
    const n = Math.round((Number(v) || 12) * 10) / 10;
    return (Math.abs(n - Math.round(n)) < 0.05 ? String(Math.round(n)) : n.toFixed(1)) + " pt";
  }

  function updateChrome() {
    $("lblFont").textContent = fmtPt(state.fontSize);
    const lf = $("lblFont");
    if (lf) {
      lf.title = state.fontFollow
        ? "跟随光标所在段落/文字的字号（" + fmtPt(state.fontSize) + "）；点 A−/A+ 可手动指定"
        : "手动指定字号 " + fmtPt(state.fontSize) + "；点「跟随」恢复跟随段落字号";
    }
    const ff = $("btnFontFollow");
    if (ff) {
      ff.classList.toggle("active", !!state.fontFollow);
      ff.title = state.fontFollow
        ? "已开启：新建公式自动采用光标处/选中文字的字号（点 A−/A+ 可手动覆盖）"
        : "已手动指定字号；点此恢复跟随段落/文字的字号";
    }
    $("lblZoom").textContent = Math.round(state.zoom * 100) + "%";
    $("btnInline").classList.toggle("active", !state.display);
    $("btnDisplay").classList.toggle("active", state.display);
    $("lblMode").textContent = state.display ? "行间" : "行内";
    const nh = $("numHint");
    if (nh) {
      nh.textContent = "编号 " + fmtNumber("1", state.numBracket) + " · 引用 " + fmtNumber("1", state.refBracket);
      nh.title = "当前格式：编号 " + fmtNumber("1", state.numBracket) + "，引用 " + fmtNumber("1", state.refBracket) + "（点「设置」修改）";
    }
    const bu = $("btnUpdateAll");
    if (bu) {
      const b = state.bridge;
      bu.disabled = !(b && (typeof b.planNumbering === "function" || typeof b.planReferences === "function"));
    }
    updateRefButtons();
    const tex = getSource();
    const n = Array.from(tex).length;
    $("lblStatus").textContent =
      "字号 " + fmtPt(state.fontSize) + (state.fontFollow ? "（跟随段落）" : "（手动）") + " · " +
      (state.display ? "行间公式" : "行内公式") + " · 缩放 " + Math.round(state.zoom * 100) + "%";
    $("lblSource").textContent = n ? n + " 字符" : "";
    $("lblSource").title = tex;
  }

  function updateOk() {
    const ok = $("btnOk");
    if (ok) ok.disabled = !!state.committing || !state.valid;
  }

  function showError(msg, warn) {
    const el = $("editorError");
    if (!el) return;
    el.textContent = msg || "";
    el.hidden = !msg;
    el.classList.toggle("warn", !!warn && !!msg);
  }

  function hidePreview(title) {
    const img = $("previewImg");
    img.hidden = true;
    img.removeAttribute("src");
    const pn = $("previewNum");
    if (pn) { pn.hidden = true; pn.textContent = ""; }
    const pbox = $("previewBox");
    if (pbox) pbox.style.paddingRight = "";
    if (state.previewUrl) {
      URL.revokeObjectURL(state.previewUrl);
      state.previewUrl = null;
    }
    const box = $("previewEmpty");
    box.hidden = false;
    const t = $("emptyTitle");
    const ex = $("examples");
    if (title) {
      t.textContent = title;
      if (ex) ex.hidden = true;
    } else {
      t.textContent = "在上方输入 LaTeX，或点「模板」里的图标拼一个";
      if (ex) ex.hidden = false;
    }
  }

  let refreshSeq = 0;
  let refreshTimer = 0;
  function scheduleRefresh(delay) {
    clearTimeout(refreshTimer);
    refreshTimer = setTimeout(refresh, delay == null ? 120 : delay);
  }

  async function refresh() {
    const eqx = state.eqx;
    if (!eqx) return;
    const seq = ++refreshSeq;
    updateChrome();
    const v = validateSource(getSource());
    state.norm = v.norm;
    if (v.error) {
      state.valid = false;
      showError(v.error, false);
      hidePreview("源码有误，修正后这里恢复预览");
      updateOk();
      return;
    }
    if (!v.norm) {
      state.valid = false;
      showError("", false);
      hidePreview();
      updateOk();
      return;
    }
    // 行间 + 顶层 \tag：预览按外置编号展示——只画公式本体，编号用右侧文本叠显（随编号括号设置变中文/英文）
    let previewSrc = v.norm;
    let previewNumText = "";
    if (state.display) {
      const tt = splitTopTag(v.norm);
      if (tt.tag && tt.base) {
        previewSrc = tt.base;
        previewNumText = previewNumberFor(tt);
      }
    }
    let png;
    try {
      png = eqx.renderLatex(previewSrc, 56 * state.zoom, state.display);
    } catch (e) {
      state.valid = false;
      showError("渲染失败：" + (e && e.message ? e.message : e), false);
      hidePreview("渲染失败，请检查源码");
      updateOk();
      return;
    }
    if (!png || png.length < 33) {
      state.valid = false;
      showError("当前源码渲染结果为空，请检查内容", false);
      hidePreview("没有可显示的内容，请检查源码");
      updateOk();
      return;
    }
    let loaded;
    try {
      loaded = await loadImageBytes(png);
    } catch (e) {
      state.valid = false;
      showError("预览生成失败：" + (e && e.message ? e.message : e), false);
      hidePreview("预览生成失败");
      updateOk();
      return;
    }
    if (seq !== refreshSeq) {
      URL.revokeObjectURL(loaded.url);
      return;
    }
    state.valid = true;
    showError("", false);
    updateOk();
    if (state.previewUrl) URL.revokeObjectURL(state.previewUrl);
    state.previewUrl = loaded.url;
    const img = $("previewImg");
    img.src = loaded.url;
    img.hidden = false;
    $("previewEmpty").hidden = true;
    const pn = $("previewNum");
    const pbox = $("previewBox");
    if (pn) {
      if (previewNumText) {
        pn.textContent = previewNumText;
        pn.style.fontSize = Math.max(12, Math.round(56 * state.zoom)) + "px";
        pn.hidden = false;
        // 右侧编号已显示：给预览区右侧留出编号宽度，公式整体居中时不与编号重叠
        if (pbox) pbox.style.paddingRight = (pn.offsetWidth + 22) + "px";
      } else {
        pn.hidden = true;
        pn.textContent = "";
        if (pbox) pbox.style.paddingRight = "";
      }
    }
  }

  // ---------- 导出 / 提交 ----------

  // 跟随光标处/选中文字的字号（1.4.4 起）：仅在「新建公式」且跟随开启时生效；
  // WPS 里取不到字号（如纯空段）时保持当前字号不动。
  async function syncFontFromContext() {
    if (!state.bridge || typeof state.bridge.getContextFontSize !== "function") return false;
    if (state.ctxBusy) return false;
    state.ctxBusy = true;
    try {
      const info = await state.bridge.getContextFontSize();
      const raw = info && typeof info === "object" ? info.size : info;
      const sz = Number(raw);
      if (!isFinite(sz) || sz < 5 || sz > 96) return false;
      const v = Math.max(5, Math.min(96, Math.round(sz * 10) / 10));
      if (Math.abs(v - Number(state.fontSize)) < 0.05) return false;
      state.fontSize = v;
      updateChrome();
      return true;
    } catch (e) {
      return false;
    } finally {
      state.ctxBusy = false;
    }
  }

  // 行内基线对齐开关（/update/status 的 config.baselineAlign，默认开；取不到时按开处理）
  function baselineAlignEnabled() {
    try {
      return !(UP && UP.data && UP.data.config && UP.data.config.baselineAlign === false);
    } catch (e) {
      return true;
    }
  }

  /** 导出当前公式为 SVG 矢量图（透明底，字形轮廓已转 path，不依赖查看端字体） */
  function exportSvg() {
    const src = getSource();
    const v = validateSource(src);
    if (!v.ok) {
      if (v.error) showError(v.error, false);
      return;
    }
    try {
      const svg = eqx.renderSvg(v.norm, 288, !!state.display);
      if (!svg || svg.indexOf("<svg") !== 0) {
        toast("SVG 生成失败");
        return;
      }
      const blob = new Blob([svg], { type: "image/svg+xml;charset=utf-8" });
      const url = URL.createObjectURL(blob);
      const a = document.createElement("a");
      a.href = url;
      a.download = "mathcraft-" + Date.now() + ".svg";
      document.body.appendChild(a);
      a.click();
      a.remove();
      setTimeout(() => URL.revokeObjectURL(url), 1000);
      toast("已导出 SVG 矢量图");
    } catch (e) {
      toast("SVG 导出失败：" + (e && e.message ? e.message : e));
    }
  }

  async function exportFormula(norm, inlineTagOnly) {
    const eqx = state.eqx;
    // 行间 + 顶层 \tag：图里只画公式本体（编号交给段落制表位右对齐）；latex 元数据仍保留完整 \tag。
    // inlineTagOnly=true（外置版式不可用时的回退）或行内公式：编号画在图内，保持原行为。
    let renderSrc = norm;
    let numberTag = null;
    if (state.display && !inlineTagOnly) {
      const tt = splitTopTag(norm);
      if (tt.tag && tt.base) {
        renderSrc = tt.base;
        const named = MathCraftNumber.isNamedTag(tt.tag, tt.star);
        numberTag = {
          text: tt.star ? tt.tag : fmtNumber(named ? numOfName(tt.tag) : tt.tag, state.numBracket),
          raw: tt.tag, star: tt.star, named: named, name: named ? tt.tag : "",
        };
      }
    } else if (state.display && inlineTagOnly) {
      // 回退图内编号（段落非空等）：命名 \tag{名字} 也要显示成编号（图内字体无法显示名字）；
      // 编辑已有公式时用其原编号，新建时按当前缓存的总数 +1 估一个（插件无法在段落里放外置编号时尽力而为）。
      const tt = splitTopTag(norm);
      if (tt.tag && tt.base && MathCraftNumber.isNamedTag(tt.tag, tt.star)) {
        let num = numOfName(tt.tag);
        if (num === "自动") num = String((Number(state.numberCache && state.numberCache.total) || 0) + 1);
        renderSrc = tt.base + " \\tag{" + num + "}";
      }
    }
    const rawPng = eqx.renderLatex(renderSrc, 288, state.display);
    if (!rawPng || rawPng.length < 33) throw new Error("渲染结果为空，无法写入");
    // 288px/em 的 PNG，按目标磅值写入 DPI：自然尺寸 = 目标显示尺寸，WPS 插入时无需先撑大再缩回
    const png = pngWithDpi(rawPng, (288 * 72) / Math.max(5, state.fontSize));
    const dv = new DataView(png.buffer, png.byteOffset, png.byteLength);
    const wpx = dv.getUint32(16);
    const hpx = dv.getUint32(20);
    const dataUrl = await blobToDataUrl(new Blob([png], { type: "image/png" }));
    // 公式基线对齐（行内/行间都算；开关关闭时跳过）：PNG 底边到公式基线的像素数 → 目标字号下的磅值。
    // 行间同样下移图片基线的意义：同段右侧手写编号/文字与公式基线对齐（否则编号会掉到公式下沿）。
    let belowBaselinePt = 0;
    if (baselineAlignEnabled()) {
      try {
        const mt = eqx.renderMetrics(renderSrc, 288, !!state.display);
        const px = Number(mt && mt.belowBaselinePx) || 0;
        belowBaselinePt = Math.round(((px * state.fontSize) / 288) * 100) / 100;
      } catch (e) { belowBaselinePt = 0; }
    }
    return {
      latex: norm,
      display: state.display,
      fontSize: Math.round(state.fontSize * 10) / 10,
      png,
      dataUrl,
      pngWidth: wpx,
      pngHeight: hpx,
      widthPt: (wpx / 288) * state.fontSize,
      heightPt: (hpx / 288) * state.fontSize,
      belowBaselinePt,
      numberTag,
    };
  }

  function setBusy(on) {
    state.committing = on;
    const ok = $("btnOk");
    if (ok) {
      ok.textContent = on ? "写入中…" : "确定";
      ok.classList.toggle("busy", on);
    }
    updateOk();
    const app = $("app");
    if (app) app.classList.toggle("busy", on);
  }

  async function commit() {
    if (!state.bridge || state.committing) return;
    // 提交前做一次同步校验（不等 debounce 的预览刷新）
    const v = validateSource(getSource());
    if (!v.ok) {
      state.norm = v.norm;
      if (v.error) {
        const el = $("src");
        const raw = getSource();
        let where = "";
        const pos = Number.isInteger(v.pos) && v.pos >= 0 ? v.pos : -1;
        if (pos >= 0) {
          const pre = raw.slice(0, Math.min(pos, raw.length));
          const lines = pre.split("\n");
          where = "（第 " + lines.length + " 行第 " + (lines[lines.length - 1].length + 1) + " 列）";
        }
        showError(v.error + where, false);
        if (el && pos >= 0) {
          el.focus();
          el.setSelectionRange(pos, Math.min(pos + 1, raw.length));
          updateHighlight(pos);
        } else if (el) {
          el.focus();
        }
        toast("源码有误，请先按提示修正");
      } else {
        toast("请先输入公式源码");
        showError("", false);
        const el = $("src");
        if (el) el.focus();
      }
      return;
    }
    clearTimeout(refreshTimer);
    showError("", false);
    const wasEditing = state.editingId != null;
    // 多文档标签保护：正在编辑的公式属于旧文档、当前活动文档却已切到别的文档时，
    // 不能把新图写进新文档/误删旧图，先提示切回（或清空后在新文档新建）。
    if (wasEditing && state.editingDocKey && state.bridge.getActiveDocKey) {
      let curKey = "";
      try { curKey = state.bridge.getActiveDocKey() || ""; } catch (e) { curKey = ""; }
      if (curKey && curKey !== state.editingDocKey) {
        showError("当前活动文档已切换，与正在编辑的公式不在同一文档；请切回原文档再点「确定」，或点「清空」后在新文档插入", false);
        toast("文档已切换，未写入");
        return;
      }
    }
    // 先给出即时反馈：按钮变成「写入中…」，编辑区暂时不可点
    setBusy(true);
    try {
      // 跟随段落字号：提交前同步读一次光标处字号，避免刚移动光标还没等到轮询就点确定
      if (state.fontFollow) await syncFontFromContext();
      let f;
      try {
        f = await exportFormula(v.norm);
      } catch (e) {
        showError("导出失败：" + (e && e.message ? e.message : e), false);
        return;
      }
      // 先把 PNG 传到本地服务（不碰文档、不改变选区）再写回文档，避免选中旧图后长时间等待造成顿挫
      if (state.bridge.prepareFormula) {
        try { await state.bridge.prepareFormula(f); } catch (e) {}
      }
      let res;
      if (wasEditing) res = await state.bridge.replaceFormula(state.editingId, f);
      else res = await state.bridge.insertFormula(f);
      // 外置编号不可用（段落非空 / 旧式公式 / 宿主不支持制表位）：退回图内编号重试一次
      // 括号样式只作用于外置编号文本；退回图内编号时数学字体没有全角括号，只能英文括号，必须明确提示
      if (res && !res.ok && res.fallbackInline && f.numberTag) {
        const zhFallback = state.numBracket === "zh" && !f.numberTag.star;
        try {
          f = await exportFormula(v.norm, true);
          if (state.bridge.prepareFormula) { try { await state.bridge.prepareFormula(f); } catch (e) {} }
          res = wasEditing ? await state.bridge.replaceFormula(state.editingId, f) : await state.bridge.insertFormula(f);
        } catch (e) {
          console.warn("MathCraft: 回退图内编号失败", e);
        }
        if (zhFallback) {
          const tip = "该段落无法使用外置编号版式（段落非空或选区受限），编号已退回公式图内；内置数学字体没有全角括号，此处只能显示英文括号 (1)";
          if (res && res.ok) {
            res = Object.assign({}, res, { warning: (res.warning ? res.warning + "；" : "") + tip });
          } else if (res) {
            res = Object.assign({}, res, { message: ((res.message || "未知错误") + "；" + tip) });
          }
        }
      }
      if (res && res.ok) {
        // 插入成功后也记住这个 shape / 条目，后续再点确定走替换，不会重复插入
        if (res.id != null) state.editingId = res.id;
        state.baselineKey = keyOfMeta(f);
        try {
          if (state.bridge.getActiveDocKey) {
            const k = state.bridge.getActiveDocKey();
            if (k) state.editingDocKey = k;
          }
        } catch (e) {}
        state.ignoreKey = null;
        // 1.7.0/1.7.4：插入/替换后自动顺延编号（只扫描并改写「外置编号版式」段落的编号文本；
        // \tag{名字} 按文档顺序取号、\tag{数字} 保持固定）。设置里「自动更新编号」关闭时只给当前公式取号，不动其它编号。
        let rn = null;
        let numberSkipped = 0;
        try {
          if (state.autoNumber) {
            if (state.bridge && typeof state.bridge.renumberAll === "function") {
              rn = await state.bridge.renumberAll({ bracket: state.numBracket });
            }
          } else if (state.bridge && typeof state.bridge.renumberCurrent === "function") {
            rn = await state.bridge.renumberCurrent({ bracket: state.numBracket, currentId: state.editingId });
            if (rn && rn.ok) numberSkipped = Math.max(0, Number(rn.totalChanges || 0) - Number(rn.applied || 0));
          }
        } catch (e) { rn = null; }
        if (rn && rn.ok) applyNumberCache(rn);
        // 1.7.1/1.7.4：编号变了且「自动更新引用」开启 → 刷新正文里带书签的引用（只改书签范围文本）
        let rr = null;
        if (state.autoRefs && rn && rn.ok && (rn.applied || 0) > 0) rr = await silentRefreshRefs();
        const refApplied = rr ? (rr.applied || 0) : 0;
        if (res.warning) {
          // 写入成功但有警告（例如外置编号文字未写入）：错误条常驻，别只靠一闪而过的 toast
          showError(res.warning, false);
          setTimeout(() => toast(res.warning), 800);
        } else if ((rn && rn.ok && rn.applied > 0) || refApplied > 0) {
          const bits = [];
          if (rn && rn.ok && rn.applied > 0) bits.push((state.autoNumber ? "自动顺延编号 " : "当前公式取号 ") + rn.applied + " 处");
          if (refApplied > 0) bits.push("刷新引用 " + refApplied + " 处");
          toast((wasEditing ? "已写入公式（更新）" : "已写入公式") + "，" + bits.join("、"));
        } else {
          toast(wasEditing ? "已写入公式（更新）" : "已写入公式");
        }
        if (!res.warning && !state.autoNumber && numberSkipped > 0) {
          showError("自动更新编号已关闭：仅当前公式取号；另有 " + numberSkipped + " 个编号未调整（可能重号/缺号），可点「重排编号」", true);
        } else if (!res.warning && ((rn && rn.ok && rn.skipped > 0) || (rr && rr.skipped > 0))) {
          const warns = [];
          if (rn && rn.ok && rn.skipped > 0) warns.push("编号 " + rn.skipped + " 处未更新：" + ((rn.warnings || []).slice(0, 2).join("；") || "位置已变化"));
          if (rr && rr.skipped > 0) warns.push("引用 " + rr.skipped + " 处未更新：" + ((rr.warnings || []).slice(0, 2).join("；") || "内容已变化"));
          showError("自动刷新有跳过：" + warns.join("；") + "；请点上方「重排编号」/「刷新引用」重试", false);
        }
        if (state.mock) renderMockDoc();
      } else {
        const m = (res && res.message) || "未知错误";
        showError("写入失败：" + m, false);
        toast("写入失败：" + m);
        console.error("commit failed:", res);
      }
    } catch (e) {
      showError("写入失败：" + (e && e.message ? e.message : e), false);
    } finally {
      setBusy(false);
    }
  }

  function cancel() {
    resetEditor();
    toast("已取消（清空为新建公式）");
  }

  /** 清空编辑器；keepIgnore=true 时忽略当前选中的公式（清空/取消后不要把刚放弃的公式又自动载入） */
  function resetEditor(keepIgnore) {
    if (keepIgnore !== false) {
      state.suppressPoll = true;
    } else {
      state.ignoreKey = null;
      state.suppressPoll = false;
    }
    state.display = false;
    state.fontFollow = true;
    state.editingId = null;
    state.editingShape = null;
    state.editingDocKey = null;
    if (state.bridge) state.bridge.editingShape = null;
    state.baselineKey = null;
    state.currentNumberText = "";
    hideRenumConfirm();
    setSource("");
    refresh();
  }

  function loadFormula(f) {
    state.display = !!f.display;
    state.fontFollow = false;
    if (f.fontSize) state.fontSize = Number(f.fontSize) || 12;
    state.editingId = f.id != null ? f.id : null;
    if (f.shape && state.bridge) state.bridge.editingShape = f.shape;
    state.editingShape = f.shape || null;
    state.editingDocKey = f.docKey || null;
    state.currentNumberText = String(f.numberText || "");
    if (!state.editingDocKey && state.bridge && state.bridge.getActiveDocKey) {
      try { state.editingDocKey = state.bridge.getActiveDocKey() || null; } catch (e) {}
    }
    state.baselineKey = keyOfMeta({ latex: String(f.latex || ""), fontSize: state.fontSize, display: state.display });
    state.ignoreKey = null;
    state.suppressPoll = false;
    hideRenumConfirm();
    setSource(String(f.latex || ""));
    clearTimeout(refreshTimer);
    refresh();
  }
  window.__loadFormula = loadFormula;

  // ---------- 跟随选区：点/选中文档里的公式图片 → 自动回填源码；点正文 → 复位新建 ----------

  function detachToBlank() {
    state.editingId = null;
    state.editingShape = null;
    state.editingDocKey = null;
    if (state.bridge) state.bridge.editingShape = null;
    state.baselineKey = null;
    state.ignoreKey = null;
    state.suppressPoll = false;
    state.display = false;
    state.fontFollow = true;
    state.currentNumberText = "";
    hideRenumConfirm();
    setSource("");
    clearTimeout(refreshTimer);
    refresh();
  }

  async function pollSelection() {
    if (!state.bridge || state.mock || state.pollBusy || state.committing || !state.eqx) return;
    state.pollBusy = true;
    try {
      const sel = await state.bridge.getSelectedFormula();
      if (!sel) {
        state.ignoreKey = null;
        state.suppressPoll = false;
        // 光标回到正文：若编辑器还挂着旧公式且没有未保存改动，就切回「新建公式」，
        // 这样直接输入再点确定 = 在光标处插入，而不是替换刚才那张公式。
        if ((state.editingId !== null || state.baselineKey !== null) && !isDirty()) {
          detachToBlank();
          toast("已切回新建公式（光标在正文中）");
        }
        if (state.fontFollow && state.editingId === null && state.baselineKey === null) {
          await syncFontFromContext();
        }
        return;
      }
      const key = keyOfMeta(sel);
      if (state.suppressPoll) {
        state.suppressPoll = false;
        state.ignoreKey = key;
        return;
      }
      if (key === state.ignoreKey) return;
      state.ignoreKey = null;
      if (key === state.baselineKey) return; // 正在编辑的就是这条
      // 选区里含多个公式（如拖选整段）时不猜，保留当前编辑内容
      if ((sel.selCount || 1) > 1) return;
      if (isDirty()) return; // 有未保存改动：不覆盖
      loadFormula({ ...sel, id: sel.id != null ? sel.id : "wps-selection" });
      toast("已载入选中的公式，修改后点「确定」原地更新");
    } catch (e) {
      // 轮询失败忽略（文档关闭、模态对话框等）
    } finally {
      state.pollBusy = false;
    }
  }

  // ---------- 模拟文档 ----------

  function renderMockDoc() {
    if (!state.mock) return;
    const box = $("mockList");
    box.innerHTML = "";
    $("mockCount").textContent = state.mock.items.length ? "（" + state.mock.items.length + " 个公式）" : "（空）";
    if (!state.mock.items.length) {
      const s = document.createElement("span");
      s.className = "empty-tip";
      s.textContent = "点上方「确定」把公式插入这里（模拟 WPS 文档里的公式图片 + alt 标记）";
      box.appendChild(s);
      return;
    }
    for (const it of state.mock.items) {
      const div = document.createElement("span");
      div.className = "formula-item" + (state.editingId === it.id ? " selected" : "");
      div.dataset.id = String(it.id);
      const img = document.createElement("img");
      img.src = it.dataUrl;
      img.alt = it.latex;
      img.title = it.latex + "（点击载入编辑）";
      img.style.height = Math.max(14, Math.round(it.heightPt)) + "px";
      div.appendChild(img);
      // 模拟文档里也显示外置编号文本（便于验证 \tag{名字} 自动顺延）
      if (it.display && it.numberTag && it.numberText != null && it.numberText !== "") {
        const num = document.createElement("span");
        num.className = "mock-num";
        num.textContent = it.numberText;
        num.title = "文档中显示的外置编号";
        div.appendChild(num);
      }
      div.addEventListener("click", () => {
        loadFormula({ latex: it.latex, fontSize: it.fontSize, display: it.display, id: it.id, numberText: it.numberText || "" });
        renderMockDoc();
        toast("已载入公式，修改后点「确定」原地更新");
      });
      const del = document.createElement("button");
      del.type = "button";
      del.className = "del";
      del.textContent = "×";
      del.title = "删除";
      del.addEventListener("click", (ev) => {
        ev.stopPropagation();
        state.mock.remove(it.id);
        if (state.editingId === it.id) resetEditor();
        renderMockDoc();
      });
      div.appendChild(del);
      box.appendChild(div);
    }
  }

  // ---------- 事件绑定 ----------

  function setPalTab(tab) {
    state.palTab = tab === "sym" ? "sym" : "tpl";
    const isSym = state.palTab === "sym";
    $("tabTpl").classList.toggle("active", !isSym);
    $("tabSym").classList.toggle("active", isSym);
    $("selTpl").hidden = isSym;
    $("selSym").hidden = !isSym;
    $("tplPal").hidden = isSym;
    $("symPal").hidden = !isSym;
  }

  function bindPaletteTabs() {
    $("tabTpl").addEventListener("click", () => {
      $("tabTpl").blur();
      setPalTab("tpl");
    });
    $("tabSym").addEventListener("click", () => {
      $("tabSym").blur();
      setPalTab("sym");
    });
  }

  function bindExamples() {
    const box = $("examples");
    if (!box) return;
    box.addEventListener("click", (ev) => {
      const b = ev.target && ev.target.closest ? ev.target.closest(".ex-chip") : null;
      if (!b) return;
      const tex = b.getAttribute("data-tex") || "";
      setSource(tex);
      const el = $("src");
      el.focus();
      el.setSelectionRange(tex.length, tex.length);
      updateChrome();
      refresh();
      toast("已填入示例，可直接改或点「确定」写入 WPS");
    });
  }

  function bindToolbar() {
    const bind = (id, fn) => {
      const el = $(id);
      el.addEventListener("click", () => {
        if (state.committing) return;
        el.blur();
        fn();
      });
    };
    bind("btnOk", commit);
    bind("btnCancel", cancel);
    bind("btnClear", () => {
      setSource("");
      updateChrome();
      scheduleRefresh(0);
    });
    bind("btnSvg", exportSvg);
    bind("btnInline", () => {
      if (state.display) {
        state.display = false;
        refresh();
      }
    });
    bind("btnDisplay", () => {
      if (!state.display) {
        state.display = true;
        refresh();
      }
    });
    bind("btnFontDown", () => {
      state.fontFollow = false;
      state.fontSize = Math.max(5, Math.round((state.fontSize - 1) * 10) / 10);
      updateChrome();
    });
    bind("btnFontUp", () => {
      state.fontFollow = false;
      state.fontSize = Math.min(96, Math.round((state.fontSize + 1) * 10) / 10);
      updateChrome();
    });
    bind("btnFontFollow", async () => {
      state.fontFollow = true;
      updateChrome();
      if (await syncFontFromContext()) toast("已跟随段落字号：" + fmtPt(state.fontSize));
      else toast("已开启跟随段落字号");
    });
    bind("btnZoomDown", () => {
      state.zoom = Math.max(0.4, state.zoom / 1.2);
      refresh();
    });
    bind("btnZoomUp", () => {
      state.zoom = Math.min(3.0, state.zoom * 1.2);
      refresh();
    });
    bind("btnSettings", () => openSettings());
    bind("btnSettingsClose", () => closeSettings());
    bind("btnSettingsCancel", () => closeSettings());
    bind("btnSettingsSave", () => saveSettings());
    bind("btnSettingsReset", () => { draftFormat = { num: "en", ref: "en", refKind: "eq", autoNumber: true, autoRefs: true }; renderSettings(); });
    bind("setNumEn", () => setDraftFormat("num", "en"));
    bind("setNumZh", () => setDraftFormat("num", "zh"));
    bind("setRefEn", () => setDraftFormat("ref", "en"));
    bind("setRefZh", () => setDraftFormat("ref", "zh"));
    bind("setRefKindEq", () => setDraftFormat("refKind", "eq"));
    bind("setRefKindNum", () => setDraftFormat("refKind", "ref"));
    const cbAutoNum = $("setAutoNumber"), cbAutoRefs = $("setAutoRefs");
    if (cbAutoNum) cbAutoNum.addEventListener("change", () => setDraftFormat("autoNumber", !!cbAutoNum.checked));
    if (cbAutoRefs) cbAutoRefs.addEventListener("change", () => setDraftFormat("autoRefs", !!cbAutoRefs.checked));
    const smask = $("settingsMask");
    if (smask) smask.addEventListener("click", (ev) => { if (ev.target === smask) closeSettings(); });
    bind("btnUpdateAll", () => startUpdateAll());
    bind("btnRenumApply", () => applyUpdateAll());
    bind("btnRenumCancel", () => { hideRenumConfirm(); toast("已取消"); });
    bind("btnInsertRef", () => insertReference());
    const selRef = $("selRefName");
    if (selRef) selRef.addEventListener("change", updateRefButtons);
    bind("btnNew", () => {
      resetEditor(true);
      renderMockDoc();
    });
  }

  function bindSource() {
    const el = $("src");
    el.addEventListener("input", () => {
      hlErrPos = -1;
      updateHighlight();
      acUpdate();
      updateChrome();
      scheduleRefresh(120);
    });
    el.addEventListener("keydown", (e) => {
      if (e.isComposing) return;
      if (acState) {
        if (e.key === "ArrowDown") {
          e.preventDefault();
          acState.idx = (acState.idx + 1) % acState.items.length;
          acRender();
          return;
        }
        if (e.key === "ArrowUp") {
          e.preventDefault();
          acState.idx = (acState.idx - 1 + acState.items.length) % acState.items.length;
          acRender();
          return;
        }
        if (e.key === "Enter" || e.key === "Tab") {
          e.preventDefault();
          acAccept(acState.idx);
          return;
        }
        if (e.key === "Escape") {
          e.preventDefault();
          acClose();
          return;
        }
      }
      if ((e.ctrlKey || e.metaKey) && e.key === "Enter") {
        e.preventDefault();
        commit();
      } else if (e.key === "Escape") {
        e.preventDefault();
        acClose();
        el.blur();
      }
    });
    // 光标移动 / 选中变化 → 重画配对高亮与补全
    const onCaret = () => {
      updateHighlight();
      acUpdate();
    };
    el.addEventListener("keyup", (e) => {
      updateHighlight();
      if (e.key === "Escape") return; // 已按 Esc 关闭补全：按键抬起不再重新弹出
      acUpdate();
    });
    el.addEventListener("click", onCaret);
    el.addEventListener("select", onCaret);
    el.addEventListener("focus", onCaret);
    el.addEventListener("blur", () => {
      acClose();
      updateHighlight();
    });
    el.addEventListener("scroll", () => {
      const pre = $("hl");
      if (pre) {
        pre.scrollTop = el.scrollTop;
        pre.scrollLeft = el.scrollLeft;
      }
      acRender();
    });
    const ac = $("acList");
    if (ac) {
      ac.addEventListener("mousedown", (e) => {
        const t = e.target && e.target.closest ? e.target.closest(".ac-item") : null;
        if (!t) return;
        e.preventDefault();
        acAccept(Number(t.getAttribute("data-i")));
      });
    }
  }

  function isTypingTarget(t) {
    if (!t) return false;
    const tag = t.tagName;
    return tag === "INPUT" || tag === "TEXTAREA" || tag === "SELECT" || t.isContentEditable;
  }

  function bindKeyboard() {
    window.addEventListener("keydown", (e) => {
      if (state.committing) return;
      if (isTypingTarget(e.target)) return; // 源码框内由 textarea 自己处理（Ctrl+Enter 提交）
      if (e.target && e.target.tagName === "BUTTON" && (e.key === "Enter" || e.key === " ")) return;
      if (e.key === "Enter") {
        e.preventDefault();
        commit();
      }
    });
  }

  // ---------- 自动更新（本地服务 /update/*） ----------
  const UP = { busy: false, pollTimer: null, refreshTimer: null, data: null, panelOpen: false, diagText: "", lastCurrent: null };

  async function upApi(path, method, body) {
    const opt = { method: method || "GET", cache: "no-store" };
    if (body) {
      opt.headers = { "Content-Type": "application/json" };
      opt.body = JSON.stringify(body);
    }
    const r = await fetch(path, opt);
    if (!r.ok) throw new Error("HTTP " + r.status);
    return await r.json();
  }

  function fmtSize(n) {
    const v = Number(n) || 0;
    if (v >= 1048576) return (v / 1048576).toFixed(v >= 10485760 ? 1 : 2) + " MB";
    if (v >= 1024) return Math.round(v / 1024) + " KB";
    return Math.max(0, Math.round(v)) + " B";
  }

  function upRenderProgress(d) {
    const box = $("upProg");
    if (!box) return;
    const fill = $("upProgFill"), txt = $("upProgText");
    let show = false, pct = -1, text = "";
    if (d.status === "downloading") {
      show = true;
      const done = Number(d.downloadBytes) || 0;
      const total = Number(d.downloadTotal) || 0;
      let p = Number(d.downloadPercent);
      if (total > 0) {
        if (!(p >= 0)) p = Math.floor((done * 100) / total);
        pct = Math.max(0, Math.min(100, p));
        text = "下载进度 " + pct + "% · " + fmtSize(done) + " / " + fmtSize(total);
      } else if (done > 0) {
        text = "已下载 " + fmtSize(done) + "（总大小未知）";
      } else {
        text = "正在连接下载服务器…";
      }
    } else if (d.status === "installing") {
      show = true;
      const raw = d.installPercent;
      const p = Number(raw);
      const known = raw !== null && raw !== undefined && isFinite(p) && p >= 0;
      if (known) pct = Math.max(0, Math.min(100, p));
      const phase = String(d.installPhase || "").trim();
      text = known ? ("安装进度 " + pct + "% · " + (phase || "正在安装更新…")) : ("正在安装：" + (phase || "正在启动安装程序…"));
      if (d.installStep && d.installTotalSteps) text += "（步骤 " + d.installStep + "/" + d.installTotalSteps + "）";
    }
    box.hidden = !show;
    if (!show) {
      box.classList.remove("indet");
      fill.style.width = "0%";
      txt.textContent = "";
      return;
    }
    box.classList.toggle("indet", pct < 0);
    fill.style.width = pct >= 0 ? pct + "%" : "";
    txt.textContent = text;
  }

  function fmtClock(secs) {
    if (!secs) return "";
    const dt = new Date(secs * 1000);
    const pad = (n) => String(n).padStart(2, "0");
    return pad(dt.getHours()) + ":" + pad(dt.getMinutes()) + ":" + pad(dt.getSeconds());
  }

  function errKindLabel(kind) {
    if (kind === "check") return "检查失败";
    if (kind === "download") return "下载失败";
    if (kind === "install") return "安装失败";
    return "出错";
  }

  function upRender(d) {
    if (!d) return;
    UP.data = d;
    if (UP.lastCurrent && d.current && d.current !== UP.lastCurrent && d.status !== "installing") {
      toast("已更新到 v" + d.current);
    }
    if (d.current) UP.lastCurrent = d.current;
    const errKind = d.errorKind || "";
    const checkFailed = d.status === "error" && errKind === "check";
    // 已是最新版本（无可用更新）时，残留的「安装失败」错误与「更新包已校验」不再作为主状态显示
    const staleInstall = !d.hasUpdate && d.status === "error" && errKind === "install";
    $("upCur").textContent = d.current ? "v" + d.current : "—";
    $("upLatest").textContent = d.latest ? ("v" + d.latest + (checkFailed ? "（缓存）" : "")) : "—";
    let msg = d.message || "";
    if (!msg) msg = d.hasUpdate ? "发现新版本 v" + d.latest : (checkFailed ? "检查更新失败，请稍后重试" : "已是最新版本");
    if (d.status === "error" && d.rateLimitReset && Number(d.rateLimitReset) * 1000 > Date.now()) {
      msg += "（预计 " + fmtClock(d.rateLimitReset) + " 恢复）";
    }
    $("upMsg").textContent = msg;
    upRenderProgress(d);
    const stMap = { idle: "空闲", checking: "正在检查…", downloading: "正在下载…", downloaded: "已下载", installing: "正在安装…", error: "出错" };
    let state = staleInstall ? "已是最新版本" : (d.status === "error" ? errKindLabel(errKind) : (stMap[d.status] || d.status || "空闲"));
    if (d.downloaded && d.hasUpdate) state += " · 更新包已校验";
    if (d.skipped) state += " · 已跳过 v" + d.latest;
    if (d.pendingInstall) state += " · 等待退出 WPS 后安装";
    $("upState").textContent = state;
    $("upAutoCheck").checked = !!(d.config && d.config.autoCheck);
    $("upAutoDownload").checked = !!(d.config && d.config.autoDownload);
    $("upAutoInstall").checked = !!(d.config && d.config.autoInstall);
    if ($("upBaselineAlign")) $("upBaselineAlign").checked = !(d.config && d.config.baselineAlign === false);
    const working = d.status === "checking" || d.status === "downloading" || d.status === "installing";
    const dis = !!UP.busy || working;
    $("upCheck").disabled = dis;
    $("upDownload").disabled = dis || !d.hasUpdate || d.downloaded || d.skipped || checkFailed;
    $("upInstall").disabled = dis || !d.hasUpdate || !d.downloaded || d.status === "installing" || checkFailed;
    $("upSkip").hidden = !d.hasUpdate || d.skipped;
    $("upUnskip").hidden = !d.hasUpdate || !d.skipped;
    $("upSkip").disabled = dis || checkFailed;
    $("upUnskip").disabled = dis || checkFailed;
    const dot = $("upDot");
    if (dot) dot.hidden = !((d.hasUpdate && !d.skipped) || working || d.pendingInstall);
    const addonBox = $("upAddon");
    if (addonBox) {
      const hint = typeof d.addonLoadedHint === "string" ? d.addonLoadedHint.trim() : "";
      addonBox.textContent = hint;
      addonBox.hidden = !hint;
    }
    const tip = $("upTip");
    if (d.pendingInstall) tip.textContent = "已计划更新：请保存文档并完全退出 WPS（任务管理器确认无 wps.exe），退出后自动安装；若退出后未自动开始（例如仍有残留进程），可直接再点「立即更新」。";
    else if (d.status === "installing") tip.textContent = "正在安装更新，请稍候；完成后重新打开 WPS。";
    else if (d.status === "error" && errKind === "install" && d.hasUpdate) tip.textContent = "上次更新未完成：请按上方提示手动运行 updates 文件夹里的安装包（--silent 或双击），完成后重新打开面板；也可再点「立即更新」重试。";
    else if (d.status === "error" && errKind === "download") tip.textContent = "下载更新失败：请检查网络/代理后重试「下载更新」；不影响已安装版本与文档。";
    else if (d.status === "error" && errKind === "check") tip.textContent = "检查更新失败（GitHub API 限流或网络不通时会出现）：不代表已是最新版本，请稍后重试；不影响已安装版本与文档。";
    else if (d.status === "error" && !staleInstall) tip.textContent = "操作失败：请查看上方提示后重试；不影响已安装版本与文档。";
    else if (d.downloaded && d.hasUpdate) tip.textContent = "更新包已下载并校验。点「立即更新」：若 WPS 正在运行会先记下计划，退出 WPS 后自动安装。";
    else if (d.wpsRunning && d.hasUpdate) tip.textContent = "WPS 正在运行：安装更新需先保存文档并完全退出 WPS（不会强制关闭 WPS）。";
    else tip.textContent = "提示：安装更新需先保存文档并完全退出 WPS；退出后会自动完成安装。";
    clearTimeout(UP.refreshTimer);
    if (working || d.pendingInstall) {
      const delay = (d.status === "installing" || d.status === "downloading") ? 700 : 1200;
      UP.refreshTimer = setTimeout(() => upRefresh(false), delay);
    }
  }

  async function upRefresh(showErr) {
    try {
      const d = await upApi("/update/status");
      upRender(d);
      return d;
    } catch (e) {
      const st = UP.data && UP.data.status;
      if (st === "downloading" || st === "installing" || (UP.busy && st)) {
        // 下载/安装期间服务可能重启或被安装器短暂接管：静默重试，不弹错误也不清空进度
        clearTimeout(UP.refreshTimer);
        UP.refreshTimer = setTimeout(() => upRefresh(false), 700);
        return null;
      }
      if (showErr) toast("更新服务不可用：" + (e && e.message ? e.message : e));
      return null;
    }
  }

  async function upAction(path, body, btn) {
    if (UP.busy) return;
    UP.busy = true;
    if (btn) btn.disabled = true;
    // 下载是阻塞式 POST（服务端边下边写进度），期间并行轮询 /update/status 显示百分比
    const poll = setInterval(() => { upRefresh(false); }, 800);
    try {
      const d = await upApi(path, "POST", body || {});
      upRender(d);
      if (d && d.message) toast(d.message);
    } catch (e) {
      toast("操作失败：" + (e && e.message ? e.message : e));
    } finally {
      clearInterval(poll);
      UP.busy = false;
      await upRefresh(false);
    }
  }

  function bindUpdate() {
    if (!$("btnUpdate")) return;
    $("btnUpdate").addEventListener("click", async () => {
      $("btnUpdate").blur();
      $("upMask").hidden = false;
      $("upPanel").hidden = false;
      UP.panelOpen = true;
      await upRefresh(false);
    });
    const closeUp = () => {
      $("upMask").hidden = true;
      $("upPanel").hidden = true;
      UP.panelOpen = false;
    };
    $("upClose").addEventListener("click", closeUp);
    $("upMask").addEventListener("click", closeUp);
    const setCfg = async (id, key) => {
      const el = $(id);
      if (!el) return;
      const body = {};
      body[key] = !!el.checked;
      try {
        const d = await upApi("/update/config", "POST", body);
        upRender(d);
        toast("更新设置已保存");
      } catch (e) {
        el.checked = !el.checked;
        toast("保存设置失败：" + (e && e.message ? e.message : e));
      }
    };
    $("upAutoCheck").addEventListener("change", () => setCfg("upAutoCheck", "autoCheck"));
    $("upAutoDownload").addEventListener("change", () => setCfg("upAutoDownload", "autoDownload"));
    $("upAutoInstall").addEventListener("change", () => setCfg("upAutoInstall", "autoInstall"));
    if ($("upBaselineAlign")) $("upBaselineAlign").addEventListener("change", () => setCfg("upBaselineAlign", "baselineAlign"));
    $("upCheck").addEventListener("click", () => {
      $("upCheck").blur();
      upAction("/update/check", {}, $("upCheck"));
    });
    $("upDownload").addEventListener("click", () => {
      $("upDownload").blur();
      upAction("/update/download", {}, $("upDownload"));
    });
    $("upInstall").addEventListener("click", () => {
      $("upInstall").blur();
      upAction("/update/install", {}, $("upInstall"));
    });
    $("upSkip").addEventListener("click", () => {
      $("upSkip").blur();
      upAction("/update/config", { skipVersion: (UP.data && UP.data.latest) || "" }, null);
    });
    $("upUnskip").addEventListener("click", () => {
      $("upUnskip").blur();
      upAction("/update/config", { clearSkip: true }, null);
    });
  }

  function upFmtTime(ts) {
    if (!ts) return "—";
    try {
      return new Date(ts * 1000).toLocaleTimeString("zh-CN", { hour12: false });
    } catch (e) {
      return String(ts);
    }
  }

  function buildDiagText(d) {
    if (!d) return "没有诊断数据";
    const L = [];
    L.push("MathCraft 诊断（v" + (d.version || "?") + "）");
    L.push("加载状态：" + (d.addonState || "?") + (d.addonLoaded ? "（已加载）" : ""));
    if (d.addonLoadedHint) L.push("提示：" + d.addonLoadedHint);
    const procs = Array.isArray(d.wpsProcesses) ? d.wpsProcesses : [];
    L.push("WPS 进程：" + (d.wpsProcessCount != null ? d.wpsProcessCount : procs.length) +
      " 个（有窗口 " + (d.wpsVisibleCount != null ? d.wpsVisibleCount : "?") +
      "，疑似残留 " + (d.wpsResidualCount != null ? d.wpsResidualCount : "?") + "）");
    for (const p of procs.slice(0, 8)) {
      L.push("  pid=" + p.pid + " 启动 " + upFmtTime(p.startedAt) +
        (p.hasWindow ? " 有窗口" : (p.residual ? " 无窗口(疑似残留)" : " 无窗口")));
    }
    L.push("最近 ribbon.xml 请求：" + (d.lastRibbonRequestAt ? upFmtTime(d.lastRibbonRequestAt) : "从未收到"));
    L.push("最近 addon 请求：" + (d.lastAddonRequestAt ? upFmtTime(d.lastAddonRequestAt) : "从未收到") +
      "；累计 " + (d.addonRequestCount != null ? d.addonRequestCount : "?") + " 次");
    if (Array.isArray(d.recentAddonRequests) && d.recentAddonRequests.length) {
      L.push("最近请求：");
      for (const r of d.recentAddonRequests.slice(-5)) {
        L.push("  " + upFmtTime(r.at) + " " + r.method + " " + r.path + " → " + r.status);
      }
    }
    if (d.publishXml) {
      L.push("publish.xml：" + (d.publishXml.exists ? "存在" : "缺失") +
        "，MathCraftWps=" + !!d.publishXml.hasMathCraftWps +
        "，本地地址=" + !!d.publishXml.hasLocalUrl);
    }
    if (d.authAddin) {
      const mc = Array.isArray(d.authAddin.mathcraft) ? d.authAddin.mathcraft : [];
      L.push("authaddin.json：" + (d.authAddin.exists ? "存在" : "缺失") +
        (mc.length ? "；MathCraftWps " + mc.map((x) => "enable=" + x.enable + " isload=" + x.isload).join(" / ") : "；暂无 MathCraftWps 记录"));
    }
    L.push("服务目录：" + (d.baseDir || "?"));
    return L.join("\n");
  }

  function bindDiag() {
    const btn = $("upDiagBtn");
    if (!btn) return;
    btn.addEventListener("click", async () => {
      btn.blur();
      try {
        const d = await upApi("/diag");
        UP.diagText = buildDiagText(d);
        $("upDiagText").textContent = UP.diagText;
        $("upDiag").hidden = false;
      } catch (e) {
        toast("获取诊断信息失败：" + (e && e.message ? e.message : e));
      }
    });
    const copy = $("upDiagCopy");
    if (copy) copy.addEventListener("click", async () => {
      copy.blur();
      const txt = UP.diagText || "";
      if (!txt) return;
      let ok = false;
      try {
        if (navigator.clipboard && navigator.clipboard.writeText) {
          await navigator.clipboard.writeText(txt);
          ok = true;
        }
      } catch (e) {}
      if (!ok) {
        try {
          const ta = document.createElement("textarea");
          ta.value = txt;
          ta.style.cssText = "position:fixed;left:-9999px;top:0";
          document.body.appendChild(ta);
          ta.select();
          ok = document.execCommand("copy");
          document.body.removeChild(ta);
        } catch (e) {}
      }
      toast(ok ? "已复制诊断信息" : "复制失败，请手动选中文本复制");
    });
  }

  async function initUpdate() {
    bindUpdate();
    await upRefresh(false);
    bindDiag();
    if (!UP.pollTimer) {
      UP.pollTimer = setInterval(() => {
        if (!UP.busy) upRefresh(false);
      }, 60000);
    }
  }

  // ---------- 启动 ----------

  async function init() {
    try {
      const fm0 = loadFormats();
      state.numBracket = fm0.num;
      state.refBracket = fm0.ref;
      state.refKind = fm0.refKind;
      state.autoNumber = fm0.autoNumber;
      state.autoRefs = fm0.autoRefs;
      const eqx = await window.Eqx.load("wasm/eqx_wasm.wasm");
      state.eqx = eqx;
      state.meta = eqx.meta();
      buildSelects();
      renderTplPalette();
      renderSymPalette();
      bindPaletteTabs();
      bindExamples();
      bindToolbar();
      bindSource();
      bindKeyboard();
      setPalTab("tpl");

      const params = new URLSearchParams(location.search);
      // 宿主适配层（core/host-api.js）：编辑器只通过 state.bridge 的契约方法操作文档
      const hostId = params.get("mock") === "1" ? "mock" : MathCraftHost.detect(window);
      if (hostId !== "wps") {
        state.mock = MathCraftHost.create("mock", { onChange: renderMockDoc });
        state.bridge = state.mock;
        $("mockDoc").hidden = false;
        $("subtitle").textContent = hostId === "mock"
          ? "本地模拟模式（未在 WPS 中运行）"
          : "本地模拟模式（宿主 " + hostId + " 的适配器尚未实现）";
      } else {
        state.bridge = MathCraftHost.create("wps");
        $("mockDoc").hidden = true;
        const b = state.bridge;
        let dk = "";
        try { dk = b.getActiveDocKey ? b.getActiveDocKey() : ""; } catch (e) { dk = ""; }
        $("subtitle").textContent = "WPS加载项" + (dk ? "·已连文档" : "·未连文档");
        $("subtitle").title = "Application:" + (!!b.app) + " doc:" + dk;
      }

      if (state.bridge.getSelectedFormula) {
        try {
          const sel = await state.bridge.getSelectedFormula();
          if (sel) loadFormula({ ...sel, id: sel.id != null ? sel.id : null });
        } catch (e) {}
      }

      if (state.fontFollow) await syncFontFromContext();
      updateChrome();
      updateRefSelect();
      await refresh();
      renderMockDoc();
      // 后台初始化编号缓存（扫描整篇是 WPS 调用，不阻塞窗格打开；预览命名编号时用到）
      setTimeout(() => { scanNumberCache().then(() => { if (state.editingId != null) refresh(); }); }, 250);
      if (!state.mock) setInterval(pollSelection, 250);
      try { initUpdate(); } catch (e) {}
      window.__formulaReady = true;
    } catch (e) {
      console.error(e);
      showError("初始化失败：" + (e && e.message ? e.message : e), false);
    }
  }

  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", init);
  else init();
})();
