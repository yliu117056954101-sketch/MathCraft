// 源码编辑器增强（1.6.3）：语法高亮 / 括号配对 / 命令补全 / 错误定位 —— Playwright 冒烟
// 运行前需在 wps/addon 起静态服务：python -m http.server 8812 --bind 127.0.0.1
import { chromium } from 'file:///E:/_workspace/_workspace/formula-editor/node_modules/playwright-core/index.mjs';
import fs from 'fs';

const EXE = 'C:/Users/yliu_/AppData/Local/ms-playwright/chromium-1234/chrome-win64/chrome.exe';
const OUT = 'E:/_workspace/_workspace/MathCraft/shots';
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

const setFormats = async (num, ref, kind) => {
  await page.click('#btnSettings');
  await page.waitForTimeout(120);
  if (num === 'zh') await page.click('#setNumZh'); else await page.click('#setNumEn');
  if (ref === 'zh') await page.click('#setRefZh'); else await page.click('#setRefEn');
  if (kind === 'ref') await page.click('#setRefKindNum'); else await page.click('#setRefKindEq');
  await page.click('#btnSettingsSave');
  await page.waitForTimeout(280);
};
const setAuto = async (autoNumber, autoRefs) => {
  await page.click('#btnSettings');
  await page.waitForTimeout(120);
  const cn = await page.isChecked('#setAutoNumber');
  const cr = await page.isChecked('#setAutoRefs');
  if (cn !== autoNumber) await page.click('#setAutoNumber');
  if (cr !== autoRefs) await page.click('#setAutoRefs');
  await page.click('#btnSettingsSave');
  await page.waitForTimeout(280);
};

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
await setFormats('en', 'en');
await setSrc('x=a+b \\tag{1}');
await page.waitForTimeout(400);
let pv9 = await page.evaluate(() => {
  const pn = document.getElementById('previewNum');
  return { hidden: pn.hidden, text: pn.textContent, imgHidden: document.getElementById('previewImg').hidden };
});
if (pv9.hidden || pv9.text !== '(1)' || pv9.imgHidden) fail('英文括号预览不对: ' + JSON.stringify(pv9));
await page.click('#btnOk');
await page.waitForTimeout(450);
let it9 = await lastItem();
if (!it9 || !it9.numberTag || it9.numberTag.text !== '(1)' || it9.numberTag.raw !== '1') fail('英文括号导出不对: ' + JSON.stringify(it9));
console.log('9a) 英文括号：预览右侧显示 (1)，导出 numberTag.text=(1)');

await resetMock();
await setFormats('zh', 'zh');
pv9 = await page.evaluate(() => {
  const pn = document.getElementById('previewNum');
  return { hidden: pn.hidden, text: pn.textContent, nStored: localStorage.getItem('mathcraft.numberBracket'), rStored: localStorage.getItem('mathcraft.refBracket') };
});
if (pv9.hidden || pv9.text !== '（1）' || pv9.nStored !== 'zh' || pv9.rStored !== 'zh') fail('中文括号预览不对: ' + JSON.stringify(pv9));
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
await setFormats('en', 'en');
console.log('9c) 行内模式不显示外置编号；已恢复英文括号默认');

// 10) 命名 \tag{名字} 自动编号与顺延（1.7.0 稳妥版）
const getMockItems = () => page.evaluate(() => window.__formulaEditor.mock.items.map((it) => ({
  id: it.id, latex: it.latex, display: it.display, numberText: it.numberText, numberTag: it.numberTag,
})));
const newFormula = async (src) => {
  await page.click('#btnNew');
  await page.waitForTimeout(120);
  await page.click('#btnDisplay');
  await page.waitForTimeout(120);
  await setSrc(src);
  await page.waitForTimeout(300);
};
await resetMock();
await setFormats('en', 'en');
await newFormula('E=mc^2 \\tag{energy}');
let pv10 = await page.evaluate(() => document.getElementById('previewNum').textContent);
if (pv10 !== '(自动)') fail('新命名编号预览应为 (自动): ' + JSON.stringify(pv10));
await page.click('#btnOk');
await page.waitForTimeout(600);
let it10 = await getMockItems();
if (it10.length !== 1 || it10[0].latex !== 'E=mc^2 \\tag{energy}' || it10[0].numberText !== '(1)' || !it10[0].numberTag || it10[0].numberTag.named !== true || it10[0].numberTag.raw !== 'energy' || it10[0].numberTag.text !== '(1)') {
  fail('第一个命名编号公式自动取号 (1) 不对: ' + JSON.stringify(it10));
}
console.log('10a) 命名 \\tag{energy}：源码不变，自动编号 (1)');

await newFormula('F=ma \\tag{force}');
await page.click('#btnOk');
await page.waitForTimeout(600);
it10 = await getMockItems();
if (it10.length !== 2 || it10[1].numberText !== '(2)' || it10[1].numberTag.named !== true) fail('第二个命名编号应为 (2): ' + JSON.stringify(it10));

await newFormula('G=mg \\tag{8}');
await page.click('#btnOk');
await page.waitForTimeout(600);
it10 = await getMockItems();
if (it10.length !== 3 || it10[2].numberText !== '(8)' || it10[2].numberTag.named !== false) fail('纯数字 \\tag{8} 应保持固定 (8): ' + JSON.stringify(it10));

await newFormula('W=Fs \\tag{work}');
await page.click('#btnOk');
await page.waitForTimeout(600);
it10 = await getMockItems();
const texts10 = it10.map((x) => x.numberText);
if (JSON.stringify(texts10) !== JSON.stringify(['(1)', '(2)', '(8)', '(4)'])) fail('加入数字占位后的顺序号不对: ' + JSON.stringify(texts10));
console.log('10b) 命名按顺序 (1)(2)、纯数字 (8) 固定但占位、第 4 个命名顺延为 (4)');

// 重排按钮：把第一个编号改坏 → 点「重排编号」出现确认 → 应用后恢复 (1)
await page.evaluate(() => { window.__formulaEditor.mock.items[0].numberText = '(9)'; });
await page.click('#btnUpdateAll');
await page.waitForTimeout(300);
const cf10 = await page.evaluate(() => ({ hidden: document.getElementById('renumConfirm').hidden, text: document.getElementById('renumText').textContent }));
if (cf10.hidden || !cf10.text.includes('(9)') || !cf10.text.includes('(1)') || !cf10.text.includes('将更新 1')) fail('重排确认条不对: ' + JSON.stringify(cf10));
await page.click('#btnRenumApply');
await page.waitForTimeout(500);
it10 = await getMockItems();
if (it10[0].numberText !== '(1)') fail('重排后第一个编号应恢复 (1): ' + JSON.stringify(it10));
console.log('10c) 重排编号：先扫描预览（(9) → (1)），确认后应用恢复');

// 编辑已有命名编号公式：预览显示其当前编号 (1)
await page.evaluate(() => {
  const it = window.__formulaEditor.mock.items[0];
  window.__loadFormula({ latex: it.latex, fontSize: 12, display: true, id: it.id, numberText: it.numberText });
});
await page.waitForTimeout(400);
pv10 = await page.evaluate(() => document.getElementById('previewNum').textContent);
if (pv10 !== '(1)') fail('编辑已有命名编号预览应显示 (1): ' + JSON.stringify(pv10));
console.log('10d) 编辑已有命名编号：预览显示当前位置的编号 (1)');

// 中文括号下的命名编号：新公式取 (5)，全部编号改为全角括号
await newFormula('K=mv^2 \\tag{kinetic}');
await setFormats('zh', 'zh');
pv10 = await page.evaluate(() => document.getElementById('previewNum').textContent);
if (pv10 !== '（自动）') fail('中文括号新命名预览应为 （自动）: ' + JSON.stringify(pv10));
await page.click('#btnOk');
await page.waitForTimeout(650);
it10 = await getMockItems();
const textsZh = it10.map((x) => x.numberText);
if (JSON.stringify(textsZh) !== JSON.stringify(['（1）', '（2）', '（8）', '（4）', '（5）']) || it10[4].numberTag.text !== '（5）' || it10[4].numberTag.raw !== 'kinetic' || it10[4].latex !== 'K=mv^2 \\tag{kinetic}') {
  fail('中文括号自动编号不对: ' + JSON.stringify(textsZh) + ' ' + JSON.stringify(it10[4]));
}
await page.screenshot({ path: `${OUT}/ed_auto_number.png` });
console.log('10e) 中文括号 + 命名 \\tag{kinetic}：全部编号变全角（1）…（5），源码仍保留名字');
await setFormats('en', 'en');

// 11) 正文引用（1.7.1）：选公式名字 → 在“正文光标处”插入带书签引用；刷新引用先预览确认
const getMockRefs = () => page.evaluate(() => window.__formulaEditor.mock.refs.map((r) => ({ id: r.id, type: r.type, name: r.name, text: r.text, bookmark: r.bookmark })));
const pickRefName = async (name) => {
  await page.selectOption('#selRefName', name);
  await page.waitForTimeout(80);
};
await pickRefName('energy');
await page.click('#btnInsertRef');
await page.waitForTimeout(350);
let refs11 = await getMockRefs();
if (refs11.length !== 1 || refs11[0].type !== 'eq' || refs11[0].name !== 'energy' || refs11[0].text !== '(1)' || refs11[0].bookmark !== 'mc_e_1_energy') {
  fail('插入 (1) 引用不对: ' + JSON.stringify(refs11));
}
await pickRefName('energy');
await page.click('#btnInsertRef');
await page.waitForTimeout(350);
// 引用类型在设置里改为「纯数字 1」后再插入
await setFormats('en', 'en', 'ref');
await pickRefName('force');
await page.click('#btnInsertRef');
await page.waitForTimeout(350);
refs11 = await getMockRefs();
if (refs11.length !== 3 || refs11[1].bookmark !== 'mc_e_2_energy' || refs11[1].text !== '(1)' || refs11[2].type !== 'ref' || refs11[2].text !== '2' || refs11[2].bookmark !== 'mc_r_1_force') {
  fail('插入编号引用/第二个同名引用不对: ' + JSON.stringify(refs11));
}
console.log('11a) 选名字点「插入」：energy→(1) 两次；设置改纯数字后 force→2；同名书签自动编号');

// 弄脏一处引用 → 刷新引用先出确认条 → 应用恢复
await page.evaluate(() => { window.__formulaEditor.mock.refs[0].text = '(9)'; });
await page.click('#btnUpdateAll');
await page.waitForTimeout(350);
const cf11 = await page.evaluate(() => ({ hidden: document.getElementById('renumConfirm').hidden, text: document.getElementById('renumText').textContent, err: document.getElementById('editorError').textContent }));
if (cf11.hidden || !cf11.text.includes('(9) → (1)') || !cf11.text.includes('将更新 1 / 3 处引用')) fail('刷新引用确认条不对: ' + JSON.stringify(cf11));
await page.click('#btnRenumApply');
await page.waitForTimeout(450);
refs11 = await getMockRefs();
if (refs11[0].text !== '(1)') fail('刷新引用后应恢复 (1): ' + JSON.stringify(refs11));
console.log('11b) 刷新引用：先预览 (9) → (1)，确认后只改书签范围引用文本');

// 编号英文、引用中文（分开配置）：引用应为全角（1）
await setFormats('en', 'zh', 'eq');
await pickRefName('energy');
await page.click('#btnInsertRef');
await page.waitForTimeout(350);
refs11 = await getMockRefs();
if (refs11.length !== 4 || refs11[3].text !== '（1）' || refs11[3].bookmark !== 'mc_e_3_energy') fail('中文括号引用不对: ' + JSON.stringify(refs11));
await setFormats('en', 'en', 'eq');
console.log('11c) 编号英文/引用中文：插入引用显示（1），书签 mc_e_3_energy');

// 引用目标不存在（公式改名/删除）：刷新给出未解析提示，不改引用文本
await page.evaluate(() => { window.__formulaEditor.mock.items[0].latex = 'E=mc^2 \\tag{other}'; });
await page.click('#btnUpdateAll');
await page.waitForTimeout(350);
const un11 = await page.evaluate(() => ({ hidden: document.getElementById('renumConfirm').hidden, err: document.getElementById('editorError').textContent, toast: document.getElementById('toast').textContent }));
if (!un11.hidden || !un11.err.includes('找不到对应公式名字') || !un11.err.includes('energy')) fail('未解析引用提示不对: ' + JSON.stringify(un11));
refs11 = await getMockRefs();
if (refs11[0].text !== '(1)') fail('未解析引用不应被改动: ' + JSON.stringify(refs11));
console.log('11d) 引用名字找不到：明确提示未解析（energy），不改动引用文本');

// 12) 设置界面（1.7.2）：编号格式/引用格式分开配置；取消不生效、保存生效、恢复默认、旧存储迁移
await resetMock();
await page.evaluate(() => { window.__formulaEditor.mock.refs.length = 0; });
await setFormats('en', 'en');
await page.click('#btnSettings');
await page.waitForTimeout(150);
let st12 = await page.evaluate(() => ({
  hidden: document.getElementById('settingsMask').hidden,
  numEn: document.getElementById('setNumEn').classList.contains('active'),
  numZh: document.getElementById('setNumZh').classList.contains('active'),
  refEn: document.getElementById('setRefEn').classList.contains('active'),
  refZh: document.getElementById('setRefZh').classList.contains('active'),
  kindEq: document.getElementById('setRefKindEq').classList.contains('active'),
  kindNum: document.getElementById('setRefKindNum').classList.contains('active'),
  hasOldBtn: !!document.getElementById('btnInsertRefEq') || !!document.getElementById('btnInsertRefNum'),
  hasInsert: !!document.getElementById('btnInsertRef'),
  pvNum: document.getElementById('setPvNum').textContent,
  pvRef: document.getElementById('setPvRef').textContent,
  settingsInTopbar: !!document.getElementById('btnSettings').closest('.topbar'),
  settingsInNumRow: !!(document.getElementById('numRow') && document.getElementById('numRow').contains(document.getElementById('btnSettings'))),
  autoNum: document.getElementById('setAutoNumber').checked,
  autoRefsOn: document.getElementById('setAutoRefs').checked,
  numLabel: document.querySelector('#numRow .num-lbl').textContent,
  updateInNumRow: document.getElementById('numRow').contains(document.getElementById('btnUpdateAll')),
  updateText: document.getElementById('btnUpdateAll').textContent,
  oldBtnsGone: !document.getElementById('btnRenumber') && !document.getElementById('btnRefreshRefs'),
  hasChkNum: !!document.getElementById('chkUpdNum'),
  hasChkRef: !!document.getElementById('chkUpdRef'),
  confirmHidden: document.getElementById('renumConfirm').hidden,
  refLabel: document.querySelector('#refRow .num-lbl').textContent,
}));
if (st12.hidden || !st12.numEn || st12.numZh || !st12.refEn || st12.refZh || !st12.kindEq || st12.kindNum || st12.hasOldBtn || !st12.hasInsert || st12.pvNum !== '(1)' || st12.pvRef !== '(1)' || !st12.settingsInTopbar || st12.settingsInNumRow || !st12.autoNum || !st12.autoRefsOn) {
  fail('设置界面初始状态不对: ' + JSON.stringify(st12));
}
if (st12.numLabel !== '更新' || !st12.updateInNumRow || st12.updateText !== '更新编号和引用' || !st12.oldBtnsGone || !st12.hasChkNum || !st12.hasChkRef || !st12.confirmHidden || st12.refLabel !== '引用') {
  fail('更新行/引用行布局不对（应为「更新 [更新编号和引用]」+「引用 [下拉] [插入]」，确认条带编号/引用勾选）: ' + JSON.stringify(st12));
}
await page.click('#setNumZh');
await page.click('#setRefEn');
await page.waitForTimeout(120);
const st12b = await page.evaluate(() => ({
  numZh: document.getElementById('setNumZh').classList.contains('active'),
  pvNum: document.getElementById('setPvNum').textContent,
  pvRef: document.getElementById('setPvRef').textContent,
}));
if (!st12b.numZh || st12b.pvNum !== '（1）' || st12b.pvRef !== '(1)') fail('设置界面预览不同步: ' + JSON.stringify(st12b));
await page.screenshot({ path: `${OUT}/ed_settings.png` });
await page.click('#btnSettingsCancel');
await page.waitForTimeout(180);
let st12c = await page.evaluate(() => ({
  maskHidden: document.getElementById('settingsMask').hidden,
  num: window.__formulaEditor.numBracket, ref: window.__formulaEditor.refBracket,
  ns: localStorage.getItem('mathcraft.numberBracket'), rs: localStorage.getItem('mathcraft.refBracket'),
}));
if (!st12c.maskHidden || st12c.num !== 'en' || st12c.ref !== 'en' || st12c.ns !== 'en' || st12c.rs !== 'en') {
  fail('取消设置不应生效: ' + JSON.stringify(st12c));
}
console.log('12a) 设置界面：默认英文 (1)/(1)；取消不保存');

// 保存分离配置：编号中文、引用英文
await page.click('#btnSettings');
await page.waitForTimeout(120);
await page.click('#setNumZh');
await page.click('#setRefEn');
await page.click('#btnSettingsSave');
await page.waitForTimeout(300);
const st12d = await page.evaluate(() => ({
  maskHidden: document.getElementById('settingsMask').hidden,
  num: window.__formulaEditor.numBracket, ref: window.__formulaEditor.refBracket,
  ns: localStorage.getItem('mathcraft.numberBracket'), rs: localStorage.getItem('mathcraft.refBracket'),
  kind: window.__formulaEditor.refKind, ks: localStorage.getItem('mathcraft.refKind'),
  hint: document.getElementById('numHint').textContent,
}));
if (!st12d.maskHidden || st12d.num !== 'zh' || st12d.ref !== 'en' || st12d.ns !== 'zh' || st12d.rs !== 'en' || st12d.kind !== 'eq' || st12d.ks !== 'eq' || !st12d.hint.includes('编号 （1）') || !st12d.hint.includes('引用 (1)')) {
  fail('保存分离配置不对: ' + JSON.stringify(st12d));
}
await newFormula('x=a+b \\tag{fmtProbe}');
await page.click('#btnOk');
await page.waitForTimeout(600);
let it12 = await getMockItems();
if (it12.length !== 1 || it12[0].numberText !== '（1）') fail('编号中文格式不生效: ' + JSON.stringify(it12));
await pickRefName('fmtProbe');
await page.click('#btnInsertRef');
await page.waitForTimeout(350);
let refs12 = await getMockRefs();
if (refs12.length !== 1 || refs12[0].text !== '(1)' || refs12[0].bookmark !== 'mc_e_1_fmtProbe') {
  fail('引用英文格式不生效（应与编号分开）: ' + JSON.stringify(refs12));
}
await page.screenshot({ path: `${OUT}/ed_settings_ref_sep.png` });
console.log('12b) 编号中文（1）+ 引用英文 (1) 独立生效（文档编号 （1）、引用 (1)）');

// 恢复默认
await page.click('#btnSettings');
await page.waitForTimeout(120);
await page.click('#btnSettingsReset');
await page.waitForTimeout(120);
const st12e = await page.evaluate(() => ({
  pvNum: document.getElementById('setPvNum').textContent,
  pvRef: document.getElementById('setPvRef').textContent,
  numEn: document.getElementById('setNumEn').classList.contains('active'),
  refEn: document.getElementById('setRefEn').classList.contains('active'),
  kindEq: document.getElementById('setRefKindEq').classList.contains('active'),
  autoNum: document.getElementById('setAutoNumber').checked,
  autoRefsOn: document.getElementById('setAutoRefs').checked,
}));
if (st12e.pvNum !== '(1)' || st12e.pvRef !== '(1)' || !st12e.numEn || !st12e.refEn || !st12e.kindEq || !st12e.autoNum || !st12e.autoRefsOn) fail('恢复默认预览不对: ' + JSON.stringify(st12e));
await page.click('#btnSettingsSave');
await page.waitForTimeout(300);
const st12f = await page.evaluate(() => ({ num: window.__formulaEditor.numBracket, ref: window.__formulaEditor.refBracket, ns: localStorage.getItem('mathcraft.numberBracket'), rs: localStorage.getItem('mathcraft.refBracket') }));
if (st12f.num !== 'en' || st12f.ref !== 'en' || st12f.ns !== 'en' || st12f.rs !== 'en') fail('恢复默认保存不对: ' + JSON.stringify(st12f));
console.log('12c) 恢复默认：编号/引用均回英文并保存');

// 引用类型=纯数字：设置预览变 1，插入引用显示 1（忽略引用括号设置）
await page.click('#btnSettings');
await page.waitForTimeout(120);
await page.click('#setRefZh');
await page.click('#setRefKindNum');
await page.waitForTimeout(120);
const st12k = await page.evaluate(() => ({
  pvNum: document.getElementById('setPvNum').textContent,
  pvRef: document.getElementById('setPvRef').textContent,
  kindNum: document.getElementById('setRefKindNum').classList.contains('active'),
  refZh: document.getElementById('setRefZh').classList.contains('active'),
}));
if (st12k.pvNum !== '(1)' || st12k.pvRef !== '1' || !st12k.kindNum || !st12k.refZh) fail('纯数字引用类型预览不对: ' + JSON.stringify(st12k));
await page.click('#btnSettingsSave');
await page.waitForTimeout(300);
const st12k2 = await page.evaluate(() => ({ kind: window.__formulaEditor.refKind, ks: localStorage.getItem('mathcraft.refKind'), ref: window.__formulaEditor.refBracket }));
if (st12k2.kind !== 'ref' || st12k2.ks !== 'ref' || st12k2.ref !== 'zh') fail('纯数字引用类型保存不对: ' + JSON.stringify(st12k2));
await pickRefName('fmtProbe');
await page.click('#btnInsertRef');
await page.waitForTimeout(350);
const refs12k = await getMockRefs();
if (refs12k.length !== 2 || refs12k[1].type !== 'ref' || refs12k[1].text !== '1' || refs12k[1].bookmark !== 'mc_r_1_fmtProbe') {
  fail('纯数字引用插入不对（应显示 1 且带 mc_r_ 书签）: ' + JSON.stringify(refs12k));
}
console.log('12e) 引用类型=纯数字：设置预览为 1，插入引用显示 1（忽略引用中文括号），书签 mc_r_1_');
await setFormats('en', 'en', 'eq');

// 旧存储迁移：只有 old numberBracket=zh、没有 refBracket → 重载后两者都 zh
await page.evaluate(() => {
  localStorage.setItem('mathcraft.numberBracket', 'zh');
  localStorage.removeItem('mathcraft.refBracket');
});
await page.reload({ waitUntil: 'load' });
await page.waitForFunction('window.__formulaReady === true', null, { timeout: 10000 });
await page.waitForTimeout(250);
const st12g = await page.evaluate(() => ({ num: window.__formulaEditor.numBracket, ref: window.__formulaEditor.refBracket, kind: window.__formulaEditor.refKind }));
if (st12g.num !== 'zh' || st12g.ref !== 'zh' || st12g.kind !== 'eq') fail('旧存储迁移应让引用跟随编号、类型默认带括号: ' + JSON.stringify(st12g));
await page.evaluate(() => {
  localStorage.setItem('mathcraft.numberBracket', 'en');
  localStorage.setItem('mathcraft.refBracket', 'en');
});
console.log('12d) 旧存储迁移：仅有 numberBracket=zh 时引用跟随为 zh；已恢复默认');

// 13) 自动更新开关（1.7.4）：设置里可关自动更新编号/引用；关闭只影响自动动作，手动按钮仍可用
await setFormats('en', 'en', 'eq');
await resetMock();
await page.evaluate(() => { window.__formulaEditor.mock.items.length = 0; window.__formulaEditor.mock.refs.length = 0; });
await setAuto(true, true);
await newFormula('E=mc^2 \\tag{energy}');
await page.click('#btnOk');
await page.waitForTimeout(650);
await newFormula('F=ma \\tag{force}');
await page.click('#btnOk');
await page.waitForTimeout(650);
await pickRefName('energy');
await page.click('#btnInsertRef');
await page.waitForTimeout(350);
let items13 = await getMockItems();
let refs13 = await getMockRefs();
if (JSON.stringify(items13.map((x) => x.numberText)) !== JSON.stringify(['(1)', '(2)']) || refs13.length !== 1 || refs13[0].text !== '(1)') {
  fail('13 准备状态不对: ' + JSON.stringify(items13) + ' ' + JSON.stringify(refs13));
}
// 13a 自动更新编号关闭：改坏 force 的编号为 (99)，插入新命名 work → 只给 work 取号 (3)，force 保持 (99) 并提示
await setAuto(false, true);
await page.evaluate(() => { window.__formulaEditor.mock.items[1].numberText = '(99)'; });
await newFormula('W=Fs \\tag{work}');
await page.click('#btnOk');
await page.waitForTimeout(650);
items13 = await getMockItems();
const txt13a = items13.map((x) => x.numberText);
const err13a = await page.evaluate(() => document.getElementById('editorError').textContent);
if (JSON.stringify(txt13a) !== JSON.stringify(['(1)', '(99)', '(3)'])) fail('自动更新编号关闭时不应改旧编号: ' + JSON.stringify(txt13a));
if (!err13a.includes('自动更新编号已关闭') || !err13a.includes('另有 1 个编号未调整')) fail('自动更新编号关闭提示不对: ' + JSON.stringify(err13a));
console.log('13a) 自动更新编号关闭：新公式 work 取号 (3)，旧 force 的 (99) 保持不动并提示另有 1 个未调整');

// 13b 自动更新引用关闭：交换前两个公式（编号将强制重排），点重排编号应用 → 引用不自动刷新；手动刷新引用才更新
await setAuto(false, false);
await page.evaluate(() => {
  const a = window.__formulaEditor.mock.items;
  const t = a[0]; a[0] = a[1]; a[1] = t;
});
await page.click('#btnUpdateAll');
await page.waitForTimeout(350);
const cf13 = await page.evaluate(() => ({
  hidden: document.getElementById('renumConfirm').hidden, text: document.getElementById('renumText').textContent,
  num: document.getElementById('chkUpdNum').checked, ref: document.getElementById('chkUpdRef').checked,
  numDis: document.getElementById('chkUpdNum').disabled, refDis: document.getElementById('chkUpdRef').disabled,
}));
if (cf13.hidden || !cf13.text.includes('将更新 2 / 3 个编号') || !cf13.text.includes('(99) → (1)') || !cf13.text.includes('(1) → (2)') || !cf13.text.includes('将更新 1 / 1 处引用') || !cf13.num || cf13.ref || cf13.numDis || cf13.refDis) {
  fail('13b 合并确认条不对（自动引用关闭时引用默认不勾）: ' + JSON.stringify(cf13));
}
await page.click('#btnRenumApply');
await page.waitForTimeout(550);
items13 = await getMockItems();
refs13 = await getMockRefs();
const err13b = await page.evaluate(() => document.getElementById('editorError').textContent);
if (JSON.stringify(items13.map((x) => x.numberText)) !== JSON.stringify(['(1)', '(2)', '(3)'])) fail('13b 重排编号结果不对: ' + JSON.stringify(items13));
if (refs13[0].text !== '(1)') fail('自动更新引用关闭时不应自动刷新引用（应保持旧的 (1)）: ' + JSON.stringify(refs13));
if (!err13b.includes('自动更新引用已关闭')) fail('13b 关闭自动引用提示不对: ' + JSON.stringify(err13b));
// 手动刷新引用仍可用：先预览 (1) → (2)，应用后更新
await page.click('#btnUpdateAll');
await page.waitForTimeout(350);
const cf13b = await page.evaluate(() => ({ hidden: document.getElementById('renumConfirm').hidden, text: document.getElementById('renumText').textContent }));
if (cf13b.hidden || !cf13b.text.includes('(1) → (2)') || !cf13b.text.includes('将更新 1 / 1 处引用')) fail('13b 手动刷新引用确认条不对: ' + JSON.stringify(cf13b));
await page.click('#btnRenumApply');
await page.waitForTimeout(500);
refs13 = await getMockRefs();
if (refs13[0].text !== '(2)') fail('手动刷新引用后应更新为 (2): ' + JSON.stringify(refs13));
console.log('13b) 自动更新引用关闭：重排编号后引用保持 (1) 并提示已关闭；手动「刷新引用」确认 (1) → (2) 后更新');

// 13c 恢复默认：两个自动开关回开并持久化
await page.click('#btnSettings');
await page.waitForTimeout(120);
await page.click('#btnSettingsReset');
await page.click('#btnSettingsSave');
await page.waitForTimeout(300);
const st13 = await page.evaluate(() => ({
  an: window.__formulaEditor.autoNumber, ar: window.__formulaEditor.autoRefs,
  ns: localStorage.getItem('mathcraft.autoNumber'), rs: localStorage.getItem('mathcraft.autoRefs'),
}));
if (!st13.an || !st13.ar || st13.ns !== '1' || st13.rs !== '1') fail('13c 恢复默认自动开关不对: ' + JSON.stringify(st13));
console.log('13c) 恢复默认：自动更新编号/引用回开并写入 mathcraft.autoNumber/autoRefs=1');

// 14) 合并更新入口（1.7.6）：一个「更新编号和引用」按钮；确认条可分别勾选编号/引用
const getUpdConfirm = () => page.evaluate(() => ({
  hidden: document.getElementById('renumConfirm').hidden,
  text: document.getElementById('renumText').textContent,
  num: document.getElementById('chkUpdNum').checked, ref: document.getElementById('chkUpdRef').checked,
  numDis: document.getElementById('chkUpdNum').disabled, refDis: document.getElementById('chkUpdRef').disabled,
  toast: document.getElementById('toast').textContent,
}));
await resetMock();
await page.evaluate(() => { window.__formulaEditor.mock.items.length = 0; window.__formulaEditor.mock.refs.length = 0; });
await setAuto(true, true);
await newFormula('E=mc^2 \\tag{energy}');
await page.click('#btnOk');
await page.waitForTimeout(650);
await newFormula('F=ma \\tag{force}');
await page.click('#btnOk');
await page.waitForTimeout(650);
await pickRefName('energy');
await page.click('#btnInsertRef');
await page.waitForTimeout(350);
// 弄脏编号与引用
await page.evaluate(() => {
  window.__formulaEditor.mock.items[0].numberText = '(9)';
  window.__formulaEditor.mock.refs[0].text = '(9)';
});
// 14a 默认都勾：编号 + 引用一起更新
await page.click('#btnUpdateAll');
await page.waitForTimeout(350);
let u14 = await getUpdConfirm();
if (u14.hidden || !u14.num || !u14.ref || u14.numDis || u14.refDis || !u14.text.includes('将更新 1 / 2 个编号') || !u14.text.includes('将更新 1 / 1 处引用') || !u14.text.includes('(9) → (1)')) {
  fail('14a 合并确认条不对（默认编号+引用都勾）: ' + JSON.stringify(u14));
}
await page.setViewportSize({ width: 330, height: 760 });
await page.waitForTimeout(150);
const ov14 = await page.evaluate(() => {
  const el = document.getElementById('renumConfirm');
  return { sw: el.scrollWidth, cw: el.clientWidth, dw: document.documentElement.scrollWidth, ww: window.innerWidth };
});
if (ov14.sw > ov14.cw + 1 || ov14.dw > ov14.ww + 1) fail('14a 窄屏确认条横向溢出: ' + JSON.stringify(ov14));
await page.setViewportSize({ width: 400, height: 760 });
await page.waitForTimeout(150);
await page.screenshot({ path: `${OUT}/ed_update_all.png` });
await page.click('#btnRenumApply');
await page.waitForTimeout(500);
let it14 = await getMockItems();
let rf14 = await getMockRefs();
if (JSON.stringify(it14.map((x) => x.numberText)) !== JSON.stringify(['(1)', '(2)']) || rf14[0].text !== '(1)') {
  fail('14a 一键更新后编号与引用应都正确: ' + JSON.stringify(it14.map((x) => x.numberText)) + ' ' + JSON.stringify(rf14));
}
console.log('14a) 一键「更新编号和引用」：确认条默认编号+引用都勾，应用后 (9) 编号与引用都恢复 (1)');

// 14b 只勾编号：引用保持旧值并提示可再点更新
await page.evaluate(() => {
  window.__formulaEditor.mock.items[1].numberText = '(8)';
  window.__formulaEditor.mock.refs[0].text = '(9)';
});
await page.click('#btnUpdateAll');
await page.waitForTimeout(350);
await page.uncheck('#chkUpdRef');
await page.click('#btnRenumApply');
await page.waitForTimeout(500);
it14 = await getMockItems();
rf14 = await getMockRefs();
const err14b = await page.evaluate(() => document.getElementById('editorError').textContent);
if (JSON.stringify(it14.map((x) => x.numberText)) !== JSON.stringify(['(1)', '(2)']) || rf14[0].text !== '(9)' || !err14b.includes('引用未勾选')) {
  fail('14b 只勾编号时应只改编号、引用保持并提示: ' + JSON.stringify(it14.map((x) => x.numberText)) + ' ' + JSON.stringify(rf14[0].text) + ' ' + JSON.stringify(err14b));
}
console.log('14b) 只勾编号：编号 (8)→(2) 更新，引用保持 (9) 并提示「引用未勾选…可再点更新」');

// 14c 只勾引用（编号已最新，编号勾选自动禁用、引用默认勾）：按新编号刷新引用
await page.click('#btnUpdateAll');
await page.waitForTimeout(350);
u14 = await getUpdConfirm();
if (u14.hidden || !u14.numDis || u14.num || u14.refDis || !u14.ref || !u14.text.includes('编号已是最新（2 个）') || !u14.text.includes('将更新 1 / 1 处引用')) {
  fail('14c 只差引用时确认条不对: ' + JSON.stringify(u14));
}
await page.click('#btnRenumApply');
await page.waitForTimeout(500);
rf14 = await getMockRefs();
if (rf14[0].text !== '(1)') fail('14c 引用应更新为 (1): ' + JSON.stringify(rf14));
console.log('14c) 编号已最新：确认条只剩引用可勾（编号禁用），应用后引用 (9)→(1)');

// 14d 未勾选任何项：不写入、确认条保留、提示勾选
await page.evaluate(() => { window.__formulaEditor.mock.refs[0].text = '(9)'; });
await page.click('#btnUpdateAll');
await page.waitForTimeout(350);
await page.uncheck('#chkUpdRef');
await page.click('#btnRenumApply');
await page.waitForTimeout(300);
u14 = await getUpdConfirm();
rf14 = await getMockRefs();
if (u14.hidden || !u14.toast.includes('未勾选任何更新项') || rf14[0].text !== '(9)') {
  fail('14d 未勾选任何更新项时应不写入并提示: ' + JSON.stringify(u14) + ' ' + JSON.stringify(rf14));
}
await page.click('#btnRenumCancel');
await page.waitForTimeout(200);
const hid14d = await page.evaluate(() => document.getElementById('renumConfirm').hidden);
if (!hid14d) fail('14d 取消后确认条应隐藏');
console.log('14d) 未勾选任何项：提示后确认条保留不改动；点取消隐藏');

// 14e 取消勾选编号、只勾引用（编号有变化也不改编号）
await page.evaluate(() => {
  window.__formulaEditor.mock.items[0].numberText = '(7)';
  window.__formulaEditor.mock.refs[0].text = '(9)';
});
await page.click('#btnUpdateAll');
await page.waitForTimeout(350);
u14 = await getUpdConfirm();
if (u14.hidden || !u14.num || !u14.ref) fail('14e 默认应编号+引用都勾: ' + JSON.stringify(u14));
await page.uncheck('#chkUpdNum');
await page.click('#btnRenumApply');
await page.waitForTimeout(500);
it14 = await getMockItems();
rf14 = await getMockRefs();
if (JSON.stringify(it14.map((x) => x.numberText)) !== JSON.stringify(['(7)', '(2)']) || rf14[0].text !== '(1)') {
  fail('14e 取消勾选编号时应只更新引用、编号保持 (7): ' + JSON.stringify(it14.map((x) => x.numberText)) + ' ' + JSON.stringify(rf14));
}
console.log('14e) 取消勾选编号只勾引用：引用刷新为 (1)，编号保持未改 (7)');

// 14f 全部最新：不显示确认条，toast 提示已是最新
await page.click('#btnUpdateAll');
await page.waitForTimeout(350);
await page.click('#btnRenumApply');
await page.waitForTimeout(450);
await page.click('#btnUpdateAll');
await page.waitForTimeout(350);
u14 = await getUpdConfirm();
if (!u14.hidden || !u14.toast.includes('已是最新')) fail('14f 无变化应提示已是最新且不出确认条: ' + JSON.stringify(u14));
console.log('14f) 编号与引用都已最新：不弹确认条，toast 提示「编号与引用都已是最新」');

console.log('pageerrors:', JSON.stringify(errors));
if (errors.length) fail('页面报错: ' + errors.join('; '));
console.log('EDITOR ENHANCE TEST PASSED');
await browser.close();
