// 黄金样例对比：eqx 渲染 vs KaTeX 渲染
// 产物：../out/eqx_<name>.png 与 ../out/katex_<name>.png
import { chromium } from 'playwright-core';
import { execFileSync } from 'child_process';
import fs from 'fs';
import path from 'path';
import { fileURLToPath } from 'url';

const __dirname = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.resolve(__dirname, '..');
const OUT = path.join(ROOT, 'out');
fs.mkdirSync(OUT, { recursive: true });

const EXE = 'C:/Users/yliu_/AppData/Local/ms-playwright/chromium-1234/chrome-win64/chrome.exe';
const RENDER = path.join(ROOT, 'target', 'debug', 'examples', 'render.exe');
const samples = JSON.parse(fs.readFileSync(path.join(__dirname, 'samples.json'), 'utf8'));

// 1) eqx 渲染
for (const s of samples) {
  const out = path.join(OUT, `eqx_${s.name}.png`);
  const args = [s.tex, out, '96', s.display ? 'display' : 'inline'];
  execFileSync(RENDER, args, { stdio: 'pipe' });
  console.log('eqx  ', s.name);
}

// 2) KaTeX 渲染
const htmlPath = path.join(__dirname, '_katex.html');
fs.writeFileSync(htmlPath, `<!DOCTYPE html><html><head><meta charset="utf-8">
<link rel="stylesheet" href="node_modules/katex/dist/katex.min.css">
<style>body{margin:0;padding:0;background:#fff}
#el{display:inline-block;padding:16px;background:#fff;font-size:96px;line-height:1.2}
</style>
<script src="node_modules/katex/dist/katex.min.js"></script></head>
<body><div id="el"></div></body></html>`);

const browser = await chromium.launch({ executablePath: EXE, headless: true });
const page = await browser.newPage({ viewport: { width: 1800, height: 700 }, deviceScaleFactor: 1 });
await page.goto('file:///' + htmlPath.replace(/\\/g, '/'));
for (const s of samples) {
  await page.evaluate(({ tex, display }) => {
    const el = document.getElementById('el');
    el.innerHTML = katex.renderToString(tex, { displayMode: display, throwOnError: false });
    // 去掉 katex 外层 display 的额外居中边距，便于裁切
    const d = el.querySelector('.katex-display');
    if (d) { d.style.margin = '0'; d.style.textAlign = 'left'; }
  }, { tex: s.tex, display: s.display });
  await page.waitForTimeout(120);
  const el = page.locator('#el');
  await el.screenshot({ path: path.join(OUT, `katex_${s.name}.png`) });
  console.log('katex', s.name);
}
await browser.close();
console.log('done');
