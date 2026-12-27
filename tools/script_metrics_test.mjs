// 普通侧上下标垂直定位回归测试（纯 Node，调用 mathcraft-cli render；不需要浏览器/WPS）
// 背景：1.4.5 及之前 layout.rs 普通上下标分支把 script 夹在 base 包围盒外（+0.08em），
//       导致下标整枚沉到基线以下（C_1 below=0.61em、height=1.36em、position=-14）、
//       上标整枚悬在 base 顶以上，行内公式把正文行高顶高。
// 修正后按 OpenType MATH 常量允许 script 与 base 垂直重叠（1.5.1 起）。
// 覆盖：
//   1) C_1 / x_1 下标 below ≈ SubscriptShiftDown(0.247em) ∈ [0.2, 0.35]em，height ≤ 1.1em，position ≈ -round(2*below)
//   2) C^1 不再整枚悬空：height ≤ 1.06em（旧 1.36em），且与 C_1 高度不再相同
//   3) A_{ij} / p_i 带 descender：below 增大但不失控（SubscriptBaselineDropMin），p_i below > C_1 below
//   4) C_1^2 上下标同时存在：below 与 C_1 一致，height ≤ 1.35em（旧 1.9em）
//   5) \sum_{i=1}^n、\lim_{x\to0} 行内上下标 below ≤ 0.55em（旧 0.85 / 0.61em）
//   6) 字号 8/12/18/24pt 等比：below/em ≈ 0.292、height/em ≈ 1.038
//   7) 所有含下标用例 below ≤ 0.46em（旧为 0.61~0.85em）
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';

const ROOT = 'E:/_workspace/_workspace/MathCraft';
const CANDIDATES = [
  process.env.MATHCRAFT_CLI,
  path.join(ROOT, 'target/release/mathcraft-cli.exe'),
  path.join(process.env.LOCALAPPDATA || '', 'MathCraft/mathcraft-cli.exe'),
].filter(Boolean);
const CLI = CANDIDATES.find((p) => fs.existsSync(p));
if (!CLI) {
  console.error('找不到 mathcraft-cli.exe（设置 MATHCRAFT_CLI 或先构建）');
  process.exit(2);
}

const tmpDir = fs.mkdtempSync(path.join(os.tmpdir(), 'mc-script-'));
let failed = 0;
function check(cond, msg) {
  if (!cond) { failed++; console.log('FAIL:', msg); } else console.log('ok:', msg);
}

function render(latex, size = 12, display = false) {
  const out = path.join(tmpDir, 'r.png');
  const args = ['render', '--latex', latex, '--size', String(size), '--out', out];
  if (display) args.push('--display');
  const stdout = execFileSync(CLI, args, { encoding: 'utf8', maxBuffer: 8 << 20 });
  const j = JSON.parse(stdout);
  if (!j.ok) throw new Error('render 失败: ' + latex + ' ' + stdout);
  return j;
}

const em = (pt, size) => pt / size;
const results = {};
const cases12 = ['C_1', 'C^1', 'x_1', 'x^2', 'A_{ij}', 'p_i', 'C_1^2', '\\sum_{i=1}^n', '\\lim_{x\\to0}'];
for (const tex of cases12) results[tex] = render(tex, 12);

// 1) C_1 / x_1
for (const tex of ['C_1', 'x_1']) {
  const r = results[tex];
  const belowEm = em(r.belowBaselinePt, 12);
  check(belowEm >= 0.2 && belowEm <= 0.35, `${tex}: below=${r.belowBaselinePt}pt (${belowEm.toFixed(3)}em) ∈ [0.20, 0.35]em`);
  check(r.heightPt <= 1.1 * 12, `${tex}: height=${r.heightPt}pt ≤ 1.1em`);
  check(Math.abs(r.positionHalfPt) >= 2 * r.belowBaselinePt - 3 && Math.abs(r.positionHalfPt) <= 2 * r.belowBaselinePt + 2,
    `${tex}: positionHalfPt=${r.positionHalfPt} 与 below=${r.belowBaselinePt}pt 匹配（旧 -14）`);
}
{
  const r = results['C_1'];
  check(r.positionHalfPt === -6, 'C_1: positionHalfPt 由 -14 回到 -6');
  check(r.heightPt < 13.0, 'C_1: height 由 16.29 降到 12.46 附近（不再撑高行）');
}

// 2) C^1
{
  const r = results['C^1'];
  check(r.heightPt <= 1.06 * 12, `C^1: height=${r.heightPt}pt ≤ 1.06em（不再整枚悬在 C 之上）`);
  check(Math.abs(r.heightPt - results['C_1'].heightPt) >= 0.05, 'C^1 与 C_1 高度不再相同（旧同为 16.29pt）');
}

// 3) 带 descender 的 base
{
  const a = results['A_{ij}'];
  const p = results['p_i'];
  check(em(a.belowBaselinePt, 12) <= 0.46, `A_{ij}: below=${a.belowBaselinePt}pt ≤ 0.46em`);
  check(em(p.belowBaselinePt, 12) <= 0.46, `p_i: below=${p.belowBaselinePt}pt ≤ 0.46em`);
  check(p.belowBaselinePt - results['C_1'].belowBaselinePt >= 1.0, 'p_i 下标比 C_1 更深（SubscriptBaselineDropMin 生效）');
}

// 4) 上下标同时存在
{
  const r = results['C_1^2'];
  check(Math.abs(r.belowBaselinePt - results['C_1'].belowBaselinePt) <= 0.1, 'C_1^2 的 below 与 C_1 一致');
  check(r.heightPt <= 1.35 * 12, `C_1^2: height=${r.heightPt}pt ≤ 1.35em（旧 22.83pt）`);
}

// 5) 行内算子上下标
for (const [tex, maxEm] of [['\\sum_{i=1}^n', 0.52], ['\\lim_{x\\to0}', 0.35]]) {
  const r = results[tex];
  check(em(r.belowBaselinePt, 12) <= maxEm, `${tex}: below=${r.belowBaselinePt}pt ≤ ${maxEm}em`);
}

// 6) 字号等比
for (const size of [8, 18, 24]) {
  const r = render('C_1', size);
  const belowEm = em(r.belowBaselinePt, size);
  const heightEm = em(r.heightPt, size);
  check(Math.abs(belowEm - 0.292) <= 0.02, `${size}pt C_1: below/em=${belowEm.toFixed(3)} ≈ 0.292`);
  check(Math.abs(heightEm - 1.038) <= 0.05, `${size}pt C_1: height/em=${heightEm.toFixed(3)} ≈ 1.038`);
}

// 7) 全部下标用例统一上限（\sum_{i=1}^n 的 below 含二级下标 i=1 中 1 的下降，单列 0.52em）
for (const tex of ['C_1', 'x_1', 'A_{ij}', 'p_i', 'C_1^2', '\\lim_{x\\to0}']) {
  check(em(results[tex].belowBaselinePt, 12) <= 0.46, `${tex}: below ≤ 0.46em（旧口径 0.61~0.85em）`);
}

try { fs.rmSync(tmpDir, { recursive: true, force: true }); } catch { /* ignore */ }
console.log(failed === 0 ? '\nALL PASS' : `\nFAILED ${failed}`);
process.exit(failed ? 1 : 0);
