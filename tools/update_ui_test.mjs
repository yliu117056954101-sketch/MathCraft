// 更新面板 UI 测试（Playwright，mock 文档模式 + 拦截 /update/* 模拟服务）
import { chromium } from 'file:///E:/_liuyang/_workspace/formula-editor/node_modules/playwright-core/index.mjs';
import fs from 'fs';

const EXE = 'C:/Users/yliu_/AppData/Local/ms-playwright/chromium-1234/chrome-win64/chrome.exe';
const ROOT = 'E:/_liuyang/_workspace/MathCraft';
const OUT = ROOT + '/shots';
fs.mkdirSync(OUT, { recursive: true });
const PAGE_URL = 'http://127.0.0.1:8812/taskpane.html?mock=1';

const browser = await chromium.launch({ executablePath: EXE, headless: true });
const page = await browser.newPage({ viewport: { width: 440, height: 900 }, deviceScaleFactor: 2 });
const errors = [];
page.on('pageerror', (e) => errors.push('pageerror: ' + e.message));

// 模拟服务状态
const st = {
  ok: true, current: '1.6.10', latest: '1.6.11', hasUpdate: true, skipped: false, downloaded: false,
  status: 'idle', message: '发现新版本 v1.6.11（当前 v1.6.10）', wpsRunning: true, pendingInstall: false,
  lastCheckedAt: 1790000000, releaseUrl: 'https://github.com/yliu117056954101-sketch/MathCraft/releases/tag/v1.6.11',
  installerPath: '',
  config: { autoCheck: true, autoDownload: false, autoInstall: false, baselineAlign: true, skipVersion: '' },
  wpsProcessCount: 2, wpsVisibleCount: 1, wpsResidualCount: 0,
  lastRibbonRequestAt: 1790000000, lastAddonRequestAt: 1790000000, addonRequestCount: 12,
  addonState: 'loaded', addonLoaded: true, addonLoadedHint: '',
};
const diag = {
  ok: true, name: 'MathCraft', version: '1.6.10', port: 8799,
  addonState: 'loaded', addonLoaded: true, addonLoadedHint: '',
  wpsProcessCount: 2, wpsVisibleCount: 1, wpsResidualCount: 0,
  wpsProcesses: [{ pid: 100, startedAt: 1789999000, hasWindow: true, residual: false },
                 { pid: 101, startedAt: 1789999001, hasWindow: false, residual: false }],
  lastRibbonRequestAt: 1790000000, lastAddonRequestAt: 1790000000, addonRequestCount: 12,
  recentAddonRequests: [{ at: 1790000000, method: 'GET', path: '/ribbon.xml', status: 200, ua: 'WPS' }],
  publishXml: { exists: true, hasMathCraftWps: true, hasLocalUrl: true },
  authAddin: { exists: true, mathcraft: [{ enable: true, isload: true, path: 'http://127.0.0.1:8799' }] },
  baseDir: 'C:////Users////test////AppData////Local////MathCraft',
};
const calls = [];
await page.route('**/diag', async (route) => {
  const body = JSON.parse(JSON.stringify(diag));
  body.addonLoadedHint = st.addonLoadedHint;
  body.wpsProcessCount = st.wpsProcessCount;
  body.wpsVisibleCount = st.wpsVisibleCount;
  body.wpsResidualCount = st.wpsResidualCount;
  return route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(body) });
});
await page.route('**/update/**', async (route) => {
  const req = route.request();
  const path = new URL(req.url()).pathname;
  const body = req.postData() ? JSON.parse(req.postData()) : {};
  calls.push({ path, method: req.method(), body });
  if (path === '/update/status') {
    return route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(st) });
  }
  if (path === '/update/config') {
    if (body.autoCheck !== undefined) st.config.autoCheck = !!body.autoCheck;
    if (body.autoDownload !== undefined) st.config.autoDownload = !!body.autoDownload;
    if (body.autoInstall !== undefined) st.config.autoInstall = !!body.autoInstall;
    if (body.baselineAlign !== undefined) st.config.baselineAlign = !!body.baselineAlign;
    if (body.skipVersion !== undefined) { st.config.skipVersion = body.skipVersion; st.skipped = st.config.skipVersion === st.latest; st.message = '新版本 v' + st.latest + ' 已被跳过（可在更新设置里恢复）'; }
    if (body.clearSkip) { st.config.skipVersion = ''; st.skipped = false; st.message = '发现新版本 v' + st.latest + '（当前 v' + st.current + '）'; }
    return route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(st) });
  }
  if (path === '/update/check') {
    if (!st.keepMessage) st.message = '发现新版本 v' + st.latest + '（当前 v' + st.current + '）';
    return route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(st) });
  }
  if (path === '/update/download') {
    if (!st.config.autoDownload) st.config.autoDownload = true;
    st.status = 'downloading';
    st.downloadTotal = 5637120;
    st.downloadBytes = 1014681;
    st.downloadPercent = 18;
    st.message = '正在下载 v' + st.latest + ' 更新包…';
    // 模拟边下边报进度（约 1.2s），让页面轮询 /update/status 读到中间百分比
    for (let n = 1; n <= 4; n++) {
      await new Promise((r) => setTimeout(r, 300));
      st.downloadPercent = 18 + n * 20;
      st.downloadBytes = Math.round((st.downloadTotal * st.downloadPercent) / 100);
    }
    st.downloaded = true; st.status = 'downloaded'; st.downloadPercent = 100; st.downloadBytes = st.downloadTotal;
    st.message = 'v' + st.latest + ' 更新包已下载并通过 SHA-256 校验，准备更新';
    return route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(st) });
  }
  if (path === '/update/install') {
    if (st.wpsRunning) {
      st.pendingInstall = true;
      st.message = '已计划更新：请先保存文档并完全退出 WPS，退出后会自动完成更新；若已退出仍未自动开始，可再点一次「立即更新」';
    } else {
      st.pendingInstall = false;
      st.status = 'installing';
      st.message = '正在安装更新，请稍候…';
    }
    return route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(st) });
  }
  return route.fulfill({ status: 404, contentType: 'application/json', body: '{"ok":false}' });
});

const fail = (m) => { throw new Error(m); };
await page.goto(PAGE_URL);
await page.waitForFunction('window.__formulaReady === true', null, { timeout: 30000 });
await page.waitForTimeout(500);
await page.waitForFunction('document.getElementById("upLatest").textContent === "v1.6.11"', null, { timeout: 5000 });

// 1) 顶栏按钮与小红点
const dotVisible = await page.evaluate('!document.getElementById("upDot").hidden');
if (!dotVisible) fail('新版本时小红点应显示');
console.log('1) 顶栏更新按钮就绪，小红点=显示');
await page.screenshot({ path: `${OUT}/up1_topbar_dot.png` });

// 2) 打开面板检查初始状态
await page.click('#btnUpdate');
await page.waitForTimeout(400);
const open = await page.evaluate('!document.getElementById("upPanel").hidden');
if (!open) fail('更新面板未打开');
const init = await page.evaluate(() => ({
  cur: document.getElementById('upCur').textContent,
  latest: document.getElementById('upLatest').textContent,
  state: document.getElementById('upState').textContent,
  msg: document.getElementById('upMsg').textContent,
  ac: document.getElementById('upAutoCheck').checked,
  ad: document.getElementById('upAutoDownload').checked,
  ai: document.getElementById('upAutoInstall').checked,
  bl: document.getElementById('upBaselineAlign').checked,
  disCheck: document.getElementById('upCheck').disabled,
  disDownload: document.getElementById('upDownload').disabled,
  disInstall: document.getElementById('upInstall').disabled,
  skipHidden: document.getElementById('upSkip').hidden,
  unskipHidden: document.getElementById('upUnskip').hidden,
  tip: document.getElementById('upTip').textContent,
}));
console.log('2) 初始面板:', JSON.stringify(init));
if (init.cur !== 'v1.6.10' || init.latest !== 'v1.6.11') fail('版本显示错误');
if (!init.ac || init.ad || init.ai) fail('默认开关应为 自动检查开 / 自动下载关 / 自动安装关');
if (!init.bl) fail('行内基线对齐开关默认应勾选');
if (init.disDownload || !init.disInstall || init.skipHidden || !init.unskipHidden) fail('按钮初始状态不对');
await page.screenshot({ path: `${OUT}/up2_panel_initial.png` });

// 2b) 行内公式基线对齐开关（默认开；可单独关闭）
await page.uncheck('#upBaselineAlign');
await page.waitForTimeout(400);
if (!calls.some((c) => c.path === '/update/config' && c.body.baselineAlign === false)) fail('未发送 baselineAlign=false');
await page.check('#upBaselineAlign');
await page.waitForTimeout(400);
if (!calls.some((c) => c.path === '/update/config' && c.body.baselineAlign === true)) fail('未发送 baselineAlign=true');
console.log('2b) 基线对齐开关：关闭/恢复 → baselineAlign false/true 已 POST');

// 2c) 加载提示与诊断按钮
if (await page.evaluate('!document.getElementById("upAddon").hidden')) fail('无异常时加载提示应隐藏');
await page.click('#upDiagBtn');
await page.waitForTimeout(400);
const diagShown = await page.evaluate(() => ({
  vis: !document.getElementById('upDiag').hidden,
  txt: document.getElementById('upDiagText').textContent,
}));
if (!diagShown.vis || !diagShown.txt.includes('加载状态') || !diagShown.txt.includes('pid=100')) fail('诊断摘要未显示/WPS 进程缺失: ' + JSON.stringify(diagShown));
console.log('2c) 诊断按钮：显示诊断摘要（含进程/请求/publish/auth）');
st.addonLoadedHint = '检测到 1 个无窗口的旧 WPS 残留进程。若重开文档后没有 MathCraft 选项卡，请完全退出所有 WPS 进程后重新打开。';
await page.click('#upCheck');
await page.waitForTimeout(500);
const hintShown = await page.evaluate(() => ({
  vis: !document.getElementById('upAddon').hidden,
  txt: document.getElementById('upAddon').textContent,
}));
if (!hintShown.vis || !hintShown.txt.includes('残留')) fail('addonLoadedHint 未显示: ' + JSON.stringify(hintShown));
st.addonLoadedHint = '';
console.log('2d) 加载异常提示：addonLoadedHint 显示在更新面板');

// 3) 开关：自动下载
await page.check('#upAutoDownload');
await page.waitForTimeout(400);
if (!calls.some((c) => c.path === '/update/config' && c.body.autoDownload === true)) fail('未发送 autoDownload=true');
console.log('3) 打开自动下载 → 已 POST /update/config', JSON.stringify(calls.filter((c) => c.path === '/update/config').pop()));

// 4) 下载更新（含下载进度条）
await page.click('#upDownload');
await page.waitForTimeout(900);
const prog4 = await page.evaluate(() => ({
  hidden: document.getElementById('upProg').hidden,
  txt: document.getElementById('upProgText').textContent,
  w: document.getElementById('upProgFill').style.width,
  indet: document.getElementById('upProg').classList.contains('indet'),
}));
console.log('4a) 下载中进度:', JSON.stringify(prog4));
if (prog4.hidden || !prog4.txt.includes('下载进度') || !prog4.txt.includes('%') || !prog4.txt.includes('MB') || prog4.indet || !prog4.w.endsWith('%')) {
  fail('下载进度显示不对: ' + JSON.stringify(prog4));
}
await page.screenshot({ path: `${OUT}/up3_downloading.png` });
await page.waitForFunction('document.getElementById("upState").textContent.includes("已下载")', null, { timeout: 6000 });
await page.waitForTimeout(250);
let s4 = await page.evaluate(() => ({
  state: document.getElementById('upState').textContent,
  msg: document.getElementById('upMsg').textContent,
  disDownload: document.getElementById('upDownload').disabled,
  disInstall: document.getElementById('upInstall').disabled,
  dot: !document.getElementById('upDot').hidden,
  progHidden: document.getElementById('upProg').hidden,
}));
console.log('4) 下载后:', JSON.stringify(s4));
if (!s4.state.includes('已下载') || !s4.msg.includes('SHA-256') || !s4.disDownload || s4.disInstall) fail('下载后状态不对');
if (!s4.progHidden) fail('下载完成后应隐藏进度条');
await page.screenshot({ path: `${OUT}/up3_downloaded.png` });

// 5) 立即更新（WPS 运行中 → 计划更新）
await page.click('#upInstall');
await page.waitForTimeout(500);
let s5 = await page.evaluate(() => ({
  state: document.getElementById('upState').textContent,
  msg: document.getElementById('upMsg').textContent,
  tip: document.getElementById('upTip').textContent,
  disInstall: document.getElementById('upInstall').disabled,
}));
console.log('5) 计划更新:', JSON.stringify(s5));
if (!s5.state.includes('等待退出 WPS') || !s5.tip.includes('完全退出 WPS') || !s5.tip.includes('再点') || s5.disInstall) fail('计划更新状态不对：待安装时应仍可再次点立即更新');
await page.screenshot({ path: `${OUT}/up4_pending_install.png` });

// 6) 跳过此版本 / 恢复跳过
await page.click('#upSkip');
await page.waitForTimeout(500);
let s6 = await page.evaluate(() => ({
  state: document.getElementById('upState').textContent,
  skipHidden: document.getElementById('upSkip').hidden,
  unskipHidden: document.getElementById('upUnskip').hidden,
  disDownload: document.getElementById('upDownload').disabled,
  disInstall: document.getElementById('upInstall').disabled,
}));
console.log('6) 跳过此版本:', JSON.stringify(s6));
if (!s6.state.includes('已跳过') || !s6.skipHidden || s6.unskipHidden || !s6.disDownload || s6.disInstall) fail('跳过状态不对');
await page.click('#upUnskip');
await page.waitForTimeout(500);
let s6b = await page.evaluate(() => ({
  skipHidden: document.getElementById('upSkip').hidden,
  unskipHidden: document.getElementById('upUnskip').hidden,
  disDownload: document.getElementById('upDownload').disabled,
  disInstall: document.getElementById('upInstall').disabled,
}));
console.log('6b) 恢复跳过:', JSON.stringify(s6b));
if (s6b.skipHidden || !s6b.unskipHidden) fail('恢复跳过状态不对'); // 已下载时下载按钮禁用属正常；待安装时「立即更新」应保持可点
// 注：此前点过「立即更新」，pendingInstall 仍为 true，但「立即更新」必须始终可再次点击（退出 WPS 后可重试）

// 7) 立即检查 + 自动安装开关 + 关闭面板
await page.click('#upCheck');
await page.waitForTimeout(400);
if (!calls.some((c) => c.path === '/update/check')) fail('未调用 /update/check');
await page.check('#upAutoInstall');
await page.waitForTimeout(400);
if (!calls.some((c) => c.path === '/update/config' && c.body.autoInstall === true)) fail('未发送 autoInstall=true');
await page.click('#upClose');
await page.waitForTimeout(300);
const closed = await page.evaluate('document.getElementById("upPanel").hidden && document.getElementById("upMask").hidden');
if (!closed) fail('面板未关闭');
console.log('7) 检查/自动安装开关/关闭面板 均通过；API 调用:', calls.map((c) => c.method + ' ' + c.path).join(', '));

// 8) 待安装状态下再次点击「立即更新」：WPS 已退出 → 进入正在安装（可重试，不再永久禁用）
await page.click('#btnUpdate');
await page.waitForTimeout(450);
const beforeRe = await page.evaluate('document.getElementById("upInstall").disabled');
if (beforeRe) fail('待安装状态下再次打开面板，立即更新仍被禁用');
st.wpsRunning = false;
const installCallsBefore = calls.filter((c) => c.path === '/update/install').length;
await page.click('#upInstall');
await page.waitForTimeout(600);
const s8 = await page.evaluate(() => ({
  state: document.getElementById('upState').textContent,
  msg: document.getElementById('upMsg').textContent,
  disInstall: document.getElementById('upInstall').disabled,
}));
const installCallsAfter = calls.filter((c) => c.path === '/update/install').length;
if (installCallsAfter !== installCallsBefore + 1) fail('再次点击未重新 POST /update/install: ' + installCallsAfter);
if (!s8.state.includes('正在安装') || !s8.msg.includes('正在安装') || !s8.disInstall) fail('WPS 退出后重试立即更新应进入正在安装: ' + JSON.stringify(s8));
console.log('8) 待安装状态可重试：再次点击「立即更新」→ 重新 POST /update/install → 进入正在安装');

// 9) 安装进度显示：installPercent/installPhase 更新后轮询刷新进度条
st.installPercent = 52;
st.installPhase = '正在释放程序文件（13/24）…';
st.installStep = 2;
st.installTotalSteps = 5;
await page.waitForTimeout(1100);
const prog9 = await page.evaluate(() => ({
  hidden: document.getElementById('upProg').hidden,
  txt: document.getElementById('upProgText').textContent,
  w: document.getElementById('upProgFill').style.width,
  indet: document.getElementById('upProg').classList.contains('indet'),
  msg: document.getElementById('upMsg').textContent,
}));
console.log('9) 安装进度:', JSON.stringify(prog9));
if (prog9.hidden || !prog9.txt.includes('安装进度 52%') || !prog9.txt.includes('正在释放程序文件') || !prog9.txt.includes('步骤 2/5') || prog9.indet || prog9.w !== '52%') {
  fail('安装进度显示不对: ' + JSON.stringify(prog9));
}
await page.screenshot({ path: `${OUT}/up5_installing_progress.png` });
console.log('9) 安装进度条：52% + 阶段文案 + 步骤 2/5');

// 10) 安装器提前退出 → status=error：显示退出码与手动安装路径，按钮恢复可点、进度条隐藏
st.status = 'error';
st.errorKind = 'install';
st.installPercent = -1;
st.installPhase = '';
st.message = '安装失败：安装器（pid=1234）在 0.1 秒后退出（退出码 5），旧服务仍在运行、程序文件未更新。请手动运行："C:////Users////x////AppData////Local////MathCraft////updates////MathCraft-Setup-1.6.11.exe" --silent（或双击该安装包），完成后重新打开更新面板。';
st.downloaded = true; st.hasUpdate = true;
await page.waitForTimeout(1400);
const err10 = await page.evaluate(() => ({
  state: document.getElementById('upState').textContent,
  msg: document.getElementById('upMsg').textContent,
  disInstall: document.getElementById('upInstall').disabled,
  progHidden: document.getElementById('upProg').hidden,
  tip: document.getElementById('upTip').textContent,
}));
if (!err10.state.includes('安装失败') || !err10.msg.includes('安装失败') || !err10.msg.includes('退出码 5') || !err10.msg.includes('手动运行') || err10.disInstall || !err10.progHidden || !err10.tip.includes('手动运行')) {
  fail('安装失败 error 状态显示不对: ' + JSON.stringify(err10));
}
await page.screenshot({ path: `${OUT}/up6_install_error.png` });
console.log('10) 安装失败兜底：状态=安装失败，显示退出码与手动安装路径，立即更新恢复可点，进度条隐藏');

// 11) 检查更新 403 限流：不再显示「已是最新版本」、不误提示手动安装、给出预计恢复时间、按钮禁用
st.keepMessage = true;
st.status = 'error'; st.errorKind = 'check';
st.current = '1.6.10'; st.latest = '1.6.10'; st.hasUpdate = false; st.downloaded = false; st.skipped = false;
st.pendingInstall = false; st.lastCheckedAt = 1790000123;
st.rateLimitReset = Math.floor(Date.now() / 1000) + 120;
st.message = '更新服务器返回 HTTP 403（GitHub API 限流，约 120 秒后恢复）';
await page.click('#upCheck');
await page.waitForTimeout(500);
const err11 = await page.evaluate(() => ({
  state: document.getElementById('upState').textContent,
  latest: document.getElementById('upLatest').textContent,
  msg: document.getElementById('upMsg').textContent,
  tip: document.getElementById('upTip').textContent,
  disInstall: document.getElementById('upInstall').disabled,
  disDownload: document.getElementById('upDownload').disabled,
  progHidden: document.getElementById('upProg').hidden,
}));
console.log('11) 检查 403 限流:', JSON.stringify(err11));
if (!err11.state.includes('检查失败') || !err11.latest.includes('（缓存）') || !err11.msg.includes('403') || !err11.msg.includes('预计') || !err11.msg.includes('恢复') || !err11.tip.includes('检查更新失败') || err11.tip.includes('手动运行') || !err11.disInstall || !err11.disDownload || !err11.progHidden) {
  fail('检查 403 限流显示不对: ' + JSON.stringify(err11));
}
await page.screenshot({ path: `${OUT}/up7_check_error.png` });
console.log('11) 检查 403：状态=检查失败、最新版本标（缓存）、给出预计恢复时间、不误提示手动安装、下载/安装按钮禁用');
st.keepMessage = false;
// 12) 已是最新版本：残留的安装失败/已校验不显示，立即更新禁用（灰）、不提示手动运行
st.keepMessage = true;
st.status = 'error'; st.errorKind = 'install';
st.current = '1.6.10'; st.latest = '1.6.10'; st.hasUpdate = false; st.downloaded = true; st.skipped = false;
st.pendingInstall = false; st.rateLimitReset = 0;
st.message = '当前已是最新版本，无需更新';
await page.click('#upCheck');
await page.waitForTimeout(500);
const err12 = await page.evaluate(() => ({
  state: document.getElementById('upState').textContent,
  msg: document.getElementById('upMsg').textContent,
  disInstall: document.getElementById('upInstall').disabled,
  disDownload: document.getElementById('upDownload').disabled,
  tip: document.getElementById('upTip').textContent,
}));
console.log('12) 已是最新版本残留安装失败:', JSON.stringify(err12));
if (err12.state.includes('安装失败') || err12.state.includes('已校验') || !err12.state.includes('已是最新版本') || err12.msg.includes('安装失败') || !err12.disInstall || !err12.disDownload || err12.tip.includes('手动运行')) {
  fail('已是最新版本状态显示不对: ' + JSON.stringify(err12));
}
await page.screenshot({ path: `${OUT}/up8_latest_stale_error.png` });
console.log('12) 已是最新版本：状态=已是最新版本（无安装失败/已校验）、立即更新与下载更新禁用、不提示手动运行');
st.keepMessage = false;
console.log('pageerrors:', JSON.stringify(errors));
if (errors.length) fail('页面错误: ' + errors.join(' | '));
console.log('UPDATE UI TEST PASSED');
await browser.close();
