//! 1.6.2 SVG 矢量输出（引擎层）
use eqx::font::Font;
use eqx::latex::parse_latex;
use eqx::render::{render_latex_svg, render_node_svg};

#[test]
fn svg_basic_structure() {
    let img = render_latex_svg("x^2+\\frac{1}{2}", 32.0, false);
    assert!(img.svg.starts_with("<svg xmlns=\"http://www.w3.org/2000/svg\""), "svg 头");
    assert!(img.svg.ends_with("</svg>"), "svg 尾");
    assert!(img.svg.contains("<path "), "字形应转为 path");
    assert!(!img.svg.contains("NaN"), "不应出现 NaN 坐标");
    assert!(!img.svg.contains("inf"), "不应出现 inf");
    assert!(img.width > 20 && img.height > 20, "尺寸 {}x{}", img.width, img.height);
    // 与 PNG 同口径：基线在图片里距顶 = pad + ascent*scale，到图片底边距离 > pad
    assert!(img.below_baseline_px > 12.0);
    // 坐标必须落在 viewBox 量级内（回归：曾漏除 upem，path 坐标放大 1000 倍）
    let d0 = img.svg.split("d=\"").nth(1).unwrap_or("").split('"').next().unwrap_or("");
    let maxc = d0
        .split(|c: char| c == 'M' || c == 'L' || c == 'Q' || c == 'C' || c == 'Z' || c == ' ')
        .filter_map(|t| t.parse::<f32>().ok())
        .fold(0.0f32, f32::max);
    assert!(maxc <= (img.width.max(img.height) as f32) * 1.2, "path 坐标越界: max={maxc} box={}x{}", img.width, img.height);

    // display 模式（大运算符 + 上下限）比行内模式更高
    let d = render_latex_svg("\\sum_{i=1}^{n} i^2", 32.0, true);
    let inl = render_latex_svg("\\sum_{i=1}^{n} i^2", 32.0, false);
    assert!(d.svg.contains("<path "));
    assert!(d.height > inl.height, "display 应更高: {} vs {}", d.height, inl.height);
}

#[test]
fn svg_colors_and_rules() {
    // 颜色进 fill
    let img = render_latex_svg("\\textcolor{red}{x}+\\color{#00ff00} y", 32.0, false);
    assert!(img.svg.contains("fill=\"#dc2626\""), "红色 fill: {}", &img.svg[..200.min(img.svg.len())]);
    assert!(img.svg.contains("fill=\"#00ff00\""), "hex 颜色 fill");
    // 默认墨色为纯黑（与正文 #000000 一致）
    let plain = render_latex_svg("x", 32.0, false);
    assert!(plain.svg.contains("fill=\"#000000\""));
    // \color{black} 也是纯黑
    let black = render_latex_svg("\\color{black}{x}", 32.0, false);
    assert!(black.svg.contains("fill=\"#000000\""));
    // boxed 的规则线 → <rect>
    let boxed = render_latex_svg("\\boxed{x}", 32.0, false);
    assert_eq!(boxed.svg.matches("<rect ").count(), 4, "boxed 应有 4 条 rect");
    // 分式横线也是 rect
    let frac = render_latex_svg("\\frac{a}{b}", 32.0, false);
    assert!(frac.svg.contains("<rect "), "分数线应为 rect");
}

#[test]
fn svg_matches_png_items() {
    // 同一公式 SVG 的可见元素数（path+rect）与布局项数一致
    let font = Font::default_math();
    let node = parse_latex("\\hat{x}+\\vec{v}+\\boxed{\\frac{a}{b}}");
    let lb = eqx::layout::layout(&node, &font, eqx::layout::Style::root(true));
    let img = render_node_svg(&node, &font, 24.0, true, 12.0);
    let n_path = img.svg.matches("<path ").count();
    let n_rect = img.svg.matches("<rect ").count();
    assert_eq!(n_path + n_rect, lb.items.len(), "svg 元素数应等于布局项数");
}

#[test]
fn svg_new_features_render() {
    for src in [
        "\\mathbf{A}+\\mathbb{R}+\\mathcal{L}",
        "\\overset{?}{=}+\\underset{n}{\\lim}",
        "\\Bigl(\\frac{1}{2}\\Bigr)",
        "\\begin{multline} a \\\\ b \\\\ c \\end{multline}",
    ] {
        let node = parse_latex(src);
        let font = Font::default_math();
        let img = render_node_svg(&node, &font, 24.0, true, 12.0);
        assert!(img.svg.contains("<path "), "{src}");
        assert!(img.width > 16 && img.height > 16, "{src}");
    }
}
