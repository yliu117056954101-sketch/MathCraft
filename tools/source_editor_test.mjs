// LaTeX 源码版编辑器（WASM 版）自动化冒烟：真实点击/键盘 + 截图（本地模拟文档模式）
import { chromium } from 'file:///E:/_workspace/_workspace/formula-editor/node_modules/playwright-core/index.mjs';
import fs from 'fs';

const EXE = 'C:/Users/yliu_/AppData/Local/ms-playwright/chromium-1234/chrome-win64/chrome.exe';
const ROOT = 'E:/_workspace/_workspace/MathCraft';
const OUT = ROOT + '/shots';
fs.mkdirSync(OUT, { recursive: true });
const URL = 'http://127.0.0.1:8812/taskpane.html?mock=1';

const browser = await chromium.launch({ executablePath: EXE, headless: true });
const page = await browser.newPage({ viewport: { width: 440, height: 900 }, deviceScaleFactor: 2 });
const errors = [];
page.on('pageerror', (e) => errors.push('pageerror: ' + e.message));
page.on('console', (m) => { if (m.type() === 'error') errors.push('console: ' + m.text()); });

const shot = async (name) => { await page.waitForTimeout(320); await page.screenshot({ path: `${OUT}/${name}.png` }); console.log('shot', name); };
const srcVal = () => page.inputValue('#src');
const errText = () => page.evaluate('document.getElementById("editorError").textContent');
const okDisabled = () => page.evaluate('document.getElementById("btnOk").disabled');
const setSrc = async (s) => {
  await page.fill('#src', s);
  await page.waitForTimeout(350);
};

await page.goto(URL);
await page.waitForFunction('window.__formulaReady === true', null, { timeout: 30000 });
await page.waitForTimeout(500);
await shot('01_initial');
console.log('initial: okDisabled=', await okDisabled(), 'err=', JSON.stringify(await errText()));

// 1) 直接输入 LaTeX
await setSrc('\\frac{a}{b} + \\sqrt{x}');
console.log('1) okDisabled=', await okDisabled(), 'err=', JSON.stringify(await errText()));
console.log('   preview hidden=', await page.evaluate('document.getElementById("previewImg").hidden'));
await shot('02_frac_preview');

// 2) 模板按钮插入到光标处（Frac → 光标在分子括号内）
await page.evaluate('document.getElementById("src").focus()');
await page.keyboard.press('Control+End');
await page.click('[data-tpl="Frac"]');
await page.waitForTimeout(200);
console.log('2) after Frac tpl:', JSON.stringify(await srcVal()));
await page.keyboard.type('1');
console.log('   after type 1:', JSON.stringify(await srcVal()));
await shot('03_tpl_inserted');

// 3) 符号面板插入（希腊小写 α → \alpha；后跟字母时补空格）
await page.click('#tabSym');
await page.waitForTimeout(150);
await page.selectOption('#selSym', '5');
await page.waitForTimeout(250);
await page.click('[data-sym="α"]');
await page.waitForTimeout(150);
await page.keyboard.type('x');
console.log('3) after sym alpha + x:', JSON.stringify(await srcVal()));

// 4) 行间 / 字号 / 缩放
await page.click('#btnDisplay');
await page.click('#btnFontUp');
await page.waitForTimeout(300);
console.log('4) display on?', await page.evaluate('window.__formulaEditor.display'), 'font=', await page.evaluate('window.__formulaEditor.fontSize'));
await shot('04_display_font');

// 5) 错误校验
await setSrc('\\frac{a}{b');
console.log('5a) missing brace: okDisabled=', await okDisabled(), 'err=', JSON.stringify(await errText()));
await shot('05_err_brace');
await setSrc('\\fraq{1}{2}');
console.log('5b) unknown cmd: okDisabled=', await okDisabled(), 'err=', JSON.stringify(await errText()));
await setSrc('\\left( x');
console.log('5c) left w/o right: okDisabled=', await okDisabled(), 'err=', JSON.stringify(await errText()));
await setSrc('{a} }');
console.log('5d) extra brace: okDisabled=', await okDisabled(), 'err=', JSON.stringify(await errText()));
await setSrc('$\\sum_{i=1}^{n} i^2$');
console.log('5e) $...$ wrapped okDisabled=', await okDisabled(), 'err=', JSON.stringify(await errText()));

// 5f) 清空后示例芯片可见，点「求根公式」→ 自动填入并渲染
await page.click('#btnClear');
await page.waitForTimeout(200);
const exVisible = await page.evaluate('!document.getElementById("examples").hidden');
await page.click('.ex-chip[data-tex*="2a"]');
await page.waitForTimeout(400);
console.log('5f) example chip visible=', exVisible, 'src=', JSON.stringify(await srcVal()), 'okDisabled=', await okDisabled());
await shot('05b_example_chip');

// 6) 确定 → 写入模拟文档
await page.click('#btnOk');
await page.waitForTimeout(500);
console.log('6) mock items=', await page.evaluate('window.__formulaEditor.mock.items.length'), 'editingId=', await page.evaluate('window.__formulaEditor.editingId'));
await shot('06_committed');
// 再点确定（应替换，不新增）
await page.fill('#src', '\\sum_{i=1}^{n} i^3');
await page.waitForTimeout(300);
await page.click('#btnOk');
await page.waitForTimeout(500);
console.log('   after replace items=', await page.evaluate('window.__formulaEditor.mock.items.length'), 'latex=', await page.evaluate('window.__formulaEditor.mock.items[0].latex'));
// 点模拟文档里的公式 → 回填源码
await page.click('.formula-item');
await page.waitForTimeout(300);
console.log('   click item → src=', JSON.stringify(await srcVal()));

// 7) 全部模板按钮逐个点：插入的片段都必须校验通过且能渲染
const tplCats = await page.evaluate('window.__formulaEditor.meta.tplCats.length');
let tplBad = [];
await page.click('#tabTpl');
await page.fill('#src', '');
for (let i = 0; i < tplCats; i++) {
  await page.selectOption('#selTpl', String(i));
  await page.waitForTimeout(120);
  const ids = await page.evaluate('Array.from(document.querySelectorAll("#tplPal .icon-btn")).map(b=>b.dataset.tpl)');
  for (const id of ids) {
    await page.click('#btnClear');
    await page.waitForTimeout(60);
    await page.click(`[data-tpl="${id}"]`);
    await page.waitForTimeout(220);
    const ok = await page.evaluate('window.__formulaEditor.valid && document.getElementById("previewImg").hidden === false');
    const err = await errText();
    if (!ok || err) tplBad.push({ id, ok, err, src: await srcVal() });
  }
}
console.log('7) templates bad:', JSON.stringify(tplBad, null, 1));

// 8) 全部符号按钮逐个点
const symCats = await page.evaluate('window.__formulaEditor.meta.symCats.length');
let symBad = [];
await page.click('#tabSym');
await page.fill('#src', '');
for (let i = 0; i < symCats; i++) {
  await page.selectOption('#selSym', String(i));
  await page.waitForTimeout(120);
  const syms = await page.evaluate('Array.from(document.querySelectorAll("#symPal .icon-btn")).map(b=>b.dataset.sym)');
  for (const ch of syms) {
    await page.click('#btnClear');
    await page.waitForTimeout(50);
    await page.click(`[data-sym="${ch}"]`);
    await page.waitForTimeout(200);
    const ok = await page.evaluate('window.__formulaEditor.valid && document.getElementById("previewImg").hidden === false');
    const err = await errText();
    if (!ok || err) symBad.push({ ch, ok, err, src: await srcVal() });
  }
}
console.log('8) symbols bad:', JSON.stringify(symBad, null, 1));

// 9) 横线 '-' 是否有字形：比较 "a-b" 与 "a b" 的墨迹像素数
const dashInk = await page.evaluate(async () => {
  const eqx = window.__formulaEditor.eqx;
  const ink = async (s) => {
    const png = eqx.renderLatex(s, 56, false);
    const url = URL.createObjectURL(new Blob([png], { type: 'image/png' }));
    const img = new Image();
    await new Promise((r, j) => { img.onload = r; img.onerror = j; img.src = url; });
    const c = document.createElement('canvas');
    c.width = img.naturalWidth; c.height = img.naturalHeight;
    const g = c.getContext('2d');
    g.drawImage(img, 0, 0);
    const d = g.getImageData(0, 0, c.width, c.height).data;
    let n = 0;
    for (let i = 3; i < d.length; i += 4) if (d[i] > 40) n++;
    URL.revokeObjectURL(url);
    return { n, w: img.naturalWidth };
  };
  return { ab: await ink('a-b'), aSpaceB: await ink('a b'), minus: await ink('a−b') };
});
console.log('9) dash ink:', JSON.stringify(dashInk));

console.log('errors:', JSON.stringify(errors));
await browser.close();
