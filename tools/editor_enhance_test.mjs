// 源码编辑器增强（1.6.3）：语法高亮 / 括号配对 / 命令补全 / 错误定位 —— Playwright 冒烟
// 运行前需在 wps/addon 起静态服务：python -m http.server 8812 --bind 127.0.0.1
import { chromium } from 'file:///E:/_liuyang/_workspace/formula-editor/node_modules/playwright-core/index.mjs';
import fs from 'fs';

const EXE = 'C:/Users/yliu_/AppData/Local/ms-playwright/chromium-1234/chrome-win64/chrome.exe';
const OUT = 'E:/_liuyang/_workspace/MathCraft/shots';
fs.mkdirSync(OUT, { recursive: true });
const fail = (m) => { console.error('FAIL: ' + m); process.exit(1); };

const browser = await chromium.launch({ executablePath: EXE, headless: true });
const page = await browser.newPage({ viewport: { width: 400, height: 760 }, deviceScaleFactor: 2 });
const errors = [];
page.on('pageerror', (e) => errors.push('pageerror: ' + e.message));
await page.goto('http://127.0.0.1:8812/taskpane.html?mock=1', { waitUntil: 'load' });
await page.waitForFunction('window.__formulaReady === true', null, { timeout: 8000 });

async function setSrc(v) {
  await page.evaluate((val) => {
    const el = document.getElementById('src');
    el.focus();
    el.value = val;
    el.setSelectionRange(val.length, val.length);
    el.dispatchEvent(new Event('input', { bubbles: true }));
  }, v);
  await page.waitForTimeout(120);
}

// 1) 语法高亮：命令 / 花括号 / 上下标 / 数字
await setSrc('\\frac{a_1}{b^2} % note');
const hl1 = await page.evaluate(() => document.getElementById('hl').innerHTML);
if (!hl1.includes('hl-cmd') || !hl1.includes('hl-brace') || !hl1.includes('hl-script') || !hl1.includes('hl-num') || !hl1.includes('hl-comment')) {
  fail('高亮类别不全: ' + hl1.slice(0, 200));
}
console.log('1) 高亮：命令/花括号/上下标/数字/注释 均有对应 span');

// 2) 括号配对：光标在 { 后 → 两个 hl-brace-match
await page.evaluate(() => {
  const el = document.getElementById('src');
  el.value = '\\frac{a}{b}';
  el.focus();
  el.setSelectionRange(6, 6); // 在 { 与 a 之间（c-1 是 {）
  el.dispatchEvent(new Event('keyup', { bubbles: true }));
});
await page.waitForTimeout(120);
const m1 = await page.evaluate(() => document.querySelectorAll('#hl .hl-brace-match').length);
if (m1 !== 2) fail('括号配对高亮数量应为 2，实际 ' + m1);
console.log('2) 括号配对：光标旁 {} 高亮两个配对位置');

// 3) 命令补全：输入 \fra → 列表含 \frac，回车接受为 "\frac "
await setSrc('\\fra');
const ac = await page.evaluate(() => {
  const l = document.getElementById('acList');
  return { hidden: l.hidden, text: l.textContent, n: l.querySelectorAll('.ac-item').length };
});
if (ac.hidden || !ac.text.includes('\\frac') || ac.n < 1) fail('补全列表不对: ' + JSON.stringify(ac));
await page.screenshot({ path: `${OUT}/ed_ac_cmd.png` });
await page.keyboard.press('Enter');
await page.waitForTimeout(120);
const v3 = await page.inputValue('#src');
if (v3 !== '\\frac ') fail('补全接受结果不对: ' + JSON.stringify(v3));
const hid3 = await page.evaluate(() => document.getElementById('acList').hidden);
if (!hid3) fail('接受后列表应关闭');
console.log('3) 命令补全：\\fra → \\frac，回车接受为 "\\frac " 并关闭列表');

// 4) 环境补全：\begin{pm → pmatrix → 接受为 \begin{pmatrix}
await setSrc('\\begin{pm');
const acEnv = await page.evaluate(() => document.getElementById('acList').textContent);
if (!acEnv.includes('pmatrix')) fail('环境补全不对: ' + acEnv);
await page.keyboard.press('Enter');
await page.waitForTimeout(120);
const v4 = await page.inputValue('#src');
if (v4 !== '\\begin{pmatrix}') fail('环境补全接受结果不对: ' + JSON.stringify(v4));
console.log('4) 环境补全：\\begin{pm → pmatrix → "\\begin{pmatrix}"');

// 5) 错误定位：多了一个右花括号 → 提示带行列；光标跳到出错字符并标红
await setSrc('{a} }');
await page.keyboard.press('Control+Enter'); // 校验失败时按钮禁用，用快捷键触发 commit
await page.waitForTimeout(250);
const e5 = await page.evaluate(() => ({
  err: document.getElementById('editorError').textContent,
  sel: document.getElementById('src').selectionStart,
  errSpan: document.querySelectorAll('#hl .hl-err').length,
}));
if (!e5.err.includes('多了一个右花括号') || !e5.err.includes('第 1 行第 5 列') || e5.sel !== 4 || e5.errSpan < 1) {
  fail('错误定位不对: ' + JSON.stringify(e5));
}
await page.screenshot({ path: `${OUT}/ed_error_pos.png` });
console.log('5) 错误定位：提示「第 1 行第 5 列」，光标选中出错字符并标红');

// 6) 未知命令定位：\fraq{1}{2} → 第 1 行第 1 列
await setSrc('\\fraq{1}{2}');
await page.keyboard.press('Control+Enter');
await page.waitForTimeout(250);
const e6 = await page.evaluate(() => ({
  err: document.getElementById('editorError').textContent,
  sel: document.getElementById('src').selectionStart,
}));
if (!e6.err.includes('不支持的命令') || !e6.err.includes('第 1 行第 1 列') || e6.sel !== 0) fail('未知命令定位不对: ' + JSON.stringify(e6));
console.log('6) 未知命令：提示「第 1 行第 1 列」并定位光标');

// 7) Escape 关闭补全但不失焦
await setSrc('\\sq');
await page.keyboard.press('Escape');
await page.waitForTimeout(120);
const e7 = await page.evaluate(() => ({
  hidden: document.getElementById('acList').hidden,
  focused: document.activeElement && document.activeElement.id,
}));
if (!e7.hidden || e7.focused !== 'src') fail('Escape 关闭补全处理不对: ' + JSON.stringify(e7));
console.log('7) Escape 关闭补全列表、输入框保持焦点');

// 8) 行间 + \tag：外置编号 numberTag（latex 元数据仍保留完整 \tag）；行内保持图内编号
const resetMock = () => page.evaluate(() => { const s = window.__formulaEditor; if (s.mock) s.mock.items.length = 0; s.editingId = null; });
const lastItem = () => page.evaluate(() => { const a = window.__formulaEditor.mock.items; return a.length ? { latex: a[a.length - 1].latex, display: a[a.length - 1].display, numberTag: a[a.length - 1].numberTag } : null; });

// 8a) 行内 + \tag：不拆分（仍画在图内）
await resetMock();
await page.click('#btnInline');
await page.waitForTimeout(120);
await setSrc('x=a+b \\tag{1}');
await page.click('#btnOk');
await page.waitForTimeout(450);
const itA = await lastItem();
if (!itA || itA.display !== false || itA.numberTag || itA.latex !== 'x=a+b \\tag{1}') fail('行内 + tag 不应外置编号: ' + JSON.stringify(itA));
console.log('8a) 行内 + \\tag：numberTag=null，保持图内编号');

// 8b) 行间 + \tag{1}：numberTag.text = "(1)"
await resetMock();
await page.click('#btnDisplay');
await page.waitForTimeout(160);
await setSrc('x=a+b \\tag{1}');
await page.click('#btnOk');
await page.waitForTimeout(500);
const itB = await lastItem();
if (!itB || itB.display !== true || !itB.numberTag || itB.numberTag.text !== '(1)' || itB.numberTag.raw !== '1' || itB.numberTag.star || itB.latex !== 'x=a+b \\tag{1}') {
  fail('行间外置编号 numberTag 不对: ' + JSON.stringify(itB));
}
console.log('8b) 行间 + \\tag{1}：numberTag=(1)，latex 保留 \\tag{1}');

// 8c) \tag*{A}：无圆括号
await resetMock();
await setSrc('y=c+d \\tag*{A}');
await page.click('#btnOk');
await page.waitForTimeout(450);
const itC = await lastItem();
if (!itC || !itC.numberTag || itC.numberTag.text !== 'A' || !itC.numberTag.star) fail('\\tag* 处理不对: ' + JSON.stringify(itC));
console.log('8c) 行间 + \\tag*{A}：numberTag.text=A（不加括号）');

// 8d) 花括号内的 \tag 不算顶层编号
await resetMock();
await setSrc('\\frac{\\tag{1}}{2}');
await page.click('#btnOk');
await page.waitForTimeout(450);
const itD = await lastItem();
if (!itD || itD.numberTag) fail('内部 \\tag 不应外置: ' + JSON.stringify(itD));
console.log('8d) 花括号内 \\tag 不外置（numberTag=null）');

// 9) 编号括号样式：英文 ( ) / 中文（ ），预览右侧文本随样式变化，导出 numberTag 同步
await resetMock();
await page.click('#btnBrEn');
await page.waitForTimeout(150);
await setSrc('x=a+b \\tag{1}');
await page.waitForTimeout(400);
let pv9 = await page.evaluate(() => {
  const pn = document.getElementById('previewNum');
  return { hidden: pn.hidden, text: pn.textContent, en: document.getElementById('btnBrEn').classList.contains('active'), zh: document.getElementById('btnBrZh').classList.contains('active'), imgHidden: document.getElementById('previewImg').hidden };
});
if (pv9.hidden || pv9.text !== '(1)' || !pv9.en || pv9.zh || pv9.imgHidden) fail('英文括号预览不对: ' + JSON.stringify(pv9));
await page.click('#btnOk');
await page.waitForTimeout(450);
let it9 = await lastItem();
if (!it9 || !it9.numberTag || it9.numberTag.text !== '(1)' || it9.numberTag.raw !== '1') fail('英文括号导出不对: ' + JSON.stringify(it9));
console.log('9a) 英文括号：预览右侧显示 (1)，导出 numberTag.text=(1)');

await resetMock();
await page.click('#btnBrZh');
await page.waitForTimeout(400);
pv9 = await page.evaluate(() => {
  const pn = document.getElementById('previewNum');
  return { hidden: pn.hidden, text: pn.textContent, en: document.getElementById('btnBrEn').classList.contains('active'), zh: document.getElementById('btnBrZh').classList.contains('active'), stored: localStorage.getItem('mathcraft.numberBracket') };
});
if (pv9.hidden || pv9.text !== '（1）' || pv9.en || !pv9.zh || pv9.stored !== 'zh') fail('中文括号预览不对: ' + JSON.stringify(pv9));
await page.click('#btnOk');
await page.waitForTimeout(450);
it9 = await lastItem();
if (!it9 || !it9.numberTag || it9.numberTag.text !== '（1）' || it9.numberTag.raw !== '1' || it9.latex !== 'x=a+b \\tag{1}') fail('中文括号导出不对: ' + JSON.stringify(it9));
await page.screenshot({ path: `${OUT}/ed_zh_bracket.png` });
console.log('9b) 中文括号：预览右侧显示 （1），导出 numberTag.text=（1），latex 仍保留原始 \\tag{1}');

// 9d) 中文括号 + 段落无法外置编号：退回图内编号，必须明确提示此处只能英文括号（不静默）
await resetMock();
await page.evaluate(() => {
  const st = window.__formulaEditor;
  if (!st.__origInsert) st.__origInsert = st.bridge.insertFormula.bind(st.bridge);
  let n = 0;
  st.bridge.insertFormula = async (f) => {
    n += 1;
    if (n === 1) return { ok: false, fallbackInline: true, message: "模拟段落非空" };
    return st.__origInsert(f);
  };
});
await setSrc('y=c+d \\tag{2}');
await page.waitForTimeout(300);
await page.click('#btnOk');
await page.waitForTimeout(500);
const fb9 = await page.evaluate(() => ({
  err: document.getElementById('editorError').textContent,
  item: (() => { const a = window.__formulaEditor.mock.items; return a.length ? { latex: a[a.length - 1].latex, display: a[a.length - 1].display, numberTag: a[a.length - 1].numberTag } : null; })(),
}));
if (!fb9.err.includes('只能显示英文括号') || !fb9.item || fb9.item.numberTag || fb9.item.latex !== 'y=c+d \\tag{2}') {
  fail('中文括号回退提示不对: ' + JSON.stringify(fb9));
}
await page.evaluate(() => { const st = window.__formulaEditor; if (st.__origInsert) { st.bridge.insertFormula = st.__origInsert; delete st.__origInsert; } });
await page.click('#btnDisplay');
await page.waitForTimeout(150);
console.log('9d) 中文括号 + 无法外置：退回图内编号并常驻提示「此处只能显示英文括号 (1)」');

// 9c) 行内模式不显示右侧编号
await page.click('#btnInline');
await page.waitForTimeout(350);
pv9 = await page.evaluate(() => ({ hidden: document.getElementById('previewNum').hidden, text: document.getElementById('previewNum').textContent }));
if (!pv9.hidden || pv9.text !== '') fail('行内不应显示右侧编号: ' + JSON.stringify(pv9));
// 恢复默认英文括号，避免污染后续/下次打开
await page.click('#btnBrEn');
await page.waitForTimeout(200);
console.log('9c) 行内模式不显示外置编号；已恢复英文括号默认');

console.log('pageerrors:', JSON.stringify(errors));
if (errors.length) fail('页面报错: ' + errors.join('; '));
console.log('EDITOR ENHANCE TEST PASSED');
await browser.close();
