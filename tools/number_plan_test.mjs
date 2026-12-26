// 自动编号规则单测（1.7.0）：命名 \tag{名字} 按文档顺序取号、\tag{数字} 固定占位、\tag* 字面不动
// 运行：node tools/number_plan_test.mjs
import fs from "node:fs";
import vm from "node:vm";
import assert from "node:assert/strict";

const numCode = fs.readFileSync(new URL("../wps/addon/core/equation-number.js", import.meta.url), "utf8");
const ctx = { console };
vm.createContext(ctx);
vm.runInContext(numCode, ctx);
const N = ctx.MathCraftNumber;
const J = (x) => JSON.parse(JSON.stringify(x));

// 1) tag 解析与数字判定
const t1 = N.splitTopTag("E=mc^2 \\tag{energy}");
assert.equal(t1.base, "E=mc^2"); assert.equal(t1.tag, "energy"); assert.equal(t1.star, false);
const t2 = N.splitTopTag("E=mc^2 \\tag*{A}");
assert.equal(t2.base, "E=mc^2"); assert.equal(t2.tag, "A"); assert.equal(t2.star, true);
assert.equal(N.isNumericTag("12"), true);
assert.equal(N.isNumericTag("1-1"), true);
assert.equal(N.isNumericTag("1.2"), true);
assert.equal(N.isNumericTag("energy"), false);
assert.equal(N.isNumericTag("eq:energy"), false);
assert.equal(N.isNumericTag("12a"), false);
assert.equal(N.isNamedTag("energy", false), true);
assert.equal(N.isNamedTag("12", false), false);
assert.equal(N.isNamedTag("A", true), false);
assert.deepEqual(N.rawNumberText("（12）"), "12");
assert.deepEqual(N.rawNumberText("(3)"), "3");
console.log("1) splitTopTag / isNumericTag / isNamedTag / rawNumberText 正常");

// 2) 顺序编号：名字取顺序号、数字固定但占位、星号不计数不改动
{
  const items = [
    { key: "a", latex: "a=1 \\tag{energy}", text: "(1)", heightPt: 30, fontSize: 12 },
    { key: "b", latex: "b=2 \\tag{5}", text: "(5)", heightPt: 30, fontSize: 12 },
    { key: "c", latex: "c=3 \\tag{force}", text: "(2)", heightPt: 28, fontSize: 12 },
    { key: "d", latex: "d=4 \\tag*{A}", text: "A", heightPt: 20, fontSize: 12 },
    { key: "e", latex: "e=5", text: "", heightPt: 20, fontSize: 12 },
    { key: "f", latex: "f=6 \\tag{work}", text: "(9)", heightPt: 28.17, fontSize: 12 },
  ];
  const p = N.planExternal(items, { bracket: "en" });
  assert.equal(p.total, 4, "非星号 tag 共 4 个: " + JSON.stringify(p.numbered));
  assert.deepEqual(J(p.numbered.map((r) => [r.key, r.index, r.display, r.newText])), [
    ["a", 1, "1", "(1)"],
    ["b", 2, "5", "(5)"],
    ["c", 3, "3", "(3)"],
    ["f", 4, "4", "(4)"],
  ]);
  assert.deepEqual(J(p.changes.map((c) => [c.key, c.oldText, c.newText])), [
    ["c", "(2)", "(3)"],
    ["f", "(9)", "(4)"],
  ]);
  assert.equal(p.names.energy, "1");
  assert.equal(p.names.force, "3");
  assert.equal(p.names.work, "4");
  assert.deepEqual(J(p.duplicates), []);
  console.log("2) 命名按顺序取号、数字占位固定、\\tag* 不改不计数、仅列出变化项");
}

// 3) 中文括号 + 重名（第一个生效、重名列表记录）+ 修改顺序后的顺延
{
  const items = [
    { key: "1", latex: "x \\tag{eq}", text: "（1）" },
    { key: "2", latex: "y \\tag{step}", text: "（2）" },
    { key: "3", latex: "z \\tag{eq}", text: "（3）" },
  ];
  const p = N.planExternal(items, { bracket: "zh" });
  assert.deepEqual(J(p.changes), []);
  assert.equal(p.names.eq, "1", "重名取第一个");
  assert.deepEqual(J(p.duplicates), ["eq"]);
  assert.equal(p.names.step, "2");
  // 中文括号时老的英文编号会全部要求改写
  const p2 = N.planExternal(items.map((x) => ({ ...x, text: "(" + x.text.slice(0, 0) + "1)" })), { bracket: "zh" });
  assert.ok(p2.changes.length === 3, "括号样式变化应全部改写");
  console.log("3) 中文括号、重名记录、括号变化全部改写正常");
}

// 4) 插入到中间后的顺延：原 (1)(2)(3) → 新公式插到第 2 位后变 (1)(2)(3)(4)
{
  const items = [
    { key: "old1", latex: "a \\tag{one}", text: "(1)" },
    { key: "new", latex: "n \\tag{new}", text: "(自动)" },
    { key: "old2", latex: "b \\tag{two}", text: "(2)" },
    { key: "old3", latex: "c \\tag{three}", text: "(3)" },
  ];
  const p = N.planExternal(items, { bracket: "en" });
  assert.deepEqual(J(p.changes.map((c) => [c.key, c.newText])), [
    ["new", "(2)"],
    ["old2", "(3)"],
    ["old3", "(4)"],
  ]);
  assert.equal(p.names.one, "1");
  assert.equal(p.names.new, "2");
  assert.equal(p.names.two, "3");
  assert.equal(p.names.three, "4");
  console.log("4) 中间插入后后续编号顺延（(2)→(3)、(3)→(4)，新公式为 (2)）");
}

// 5) \label{name} 也进入引用名表；书签编码/解码往返；eq/ref 显示文本
{
  const items = [
    { key: "a", latex: "E=mc^2 \\label{energy} \\tag{theory}", text: "(1)" },
    { key: "b", latex: "F=ma \\label{force} \\tag{5}", text: "(5)" },
    { key: "c", latex: "x=y \\label{energy} \\tag{other}", text: "(3)" },
  ];
  const p = N.planExternal(items, { bracket: "en" });
  assert.equal(p.names.theory, "1");
  assert.equal(p.names.energy, "1", "重名 label 保留第一个");
  assert.equal(p.names.force, "5", "数字 tag 的 label 绑定其固定编号");
  assert.equal(p.names.other, "3");
  assert.ok(J(p.duplicates).includes("energy"), "重复 label 应列出: " + JSON.stringify(p.duplicates));
  for (const [type, name] of [["eq", "energy"], ["ref", "eq:energy"], ["eq", "中文_1"], ["ref", "a-b.c"]]) {
    const bm = N.encodeRefBookmark(type, name, 2);
    assert.ok(bm && bm.length <= 40, "书签名合法且 ≤40: " + bm);
    assert.ok(/^[A-Za-z][A-Za-z0-9_]*$/.test(bm), "书签名只含字母数字下划线: " + bm);
    const d = N.decodeRefBookmark(bm);
    assert.equal(d.type, type); assert.equal(d.name, name); assert.equal(d.seq, 2);
  }
  assert.equal(N.encodeRefBookmark("eq", "x".repeat(50), 1), null, "超长名字拒绝");
  assert.equal(N.decodeRefBookmark("_Toc123"), null);
  assert.equal(N.refText("eq", "3", "en"), "(3)");
  assert.equal(N.refText("eq", "3", "zh"), "（3）");
  assert.equal(N.refText("ref", "3", "zh"), "3");
  console.log("5) label 进引用表；书签编码往返（含冒号/中文/特殊字符、≤40、拒绝超长）；eq/ref 文本");
}

console.log("NUMBER PLAN TEST PASSED");
