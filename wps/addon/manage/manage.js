// MathCraft 管理界面：复用本地服务的 /update/* 与 /diag 接口（不重复业务逻辑）
(function () {
  "use strict";

  const $ = (id) => document.getElementById(id);
  const REPO = "https://github.com/yliu117056954101-sketch/MathCraft";
  const state = { busy: false, data: null, diag: null, pollTimer: 0, lastCurrent: null };

  function toast(msg) {
    const el = $("toast");
    if (!el) return;
    el.textContent = msg;
    el.classList.add("show");
    clearTimeout(toast._t);
    toast._t = setTimeout(() => el.classList.remove("show"), 2400);
  }

  async function api(path, method, body) {
    const opt = { method: method || "GET", cache: "no-store" };
    if (body !== undefined) {
      opt.headers = { "Content-Type": "application/json" };
      opt.body = JSON.stringify(body);
    }
    const r = await fetch(path, opt);
    if (!r.ok) throw new Error("HTTP " + r.status);
    return await r.json();
  }

  function fmtTime(ts) {
    if (!ts) return "—";
    try {
      const d = new Date(ts * 1000);
      const p = (n) => String(n).padStart(2, "0");
      return d.getFullYear() + "-" + p(d.getMonth() + 1) + "-" + p(d.getDate()) + " " +
        p(d.getHours()) + ":" + p(d.getMinutes()) + ":" + p(d.getSeconds());
    } catch (e) {
      return String(ts);
    }
  }

  function fmtHms(ts) {
    if (!ts) return "—";
    try {
      return new Date(ts * 1000).toLocaleTimeString("zh-CN", { hour12: false });
    } catch (e) {
      return String(ts);
    }
  }

  async function copyText(text) {
    if (!text) return false;
    try {
      if (navigator.clipboard && navigator.clipboard.writeText) {
        await navigator.clipboard.writeText(text);
        return true;
      }
    } catch (e) {}
    try {
      const ta = document.createElement("textarea");
      ta.value = text;
      ta.style.cssText = "position:fixed;left:-9999px;top:0";
      document.body.appendChild(ta);
      ta.select();
      const ok = document.execCommand("copy");
      document.body.removeChild(ta);
      return !!ok;
    } catch (e) {
      return false;
    }
  }

  // ---------- 更新状态 ----------

  function fmtSize(n) {
    const v = Number(n) || 0;
    if (v >= 1048576) return (v / 1048576).toFixed(v >= 10485760 ? 1 : 2) + " MB";
    if (v >= 1024) return Math.round(v / 1024) + " KB";
    return Math.max(0, Math.round(v)) + " B";
  }

  function renderProgress(d) {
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

  function renderUpdate(d) {
    state.data = d;
    $("offlineBar").hidden = true;
    if (state.lastCurrent && d.current && d.current !== state.lastCurrent && d.status !== "installing") {
      toast("已更新到 v" + d.current);
    }
    if (d.current) state.lastCurrent = d.current;
    if (d.current) {
      $("heroVer").textContent = "版本 " + d.current;
      $("metaVer").textContent = d.current;
      document.title = "MathCraft 管理 · v" + d.current;
    }
    const errKind = d.errorKind || "";
    const checkFailed = d.status === "error" && errKind === "check";
    // 已是最新版本（无可用更新）时，残留的「安装失败」错误与「更新包已校验」不再作为主状态显示
    const staleInstall = !d.hasUpdate && d.status === "error" && errKind === "install";
    $("upCur").textContent = d.current ? "v" + d.current : "—";
    const latestOk = d.latest && (d.hasUpdate || d.latest === d.current);
    if (checkFailed && d.latest) {
      // 检查失败时 latest 是上次成功检查的缓存，明确标注，避免误以为最新
      $("upLatest").textContent = "v" + d.latest + "（缓存）";
    } else {
      $("upLatest").textContent = latestOk ? "v" + d.latest : "—";
    }
    const stMap = {
      idle: "空闲", checking: "正在检查…", downloading: "正在下载…",
      downloaded: "已下载", installing: "正在安装…", error: "出错",
    };
    let stateTxt = staleInstall ? "已是最新版本" : (d.status === "error" ? errKindLabel(errKind) : (stMap[d.status] || d.status || "空闲"));
    if (d.downloaded && d.hasUpdate) stateTxt += " · 已校验";
    if (d.skipped) stateTxt += " · 已跳过";
    if (d.pendingInstall) stateTxt += " · 等待退出 WPS 后安装";
    $("upState").textContent = stateTxt;

    let msg = d.message || "";
    if (!msg) msg = d.hasUpdate ? "发现新版本 v" + d.latest : (checkFailed ? "检查更新失败，请稍后重试" : "已是最新版本");
    if (d.status === "error" && d.rateLimitReset && Number(d.rateLimitReset) * 1000 > Date.now()) {
      msg += "（预计 " + fmtClock(d.rateLimitReset) + " 恢复）";
    }
    $("upMsg").textContent = msg;
    renderProgress(d);

    if (checkFailed) {
      const when = d.lastCheckedAt ? fmtClock(d.lastCheckedAt) : "";
      $("upHeadState").textContent = when
        ? ("检查失败 · 上次成功 " + when + (d.latest ? "，最新 v" + d.latest + "（缓存）" : ""))
        : ("检查失败 · " + (d.latest ? "最新 v" + d.latest + " 为缓存，未能确认" : "未能确认最新版本"));
      $("upHeadState").style.color = "var(--danger)";
    } else if (d.hasUpdate && !d.skipped) {
      $("upHeadState").textContent = "发现新版本 v" + d.latest;
      $("upHeadState").style.color = "var(--accent)";
    } else if (d.hasUpdate && d.skipped) {
      $("upHeadState").textContent = "已跳过 v" + d.latest;
      $("upHeadState").style.color = "";
    } else {
      $("upHeadState").textContent = "已是最新版本";
      $("upHeadState").style.color = "";
    }

    const cfg = d.config || {};
    $("upAutoCheck").checked = !!cfg.autoCheck;
    $("upAutoDownload").checked = !!cfg.autoDownload;
    $("upAutoInstall").checked = !!cfg.autoInstall;
    $("optBaseline").checked = cfg.baselineAlign !== false;

    const working = d.status === "checking" || d.status === "downloading" || d.status === "installing";
    const dis = !!state.busy || working;
    $("upCheck").disabled = dis;
    $("upDownload").disabled = dis || !d.hasUpdate || !!d.downloaded || !!d.skipped || checkFailed;
    $("upInstall").disabled = dis || !d.hasUpdate || !d.downloaded || d.status === "installing" || checkFailed;
    $("upSkip").hidden = !d.hasUpdate || !!d.skipped;
    $("upUnskip").hidden = !d.hasUpdate || !d.skipped;
    $("upSkip").disabled = dis || checkFailed;
    $("upUnskip").disabled = dis || checkFailed;
    ["upAutoCheck", "upAutoDownload", "upAutoInstall", "optBaseline"].forEach((id) => {
      if ($(id)) $(id).disabled = dis;
    });

    if (d.releaseUrl) $("upRelease").href = d.releaseUrl;

    const tip = $("upTip");
    if (d.pendingInstall) tip.textContent = "已计划更新：请保存文档并完全退出 WPS（任务管理器确认无 wps.exe），退出后自动安装；若退出后未自动开始（例如仍有残留进程），可直接再点「立即更新」。";
    else if (d.status === "installing") tip.textContent = "正在安装更新，请稍候；完成后请重新打开 WPS 与管理界面。";
    else if (d.status === "error" && errKind === "install" && d.hasUpdate) tip.textContent = "上次更新未完成：请按上方提示手动运行 updates 文件夹里的安装包（--silent 或双击），完成后重开管理界面；也可再点「立即更新」重试。";
    else if (d.status === "error" && errKind === "download") tip.textContent = "下载更新失败：请检查网络/代理后重试「下载更新」；不影响已安装版本与文档。";
    else if (d.status === "error" && errKind === "check") tip.textContent = "检查更新失败（GitHub API 限流或网络不通时会出现）：不代表已是最新版本，请稍后重试「立即检查」；不影响已安装版本与文档。";
    else if (d.status === "error" && !staleInstall) tip.textContent = "操作失败：请查看上方提示后重试；不影响已安装版本与文档。";
    else if (d.downloaded && d.hasUpdate) tip.textContent = "更新包已下载并通过 SHA-256 校验。点「立即更新」：若 WPS 正在运行会记下计划，完全退出 WPS 后自动安装。";
    else if (d.wpsRunning && d.hasUpdate) tip.textContent = "检测到 WPS 正在运行：安装更新需先保存文档并完全退出 WPS（不会强制关闭 WPS）。";
    else tip.textContent = "提示：安装更新需先保存文档并完全退出 WPS（任务管理器确认无 wps.exe），退出后会自动完成。";

    clearTimeout(state.pollTimer);
    if (working || d.pendingInstall) {
      const delay = (d.status === "installing" || d.status === "downloading") ? 700 : 1200;
      state.pollTimer = setTimeout(() => refreshStatus(true), delay);
    }
  }

  async function refreshStatus(quiet) {
    try {
      const d = await api("/update/status");
      $("offlineBar").hidden = true;
      renderUpdate(d);
      return d;
    } catch (e) {
      const st = state.data && state.data.status;
      if (st === "downloading" || st === "installing" || state.busy) {
        // 下载/安装期间服务可能重启或被安装器短暂接管：静默快速重试，不显示断线也不清空进度
        clearTimeout(state.pollTimer);
        state.pollTimer = setTimeout(() => refreshStatus(true), 700);
        return null;
      }
      $("offlineBar").hidden = false;
      if (!quiet) toast("连不上本地服务：" + (e && e.message ? e.message : e));
      return null;
    }
  }

  async function action(path, body, btn) {
    if (state.busy) return;
    state.busy = true;
    if (btn) btn.disabled = true;
    const poll = setInterval(() => { refreshStatus(true); }, 800);
    try {
      const d = await api(path, "POST", body || {});
      renderUpdate(d);
      if (d && d.message) toast(d.message);
    } catch (e) {
      toast("操作失败：" + (e && e.message ? e.message : e));
    } finally {
      clearInterval(poll);
      state.busy = false;
      await refreshStatus(true);
    }
  }

  async function setConfig(id, key) {
    const el = $(id);
    if (!el) return;
    const body = {};
    body[key] = !!el.checked;
    try {
      const d = await api("/update/config", "POST", body);
      renderUpdate(d);
      toast("设置已保存");
    } catch (e) {
      el.checked = !el.checked;
      toast("保存设置失败：" + (e && e.message ? e.message : e));
    }
  }

  // ---------- 诊断 ----------

  function addonLabel(s) {
    const map = {
      loaded: ["已加载", "ok"],
      starting: ["WPS 启动中", "warn"],
      timeout: ["可能未加载", "err"],
      "no-wps": ["未检测到 WPS", ""],
      "no-window": ["无窗口进程", "warn"],
      unknown: ["无法判断", "warn"],
    };
    return map[s] || [s || "未知", ""];
  }

  function buildDiagText(d) {
    const L = [];
    L.push("MathCraft 诊断摘要（v" + (d.version || "?") + " · " + fmtTime(d.now) + "）");
    L.push("加载状态：" + (d.addonState || "?") + (d.addonLoaded ? "（已加载）" : ""));
    if (d.addonLoadedHint) L.push("提示：" + d.addonLoadedHint);
    const procs = Array.isArray(d.wpsProcesses) ? d.wpsProcesses : [];
    L.push("WPS 进程：" + (d.wpsProcessCount || 0) + " 个（有窗口 " + (d.wpsVisibleCount || 0) +
      "，疑似残留 " + (d.wpsResidualCount || 0) + "）");
    for (const p of procs.slice(0, 8)) {
      L.push("  pid=" + p.pid + " 启动 " + fmtTime(p.startedAt) +
        (p.hasWindow ? " 有窗口" : (p.residual ? " 无窗口(疑似残留)" : " 无窗口")));
    }
    L.push("最近 ribbon.xml 请求：" + (d.lastRibbonRequestAt ? fmtTime(d.lastRibbonRequestAt) : "从未收到"));
    L.push("最近 addon 请求：" + (d.lastAddonRequestAt ? fmtTime(d.lastAddonRequestAt) : "从未收到") +
      "；累计 " + (d.addonRequestCount || 0) + " 次");
    if (Array.isArray(d.recentAddonRequests) && d.recentAddonRequests.length) {
      L.push("最近请求：");
      for (const r of d.recentAddonRequests.slice(-5)) {
        L.push("  " + fmtHms(r.at) + " " + r.method + " " + r.path + " → " + r.status);
      }
    }
    if (d.publishXml) {
      L.push("publish.xml：" + (d.publishXml.exists ? "存在" : "缺失") +
        "，MathCraftWps=" + !!d.publishXml.hasMathCraftWps + "，本地地址=" + !!d.publishXml.hasLocalUrl);
    }
    if (d.authAddin) {
      const mc = Array.isArray(d.authAddin.mathcraft) ? d.authAddin.mathcraft : [];
      L.push("authaddin.json：" + (d.authAddin.exists ? "存在" : "缺失") +
        (mc.length ? "；MathCraftWps " + mc.map((x) => "enable=" + x.enable + " isload=" + x.isload).join(" / ") : "；暂无 MathCraftWps 记录"));
    }
    L.push("安装目录：" + (d.baseDir || "?"));
    return L.join("\n");
  }

  function renderDiag(d) {
    state.diag = d;
    if (!d) {
      $("addonBadge").textContent = "不可用";
      $("addonBadge").className = "badge err";
      $("addonHint").hidden = true;
      $("diagText").textContent = "读取诊断信息失败（本地服务不可用）";
      if ($("btnKillResidual")) $("btnKillResidual").disabled = true;
      return;
    }
    const [label, cls] = addonLabel(d.addonState);
    $("addonBadge").textContent = label;
    $("addonBadge").className = "badge " + cls;
    $("addonHint").hidden = !d.addonLoadedHint;
    $("addonHint").textContent = d.addonLoadedHint || "";
    const desc = [];
    desc.push("WPS 进程 " + (d.wpsProcessCount || 0) + " 个（有窗口 " + (d.wpsVisibleCount || 0) +
      "，疑似残留 " + (d.wpsResidualCount || 0) + "）");
    desc.push("最近 ribbon.xml 请求：" + (d.lastRibbonRequestAt ? fmtHms(d.lastRibbonRequestAt) : "从未收到"));
    desc.push("addon 请求累计 " + (d.addonRequestCount || 0) + " 次");
    $("addonDesc").textContent = desc.join(" · ");

    $("svcState").textContent = "运行中 · v" + (d.version || "?");
    $("svcState").className = "pill ok";
    $("svcDot").classList.remove("bad");
    $("svcDesc").textContent = "127.0.0.1:8799 · 启动于 " + fmtTime(d.serviceStartedAt) + " · 仅监听本机";

    if (d.baseDir) {
      $("pathInstall").textContent = d.baseDir;
      $("pathLog").textContent = d.baseDir.replace(/[\\/]+$/, "") + "\\service.log";
      $("pathConfig").textContent = d.baseDir.replace(/[\\/]+$/, "") + "\\update.json";
      $("uninstallDir").textContent = d.baseDir;
    }
    $("diagText").textContent = buildDiagText(d);
    const kb = $("btnKillResidual");
    if (kb) {
      const res = d.wpsResidualCount || 0;
      kb.disabled = res <= 0;
      kb.title = res > 0
        ? "结束 " + res + " 个无窗口的 WPS 残留进程（不会关闭有窗口的 WPS）"
        : "没有检测到无窗口的残留进程";
    }
  }

  async function refreshDiag() {
    try {
      const d = await api("/diag");
      renderDiag(d);
    } catch (e) {
      renderDiag(null);
      $("offlineBar").hidden = false;
    }
  }

  // ---------- 弹窗 / 欢迎页 ----------

  function openModal(id) {
    $(id).hidden = false;
  }
  function closeModal(id) {
    $(id).hidden = true;
  }

  function initWelcome() {
    const K = "mc_manage_whats_new";
    try {
      if (localStorage.getItem(K) === null) localStorage.setItem(K, "1");
      $("optWhatsNew").checked = localStorage.getItem(K) !== "0";
    } catch (e) {
      $("optWhatsNew").checked = true;
    }
    $("optWhatsNew").addEventListener("change", () => {
      try { localStorage.setItem(K, $("optWhatsNew").checked ? "1" : "0"); } catch (e) {}
      toast($("optWhatsNew").checked ? "已开启更新后显示新功能" : "已关闭更新后自动显示");
    });
    $("btnWelcome").addEventListener("click", () => openModal("welcomeModal"));
    $("welcomeClose").addEventListener("click", () => closeModal("welcomeModal"));
    $("welcomeOk").addEventListener("click", () => closeModal("welcomeModal"));
    $("welcomeModal").addEventListener("click", (e) => {
      if (e.target === $("welcomeModal")) closeModal("welcomeModal");
    });
  }

  // 更新后首次打开自动弹一次欢迎页（只弹一次）
  function maybeShowWhatsNew() {
    const d = state.data;
    if (!d || !d.current) return;
    try {
      const checked = localStorage.getItem("mc_manage_whats_new") !== "0";
      const last = localStorage.getItem("mc_manage_last_version") || "";
      if (checked && last && last !== d.current) openModal("welcomeModal");
      if (last !== d.current) localStorage.setItem("mc_manage_last_version", d.current);
    } catch (e) {}
  }

  function initUninstall() {
    $("btnKillResidual").addEventListener("click", () => {
      const d = state.diag || {};
      const n = d.wpsResidualCount || 0;
      if (!n) {
        toast("没有检测到无窗口的 WPS 残留进程");
        return;
      }
      $("residualLead").textContent = "检测到 " + n + " 个无窗口的旧 wps.exe 残留进程（当前有窗口的 WPS " +
        (d.wpsVisibleCount || 0) + " 个；有窗口的不会被关闭）。";
      openModal("residualModal");
    });
    $("residualClose").addEventListener("click", () => closeModal("residualModal"));
    $("residualCancel").addEventListener("click", () => closeModal("residualModal"));
    $("residualModal").addEventListener("click", (e) => {
      if (e.target === $("residualModal")) closeModal("residualModal");
    });
    $("residualConfirm").addEventListener("click", async () => {
      const btn = $("residualConfirm");
      if (btn.disabled) return;
      btn.disabled = true;
      btn.textContent = "清理中…";
      try {
        const r = await fetch("/diag/kill-residual", {
          method: "POST",
          headers: { "Content-Type": "application/json", "X-MathCraft-Action": "confirm" },
          body: "{}",
          cache: "no-store",
        });
        if (!r.ok) throw new Error("HTTP " + r.status);
        const resp = await r.json();
        closeModal("residualModal");
        toast((resp && resp.message) || "已清理残留进程");
        await new Promise((resolve) => setTimeout(resolve, 250));
        await Promise.all([refreshStatus(true), refreshDiag()]);
      } catch (e) {
        toast("清理失败：" + (e && e.message ? e.message : e));
      } finally {
        btn.disabled = false;
        btn.textContent = "确认清理";
      }
    });
    $("btnUninstall").addEventListener("click", () => openModal("uninstallModal"));
    $("uninstallClose").addEventListener("click", () => closeModal("uninstallModal"));
    $("uninstallCancel").addEventListener("click", () => closeModal("uninstallModal"));
    $("uninstallModal").addEventListener("click", (e) => {
      if (e.target === $("uninstallModal")) closeModal("uninstallModal");
    });
    $("uninstallConfirm").addEventListener("click", async () => {
      const btn = $("uninstallConfirm");
      btn.disabled = true;
      btn.textContent = "正在卸载…";
      try {
        const resp = await fetch("/sys/uninstall", {
          method: "POST",
          headers: { "Content-Type": "application/json", "X-MathCraft-Action": "confirm" },
          body: JSON.stringify({ confirm: true }),
        });
        if (!resp.ok) throw new Error("HTTP " + resp.status);
        const r = await resp.json();
        toast((r && r.message) || "已开始卸载，可关闭此窗口");
        $("uninstallModal").hidden = true;
        $("offlineBar").hidden = false;
        $("offlineBar").textContent = "已开始卸载 MathCraft：后台服务与托盘将退出，安装目录会被清理。可关闭本窗口。";
      } catch (e) {
        btn.disabled = false;
        btn.textContent = "确认卸载";
        toast("卸载失败：" + (e && e.message ? e.message : e));
      }
    });
  }

  function bind() {
    $("updateHead").addEventListener("click", () => {
      $("cardUpdate").classList.toggle("collapsed");
    });
    $("updateHead").addEventListener("keydown", (e) => {
      if (e.key === "Enter" || e.key === " ") {
        e.preventDefault();
        $("cardUpdate").classList.toggle("collapsed");
      }
    });
    $("upCheck").addEventListener("click", () => action("/update/check", {}, $("upCheck")));
    $("upDownload").addEventListener("click", () => action("/update/download", {}, $("upDownload")));
    $("upInstall").addEventListener("click", () => action("/update/install", {}, $("upInstall")));
    $("upSkip").addEventListener("click", () => action("/update/config", { skipVersion: (state.data && state.data.latest) || "" }, null));
    $("upUnskip").addEventListener("click", () => action("/update/config", { clearSkip: true }, null));
    $("upAutoCheck").addEventListener("change", () => setConfig("upAutoCheck", "autoCheck"));
    $("upAutoDownload").addEventListener("change", () => setConfig("upAutoDownload", "autoDownload"));
    $("upAutoInstall").addEventListener("change", () => setConfig("upAutoInstall", "autoInstall"));
    $("optBaseline").addEventListener("change", () => setConfig("optBaseline", "baselineAlign"));

    $("btnDiagToggle").addEventListener("click", () => {
      const box = $("diagBody");
      box.hidden = !box.hidden;
      if (!box.hidden) refreshDiag();
    });
    $("btnDiagRefresh").addEventListener("click", async () => {
      await Promise.all([refreshStatus(false), refreshDiag()]);
      toast("已刷新");
    });
    $("btnDiagZip").addEventListener("click", () => {
      const a = document.createElement("a");
      a.href = "/diag/zip";
      a.download = "";
      document.body.appendChild(a);
      a.click();
      document.body.removeChild(a);
      toast("已开始下载诊断包 MathCraft-diag.zip");
    });
    $("btnDiagCopy").addEventListener("click", async () => {
      if (!state.diag) await refreshDiag();
      const txt = state.diag ? buildDiagText(state.diag) : "";
      if (!txt) {
        toast("还没有诊断数据，请稍候");
        return;
      }
      const ok = await copyText(txt);
      toast(ok ? "已复制诊断摘要" : "复制失败，请展开「查看诊断」手动复制");
    });
    document.querySelectorAll(".btn-copy").forEach((b) => {
      b.addEventListener("click", async () => {
        const el = $(b.getAttribute("data-path"));
        const ok = el ? await copyText(el.textContent.trim()) : false;
        toast(ok ? "路径已复制" : "复制失败");
      });
    });
    window.addEventListener("keydown", (e) => {
      if (e.key === "Escape") {
        closeModal("welcomeModal");
        closeModal("residualModal");
        closeModal("uninstallModal");
      }
    });
  }

  async function loadAll() {
    await refreshStatus(false);
    await refreshDiag();
    maybeShowWhatsNew();
  }

  function start() {
    bind();
    initUninstall();
    initWelcome();
    loadAll();
    setInterval(() => {
      if (!state.busy) refreshStatus(true);
    }, 60000);
  }

  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", start);
  else start();
})();
