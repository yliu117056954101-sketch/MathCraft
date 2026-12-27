// 源码版编辑器：不同窗格宽度下的布局截图（400px 是 WPS 任务窗格目标宽度；320px 是窄屏兜底）
import { chromium } from 'file:///E:/_workspace/_workspace/formula-editor/node_modules/playwright-core/index.mjs';
const EXE = 'C:/Users/yliu_/AppData/Local/ms-playwright/chromium-1234/chrome-win64/chrome.exe';
const OUT = 'E:/_workspace/_workspace/MathCraft/shots';
const URL = 'http://127.0.0.1:8812/taskpane.html?mock=1';
const browser = await chromium.launch({ executablePath: EXE, headless: true });
for (const [w, h, tag] of [[400, 720, 'w400'], [320, 640, 'w320']]) {
  const page = await browser.newPage({ viewport: { width: w, height: h }, deviceScaleFactor: 2 });
  await page.goto(URL);
  await page.waitForFunction('window.__formulaReady === true', null, { timeout: 30000 });
  await page.fill('#src', '\\int_{0}^{\\infty} \\frac{\\sin x}{x}\\,dx = \\frac{\\pi}{2}');
  await page.waitForTimeout(500);
  await page.screenshot({ path: `${OUT}/layout_${tag}_valid.png` });
  await page.fill('#src', '\\frac{a}{b');
  await page.waitForTimeout(400);
  await page.screenshot({ path: `${OUT}/layout_${tag}_error.png` });
  console.log(tag, 'ok, img hidden=', await page.evaluate('document.getElementById("previewImg").hidden'));
  await page.close();
}
await browser.close();
