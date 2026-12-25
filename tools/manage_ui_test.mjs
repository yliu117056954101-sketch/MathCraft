// 管理界面 UI 测试（Playwright，静态服务 8812 + 拦截 /update/*、/diag、/sys/uninstall）
import { chromium } from 'file:///E:/_liuyang/_workspace/formula-editor/node_modules/playwright-core/index.mjs';
import fs from 'fs';

const EXE = 'C:/Users/yliu_/AppData/Local/ms-playwright/chromium-1234/chrome-win64/chrome.exe';
const ROOT = 'E:/_liuyang/_workspace/MathCraft';
const OUT = ROOT + '/shots';
fs.mkdirSync(OUT, { recursive: true });
const PAGE_URL = 'http://127.0.0.1:8812/manage.html';

const browser = await chromium.launch({ executablePath: EXE, headless: true });
const page = await browser.newPage({ viewport: { width: 1060, height: 900 }, deviceScaleFactor: 2 });
const errors = [];
page.on('pageerror', (e) => errors.push('pageerror: ' + e.message));
page.on('console', (m) => { if (m.type() === 'error') errors.push('console: ' + m.text()); });

const st = {
  ok: true, current: '1.5.19', latest: '1.5.20', hasUpdate: true, skipped: false, downloaded: false,
  status: 'idle', message: '发现新版本 v1.5.20（当前 v1.5.19）', wpsRunning: false, pendingInstall: false,
  lastCheckedAt: 1790000000, releaseUrl: 'https://github.com/yliu117056954101-sketch/MathCraft/releases/tag/v1.5.20',
  installerPath: '',
  config: { autoCheck: true, autoDownload: false, autoInstall: false, baselineAlign: true, skipVersion: '' },
  wpsProcessCount: 2, wpsVisibleCount: 1, wpsResidualCount: 1,
  lastRibbonRequestAt: 1790000000, addonRequestCount: 8, addonState: 'loaded', addonLoaded: true, addonLoadedHint: '',
};
const diag = {
  ok: true, version: '1.5.19', addonState: 'loaded', addonLoaded: true, addonLoadedHint: '',
  wpsProcessCount: 2, wpsVisibleCount: 1, wpsResidualCount: 1,
  wpsProcesses: [{ pid: 100, startedAt: 1789999500, hasWindow: true, residual: false },
                 { pid: 101, startedAt: 1789999000, hasWindow: false, residual: true }],
  lastRibbonRequestAt: 1790000000, lastAddonRequestAt: 1790000000, addonRequestCount: 8,
  recentAddonRequests: [{ at: 1790000000, method: 'GET', path: '/ribbon.xml', status: 200, ua: 'WPS' }],
  publishXml: { exists: true, hasMathCraftWps: true, hasLocalUrl: true },
  authAddin: { exists: true, mathcraft: [{ enable: true, isload: true, path: 'http://127.0.0.1:8799' }] },
  baseDir: 'C:\\Users\\test\\AppData\\Local\\MathCraft', serviceStartedAt: 1789998000, now: 1790000100,
};
const calls = [];
const fail = (m) => { throw new Error(m); };

await page.route('**/update/status', (route) => route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(st) }));
await page.route('**/update/**', async (route) => {
  const req = route.request();
  const path = new URL(req.url()).pathname;
  const body = req.postData() ? JSON.parse(req.postData()) : {};
  calls.push({ path, method: req.method(), body, headers: req.headers() });
  if (path === '/update/config') {
    if (body.autoDownload !== undefined) st.config.autoDownload = !!body.autoDownload;
    if (body.baselineAlign !== undefined) st.config.baselineAlign = !!body.baselineAlign;
    if (body.skipVersion !== undefined) { st.config.skipVersion = body.skipVersion; st.skipped = !!body.skipVersion; }
    if (body.clearSkip) { st.config.skipVersion = ''; st.skipped = false; }
    return route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(st) });
  }
  if (path === '/update/check') {
    if (!st.keepMessage) st.message = '发现新版本 v1.5.20（当前 v1.5.19）';
    return route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(st) });
  }
  return route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(st) });
});
await page.route('**/diag', (route) => route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify(diag) }));
await page.route('**/diag/kill-residual', async (route) => {
  const req = route.request();
  calls.push({ path: '/diag/kill-residual', method: req.method(), body: req.postData() ? JSON.parse(req.postData()) : {}, headers: req.headers() });
  return route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify({
    ok: true, action: 'kill-residual', killed: [101], killedCount: 1, failed: [], failedCount: 0, skippedRecent: 0,
    wpsProcessCount: 1, wpsVisibleCount: 1, wpsResidualCount: 0, addonState: 'loaded',
    message: '已清理 1 个无窗口 WPS 残留进程；当前 WPS 进程 1 个（有窗口 1）',
  }) });
});
await page.route('**/sys/uninstall', async (route) => {
  const req = route.request();
  calls.push({ path: '/sys/uninstall', method: req.method(), body: req.postData() ? JSON.parse(req.postData()) : {}, headers: req.headers() });
  return route.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify({ ok: true, message: '已开始卸载 MathCraft' }) });
});

await page.goto(PAGE_URL);
await page.waitForFunction('document.getElementById("upCur").textContent === "v1.5.19"', null, { timeout: 8000 });
await page.waitForTimeout(400);
const init = await page.evaluate(() => ({
  title: document.title,
  hero: document.getElementById('heroVer').textContent,
  cur: document.getElementById('upCur').textContent,
  latest: document.getElementById('upLatest').textContent,
  head: document.getElementById('upHeadState').textContent,
  ac: document.getElementById('upAutoCheck').checked,
  ad: document.getElementById('upAutoDownload').checked,
  ai: document.getElementById('upAutoInstall').checked,
  bl: document.getElementById('optBaseline').checked,
  addon: document.getElementById('addonBadge').textContent,
  addonDesc: document.getElementById('addonDesc').textContent,
  pathOk: document.getElementById('pathInstall').textContent.includes('MathCraft'),
  overflowX: document.documentElement.scrollWidth > window.innerWidth,
}));
if (init.title !== 'MathCraft 管理 · v1.5.19') fail('title wrong: ' + init.title);
if (init.cur !== 'v1.5.19' || init.latest !== 'v1.5.20' || !init.head.includes('发现新版本')) fail('version/status wrong: ' + JSON.stringify(init));
if (!init.ac || init.ad || init.ai || !init.bl) fail('toggle defaults wrong');
if (init.addon !== '已加载' || !init.addonDesc.includes('WPS 进程 2 个') || !init.addonDesc.includes('疑似残留 1')) fail('diag badge wrong: ' + JSON.stringify(init));
if (!init.pathOk || init.overflowX) fail('path/overflow wrong: ' + JSON.stringify(init));
console.log('1) 初始渲染：版本/开关/加载状态/路径 正确');
await page.screenshot({ path: `${OUT}/manage_test_1_initial.png`, fullPage: true });

// 2) 开关
await page.locator('label.switch:has(#upAutoDownload)').click();
await page.waitForTimeout(400);
if (!calls.some((c) => c.path === '/update/config' && c.body.autoDownload === true)) fail('未 POST autoDownload=true');
await page.locator('label.switch:has(#optBaseline)').click();
await page.waitForTimeout(350);
if (!calls.some((c) => c.path === '/update/config' && c.body.baselineAlign === false)) fail('未 POST baselineAlign=false');
console.log('2) 开关：autoDownload / baselineAlign → POST /update/config 正确');

// 2b) pendingInstall（等待退出 WPS）时「立即更新」仍可再次点击重试
st.pendingInstall = true; st.downloaded = true;
await page.click('#upCheck');
await page.waitForTimeout(400);
const pend = await page.evaluate(() => ({
  state: document.getElementById('upState').textContent,
  disInstall: document.getElementById('upInstall').disabled,
  tip: document.getElementById('upTip').textContent,
}));
if (!pend.state.includes('等待退出 WPS') || pend.disInstall || !pend.tip.includes('再点')) fail('pendingInstall 时立即更新应保持可点: ' + JSON.stringify(pend));
await page.click('#upInstall');
await page.waitForTimeout(400);
if (!calls.some((c) => c.path === '/update/install' && c.method === 'POST')) fail('待安装状态下再次点击未 POST /update/install');
st.pendingInstall = false; st.downloaded = false;
console.log('2b) 待安装状态：立即更新保持可点，再次点击重新 POST /update/install');

// 2c) 安装进度条（installPercent/installPhase）
st.status = 'installing';
st.pendingInstall = false;
st.installPercent = 40;
st.installPhase = '正在释放程序文件（8/20）…';
st.installStep = 2;
st.installTotalSteps = 5;
st.message = '正在安装更新，请稍候…';
await page.click('#upCheck');
await page.waitForTimeout(500);
const prog2c = await page.evaluate(() => ({
  hidden: document.getElementById('upProg').hidden,
  txt: document.getElementById('upProgText').textContent,
  w: document.getElementById('upProgFill').style.width,
  indet: document.getElementById('upProg').classList.contains('indet'),
}));
if (prog2c.hidden || !prog2c.txt.includes('安装进度 40%') || !prog2c.txt.includes('正在释放程序文件') || prog2c.indet || prog2c.w !== '40%') {
  fail('管理页安装进度显示不对: ' + JSON.stringify(prog2c));
}
console.log('2c) 管理页安装进度条：40% + 阶段文案');
st.status = 'idle'; st.installPercent = -1; st.installPhase = ''; st.installStep = 0; st.installTotalSteps = 0;
st.message = '发现新版本 v1.5.20（当前 v1.5.19）';
await page.waitForTimeout(1100);

// 2d) 安装失败 error：显示错误与手动安装提示，按钮可点、进度条隐藏
st.status = 'error'; st.errorKind = 'install'; st.installPercent = -1; st.installPhase = ''; st.downloaded = true;
st.keepMessage = true;
st.message = '安装失败：安装器（pid=1234）在 0.1 秒后退出（退出码 5），旧服务仍在运行、程序文件未更新。请手动运行："C:////Users////x////AppData////Local////MathCraft////updates////MathCraft-Setup-1.5.20.exe" --silent（或双击该安装包），完成后重新打开更新面板。';
await page.click('#upCheck');
await page.waitForTimeout(500);
const err2d = await page.evaluate(() => ({
  state: document.getElementById('upState').textContent,
  msg: document.getElementById('upMsg').textContent,
  disInstall: document.getElementById('upInstall').disabled,
  progHidden: document.getElementById('upProg').hidden,
  tip: document.getElementById('upTip').textContent,
}));
if (!err2d.state.includes('安装失败') || !err2d.msg.includes('安装失败') || !err2d.msg.includes('手动运行') || err2d.disInstall || !err2d.progHidden || !err2d.tip.includes('手动运行')) {
  fail('管理页 error 状态显示不对: ' + JSON.stringify(err2d));
}
console.log('2d) 管理页安装失败：状态=安装失败，显示手动安装提示，立即更新可点，进度条隐藏');
st.keepMessage = true;

// 2e) 检查更新 403 限流：不再显示「已是最新版本」、不误提示手动安装、给出预计恢复时间、按钮禁用
st.status = 'error'; st.errorKind = 'check';
st.current = '1.5.19'; st.latest = '1.5.19'; st.hasUpdate = false; st.downloaded = false; st.skipped = false;
st.lastCheckedAt = 1790000123;
st.rateLimitReset = Math.floor(Date.now() / 1000) + 120;
st.message = '更新服务器返回 HTTP 403（GitHub API 限流，约 120 秒后恢复）';
await page.click('#upCheck');
await page.waitForTimeout(500);
const err2e = await page.evaluate(() => ({
  head: document.getElementById('upHeadState').textContent,
  state: document.getElementById('upState').textContent,
  latest: document.getElementById('upLatest').textContent,
  msg: document.getElementById('upMsg').textContent,
  tip: document.getElementById('upTip').textContent,
  disInstall: document.getElementById('upInstall').disabled,
  disDownload: document.getElementById('upDownload').disabled,
  progHidden: document.getElementById('upProg').hidden,
}));
console.log('2e) 管理页检查 403:', JSON.stringify(err2e));
if (!err2e.head.includes('检查失败') || !err2e.head.includes('上次成功') || !err2e.head.includes('缓存') || err2e.head.includes('已是最新版本')
  || !err2e.state.includes('检查失败') || !err2e.latest.includes('（缓存）')
  || !err2e.msg.includes('403') || !err2e.msg.includes('预计') || !err2e.msg.includes('恢复')
  || !err2e.tip.includes('检查更新失败') || err2e.tip.includes('手动运行')
  || !err2e.disInstall || !err2e.disDownload || !err2e.progHidden) {
  fail('管理页检查 403 限流显示不对: ' + JSON.stringify(err2e));
}
await page.screenshot({ path: `${OUT}/manage_test_2e_check_error.png`, fullPage: true });
console.log('2e) 管理页检查 403：标题=检查失败·上次成功…（缓存）、最新版本标（缓存）、预计恢复时间、不误提示手动安装、按钮禁用');
st.keepMessage = true;

// 2f) 已是最新版本：残留的安装失败/已校验不显示，立即更新禁用（灰）
st.status = 'error'; st.errorKind = 'install';
st.current = '1.5.19'; st.latest = '1.5.19'; st.hasUpdate = false; st.downloaded = true; st.skipped = false;
st.rateLimitReset = 0;
st.message = '当前已是最新版本，无需更新';
await page.click('#upCheck');
await page.waitForTimeout(500);
const err2f = await page.evaluate(() => ({
  head: document.getElementById('upHeadState').textContent,
  state: document.getElementById('upState').textContent,
  msg: document.getElementById('upMsg').textContent,
  tip: document.getElementById('upTip').textContent,
  disInstall: document.getElementById('upInstall').disabled,
  disDownload: document.getElementById('upDownload').disabled,
}));
console.log('2f) 管理页已是最新版本残留安装失败:', JSON.stringify(err2f));
if (!err2f.head.includes('已是最新版本') || err2f.head.includes('检查失败') || err2f.state.includes('安装失败') || err2f.state.includes('已校验') || !err2f.state.includes('已是最新版本') || err2f.msg.includes('安装失败') || !err2f.disInstall || !err2f.disDownload || err2f.tip.includes('手动运行')) {
  fail('管理页已是最新版本状态显示不对: ' + JSON.stringify(err2f));
}
await page.screenshot({ path: `${OUT}/manage_test_2f_latest_stale_error.png`, fullPage: true });
console.log('2f) 管理页已是最新版本：标题/状态=已是最新版本、无已校验、立即更新与下载更新禁用、不提示手动运行');
st.keepMessage = false;
st.keepMessage = false;
st.errorKind = '';
st.status = 'idle'; st.downloaded = false;

// 3) 诊断展开 / 复制按钮存在
await page.click('#btnDiagToggle');
await page.waitForTimeout(350);
const dtxt = await page.textContent('#diagText');
if (!dtxt.includes('加载状态：loaded') || !dtxt.includes('pid=100')) fail('diag text wrong: ' + dtxt.slice(0, 120));
if (await page.evaluate('document.getElementById("diagBody").hidden')) fail('diag body still hidden');
console.log('3) 诊断展开：摘要含加载状态/进程/请求');
await page.screenshot({ path: `${OUT}/manage_test_2_diag.png`, fullPage: true });

// 3b) 清理残留：按钮可用 → 确认弹窗 → POST /diag/kill-residual + X-MathCraft-Action: confirm
if (await page.evaluate('document.getElementById("btnKillResidual").disabled')) fail('有残留时清理按钮不应禁用');
await page.click('#btnKillResidual');
await page.waitForTimeout(250);
if (await page.evaluate('document.getElementById("residualModal").hidden')) fail('清理残留弹窗未打开');
const lead = await page.textContent('#residualLead');
if (!lead.includes('1 个无窗口')) fail('清理弹窗计数不对: ' + lead);
await page.screenshot({ path: `${OUT}/manage_test_2b_residual_modal.png` });
await page.click('#residualConfirm');
await page.waitForTimeout(700);
const kc = calls.find((c) => c.path === '/diag/kill-residual');
if (!kc || kc.method !== 'POST') fail('未 POST /diag/kill-residual');
if (!kc.headers['x-mathcraft-action'] || kc.headers['x-mathcraft-action'] !== 'confirm') fail('清理残留缺少 X-MathCraft-Action 头: ' + JSON.stringify(kc.headers));
if (!(await page.evaluate('document.getElementById("residualModal").hidden'))) fail('清理后弹窗未关闭');
const toastTxt = await page.textContent('#toast');
if (!toastTxt.includes('已清理 1 个')) fail('清理提示不对: ' + toastTxt);
console.log('3b) 清理残留：确认弹窗 → POST /diag/kill-residual + X-MathCraft-Action: confirm，提示正确');

// 4) 欢迎页弹窗
await page.click('#btnWelcome');
await page.waitForTimeout(250);
if (await page.evaluate('document.getElementById("welcomeModal").hidden')) fail('欢迎页弹窗未打开');
await page.screenshot({ path: `${OUT}/manage_test_3_welcome.png` });
await page.click('#welcomeOk');
await page.waitForTimeout(200);
if (!(await page.evaluate('document.getElementById("welcomeModal").hidden'))) fail('欢迎页弹窗未关闭');
console.log('4) 欢迎页弹窗打开/关闭正常');

// 5) 卸载确认：必须带 X-MathCraft-Action: confirm
await page.click('#btnUninstall');
await page.waitForTimeout(250);
if (await page.evaluate('document.getElementById("uninstallModal").hidden')) fail('卸载弹窗未打开');
await page.screenshot({ path: `${OUT}/manage_test_4_uninstall.png` });
await page.click('#uninstallConfirm');
await page.waitForTimeout(500);
const uc = calls.find((c) => c.path === '/sys/uninstall');
if (!uc || uc.method !== 'POST' || uc.body.confirm !== true) fail('未 POST /sys/uninstall {confirm:true}');
if (!uc.headers['x-mathcraft-action'] || uc.headers['x-mathcraft-action'] !== 'confirm') fail('缺少 X-MathCraft-Action 头: ' + JSON.stringify(uc.headers));
const offlineShown = await page.evaluate('!document.getElementById("offlineBar").hidden');
if (!offlineShown) fail('卸载开始后应显示提示条');
console.log('5) 卸载确认：POST /sys/uninstall + X-MathCraft-Action: confirm，提示显示');

// 6) 窄屏不横向溢出
await page.setViewportSize({ width: 560, height: 900 });
await page.waitForTimeout(300);
if (await page.evaluate('document.documentElement.scrollWidth > window.innerWidth')) fail('窄屏横向溢出');
await page.screenshot({ path: `${OUT}/manage_test_5_narrow.png`, fullPage: true });
console.log('6) 560px 窄屏无横向溢出');

if (errors.length) fail('页面有报错: ' + errors.join(' | '));
console.log('MANAGE UI TEST PASSED');
await browser.close();
