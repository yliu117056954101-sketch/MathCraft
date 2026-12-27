// 多文档标签集成测试（Playwright + 假 WPS Application）：
// 验证 editor.js + bridges.js 在同一 WPS 窗口切多个文档标签时：
//  1) 轮询载入的是当前活动文档的公式；2) 切到别的文档后点确定不会写错文档（给出提示）；
//  3) 没有活动文档时给出明确报错；4) 切回原文档后仍能原地替换且只写原文档。
import { chromium } from 'file:///E:/_workspace/_workspace/formula-editor/node_modules/playwright-core/index.mjs';
import fs from 'fs';

const EXE = 'C:/Users/yliu_/AppData/Local/ms-playwright/chromium-1234/chrome-win64/chrome.exe';
const ROOT = 'E:/_workspace/_workspace/MathCraft';
const OUT = ROOT + '/shots';
fs.mkdirSync(OUT, { recursive: true });
const URL = 'http://127.0.0.1:8812/taskpane.html';

const browser = await chromium.launch({ executablePath: EXE, headless: true });
const page = await browser.newPage({ viewport: { width: 440, height: 900 }, deviceScaleFactor: 2 });
const errors = [];
page.on('pageerror', (e) => errors.push('pageerror: ' + e.message));

await page.addInitScript(() => {
  const enc = new TextEncoder();
  function b64(str) {
    let bin = '';
    const b = enc.encode(str);
    for (let i = 0; i < b.length; i++) bin += String.fromCharCode(b[i]);
    return btoa(bin);
  }
  function alt(latex) {
    return 'formula:v1:' + b64(JSON.stringify({ latex, fontSize: 12, display: false }));
  }
  const docA = { Name: 'A.docx', FullName: 'C:\\docs\\A.docx', log: [], addCalls: [], shapes: [], deleted: false };
  docA.selection = { Range: { doc: 'A' }, InlineShapes: { Count: 0, async Item() { return null; } } };
  docA.ActiveWindow = { Selection: docA.selection };
  docA.InlineShapes = {
    async AddPicture(opt) {
      docA.addCalls.push(opt);
      docA.log.push('add');
      const s = { AlternativeText: '', Width: 20, Height: 10, Range: { Font: { Position: 0 } } };
      docA.shapes.push(s);
      return s;
    },
  };

  const docB = { Name: 'B.docx', FullName: 'C:\\docs\\B.docx', log: [], addCalls: [], shapes: [], deleted: false };
  const bShape = {
    AlternativeText: alt('\\frac{a}{b}'),
    Width: 20,
    Height: 10,
    Range: { Font: { Position: 0 } },
    async Select() { docB.log.push('select'); },
    async Delete() { docB.deleted = true; docB.log.push('delete'); docB.shapes = docB.shapes.filter((s) => s !== bShape); },
  };
  docB.shapes.push(bShape);
  docB.selection = {
    Range: { doc: 'B' },
    InlineShapes: {
      get Count() { return docB.shapes.length; },
      async Item(i) { return docB.shapes[i - 1] || null; },
    },
  };
  docB.ActiveWindow = { Selection: docB.selection };
  docB.InlineShapes = {
    async AddPicture(opt) {
      docB.addCalls.push(opt);
      docB.log.push('add');
      const s = { AlternativeText: '', Width: 20, Height: 10, Range: { Font: { Position: 0 } } };
      docB.shapes.push(s);
      return s;
    },
  };

  const app = {
    ScreenUpdating: true,
    get ActiveDocument() { return window.__fake.active; },
    get Selection() { const d = window.__fake.active; return d ? d.selection : null; },
  };
  window.__fake = { app, docA, docB, active: docB };
  window.wps = { WpsApplication: () => app };
});

await page.goto(URL);
await page.waitForFunction('window.__formulaReady === true', null, { timeout: 30000 });
await page.waitForTimeout(700);
const src = () => page.inputValue('#src');
const errText = () => page.evaluate('document.getElementById("editorError").textContent');
const errVisible = () => page.evaluate('!document.getElementById("editorError").hidden');
const fakeState = () => page.evaluate(() => ({
  aAdds: window.__fake.docA.addCalls.length,
  bAdds: window.__fake.docB.addCalls.length,
  aShapes: window.__fake.docA.shapes.length,
  bShapes: window.__fake.docB.shapes.length,
  bDeleted: window.__fake.docB.deleted,
  bRangeOk: window.__fake.docB.addCalls.length > 0 && window.__fake.docB.addCalls[0].Range === window.__fake.docB.selection.Range,
}));

// 1) 启动时（活动文档 B）轮询应载入 B 的公式
await page.waitForFunction('document.getElementById("src").value === "\\\\frac{a}{b}"', null, { timeout: 5000 });
console.log('1) loaded from B ok, subtitle=', await page.evaluate('document.getElementById("subtitle").textContent'));
await page.screenshot({ path: `${OUT}/md1_loaded_B.png` });

// 2) 编辑成 dirty，然后切到空白文档 A：轮询不应清空编辑内容
await page.fill('#src', '\\frac{a}{b}+1');
await page.waitForTimeout(350);
await page.evaluate(() => { window.__fake.active = window.__fake.docA; });
await page.waitForTimeout(700);
console.log('2) active=A(blank) dirty kept src=', JSON.stringify(await src()));

// 3) 点确定：应提示切换了活动文档，A/B 都不写
await page.click('#btnOk');
await page.waitForTimeout(500);
const e3 = await errText();
let st = await fakeState();
console.log('3) cross-doc commit: err=', JSON.stringify(e3), 'visible=', await errVisible(), 'state=', JSON.stringify(st));
if (!e3.includes('当前活动文档已切换') || st.aAdds !== 0 || st.bAdds !== 0) throw new Error('cross-doc guard failed');
await page.screenshot({ path: `${OUT}/md2_guard_error.png` });

// 4) 无活动文档（ActiveDocument=null）：明确报错且不写入
await page.evaluate(() => { window.__fake.active = null; });
await page.waitForTimeout(400);
await page.click('#btnOk');
await page.waitForTimeout(700);
const e4 = await errText();
st = await fakeState();
console.log('4) no active doc: err=', JSON.stringify(e4), 'state=', JSON.stringify(st));
if (!e4.includes('没有活动的 WPS 文档') || st.aAdds !== 0 || st.bAdds !== 0) throw new Error('no active doc error failed');

// 5) 切回 B：点确定应原地替换（只写 B，A 仍为 0；B 旧图删除、新图 1 张；Range 来自 B）
await page.evaluate(() => { window.__fake.active = window.__fake.docB; });
await page.waitForTimeout(500);
await page.click('#btnOk');
await page.waitForFunction('window.__fake.docB.addCalls.length >= 1', null, { timeout: 8000 }).catch(() => {});
await page.waitForTimeout(500);
st = await fakeState();
console.log('5) back to B replace: state=', JSON.stringify(st), 'err=', JSON.stringify(await errText()));
if (st.aAdds !== 0 || st.bAdds < 1 || !st.bRangeOk || !st.bDeleted || st.bShapes !== 1) {
  throw new Error('replace in B failed: ' + JSON.stringify(st));
}
await page.screenshot({ path: `${OUT}/md3_replaced_B.png` });

console.log('pageerrors:', JSON.stringify(errors));
if (errors.length) throw new Error('page errors: ' + errors.join(' | '));
console.log('MULTI-DOC EDITOR INTEGRATION TEST PASSED');
await browser.close();
