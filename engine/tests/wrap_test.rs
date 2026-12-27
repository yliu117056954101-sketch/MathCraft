//! 1.6.5 长公式自动断行（wrap_display）与 aligned 多列对齐增强
use eqx::edit::to_latex;
use eqx::font::Font;
use eqx::latex::parse_latex;
use eqx::layout::{layout, wrap_display, SlotBox, SlotKind, Style};

fn all_cells(lb: &eqx::layout::LayoutBox) -> Vec<(usize, usize, f32, f32)> {
    fn walk(slots: &[SlotBox], out: &mut Vec<(usize, usize, f32, f32)>) {
        for s in slots {
            if let SlotKind::Cell(r, c) = s.kind {
                out.push((r, c, s.x, s.w));
            }
            walk(&s.inner, out);
        }
    }
    let mut out = Vec::new();
    walk(&lb.slots, &mut out);
    out
}

#[test]
fn short_formula_not_wrapped() {
    let font = Font::default_math();
    let node = parse_latex("a+b=c");
    let w = wrap_display(&node, &font, 30.0);
    assert!(!matches!(w, eqx::ast::Node::Multline { .. }), "不超宽不应折行");
    let // 非行间/非 Row 也原样
    single = eqx::ast::Node::Sym("x".into());
    assert!(matches!(wrap_display(&single, &font, 1.0), eqx::ast::Node::Sym(_)));
}

#[test]
fn long_formula_wraps_at_operator() {
    let font = Font::default_math();
    let src = "a+b+c+d+e+f+g+h+i+j=k+l+m+n+o+p";
    let node = parse_latex(src);
    let wrapped = wrap_display(&node, &font, 6.0);
    let eqx::ast::Node::Multline { rows } = &wrapped else { panic!("应折成 Multline: {}", to_latex(&wrapped)) };
    assert!(rows.len() >= 2, "应折成多行，实际 {} 行", rows.len());
    // 折行后的高度明显大于单行
    let single = layout(&node, &font, Style::root(true));
    let multi = layout(&wrapped, &font, Style::root(true));
    assert!(multi.ascent + multi.descent > single.ascent + single.descent + 0.5);
    // 每行内容拼接回来仍是原公式（不丢项、不重复）
    let rt = to_latex(&wrapped);
    assert!(rt.contains("multline"), "{rt}");
    let body = rt.trim_start_matches("\\begin{multline} ").trim_end_matches(" \\end{multline}");
    let joined: String = body.split("\\\\").map(|s| s.trim().replace(' ', "")).collect::<Vec<_>>().join("");
    assert_eq!(joined.replace('=', "="), src, "拼接后应与原公式一致");
}

#[test]
fn prefers_break_after_relation() {
    let font = Font::default_math();
    // 在 = 后断：(a+b)= 作为第一行
    let node = parse_latex("a+b = c+d+e+f+g+h+i");
    let wrapped = wrap_display(&node, &font, 4.5);
    let eqx::ast::Node::Multline { rows } = &wrapped else { panic!("应折行: {}", to_latex(&wrapped)) };
    assert!(rows.len() >= 2);
    let first = to_latex(&wrapped);
    let body = first.trim_start_matches("\\begin{multline} ");
    let first_line = body.split("\\\\").next().unwrap_or("").trim();
    assert!(first_line.contains('='), "优先断在关系符后，第一行应含 '='：{first_line}");
    assert!(!first_line.contains("c+"), "第一行不应越过 =：{first_line}");
}

#[test]
fn aligned_multi_column_groups() {
    let font = Font::default_math();
    // 两组对齐点：a &= b   &   c &= d（4 列：r l r l）
    let node = parse_latex("\\begin{aligned} a &= b & c &= d \\end{aligned}");
    let lb = layout(&node, &font, Style::root(true));
    let mut cells = all_cells(&lb);
    cells.sort_by(|a, b| a.2.partial_cmp(&b.2).unwrap());
    assert_eq!(cells.len(), 4, "应有 4 个单元格: {:?}", cells);
    let gap01 = cells[1].2 - (cells[0].2 + cells[0].3);
    let gap12 = cells[2].2 - (cells[1].2 + cells[1].3);
    let gap23 = cells[3].2 - (cells[2].2 + cells[2].3);
    // 同一对内（0→1、2→3）紧贴；组间（1→2）留大间距（≈1.1em）
    assert!(gap01 < 0.2, "组内列间距应很小: {gap01}");
    assert!(gap12 > 0.8, "组间应留较大间距: {gap12}");
    assert!(gap23 < 0.2, "组内列间距应很小: {gap23}");
    assert!(gap12 > gap01 * 3.0 && gap12 > gap23 * 3.0);
}

#[test]
fn aligned_cells_keep_display_style_in_display_math() {
    // 1.8.2 回归：行间公式里的 aligned 单元格沿用 display 风格（分式/求和号不再缩成行内尺寸），
    // 否则折行后的公式比未折行的同类公式小一号；pmatrix/cases 仍是行内尺寸。
    let font = Font::default_math();
    let aligned = parse_latex("\\begin{aligned} a &= \\frac{1}{2} \\end{aligned}");
    let disp = layout(&aligned, &font, Style::root(true));
    let text = layout(&aligned, &font, Style { display: false, ..Style::root(true) });
    assert!(
        disp.ascent > text.ascent + 0.3,
        "行间 aligned 的分式应比行内版高：display ascent {} vs text {}",
        disp.ascent, text.ascent
    );
    // 行内（display=false）里 aligned 仍按行内尺寸
    let inline = layout(&aligned, &font, Style::root(false));
    assert!((inline.ascent - text.ascent).abs() < 1e-3, "行内 aligned 应保持行内尺寸");
    // 普通矩阵不受影响：行间 pmatrix 里的分式仍按行内尺寸（与 display=false 同高）
    let mat = parse_latex("\\begin{pmatrix} \\frac{1}{2} \\end{pmatrix}");
    let mdisp = layout(&mat, &font, Style::root(true));
    let mtext = layout(&mat, &font, Style { display: false, ..Style::root(true) });
    assert!((mdisp.ascent - mtext.ascent).abs() < 1e-3, "pmatrix 单元格应保持行内尺寸");
}
