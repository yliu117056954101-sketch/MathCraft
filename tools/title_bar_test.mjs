// 顶栏标题回归测试：窄窗格下版本徽标不能被截掉，完整标题走 tooltip
// 运行前需在 wps/addon 起静态服务：python -m http.server 8812 --bind 127.0.0.1
import { chromium } from 'file:///E:/_workspace/_workspace/formula-editor/node_modules/playwright-core/index.mjs';
import fs from 'fs';

const EXE = 'C:/Users/yliu_/AppData/Local/ms-playwright/chromium-1234/chrome-win64/chrome.exe';
const ROOT = 'E:/_workspace/_workspace/MathCraft';
const OUT = ROOT + '/shots';
fs.mkdirSync(OUT, { recursive: true });
const URL = 'http://127.0.0.1:8812/taskpane.html?mock=1';

let failed = 0;
function check(cond, msg) {
  if (!cond) { failed++; console.log('FAIL:', msg); }
}

const browser = await chromium.launch({ executablePath: EXE, headless: true });
for (const w of [400, 370, 360, 340, 320, 290]) {
  const page = await browser.newPage({ viewport: { width: w, height: 640 }, deviceScaleFactor: 2 });
  await page.goto(URL);
  await page.waitForFunction('window.__formulaReady === true', null, { timeout: 30000 });
  const info = await page.evaluate((w) => {
    const bar = document.querySelector('.topbar').getBoundingClientRect();
    const app = document.getElementById('app');
    const title = document.getElementById('appTitle');
    const ver = title.querySelector('.ver');
    const name = title.querySelector('.title-name');
    const vb = ver.getBoundingClientRect();
    const nb = name.getBoundingClientRect();
    return {
      fullTitle: title.getAttribute('title') || '',
      verText: ver.textContent.trim(),
      verVisible: vb.width > 0 && vb.height > 0,
      verInside: vb.left >= bar.left - 0.5 && vb.right <= bar.right + 0.5 && vb.right <= w + 0.5,
      nameTruncated: name.scrollWidth > name.clientWidth + 1,
      topbarOverflow: document.querySelector('.topbar').scrollWidth > document.querySelector('.topbar').clientWidth + 1,
      appOverflow: app.scrollWidth > window.innerWidth + 1,
      titleText: title.textContent.replace(/\s+/g, ' ').trim(),
      verRight: Math.round(vb.right),
      nameWidth: Math.round(nb.width),
    };
  }, w);
  console.log(w, JSON.stringify(info));
  const pkgVer = JSON.parse(fs.readFileSync(ROOT + '/wps/addon/package.json', 'utf8')).version;
  check(info.verVisible, `w=${w} 版本徽标不可见`);
  check(info.verText === 'v' + pkgVer, `w=${w} 版本徽标内容应为 v${pkgVer}，实际 ${info.verText}`);
  check(info.verInside, `w=${w} 版本徽标被挤出顶栏`);
  check(info.fullTitle.includes(pkgVer) && info.fullTitle.includes('WPS'), `w=${w} 标题 tooltip 不完整: ${info.fullTitle}`);
  check(!info.topbarOverflow, `w=${w} 顶栏横向溢出`);
  check(!info.appOverflow, `w=${w} 页面横向溢出`);
  if (w === 400 || w === 320 || w === 340) {
    await page.screenshot({ path: `${OUT}/title_w${w}.png`, clip: { x: 0, y: 0, width: w, height: 60 } });
  }
  await page.close();
}
await browser.close();
if (failed) { console.log('TITLE BAR TEST FAILED:', failed); process.exit(1); }
console.log('TITLE BAR TEST PASSED');
