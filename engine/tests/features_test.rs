//! 1.6.1 高频 LaTeX 命令：字体变体 / 重音 / overset / boxed / color / big 定界符 / phantom / substack / 多行环境

use eqx::ast::Variant;
use eqx::edit::to_latex;
use eqx::font::Font;
use eqx::latex::parse_latex;
use eqx::layout::{layout, Item, Style};


fn all_slots(lb: &eqx::layout::LayoutBox) -> Vec<eqx::layout::SlotKind> {
    fn walk(slots: &[eqx::layout::SlotBox], out: &mut Vec<eqx::layout::SlotKind>) {
        for s in slots {
            out.push(s.kind);
            walk(&s.inner, out);
        }
    }
    let mut out = Vec::new();
    walk(&lb.slots, &mut out);
    out
}

fn items(latex: &str, display: bool) -> (Vec<Item>, eqx::layout::LayoutBox) {
    let font = Font::default_math();
    let node = parse_latex(latex);
    let lb = layout(&node, &font, Style::root(display));
    (lb.items.clone(), lb)
}

#[test]
fn accents_supported() {
    for cmd in ["hat", "bar", "vec", "tilde", "dot", "ddot", "check", "breve", "acute", "grave", "widehat", "widetilde"] {
        let src = format!("\\{cmd}{{x}}");
        let (its, lb) = items(&src, false);
        assert!(!its.is_empty(), "{src} 应有绘制项");
        assert!(lb.width > 0.0 && lb.ascent > 0.0, "{src} 尺寸异常 w={} asc={}", lb.width, lb.ascent);
        assert!(to_latex(&parse_latex(&src)).starts_with(&format!("\\{cmd}")), "{src} 回写");
    }
}

#[test]
fn font_variants_map_to_unicode_math_alphanumerics() {
    let font = Font::default_math();
    // \mathbf{x} → 粗体 x（U+1D431? 小写 x: 1D41A + 23 = 1D431）
    let (its, _) = items("\\mathbf{x}", false);
    let Item::Glyph { gid, .. } = &its[0] else { panic!("glyph") };
    let want = font.glyph_variant('x', true, Variant::Bold).unwrap();
    assert_eq!(*gid, want.0, "\\mathbf{{x}} 应为粗体 x 字形");
    // \mathbb{R} → ℝ（空心 R 是 hole 码位 0x211D）
    let (its, _) = items("\\mathbb{R}", false);
    let Item::Glyph { gid, .. } = &its[0] else { panic!("glyph") };
    let want = font.glyph_variant('R', true, Variant::DoubleStruck).unwrap();
    assert_eq!(*gid, want.0, "\\mathbb{{R}} 应为 ℝ 字形");
    // \mathcal{L} → 花体 L（hole 0x2112）；小写回退斜体但不报错
    let (its, _) = items("\\mathcal{L}", false);
    let Item::Glyph { gid, .. } = &its[0] else { panic!("glyph") };
    assert_eq!(*gid, font.glyph_variant('L', true, Variant::Script).unwrap().0);
    let (its, _) = items("\\mathcal{a}", false);
    assert!(!its.is_empty(), "\\mathcal 小写应回退字形");
    // \mathfrak{g}、\mathsf{A}、\mathtt{x}
    for (src, ch, v) in [
        ("\\mathfrak{g}", 'g', Variant::Fraktur),
        ("\\mathsf{A}", 'A', Variant::SansSerif),
        ("\\mathtt{x}", 'x', Variant::Monospace),
        ("\\boldsymbol{\\alpha}", 'α', Variant::BoldItalic),
        ("\\bm{v}", 'v', Variant::BoldItalic),
        ("\\mathit{x}", 'x', Variant::Italic),
    ] {
        let (its, _) = items(src, false);
        let Item::Glyph { gid, .. } = &its[0] else { panic!("glyph {src}") };
        assert_eq!(*gid, font.glyph_variant(ch, true, v).unwrap().0, "{src}");
    }
    // \mathrm 应为正体（不再斜体）
    let (its, _) = items("\\mathrm{d}", false);
    let Item::Glyph { gid, .. } = &its[0] else { panic!("glyph") };
    assert_eq!(*gid, font.glyph('d', false).unwrap().0, "\\mathrm{{d}} 应正体");
}

#[test]
fn overset_underset_stackrel() {
    for src in ["\\overset{a}{=}", "\\underset{b}{=}", "\\stackrel{def}{=}", "\\overset{!}{=}_{x}"] {
        let font = Font::default_math();
        let node = parse_latex(src);
        let lb = layout(&node, &font, Style::root(false));
        let its = lb.items.clone();
        assert!(its.len() >= 2, "{src} 应包含底与标注字形");
        let has_stack_slot = all_slots(&lb).iter().any(|k| matches!(k, eqx::layout::SlotKind::StackAbove | eqx::layout::SlotKind::StackBelow));
        assert!(has_stack_slot, "{src} 应有 StackAbove/StackBelow 槽");
        assert!(lb.width > 0.0 && lb.ascent + lb.descent > 0.6, "{src} 尺寸异常");
        let rt = to_latex(&node);
        assert!(rt.contains("overset") || rt.contains("underset"), "{src} 回写: {rt}");
    }
    // \overset 比单个 = 更高；\underset 更深
    let (_, plain) = items("=", false);
    let (_, over) = items("\\overset{a}{=}", false);
    let (_, under) = items("\\underset{b}{=}", false);
    assert!(over.ascent > plain.ascent + 0.2, "overset 应抬高 ascent");
    assert!(under.descent > plain.descent + 0.2, "underset 应加深 descent");
}

#[test]
fn boxed_draws_four_rules() {
    let (its, lb) = items("\\boxed{x+y}", false);
    let rules = its.iter().filter(|i| matches!(i, Item::Rule { .. })).count();
    assert_eq!(rules, 4, "\\boxed 应有 4 条边框线");
    assert!(lb.width > 0.8 && lb.ascent > 0.6);
    assert!(to_latex(&parse_latex("\\boxed{x}")).starts_with("\\boxed"));
}

#[test]
fn color_applies_to_items() {
    let (its, _) = items("\\textcolor{red}{x+y}", false);
    let red = Some([220u8, 38, 38]);
    assert!(its.iter().all(|i| match i {
        Item::Glyph { color, .. } | Item::Rule { color, .. } => *color == red,
    }));
    // \color{blue} x
    let (its, _) = items("\\color{blue} x", false);
    let blue = Some([37u8, 99, 235]);
    assert!(its.iter().any(|i| matches!(i, Item::Glyph { color, .. } if *color == blue)));
    // 十六进制
    let (its, _) = items("\\textcolor{#00ff00}{x}", false);
    assert!(its.iter().any(|i| matches!(i, Item::Glyph { color, .. } if *color == Some([0, 255, 0]))));
    // xcolor 的 black 就是纯黑 (0,0,0)，不是默认墨色
    let (its, _) = items("\\textcolor{black}{x}", false);
    assert!(its.iter().all(|i| matches!(i, Item::Glyph { color: Some([0, 0, 0]), .. })));
    let (its, _) = items("\\color{black}{x+y}", false);
    assert!(its.iter().all(|i| matches!(i, Item::Glyph { color: Some([0, 0, 0]), .. })));
    // 未指定颜色时为 None（默认墨色）
    let (its, _) = items("x", false);
    assert!(its.iter().all(|i| matches!(i, Item::Glyph { color: None, .. })));
    let rt = to_latex(&parse_latex("\\textcolor{red}{x}"));
    assert!(rt.contains("#dc2626"), "颜色回写: {rt}");
}

#[test]
fn big_delimiters_scale() {
    let (its_n, lb_n) = items("(", false);
    let (its_big, lb_big) = items("\\big(", false);
    let (its_bigg, lb_bigg) = items("\\Bigg(", false);
    let size = |its: &[Item]| match its[0] {
        Item::Glyph { size, .. } => size,
        _ => panic!(),
    };
    assert!((size(&its_big) - size(&its_n) * 1.2).abs() < 1e-4);
    assert!((size(&its_bigg) - size(&its_n) * 3.0).abs() < 1e-4);
    assert!(lb_bigg.ascent + lb_bigg.descent > lb_n.ascent + lb_n.descent);
    for src in ["\\Bigl( x \\Bigr)", "\\bigg\\{ x \\bigg\\}", "\\Big[ x \\Big]"] {
        let (its, _) = items(src, true);
        assert!(its.len() >= 3, "{src}");
    }
    assert!(to_latex(&parse_latex("\\big(")).starts_with("\\big("));
}

#[test]
fn phantom_keeps_size_without_drawing() {
    let (its, lb) = items("\\phantom{abc}", false);
    assert!(its.is_empty(), "\\phantom 不应有绘制项");
    assert!(lb.width > 0.5 && lb.ascent > 0.0, "\\phantom 应保留占位尺寸");
    let (_, plain) = items("abc", false);
    assert!((lb.width - plain.width).abs() < 1e-4, "\\phantom 宽度应与内容一致");
}

fn cell_rows(latex: &str) -> usize {
    let font = Font::default_math();
    let node = parse_latex(latex);
    let lb = layout(&node, &font, Style::root(true));
    let mut rows: Vec<usize> = all_slots(&lb)
        .into_iter()
        .filter_map(|k| match k {
            eqx::layout::SlotKind::Cell(r, _) => Some(r),
            _ => None,
        })
        .collect();
    rows.sort_unstable();
    rows.dedup();
    rows.len()
}

#[test]
fn substack_and_multiline_envs() {
    // \substack：上下两行（在上下标里）——布局出两个不同基线的字形
    let font = Font::default_math();
    let node = parse_latex("\\sum_{\\substack{i=1\\\\j=2}}^{n} a");
    let lb = layout(&node, &font, Style::root(true));
    assert!(lb.ascent + lb.descent > 1.0, "substack 分两行");
    // gather 两行居中；multline 三行（首左末右）；split / align* 两行
    assert_eq!(cell_rows("\\begin{gather} a+b \\\\ c+d \\end{gather}"), 2, "gather 两行");
    assert_eq!(cell_rows("\\begin{gather*} a \\\\ b \\\\ c \\end{gather*}"), 3, "gather* 三行");
    assert_eq!(cell_rows("\\begin{multline} a \\\\ b \\\\ c \\end{multline}"), 3, "multline 三行");
    assert_eq!(cell_rows("\\begin{split} a &= b \\\\ &= c \\end{split}"), 2, "split 两行");
    assert_eq!(cell_rows("\\begin{align*} x &= 1 \\\\ y &= 2 \\end{align*}"), 2, "align* 两行");
    let rt = to_latex(&parse_latex("\\begin{multline} a \\\\ b \\end{multline}"));
    assert!(rt.contains("multline"), "multline 回写: {rt}");
}

#[test]
fn render_smoke_all_new_commands() {
    // 每个新命令都能完整渲染 PNG（不 panic、尺寸合理）
    let cases = [
        "\\hat{x}+\\vec{v}+\\bar{y}+\\tilde{z}+\\dot{a}+\\ddot{b}",
        "\\mathbf{A}+\\mathbb{R}+\\mathcal{L}+\\mathfrak{g}+\\mathsf{S}+\\mathtt{x}+\\boldsymbol{\\alpha}",
        "\\overset{?}{=}+\\underset{n}{\\lim}",
        "\\boxed{\\frac{a}{b}}",
        "\\textcolor{red}{x^2}+\\color{blue} y",
        "\\left\\big(\\frac{1}{2}\\big\\}",
        "\\phantom{x}+\\phantom{\\frac{a}{b}}",
        "\\sum_{\\substack{i=1\\\\j=1}}^{n} a_{ij}",
        "\\begin{gather} a=b \\\\ c=d \\end{gather}",
        "\\begin{multline} a+b+c \\\\ = d \\\\ + e \\end{multline}",
        "\\begin{split} x &= 1 \\\\ &= 2 \\end{split}",
    ];
    for src in cases {
        let node = parse_latex(src);
        let font = Font::default_math();
        let img = eqx::render::render_node_png(&node, &font, 32.0, true, 8.0).expect("render");
        assert!(img.width > 8 && img.height > 8, "{src}: {}x{}", img.width, img.height);
        // 回写再解析不 panic
        let rt = to_latex(&node);
        let _ = parse_latex(&rt);
    }
}

#[test]
fn escaped_braces_render_as_braces_and_report_diagnostics() {
    use eqx::latex::parse_latex_checked;
    // 1.8.4：\{ \} 输出花括号本身，不再按字面反斜杠文本输出
    let (node, diag) = parse_latex_checked("\\{ a \\}");
    assert!(diag.unknown_commands.is_empty() && diag.warnings.is_empty(), "转义花括号不应告警: {:?}", diag);
    let (its, lb) = items("\\{ a \\}", false);
    let font = Font::default_math();
    let backslash = font.glyph('\\', false).map(|g| g.0);
    let gids: Vec<u16> = its.iter().filter_map(|it| if let Item::Glyph { gid, .. } = it { Some(*gid) } else { None }).collect();
    assert!(!backslash.map_or(false, |b| gids.contains(&b)), "不应出现字面反斜杠字形");
    let lbrace = font.glyph('{', false).unwrap().0;
    let rbrace = font.glyph('}', false).unwrap().0;
    assert!(gids.contains(&lbrace) && gids.contains(&rbrace), "应画出花括号字形");
    assert!(lb.width > 0.5, "宽度应正常: {}", lb.width);
    // 具名定界符命令（\{ \} 的等价别名）也应可用且不告警
    for src in ["\\lbrace a \\rbrace", "\\lbrack a \\rbrack", "\\vert x \\Vert"] {
        let (_, d) = parse_latex_checked(src);
        assert!(d.unknown_commands.is_empty(), "{src} 不应告警: {:?}", d);
    }
    // 无空格的 `\{a\}` 与普通字面宽不同（旧行为 35.38pt / 849px，现 19.38pt / 465px @12pt）
    let (_, lb2) = items("\\{a\\}", false);
    assert!(lb2.width < 20.0, "\\{{a\\}} 宽度异常: {}", lb2.width);

    // 2. 常用张量积/直和/关系符号不再按字面输出
    for src in [
        "a\\otimes b", "\\bigotimes", "\\oplus", "\\bigoplus", "\\odot", "\\boxtimes", "\\boxplus",
        "\\otimes_{i} \\oplus^{j}", "\\cong \\simeq \\ll \\gg \\preceq",
    ] {
        let (n, d) = parse_latex_checked(src);
        assert!(d.unknown_commands.is_empty(), "{src} 不应报未知命令: {:?}", d);
        let (its, _) = {
            let font = Font::default_math();
            let lb = layout(&n, &font, Style::root(false));
            (lb.items.clone(), lb)
        };
        assert!(!its.is_empty(), "{src} 应有字形");
    }
    // 回写保留 \otimes
    assert!(to_latex(&parse_latex("a\\otimes b")).contains("\\otimes"));

    // 3. 未知命令不静默：unknownCommands/warnings 有记录（节点仍按字面文本保留）
    let (_, d) = parse_latex_checked("\\foo{x}");
    assert_eq!(d.unknown_commands, vec!["\\foo".to_string()]);
    assert!(d.warnings.iter().any(|w| w.contains("\\foo")), "warnings: {:?}", d.warnings);

    // 4. \text{中文} 给出字体不支持告警
    let (_, d) = parse_latex_checked("\\text{和}");
    assert!(d.unknown_commands.is_empty());
    assert!(d.warnings.iter().any(|w| w.contains("和")), "warnings: {:?}", d.warnings);
}

#[test]
fn mathrm_with_commands_and_scripts_renders_upright() {
    // 1.8.1 回归：\mathrm 内含命令（\cdot 等）不再把 "\cdot" 当普通字符画出来
    let font = Font::default_math();
    let (its, lb) = items("\\mathrm{MN\\cdot m}", false);
    assert!(!its.is_empty() && lb.width > 0.0, "\\mathrm{{MN\\cdot m}} 应有绘制项");
    let gids: Vec<u16> = its
        .iter()
        .filter_map(|it| if let Item::Glyph { gid, .. } = it { Some(*gid) } else { None })
        .collect();
    let backslash = font.glyph('\\', false).map(|g| g.0);
    assert!(!backslash.map_or(false, |b| gids.contains(&b)), "不应出现字面反斜杠字形");
    let dot = font.glyph('⋅', false).unwrap().0;
    assert!(gids.contains(&dot), "应画出 \\cdot 的 ⋅ 字形");
    let m_up = font.glyph('m', false).unwrap().0;
    assert!(gids.contains(&m_up), "\\mathrm 内字母应为正体 m");
    // 回写不应出现 "\\cdotm"（被吞掉成普通字符）的迹象
    let rt = to_latex(&parse_latex("\\mathrm{MN\\cdot m}"));
    assert!(!rt.contains("\\cdotm"), "回写异常：{rt}");

    // 2. \mathrm{m^2}：含上下标时按子表达式解析（base 正体 m + 上标 2）
    let (its2, lb2) = items("\\mathrm{m^2}", false);
    assert!(lb2.ascent > 0.0, "\\mathrm{{m^2}} 应有上标高度");
    let gids2: Vec<u16> = its2
        .iter()
        .filter_map(|it| if let Item::Glyph { gid, .. } = it { Some(*gid) } else { None })
        .collect();
    assert!(gids2.contains(&m_up), "\\mathrm{{m^2}} 的 m 应为正体");
    let two = font.glyph('2', false).unwrap().0;
    assert!(gids2.contains(&two), "\\mathrm{{m^2}} 应含上标 2");

    // 3. 旧行为不变：纯字母 \mathrm{d} 仍是 Upright 正体
    let (its3, _) = items("\\mathrm{d}", false);
    let Item::Glyph { gid, .. } = &its3[0] else { panic!("glyph") };
    assert_eq!(*gid, font.glyph('d', false).unwrap().0);
}
