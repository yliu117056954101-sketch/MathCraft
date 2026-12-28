//! 排版引擎（P0 切片）：TeX 风格的盒子模型 + OpenType MATH 常量。
//! 一切长度单位：em（相对于当前 style.size 的倍率已乘进去后的绝对值）。
//! 坐标系：x 向右，y 向上为正；盒子的基线在 y=0。

use crate::ast::{AccentKind, Node, Variant};
use crate::font::Font;
use ttf_parser::GlyphId;

#[derive(Clone, Copy, Debug)]
pub struct Style {
    pub display: bool,
    pub size: f32,
    pub cramped: bool,
    /// 字体变体（\mathbf \mathbb \mathcal …；默认 Normal）
    pub variant: Variant,
    /// 当前颜色（None = 默认墨色 #000000）；由 \color / \textcolor 节点设置并向下传递
    pub color: Option<[u8; 3]>,
}

impl Style {
    pub fn root(display: bool) -> Style {
        Style { display, size: 1.0, cramped: false, variant: Variant::Normal, color: None }
    }
}

#[derive(Clone, Debug)]
pub enum Item {
    /// 字形：x 为相对盒左缘的水平位置，y 为基线上移量（向上为正），size 为字号（em 倍率），
    /// sx 为水平缩放倍率（1.0 = 原样；拉伸箭头等用）
    Glyph { gid: u16, x: f32, y: f32, size: f32, sx: f32, color: Option<[u8; 3]> },
    /// 实心矩形（分数线、根号线等）：x 左缘，y 下缘（相对基线，上正），w 宽，h 高
    Rule { x: f32, y: f32, w: f32, h: f32, color: Option<[u8; 3]> },
}

/// 槽位种类：编辑用（二维光标定位/命中/高亮）。`Item(i)` 是 Row 的第 i 个子节点。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlotKind {
    Item(usize),
    FracNum,
    FracDen,
    SqrtRad,
    SqrtDeg,
    ScriptBase,
    ScriptSub,
    ScriptSup,
    DelimInner,
    Cell(usize, usize),
    /// 箭头结构的三个槽（\overrightarrow 的底内容 / \xrightarrow 的上标注、下标注）
    ArrowBase,
    ArrowAbove,
    ArrowBelow,
    /// 重音/上划线/下划线/上下花括号的底内容
    DecorBase,
    /// 上/下花括号外侧标注
    BraceLabel,
    /// 左侧上下标（prescript）
    PreBase,
    PreSub,
    PreSup,
    /// \overset / \underset 的上/下标注（base 用 DecorBase）
    StackAbove,
    StackBelow,
}

/// 一个槽（子盒）在父盒坐标系里的几何，递归携带内部槽。
#[derive(Clone, Debug)]
pub struct SlotBox {
    pub kind: SlotKind,
    /// 相对父盒左缘 / 基线的位置（y 向上为正）
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub ascent: f32,
    pub descent: f32,
    pub inner: Vec<SlotBox>,
}

#[derive(Clone, Debug, Default)]
pub struct LayoutBox {
    pub width: f32,
    pub ascent: f32,
    pub descent: f32,
    pub items: Vec<Item>,
    pub slots: Vec<SlotBox>,
}

impl LayoutBox {
    fn shift(&mut self, dx: f32) {
        match_items(&mut self.items, dx);
    }

    /// 记录一个子盒作为槽（在子盒被 `hbox_append` 消耗前调用）。
    fn push_slot(&mut self, kind: SlotKind, child: &LayoutBox, x: f32, y: f32) {
        self.slots.push(SlotBox {
            kind,
            x,
            y,
            w: child.width,
            ascent: child.ascent,
            descent: child.descent,
            inner: child.slots.clone(),
        });
    }
}

fn match_items(items: &mut [Item], dx: f32) {
    for it in items {
        match it {
            Item::Glyph { x, .. } => *x += dx,
            Item::Rule { x, .. } => *x += dx,
        }
    }
}

fn hbox_append(dst: &mut LayoutBox, child: LayoutBox, dx: f32, dy: f32) {
    dst.ascent = dst.ascent.max(child.ascent + dy);
    dst.descent = dst.descent.max(child.descent - dy);
    for mut it in child.items {
        match &mut it {
            Item::Glyph { x, y, .. } => {
                *x += dx;
                *y += dy;
            }
            Item::Rule { x, y, .. } => {
                *x += dx;
                *y += dy;
            }
        }
        dst.items.push(it);
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Class {
    Ord,
    Op,
    Bin,
    Rel,
    Open,
    Close,
    Punct,
    Inner,
}

fn class_of(node: &Node) -> Class {
    match node {
        Node::Sym(s) => {
            let c = s.chars().next().unwrap_or(' ');
            match c {
                '+' | '-' | '−' | '±' | '∓' | '×' | '·' | '⋅' | '÷' | '*' | '∗' => Class::Bin,
                '⊗' | '⨂' | '⊕' | '⨁' | '⊖' | '⊙' | '⨀' | '⊘' | '⊠' | '⊞' | '⊟' | '⊡' | '⋉' | '⋊' | '⋈' | '∧' | '∨' => Class::Bin,
                '=' | '<' | '>' | '≤' | '≥' | '≠' | '≈' | '≡' | '∼' | '∝' | '→' | '←' | '⇒' | '⇐' | '⇔' | '↔' | '∈' | '∉' | '⊂' | '⊆' | '→' => Class::Rel,
                '≅' | '≃' | '≍' | '≪' | '≫' | '≺' | '≻' | '⪯' | '⪰' | '⊃' | '⊇' | '⊊' | '⊋' | '∋' | '⊢' | '⊨' | '∴' | '∵' => Class::Rel,
                '(' | '[' | '⟨' | '⌊' | '⌈' | '{' => Class::Open,
                ')' | ']' | '⟩' | '⌋' | '⌉' | '}' => Class::Close,
                ',' | ';' => Class::Punct,
                '∑' | '∏' | '∐' | '∫' | '∬' | '∭' | '∮' | '⋃' | '⋂' | '⋁' | '⋀' => Class::Op,
                _ => Class::Ord,
            }
        }
        Node::Upright(_) => Class::Op,
        Node::Delim { .. } => Class::Inner,
        Node::Matrix { .. } => Class::Ord,
        Node::Row(items) if items.len() == 1 => class_of(&items[0]),
        _ => Class::Ord,
    }
}

/// TeXbook 附录 G 的原子间距表（单位 mu，1mu = 1/18 em）
fn inter_space(l: Class, r: Class) -> f32 {
    use Class::*;
    // 简化的核心规则（对齐 TeX：thin=3mu, med=4mu, thick=5mu）
    match (l, r) {
        (Ord, Op) | (Op, Ord) | (Op, Op) | (Op, Inner) | (Inner, Op) => 3.0,
        (Ord, Bin) | (Bin, Ord) | (Bin, Open) | (Close, Bin) | (Bin, Inner) | (Bin, Op) => 4.0,
        (Ord, Rel) | (Rel, Ord) | (Rel, Op) | (Rel, Open) | (Op, Rel) | (Close, Rel) | (Rel, Rel) => 5.0,
        (Punct, _) => 3.0,
        (_, Punct) => 0.0,
        (Open, _) | (_, Close) | (_, Open) | (Close, _) => 0.0,
        (Inner, Ord) | (Ord, Inner) => 3.0,
        _ => 0.0,
    }
}

pub fn layout(node: &Node, font: &Font, style: Style) -> LayoutBox {
    match node {
        Node::Row(items) => layout_row(items, font, style),
        Node::Sym(s) => layout_sym(s, font, style, true),
        Node::Upright(s) => layout_sym(s, font, style, false),
        Node::Text(s) => layout_sym(s, font, style, false),
        Node::Space(em) => LayoutBox { width: em * style.size, ascent: 0.0, descent: 0.0, items: vec![], slots: vec![] },
        Node::Frac { num, den } => layout_frac(num, den, font, style),
        Node::Binom { num, den } => layout_binom(num, den, font, style),
        Node::Arrow { base, above, below, left } => {
            layout_arrow(base, above.as_deref(), below.as_deref(), *left, font, style)
        }
        Node::Accent { base, kind } => layout_accent(base, *kind, font, style),
        Node::Overline { base, under } => layout_overline(base, *under, font, style),
        Node::Brace { base, label, over } => layout_brace(base, label.as_deref(), *over, font, style),
        Node::Prescript { base, sub, sup } => layout_prescript(base, sub.as_deref(), sup.as_deref(), font, style),
        Node::Sqrt { radicand, degree } => layout_sqrt(radicand, degree.as_deref(), font, style),
        Node::Script { base, sub, sup } => layout_script(base, sub.as_deref(), sup.as_deref(), font, style),
        Node::Delim { left, right, inner } => layout_delim(left, right, inner, font, style),
        Node::Matrix { rows, left, right, aligned, cases } => layout_matrix(rows, left, right, *aligned, *cases, font, style),
        Node::Fancy { variant, body } => layout(body, font, Style { variant: *variant, ..style }),
        Node::Stack { base, above, below } => layout_stack(base, above.as_deref(), below.as_deref(), font, style),
        Node::Boxed { base } => layout_boxed(base, font, style),
        Node::Phantom { base } => layout_phantom(base, font, style),
        Node::BigDelim { ch, level } => layout_bigdelim(ch, *level, font, style),
        Node::Color { color, body } => layout(body, font, Style { color: Some(*color), ..style }),
        Node::Multline { rows } => layout_multline(rows, font, style),
        Node::Label { .. } => LayoutBox::default(),
        Node::Tagged { body, tag, star } => layout_tagged(body, tag, *star, font, style),
    }
}

fn is_italic_char(c: char) -> bool {
    c.is_ascii_alphabetic()
        || matches!(
            c,
            'α' | 'β' | 'γ' | 'δ' | 'ε' | 'ζ' | 'η' | 'θ' | 'ϑ' | 'ι' | 'κ' | 'λ' | 'μ' | 'ν'
                | 'ξ' | 'π' | 'ϖ' | 'ρ' | 'ϱ' | 'σ' | 'ς' | 'τ' | 'υ' | 'φ' | 'ϕ' | 'χ' | 'ψ'
                | 'ω' | 'ϵ' | '∂'
        )
}

fn layout_sym(s: &str, font: &Font, style: Style, italicize: bool) -> LayoutBox {
    let mut out = LayoutBox::default();
    let mut x = 0.0f32;
    let sz = style.size;
    let mut first = true;
    for ch in s.chars() {
        // 数学里的减号/星号用专用字形；\text / \mathrm 等正体文本保留原字符（连字符 - 不变成数学减号 −）
        let ch = if italicize {
            match ch {
                '-' => '−',
                '*' => '∗',
                _ => ch,
            }
        } else {
            ch
        };
        let italic = italicize && is_italic_char(ch);
        let Some(base_gid) = font.glyph_variant(ch, italic, style.variant) else { continue };
        // display 风格下大运算符用更大的尺寸变体（∑ ∫ ∏ ⋃ ⋂ …）
        let is_big_op = matches!(ch, '∑' | '∏' | '∐' | '∫' | '∬' | '∭' | '∮' | '⋃' | '⋂' | '⋁' | '⋀');
        let gid = if style.display && is_big_op && italicize {
            let (v, _h) = font.vertical_variant(base_gid, font.consts.display_operator_min_height);
            v
        } else {
            base_gid
        };
        let adv = font.advance_em(gid) * sz;
        let (asc, desc) = match font.bbox_em(gid) {
            Some((_x0, y0, _x1, y1)) => ((y1 * sz).max(0.0), (-y0 * sz).max(0.0)),
            None => (0.0, 0.0),
        };
        if first {
            out.items.push(Item::Glyph { gid: gid.0, x, y: 0.0, size: sz, sx: 1.0, color: style.color });
            first = false;
        } else {
            out.items.push(Item::Glyph { gid: gid.0, x, y: 0.0, size: sz, sx: 1.0, color: style.color });
        }
        x += adv;
        out.ascent = out.ascent.max(asc);
        out.descent = out.descent.max(desc);
    }
    out.width = x;
    // 空串时给一个兜底高度（不至于 0 高）
    if out.items.is_empty() {
        out.ascent = 0.6 * sz;
        out.descent = 0.0;
    }
    out
}

fn layout_row(items: &[Node], font: &Font, style: Style) -> LayoutBox {
    let mut out = LayoutBox::default();
    let mut x = 0.0f32;
    let mut prev: Option<Class> = None;
    let n = items.len();
    for (i, node) in items.iter().enumerate() {
        if let Node::Space(em) = node {
            out.slots.push(SlotBox { kind: SlotKind::Item(i), x, y: 0.0, w: em * style.size, ascent: 0.0, descent: 0.0, inner: Vec::new() });
            x += em * style.size;
            continue;
        }
        let mut cls = class_of(node);
        // Bin 在一元位置（开头、或前面是 Bin/Op/Rel/Open/Punct）按 Ord 处理
        if cls == Class::Bin {
            let unary = match prev {
                None => true,
                Some(p) => matches!(p, Class::Bin | Class::Op | Class::Rel | Class::Open | Class::Punct),
            };
            if unary {
                cls = Class::Ord;
            }
        }
        // 结尾的 Bin 也按 Ord
        if cls == Class::Bin && i + 1 == n {
            cls = Class::Ord;
        }
        if let Some(p) = prev {
            // TeX 规定：script / scriptscript 风格不插入原子间距离（只有 text/display 风格才加）
            if style.size >= 0.95 {
                let mu = inter_space(p, cls);
                x += mu * style.size / 18.0;
            }
        }
        let child = layout(node, font, style);
        let child_w = child.width;
        out.push_slot(SlotKind::Item(i), &child, x, 0.0);
        hbox_append(&mut out, child, x, 0.0);
        x += child_w;
        prev = Some(cls);
    }
    out.width = x;
    out
}

fn layout_frac(num: &Node, den: &Node, font: &Font, style: Style) -> LayoutBox {
    let c = &font.consts;
    let sz = style.size;
    // display 下分子分母仍是 text style（同字号）；inline 下进入 script 级别（0.7）
    let child_size = if style.display { sz } else { sz * c.script_scale };
    let num_style = Style { display: false, size: child_size, cramped: style.cramped, ..style };
    let den_style = Style { display: false, size: child_size, cramped: true, ..style };
    let num_box = layout(num, font, num_style);
    let den_box = layout(den, font, den_style);

    let axis = c.axis_height * sz;
    let t = c.frac_rule_thickness * sz;
    let gap_n = (if style.display { c.frac_num_display_gap_min } else { c.frac_num_gap_min }) * sz;
    let gap_d = (if style.display { c.frac_den_display_gap_min } else { c.frac_den_gap_min }) * sz;
    let shift_n = (if style.display { c.frac_num_display_shift_up } else { c.frac_num_shift_up }) * sz;
    let shift_d = (if style.display { c.frac_den_display_shift_down } else { c.frac_den_shift_down }) * sz;

    // 分子基线
    let y_num = shift_n.max(axis + t / 2.0 + gap_n + num_box.descent);
    // 分母基线（向下为负）
    let y_den = (-shift_d).min(axis - t / 2.0 - gap_d - den_box.ascent);

    let width = num_box.width.max(den_box.width);
    let mut out = LayoutBox::default();
    out.width = width;
    let dx_num = (width - num_box.width) / 2.0;
    let dx_den = (width - den_box.width) / 2.0;
    out.ascent = (y_num + num_box.ascent).max(axis + t / 2.0);
    out.descent = (-(y_den - den_box.descent)).max(-(axis - t / 2.0));
    out.push_slot(SlotKind::FracNum, &num_box, dx_num, y_num);
    out.push_slot(SlotKind::FracDen, &den_box, dx_den, y_den);
    hbox_append(&mut out, num_box, dx_num, y_num);
    hbox_append(&mut out, den_box, dx_den, y_den);
    out.items.push(Item::Rule { x: 0.0, y: axis - t / 2.0, w: width, h: t, color: style.color });
    out
}

fn shift_item_x(it: &mut Item, dx: f32) {
    match it {
        Item::Glyph { x, .. } => *x += dx,
        Item::Rule { x, .. } => *x += dx,
    }
}

/// 二项式系数 \binom{n}{k}：分子分母堆叠（无分数线），外包随高度伸缩的圆括号
fn layout_binom(num: &Node, den: &Node, font: &Font, style: Style) -> LayoutBox {
    let c = &font.consts;
    let sz = style.size;
    let child_size = if style.display { sz } else { sz * c.script_scale };
    let num_style = Style { display: false, size: child_size, cramped: style.cramped, ..style };
    let den_style = Style { display: false, size: child_size, cramped: true, ..style };
    let num_box = layout(num, font, num_style);
    let den_box = layout(den, font, den_style);

    let axis = c.axis_height * sz;
    let gap = 0.16 * sz;
    let shift_n = (if style.display { c.frac_num_display_shift_up } else { c.frac_num_shift_up }) * sz;
    let shift_d = (if style.display { c.frac_den_display_shift_down } else { c.frac_den_shift_down }) * sz;
    let y_num = shift_n.max(axis + gap + num_box.descent);
    let y_den = (-shift_d).min(axis - gap - den_box.ascent);

    let body_w = num_box.width.max(den_box.width).max(0.34 * sz);
    let mut ascent = (y_num + num_box.ascent).max(axis);
    let mut descent = (-(y_den - den_box.descent)).max(-axis);
    let target_h = (ascent + descent).max(1.05 * sz);

    let mut out = LayoutBox::default();
    let mut x = 0.0f32;
    if let Some((adv, items, a, d)) = stretchy_delim("(", target_h, axis, font, sz, style.color) {
        out.items.extend(items);
        x += adv;
        ascent = ascent.max(a);
        descent = descent.max(d);
    }
    let dx_num = x + (body_w - num_box.width) / 2.0;
    let dx_den = x + (body_w - den_box.width) / 2.0;
    out.push_slot(SlotKind::FracNum, &num_box, dx_num, y_num);
    out.push_slot(SlotKind::FracDen, &den_box, dx_den, y_den);
    hbox_append(&mut out, num_box, dx_num, y_num);
    hbox_append(&mut out, den_box, dx_den, y_den);
    x += body_w;
    if let Some((adv, items, a, d)) = stretchy_delim(")", target_h, axis, font, sz, style.color) {
        for mut it in items {
            shift_item_x(&mut it, x);
            out.items.push(it);
        }
        x += adv;
        ascent = ascent.max(a);
        descent = descent.max(d);
    }
    out.width = x;
    out.ascent = ascent;
    out.descent = descent;
    out
}

/// 箭头结构：\overrightarrow 等（箭头在 base 上方）与 \xrightarrow[below]{above}（标注式，箭头居中于数学轴）
fn layout_arrow(base: &Node, above: Option<&Node>, below: Option<&Node>, left: bool, font: &Font, style: Style) -> LayoutBox {
    let c = &font.consts;
    let sz = style.size;
    let script = c.script_scale;
    let base_box = layout(base, font, style);
    let above_box = above.map(|n| layout(n, font, Style { display: false, size: sz * script, cramped: false, ..style }));
    let below_box = below.map(|n| layout(n, font, Style { display: false, size: sz * script, cramped: true, ..style }));
    let has_labels = above_box.is_some() || below_box.is_some();
    let base_is_empty = matches!(base, Node::Row(v) if v.is_empty());
    let show_base_slot = !base_is_empty || !has_labels;

    let label_w = above_box.as_ref().map_or(0.0, |b| b.width).max(below_box.as_ref().map_or(0.0, |b| b.width));
    let content_w = base_box.width.max(label_w);
    let w = content_w.max(0.95 * sz);

    // 长箭头用 ⟶/⟵，短箭头用 →/←；仍不够宽则水平缩放拉伸到所需宽度
    let long = w > 1.55 * sz;
    let ch = match (left, long) {
        (false, false) => '→',
        (true, false) => '←',
        (false, true) => '⟶',
        (true, true) => '⟵',
    };
    let gid = font.glyph(ch, false).unwrap_or(GlyphId(0));
    let (gx0, gy0, gx1, gy1) = font.bbox_em(gid).unwrap_or((0.0, -0.05, 0.9, 0.5));
    let adv = font.advance_em(gid).max(0.2) * sz;
    let sx = (w / adv).max(0.6);
    let arrow_item_x = (w - (gx1 - gx0) * sz * sx) * 0.5 - gx0 * sz * sx;

    let mut out = LayoutBox::default();
    let mut ascent: f32;
    let mut descent: f32;
    let yb_arrow;
    if !has_labels {
        // \overrightarrow{X}：箭头压在 base 上方
        let gap = 0.12 * sz;
        let yb = base_box.ascent + gap - gy0 * sz;
        yb_arrow = yb;
        out.items.push(Item::Glyph { gid: gid.0, x: arrow_item_x, y: yb, size: sz, sx, color: style.color });
        ascent = (yb + gy1 * sz).max(base_box.ascent);
        descent = base_box.descent;
    } else {
        // \xrightarrow[below]{above}：箭头竖直居中于数学轴
        let axis = c.axis_height * sz;
        let yb = axis - (gy0 + gy1) * 0.5 * sz;
        yb_arrow = yb;
        out.items.push(Item::Glyph { gid: gid.0, x: arrow_item_x, y: yb, size: sz, sx, color: style.color });
        let arrow_top = yb + gy1 * sz;
        let arrow_bottom = yb + gy0 * sz;
        ascent = arrow_top.max(base_box.ascent);
        descent = base_box.descent.max(-arrow_bottom);
    }

    if show_base_slot {
        let dx = (w - base_box.width) / 2.0;
        out.push_slot(SlotKind::ArrowBase, &base_box, dx, 0.0);
        hbox_append(&mut out, base_box.clone(), dx, 0.0);
    }
    if let Some(ab) = above_box {
        let arrow_top = yb_arrow + gy1 * sz;
        let dy = arrow_top + 0.14 * sz + ab.descent;
        let dx = (w - ab.width) / 2.0;
        let a_asc = ab.ascent;
        ascent = ascent.max(dy + a_asc);
        out.push_slot(SlotKind::ArrowAbove, &ab, dx, dy);
        hbox_append(&mut out, ab, dx, dy);
    }
    if let Some(bb) = below_box {
        let arrow_bottom = yb_arrow + gy0 * sz;
        let dy = arrow_bottom - 0.14 * sz - bb.ascent;
        let dx = (w - bb.width) / 2.0;
        descent = descent.max(-(dy - bb.descent));
        out.push_slot(SlotKind::ArrowBelow, &bb, dx, dy);
        hbox_append(&mut out, bb, dx, dy);
    }
    out.width = w;
    out.ascent = ascent;
    out.descent = descent;
    out
}

/// 单字形基的顶部重音附着点（来自 MATH topAccentAttachment）
fn single_glyph_attach(base: &Node, font: &Font) -> Option<f32> {
    if let Node::Sym(s) = base {
        let mut it = s.chars();
        let ch = it.next()?;
        if it.next().is_some() {
            return None;
        }
        let ch = match ch {
            '-' => '−',
            '*' => '∗',
            _ => ch,
        };
        let g = font.glyph(ch, is_italic_char(ch))?;
        return font.top_accent_attachment_em(g);
    }
    None
}

/// 重音：组合重音符（U+0302 等）吸附到基字符顶部；\widehat/\widetilde 用水平变体并拉宽到基宽
fn layout_accent(base: &Node, kind: AccentKind, font: &Font, style: Style) -> LayoutBox {
    let sz = style.size;
    let base_box = layout(base, font, style);
    let Some(base_gid) = font.glyph(kind.mark(), false) else {
        return base_box;
    };
    let base_w = base_box.width.max(0.35 * sz);
    let dx_base = (base_w - base_box.width) * 0.5;
    let attach_x = if kind.is_wide() {
        dx_base + base_box.width * 0.5
    } else {
        dx_base + single_glyph_attach(base, font).unwrap_or(base_box.width * 0.5)
    };
    let (mgid, sx) = if kind.is_wide() {
        let target = (base_box.width.max(0.30 * sz) + 0.10 * sz).max(0.45 * sz);
        let (vg, _vw) = font.horizontal_variant(base_gid, target / sz * 0.85);
        let adv = font.advance_em(vg).max(0.05) * sz;
        (vg, (target / adv).clamp(0.6, 4.5))
    } else {
        (base_gid, 1.0)
    };
    let (gx0, gy0, gx1, gy1) = font.bbox_em(mgid).unwrap_or((0.0, 0.55, 0.6, 0.72));
    let ink_w = (gx1 - gx0) * sz * sx;
    let item_x = attach_x - ink_w * 0.5 - gx0 * sz * sx;
    let gap = if kind.is_wide() { 0.04 * sz } else { 0.06 * sz };
    let yb = base_box.ascent + gap - gy0 * sz;
    let ink_right = item_x + gx1 * sz * sx;
    let mut out = LayoutBox::default();
    out.width = base_w.max(ink_right);
    out.ascent = base_box.ascent.max(yb + gy1 * sz);
    out.descent = base_box.descent;
    out.push_slot(SlotKind::DecorBase, &base_box, dx_base, 0.0);
    hbox_append(&mut out, base_box, dx_base, 0.0);
    out.items.push(Item::Glyph { gid: mgid.0, x: item_x, y: yb, size: sz, sx, color: style.color });
    out
}

/// \overline / \underline：宽度跟随内容、上下留 gap 的实心线
fn layout_overline(base: &Node, under: bool, font: &Font, style: Style) -> LayoutBox {
    let c = &font.consts;
    let sz = style.size;
    let base_box = layout(base, font, style);
    let t = (if under { c.underbar_rule_thickness } else { c.overbar_rule_thickness }) * sz;
    let gap = (if under { c.underbar_vertical_gap } else { c.overbar_vertical_gap }) * sz;
    let w = base_box.width.max(0.45 * sz);
    let dx_base = (w - base_box.width) * 0.5;
    let mut out = LayoutBox::default();
    out.push_slot(SlotKind::DecorBase, &base_box, dx_base, 0.0);
    hbox_append(&mut out, base_box.clone(), dx_base, 0.0);
    out.width = w;
    if under {
        let top = -(base_box.descent + gap);
        out.items.push(Item::Rule { x: 0.0, y: top - t, w, h: t, color: style.color });
        out.ascent = base_box.ascent;
        out.descent = base_box.descent.max(-(top - t));
    } else {
        let bottom = base_box.ascent + gap;
        out.items.push(Item::Rule { x: 0.0, y: bottom, w, h: t, color: style.color });
        out.ascent = (bottom + t).max(base_box.ascent);
        out.descent = base_box.descent;
    }
    out
}

/// \overbrace / \underbrace：水平变体花括号（⏞/⏟）套在内容外侧，外侧可挂 script 标注
fn layout_brace(base: &Node, label: Option<&Node>, over: bool, font: &Font, style: Style) -> LayoutBox {
    let c = &font.consts;
    let sz = style.size;
    let script = c.script_scale;
    let base_box = layout(base, font, style);
    let label_box = label.map(|n| layout(n, font, Style { display: false, size: sz * script, cramped: !over, ..style }));
    let needed_w = base_box.width.max(label_box.as_ref().map_or(0.0, |b| b.width)).max(0.55 * sz);
    let ch = if over { '\u{23DE}' } else { '\u{23DF}' };
    let g0 = font.glyph(ch, false).unwrap_or(GlyphId(0));
    let (vg, _vw) = font.horizontal_variant(g0, needed_w / sz * 0.8);
    let adv = font.advance_em(vg).max(0.1) * sz;
    let (gx0, gy0, gx1, gy1) = font.bbox_em(vg).unwrap_or((0.0, 0.0, 1.0, 0.4));
    let sx = (needed_w / adv).clamp(0.65, 6.0);
    let w = needed_w;
    let ink_w = (gx1 - gx0) * sz * sx;
    let gx_item = (w - ink_w) * 0.5 - gx0 * sz * sx;
    let gap = 0.12 * sz;

    let mut out = LayoutBox::default();
    let mut ascent;
    let mut descent;
    if over {
        let yb = base_box.ascent + gap - gy0 * sz;
        let brace_top = yb + gy1 * sz;
        out.items.push(Item::Glyph { gid: vg.0, x: gx_item, y: yb, size: sz, sx, color: style.color });
        ascent = brace_top.max(base_box.ascent);
        descent = base_box.descent;
        if let Some(lb) = &label_box {
            let dy = brace_top + 0.10 * sz + lb.descent;
            let dx = (w - lb.width) / 2.0;
            ascent = ascent.max(dy + lb.ascent);
            out.push_slot(SlotKind::BraceLabel, lb, dx, dy);
            hbox_append(&mut out, lb.clone(), dx, dy);
        }
    } else {
        let yb = -(base_box.descent + gap) - gy1 * sz;
        let brace_bottom = yb + gy0 * sz;
        out.items.push(Item::Glyph { gid: vg.0, x: gx_item, y: yb, size: sz, sx, color: style.color });
        ascent = base_box.ascent;
        descent = base_box.descent.max(-brace_bottom);
        if let Some(lb) = &label_box {
            let dy = brace_bottom - 0.10 * sz - lb.ascent;
            let dx = (w - lb.width) / 2.0;
            descent = descent.max(-(dy - lb.descent));
            out.push_slot(SlotKind::BraceLabel, lb, dx, dy);
            hbox_append(&mut out, lb.clone(), dx, dy);
        }
    }
    let dx_base = (w - base_box.width) / 2.0;
    out.push_slot(SlotKind::DecorBase, &base_box, dx_base, 0.0);
    hbox_append(&mut out, base_box, dx_base, 0.0);
    out.width = w;
    out.ascent = ascent;
    out.descent = descent;
    out
}

/// 左侧上下标：{}^{sup}_{sub} base（同位素/张量写法）；左上/左下为 script 字号
fn layout_prescript(base: &Node, sub: Option<&Node>, sup: Option<&Node>, font: &Font, style: Style) -> LayoutBox {
    let c = &font.consts;
    let sz = style.size;
    let ssz = sz * c.script_scale;
    let base_box = layout(base, font, style);
    let sup_box = sup.map(|n| layout(n, font, Style { display: false, size: ssz, cramped: false, ..style }));
    let sub_box = sub.map(|n| layout(n, font, Style { display: false, size: ssz, cramped: true, ..style }));
    let pre_w = sup_box.as_ref().map_or(0.0, |b| b.width).max(sub_box.as_ref().map_or(0.0, |b| b.width));
    let gap = 0.04 * sz;
    let base_dx = pre_w + gap;
    let base_w = base_box.width.max(0.35 * sz);
    let mut out = LayoutBox::default();
    let mut ascent = base_box.ascent;
    let mut descent = base_box.descent;
    if let Some(sb) = &sup_box {
        let dy = (base_box.ascent + 0.04 * sz - sb.ascent).max(0.18 * sz);
        let dx = pre_w - sb.width;
        ascent = ascent.max(dy + sb.ascent);
        out.push_slot(SlotKind::PreSup, sb, dx, dy);
        hbox_append(&mut out, sb.clone(), dx, dy);
    }
    if let Some(sb) = &sub_box {
        let dy = -(base_box.descent + 0.06 * sz) - sb.ascent;
        let dx = pre_w - sb.width;
        descent = descent.max(-(dy - sb.descent));
        out.push_slot(SlotKind::PreSub, sb, dx, dy);
        hbox_append(&mut out, sb.clone(), dx, dy);
    }
    out.push_slot(SlotKind::PreBase, &base_box, base_dx, 0.0);
    hbox_append(&mut out, base_box, base_dx, 0.0);
    out.width = base_dx + base_w;
    out.ascent = ascent;
    out.descent = descent;
    out
}

fn layout_sqrt(radicand: &Node, degree: Option<&Node>, font: &Font, style: Style) -> LayoutBox {
    let c = &font.consts;
    let sz = style.size;
    let rad_style = Style { display: false, size: sz, cramped: true, ..style };
    let rad = layout(radicand, font, rad_style);

    let gap = (if style.display { c.radical_display_vertical_gap } else { c.radical_vertical_gap }) * sz;
    let t = c.radical_rule_thickness * sz;
    let extra = c.radical_extra_ascender * sz;

    // 根号符号随内容高度选尺寸变体
    let base_gid = font.glyph('√', false).unwrap_or(GlyphId(0));
    let needed = rad.ascent + rad.descent + 2.0 * gap + t + extra;
    let (vgid, _vh) = font.vertical_variant(base_gid, needed / sz);
    let (x0, y0, x1, y1) = font.bbox_em(vgid).unwrap_or((0.0, -0.2, 0.6, 0.8));
    let mut g_size = sz;
    let mut g_h = (y1 - y0) * g_size;
    let mut g_top_target = rad.ascent + gap + t + 0.06 * sz;
    let want_h = g_top_target - (-rad.descent + 0.06 * sz);
    if g_h < want_h {
        // 变体不够高：纵向拉伸（后续用 variant assembly 取代）
        g_size = sz * (want_h / g_h);
        g_h = want_h;
    }
    let top = g_top_target;
    let g_base_y = top - y1 * g_size; // 字形基线相对主基线
    let glyph_bottom = g_base_y + y0 * g_size;
    let glyph_w = x1 * g_size;
    let rad_x = (glyph_w - 0.03 * sz).max(0.0);

    let mut out = LayoutBox::default();
    let bar_y = rad.ascent + gap; // 线底
    let rad_w = rad.width;
    let rad_desc = rad.descent;
    let bar_w = rad_x + rad_w + 0.12 * sz;
    out.items.push(Item::Glyph { gid: vgid.0, x: 0.0, y: g_base_y, size: g_size, sx: 1.0, color: style.color });
    out.items.push(Item::Rule { x: rad_x, y: bar_y, w: rad_w + 0.12 * sz, h: t, color: style.color });
    out.push_slot(SlotKind::SqrtRad, &rad, rad_x, 0.0);
    hbox_append(&mut out, rad, rad_x, 0.0);

    let mut ascent = (bar_y + t).max(top);
    let mut descent = rad_desc.max(-glyph_bottom);

    // 次数（√[n]）：小字号放在左上
    if let Some(deg) = degree {
        let dsize = sz * c.script_scale * 0.85;
        let dbox = layout(deg, font, Style { display: false, size: dsize, cramped: true, ..style });
        let dx = 0.10 * sz;
        // 次数小字：基线略低于根号横线顶，紧贴根号钩子左上
        let dy = bar_y + t - 0.55 * dsize;
        let dasc = dbox.ascent;
        out.push_slot(SlotKind::SqrtDeg, &dbox, dx, dy);
        hbox_append(&mut out, dbox, dx, dy);
        ascent = ascent.max(dy + dasc);
    }
    out.ascent = ascent;
    out.descent = descent;
    out.width = bar_w.max(rad_x + rad_w + 0.12 * sz);
    out
}

fn is_limit_op(base: &Node) -> bool {
    match base {
        Node::Sym(s) => matches!(s.as_str(), "∑" | "∏" | "∐" | "⋃" | "⋂" | "⋁" | "⋀"),
        Node::Upright(s) => matches!(s.as_str(), "lim" | "max" | "min" | "sup" | "inf" | "det" | "gcd" | "Pr"),
        _ => false,
    }
}

fn layout_script(base: &Node, sub: Option<&Node>, sup: Option<&Node>, font: &Font, style: Style) -> LayoutBox {
    let c = &font.consts;
    let sz = style.size;
    let base_box = layout(base, font, style);
    let script_size = sz * c.script_scale;

    // 大型运算符 / lim 类：display 下把上下限放在正上方/正下方
    if style.display && is_limit_op(base) {
        let sup_box = sup.map(|n| layout(n, font, Style { display: false, size: script_size, cramped: false, ..style }));
        let sub_box = sub.map(|n| layout(n, font, Style { display: false, size: script_size, cramped: true, ..style }));
        let width = [
            base_box.width,
            sup_box.as_ref().map_or(0.0, |b| b.width),
            sub_box.as_ref().map_or(0.0, |b| b.width),
        ]
        .into_iter()
        .fold(0.0f32, f32::max);

        let mut out = LayoutBox::default();
        let base_dx = (width - base_box.width) / 2.0;
        hbox_append(&mut out, base_box.clone(), base_dx, 0.0);
        out.push_slot(SlotKind::ScriptBase, &base_box, base_dx, 0.0);
        let gap_up = c.upper_limit_gap_min * sz;
        let gap_lo = c.lower_limit_gap_min * sz;
        let mut ascent = base_box.ascent;
        let mut descent = base_box.descent;
        if let Some(sb) = sup_box {
            let dy = (base_box.ascent + gap_up + sb.descent).max(c.upper_limit_baseline_rise_min * sz);
            let dx = (width - sb.width) / 2.0;
            ascent = ascent.max(dy + sb.ascent);
            out.push_slot(SlotKind::ScriptSup, &sb, dx, dy);
            hbox_append(&mut out, sb, dx, dy);
        }
        if let Some(sb) = sub_box {
            let dy = (-(base_box.descent + gap_lo + sb.ascent)).min(-c.lower_limit_baseline_drop_min * sz);
            let dx = (width - sb.width) / 2.0;
            descent = descent.max(-(dy - sb.descent));
            out.push_slot(SlotKind::ScriptSub, &sb, dx, dy);
            hbox_append(&mut out, sb, dx, dy);
        }
        out.width = width;
        out.ascent = ascent;
        out.descent = descent;
        return out;
    }

    let sup_box = sup.map(|n| layout(n, font, Style { display: false, size: script_size, cramped: true, ..style }));
    let sub_box = sub.map(|n| layout(n, font, Style { display: false, size: script_size, cramped: false, ..style }));

    // 普通侧上下标：按 OpenType MATH / TeX 规则，允许上下标与 base 在垂直方向重叠。
    // 上标：基础抬升 SuperscriptShiftUp（cramped 用 Cramped 版）；base 高时上标基线最多下沉
    //   SuperscriptBaselineDropMax（相对 base 顶）；上标底不低于 SuperscriptBottomMin。
    // 下标：基础下沉 SubscriptShiftDown；base 有 descender 时下标基线至少再下沉
    //   SubscriptBaselineDropMin（相对 base 底）；下标顶不高于 SubscriptTopMax。
    // 旧实现对 script 强制夹在 base 包围盒外（+0.08em 间隙），导致下标整枚沉到基线下、
    // 上标悬在 base 顶之上，行内公式高度虚高、w:position 下移过多。
    let mut y_sup = if style.cramped {
        c.sup_shift_up_cramped * sz
    } else {
        c.sup_shift_up * sz
    };
    let mut y_sub = -c.sub_shift_down * sz;
    if let Some(sb) = &sup_box {
        y_sup = y_sup
            .max(base_box.ascent - c.sup_baseline_drop_max * sz)
            .max(c.sup_bottom_min * sz + sb.descent);
    }
    if let Some(sb) = &sub_box {
        y_sub = y_sub
            .min(-(base_box.descent + c.sub_baseline_drop_min * sz))
            .min(c.sub_top_max * sz - sb.ascent);
    }
    if let (Some(sup_b), Some(sub_b)) = (&sup_box, &sub_box) {
        let gap = (y_sup - sup_b.descent) - (y_sub + sub_b.ascent);
        let need = c.sub_sup_gap_min * sz;
        if gap < need {
            let extra = (need - gap) / 2.0;
            y_sup += extra;
            y_sub -= extra;
        }
    }

    let mut out = LayoutBox::default();
    hbox_append(&mut out, base_box.clone(), 0.0, 0.0);
    out.push_slot(SlotKind::ScriptBase, &base_box, 0.0, 0.0);
    let script_w = sup_box.as_ref().map_or(0.0, |b| b.width).max(sub_box.as_ref().map_or(0.0, |b| b.width));
    let sx = base_box.width + 0.02 * sz;
    let mut ascent = base_box.ascent;
    let mut descent = base_box.descent;
    if let Some(sb) = sup_box {
        ascent = ascent.max(y_sup + sb.ascent);
        out.push_slot(SlotKind::ScriptSup, &sb, sx, y_sup);
        hbox_append(&mut out, sb, sx, y_sup);
    }
    if let Some(sb) = sub_box {
        descent = descent.max(-(y_sub - sb.descent));
        out.push_slot(SlotKind::ScriptSub, &sb, sx, y_sub);
        hbox_append(&mut out, sb, sx, y_sub);
    }
    let _ = script_w;
    out.width = base_box.width + script_w + 0.03 * sz;
    out.ascent = ascent;
    out.descent = descent;
    out
}

fn layout_delim(left: &str, right: &str, inner: &Node, font: &Font, style: Style) -> LayoutBox {
    let c = &font.consts;
    let sz = style.size;
    let inner_box = layout(inner, font, style);
    let axis = c.axis_height * sz;
    let needed = inner_box.ascent + inner_box.descent;
    // 高度至少覆盖内容，且不小于 1.2em 的基础括号观感
    let target_h = (needed * 0.95).max(1.0 * sz);

    let mut out = LayoutBox::default();
    let mut x = 0.0f32;
    let mut ascent = inner_box.ascent;
    let mut descent = inner_box.descent;

    let mut place = |ch: &str, out: &mut LayoutBox, x: &mut f32, ascent: &mut f32, descent: &mut f32| {
        if ch.is_empty() {
            return;
        }
        let Some(base) = font.glyph(ch.chars().next().unwrap(), false) else { return };
        let (vgid, _) = font.vertical_variant(base, target_h / sz);
        let (x0, y0, x1, y1) = font.bbox_em(vgid).unwrap_or((0.0, -0.2, 0.4, 0.8));
        let mut g_size = sz;
        let mut gh = (y1 - y0) * g_size;
        if gh < target_h {
            g_size = sz * (target_h / gh);
            gh = target_h;
        }
        // 以数学轴为中心
        let center = (y0 + y1) / 2.0 * g_size;
        let yb = axis - center;
        let w = font.advance_em(vgid) * g_size;
        let adv = if w <= 0.0 { (x1 - x0) * g_size + 0.08 * sz } else { w };
        out.items.push(Item::Glyph { gid: vgid.0, x: *x + (x0 * g_size).min(0.0), y: yb, size: g_size, sx: 1.0, color: style.color });
        *ascent = (*ascent).max(yb + y1 * g_size);
        *descent = (*descent).max(-(yb + y0 * g_size));
        *x += adv.max((x1 - x0) * g_size);
    };

    place(left, &mut out, &mut x, &mut ascent, &mut descent);
    let inner_dx = x;
    let empty_inner = matches!(inner, Node::Row(v) if v.is_empty());
    // 空内容时给内部留最小间距，避免左右括号挤在一起/占位框重叠
    let min_inner = if empty_inner { 0.6 * sz } else { 0.0 };
    let inner_w = inner_box.width.max(min_inner);
    if inner_w > inner_box.width {
        let mut ib = inner_box.clone();
        ib.width = inner_w;
        out.push_slot(SlotKind::DelimInner, &ib, inner_dx, 0.0);
    } else {
        out.push_slot(SlotKind::DelimInner, &inner_box, inner_dx, 0.0);
        hbox_append(&mut out, inner_box.clone(), inner_dx, 0.0);
    }
    x += inner_w;
    place(right, &mut out, &mut x, &mut ascent, &mut descent);

    out.width = x;
    out.ascent = ascent;
    out.descent = descent;
    out
}

/// 取一个纵向可伸缩定界符字形并定位：以数学轴 axis 为中心，高度至少 target_h。
/// 返回 (水平宽度, 字形 item 列表, ascent, descent)。
fn stretchy_delim(ch: &str, target_h: f32, axis: f32, font: &Font, sz: f32, color: Option<[u8; 3]>) -> Option<(f32, Vec<Item>, f32, f32)> {
    let c0 = ch.chars().next()?;
    let base = font.glyph(c0, false)?;
    let (vgid, _) = font.vertical_variant(base, (target_h / sz).max(0.1));
    let (x0, y0, x1, y1) = font.bbox_em(vgid)?;
    let mut g_size = sz;
    let gh = (y1 - y0) * g_size;
    if gh < target_h && gh > 0.0 {
        g_size = sz * (target_h / gh);
    }
    let center = (y0 + y1) / 2.0 * g_size;
    let yb = axis - center;
    // 水平占位必须用字形实际 advance（含左右侧留白），不能只用墨迹宽度：
    // 伸缩括号等变体的墨迹远窄于 advance，按墨迹宽度会让右括号内移/贴边裁切、与左括号不对称。
    let ink_w = (x1 - x0) * g_size;
    let adv_natural = font.advance_em(vgid) * g_size;
    let adv = if adv_natural <= 0.0 { ink_w + 0.08 * sz } else { adv_natural.max(ink_w) };
    let items = vec![Item::Glyph { gid: vgid.0, x: (x0 * g_size).min(0.0), y: yb, size: g_size, sx: 1.0, color }];
    let asc = (yb + y1 * g_size).max(0.0);
    let desc = (-(yb + y0 * g_size)).max(0.0);
    Some((adv, items, asc, desc))
}

fn layout_matrix(rows: &[Vec<Node>], left: &str, right: &str, aligned: bool, cases: bool, font: &Font, style: Style) -> LayoutBox {
    let c = &font.consts;
    let sz = style.size;
    // aligned/align/split 等「对齐环境」在行间公式里沿用外层 display 风格（否则 frac/求和号会缩成行内尺寸，
    // 与正文其它行间公式不一致）；矩阵（pmatrix 等）/ cases 仍按行内尺寸排。
    let cell_style = Style { display: aligned && style.display, size: sz, cramped: false, ..style };
    let cells: Vec<Vec<LayoutBox>> = rows
        .iter()
        .map(|r| r.iter().map(|n| layout(n, font, cell_style)).collect())
        .collect();
    let ncols = cells.iter().map(|r| r.len()).max().unwrap_or(1).max(1);
    let mut col_w = vec![0.0f32; ncols];
    for r in &cells {
        for (j, cb) in r.iter().enumerate() {
            col_w[j] = col_w[j].max(cb.width);
        }
    }
    // 列间距：cases 固定 0.95em；aligned 按「对」排布（偶数列右对齐、奇数列左对齐）：
    // 同一对内紧贴（0.10em），对与对之间留 1.1em（\quad 级），多组 & 对齐点看起来才分组清晰；
    // 普通矩阵/居中列 0.55em。
    let gap_after = |j: usize| -> f32 {
        if cases {
            0.95 * sz
        } else if aligned {
            if j % 2 == 0 { 0.10 * sz } else { 1.1 * sz }
        } else {
            0.55 * sz
        }
    };
    let row_gap = if cases { 0.3 * sz } else { 0.22 * sz };
    let nrows = cells.len();
    let mut row_asc = vec![0.0f32; nrows];
    let mut row_desc = vec![0.0f32; nrows];
    for (i, r) in cells.iter().enumerate() {
        for cb in r {
            row_asc[i] = row_asc[i].max(cb.ascent);
            row_desc[i] = row_desc[i].max(cb.descent);
        }
    }
    let total_h: f32 = row_asc.iter().zip(&row_desc).map(|(a, d)| a + d).sum::<f32>()
        + row_gap * (nrows.saturating_sub(1)) as f32;
    let total_w: f32 = col_w.iter().sum::<f32>()
        + (0..ncols.saturating_sub(1)).map(gap_after).sum::<f32>();

    let axis = c.axis_height * sz;
    let mut y_top = axis + total_h / 2.0;
    let mut body = LayoutBox::default();
    for i in 0..nrows {
        let baseline_y = y_top - row_asc[i];
        let mut col_x = 0.0f32;
        for j in 0..ncols {
            if let Some(cb) = cells[i].get(j) {
                let dx = if aligned {
                    if j % 2 == 0 {
                        col_x + col_w[j] - cb.width
                    } else {
                        col_x
                    }
                } else {
                    col_x + (col_w[j] - cb.width) / 2.0
                };
                body.push_slot(SlotKind::Cell(i, j), cb, dx, baseline_y);
                hbox_append(&mut body, cb.clone(), dx, baseline_y);
            }
            col_x += col_w[j] + if j + 1 < ncols { gap_after(j) } else { 0.0 };
        }
        y_top -= row_asc[i] + row_desc[i] + row_gap;
    }
    body.width = total_w;

    // 定界符（括号等）按整体高度居中于数学轴
    let target_h = if left.is_empty() && right.is_empty() {
        0.0
    } else if cases {
        (total_h + 0.35 * sz).max(1.4 * sz)
    } else {
        (total_h * 0.98).max(1.1 * sz)
    };
    let mut out = LayoutBox::default();
    let mut x = 0.0f32;
    let mut ascent = axis + total_h / 2.0;
    let mut descent = -(axis - total_h / 2.0);
    if let Some((adv, items, asc, desc)) = stretchy_delim(left, target_h, axis, font, sz, style.color) {
        for it in items {
            out.items.push(it);
        }
        x += adv;
        ascent = ascent.max(asc);
        descent = descent.max(desc);
    }
    for mut s in std::mem::take(&mut body.slots) {
        s.x += x;
        out.slots.push(s);
    }
    hbox_append(&mut out, body, x, 0.0);
    x += total_w;
    if let Some((adv, items, asc, desc)) = stretchy_delim(right, target_h, axis, font, sz, style.color) {
        for mut it in items {
            match &mut it {
                Item::Glyph { x: gx, .. } => *gx += x,
                Item::Rule { x: rx, .. } => *rx += x,
            }
            out.items.push(it);
        }
        x += adv;
        ascent = ascent.max(asc);
        descent = descent.max(desc);
    }
    out.width = x;
    out.ascent = ascent;
    out.descent = descent;
    out
}

fn layout_stack(base: &Node, above: Option<&Node>, below: Option<&Node>, font: &Font, style: Style) -> LayoutBox {
    let c = &font.consts;
    let sz = style.size;
    let base_box = layout(base, font, style);
    let script = c.script_scale;
    let above_box = above.map(|n| layout(n, font, Style { display: false, size: sz * script, cramped: true, ..style }));
    let below_box = below.map(|n| layout(n, font, Style { display: false, size: sz * script, cramped: true, ..style }));
    let w = base_box.width
        .max(above_box.as_ref().map(|b| b.width).unwrap_or(0.0))
        .max(below_box.as_ref().map(|b| b.width).unwrap_or(0.0));
    let mut out = LayoutBox::default();
    let dx_base = (w - base_box.width) / 2.0;
    out.push_slot(SlotKind::DecorBase, &base_box, dx_base, 0.0);
    hbox_append(&mut out, base_box.clone(), dx_base, 0.0);
    let mut ascent = base_box.ascent;
    let mut descent = base_box.descent;
    if let Some(ab) = &above_box {
        let gap = c.upper_limit_gap_min * sz;
        let dy = base_box.ascent + gap + ab.descent;
        let dx = (w - ab.width) / 2.0;
        out.push_slot(SlotKind::StackAbove, ab, dx, dy);
        hbox_append(&mut out, ab.clone(), dx, dy);
        ascent = ascent.max(dy + ab.ascent);
    }
    if let Some(bb) = &below_box {
        let gap = c.lower_limit_gap_min * sz;
        let dy = -(base_box.descent + gap + bb.ascent);
        let dx = (w - bb.width) / 2.0;
        out.push_slot(SlotKind::StackBelow, bb, dx, dy);
        hbox_append(&mut out, bb.clone(), dx, dy);
        descent = descent.max(-(dy - bb.descent));
    }
    out.width = w;
    out.ascent = ascent;
    out.descent = descent;
    out
}

fn layout_boxed(base: &Node, font: &Font, style: Style) -> LayoutBox {
    let sz = style.size;
    let base_box = layout(base, font, style);
    let pad = 0.28 * sz;
    let t = (0.04 * sz).max(0.01);
    let w = base_box.width + 2.0 * pad;
    let ascent = base_box.ascent + pad;
    let descent = base_box.descent + pad;
    let col = style.color;
    let mut out = LayoutBox::default();
    out.push_slot(SlotKind::DecorBase, &base_box, pad, 0.0);
    hbox_append(&mut out, base_box, pad, 0.0);
    // 上、下、左、右四条边框
    out.items.push(Item::Rule { x: 0.0, y: ascent - t, w, h: t, color: col });
    out.items.push(Item::Rule { x: 0.0, y: -descent, w, h: t, color: col });
    out.items.push(Item::Rule { x: 0.0, y: -descent, w: t, h: ascent + descent, color: col });
    out.items.push(Item::Rule { x: w - t, y: -descent, w: t, h: ascent + descent, color: col });
    out.width = w;
    out.ascent = ascent;
    out.descent = descent;
    out
}

fn layout_phantom(base: &Node, font: &Font, style: Style) -> LayoutBox {
    let mut b = layout(base, font, style);
    b.items.clear();
    b.slots.clear();
    b
}

fn layout_bigdelim(ch: &str, level: u8, font: &Font, style: Style) -> LayoutBox {
    let fac = [1.2f32, 1.8, 2.4, 3.0][level.min(3) as usize];
    let Some(c) = ch.chars().next() else {
        return LayoutBox::default();
    };
    let Some(gid) = font.glyph(c, false) else {
        return LayoutBox::default();
    };
    let sz = style.size;
    let size = sz * fac;
    let axis = font.consts.axis_height * sz;
    let (x0, y0, x1, y1) = font.bbox_em(gid).unwrap_or((0.0, -0.25, 0.4, 0.75));
    let cy = (y0 + y1) / 2.0 * size;
    let yb = axis - cy;
    let adv = font.advance_em(gid) * size;
    let mut out = LayoutBox::default();
    out.items.push(Item::Glyph { gid: gid.0, x: 0.0, y: yb, size, sx: 1.0, color: style.color });
    out.width = adv.max((x1 - x0) * size);
    out.ascent = (yb + y1 * size).max(0.0);
    out.descent = (-(yb + y0 * size)).max(0.0);
    out
}

fn layout_multline(rows: &[Vec<Node>], font: &Font, style: Style) -> LayoutBox {
    let sz = style.size;
    // 多行公式每行沿用当前 display 风格（multline / 自动断行的行间公式里大运算符仍是行间尺寸）
    let cell_style = Style { size: sz, cramped: false, ..style };
    let boxes: Vec<LayoutBox> = rows
        .iter()
        .map(|r| layout(&Node::Row(r.clone()), font, cell_style))
        .collect();
    let w = boxes.iter().map(|b| b.width).fold(0.0f32, f32::max);
    let row_gap = 0.3 * sz;
    let n = boxes.len();
    let mut out = LayoutBox::default();
    let mut baseline = 0.0f32;
    let mut ascent = 0.0f32;
    let mut descent = 0.0f32;
    for (i, b) in boxes.iter().enumerate() {
        if i > 0 {
            baseline -= boxes[i - 1].descent + row_gap + b.ascent;
        }
        let dx = if n <= 1 || i == 0 {
            0.0
        } else if i + 1 == n {
            w - b.width
        } else {
            (w - b.width) / 2.0
        };
        out.push_slot(SlotKind::Cell(i, 0), b, dx, baseline);
        hbox_append(&mut out, b.clone(), dx, baseline);
        ascent = ascent.max(baseline + b.ascent);
        descent = descent.max(-(baseline - b.descent));
    }
    out.width = w;
    out.ascent = ascent;
    out.descent = descent;
    out
}

/// 长行间公式自动断行：把顶层 `Row` 按最大宽度 `max_width_em`（em）贪心折行，优先在关系符/二元运算符后断开
/// （TeX 习惯：`a = b + c` 断成 `a =` / `b + c`）；折成 `Node::Multline`（首行左、中间居中、末行右）。
/// 不超宽、不是 Row、或只有 1 项/只折出 1 行时原样返回。调用方随后照常 layout/render 即可。
pub fn wrap_display(node: &Node, font: &Font, max_width_em: f32) -> Node {
    let items = match node {
        Node::Row(v) => v,
        _ => return node.clone(),
    };
    if items.len() < 2 || !(max_width_em > 0.0) {
        return node.clone();
    }
    let style = Style::root(true);
    let widths: Vec<f32> = items.iter().map(|it| layout(it, font, style).width).collect();
    // 原子间距类别（与 layout_row 一致：开头/运算符后的 Bin 按 Ord）
    let base_cls: Vec<Class> = items.iter().map(class_of).collect();
    let mut cls = base_cls.clone();
    for i in 0..cls.len() {
        if cls[i] == Class::Bin {
            let unary = if i == 0 {
                true
            } else {
                matches!(base_cls[i - 1], Class::Bin | Class::Op | Class::Rel | Class::Open | Class::Punct)
            };
            if unary {
                cls[i] = Class::Ord;
            }
        }
    }
    let mut lines: Vec<Vec<usize>> = Vec::new();
    let mut start = 0usize;
    while start < items.len() {
        let mut end = start;
        let mut w = 0.0f32;
        let mut i = start;
        while i < items.len() {
            // inter_space 返回 mu（1/18 em），换算成 em
            let sp = if i == start { 0.0 } else { inter_space(cls[i - 1], cls[i]) / 18.0 * style.size };
            let add = sp + widths[i];
            if i > start && w + add > max_width_em {
                break;
            }
            w += add;
            end = i;
            i += 1;
        }
        if i < items.len() {
            // 在已容纳的 [start..=end] 里找最后一个关系符/二元运算符，断在其后
            let mut last = end; // 找不到时硬断在最后一项
            for k in (start..=end).rev() {
                if cls[k] == Class::Rel || cls[k] == Class::Bin {
                    last = k;
                    break;
                }
            }
            lines.push((start..=last).collect());
            start = last + 1;
        } else {
            lines.push((start..=end).collect());
            break;
        }
    }
    if lines.len() <= 1 {
        return node.clone();
    }
    let rows: Vec<Vec<Node>> = lines
        .into_iter()
        .map(|idx| vec![Node::Row(idx.into_iter().map(|j| items[j].clone()).collect())])
        .collect();
    Node::Multline { rows }
}

/// 带编号公式：正文照常排版，右侧间隔 1em 画编号（默认加圆括号，\tag* 不加）
fn layout_tagged(body: &Node, tag: &str, star: bool, font: &Font, style: Style) -> LayoutBox {
    let sz = style.size;
    let body_box = layout(body, font, Style { display: style.display, ..style });
    let text = if star { tag.to_string() } else { format!("({})", tag) };
    let tag_box = layout(&Node::Text(text), font, Style { display: false, size: sz, cramped: false, ..style });
    let gap = 1.0 * sz;
    let dx_tag = body_box.width + gap;
    let mut out = LayoutBox::default();
    out.push_slot(SlotKind::DecorBase, &body_box, 0.0, 0.0);
    hbox_append(&mut out, body_box.clone(), 0.0, 0.0);
    hbox_append(&mut out, tag_box.clone(), dx_tag, 0.0);
    out.width = dx_tag + tag_box.width;
    out.ascent = body_box.ascent.max(tag_box.ascent);
    out.descent = body_box.descent.max(tag_box.descent);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stretchy_delim_advance_uses_glyph_advance() {
        // 回归：曾用墨迹宽度 (x1-x0) 当作括号 advance，导致 \binom/矩阵的右括号内移、偏右/裁切
        let font = Font::default_math();
        let (adv, items, _, _) = stretchy_delim("(", 1.3, 0.25, &font, 1.0, None).expect("paren");
        let Item::Glyph { gid, size, .. } = items[0] else { panic!("glyph item") };
        let natural = font.advance_em(GlyphId(gid)) * size;
        assert!(natural > 0.0);
        assert!((adv - natural.max(0.0)).abs() < 1e-4, "adv={adv} natural={natural}");
        assert!(adv >= 0.40, "advance should include side bearings, got {adv}");
        let (adv_r, _, _, _) = stretchy_delim(")", 1.3, 0.25, &font, 1.0, None).expect("paren");
        assert!((adv - adv_r).abs() < 1e-4, "left/right advances differ: {adv} vs {adv_r}");
    }
}
