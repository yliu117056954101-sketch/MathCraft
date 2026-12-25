//! 结构化编辑内核自测：模板插入、导航、退格、LaTeX 往返、光标几何/命中。

use eqx::ast::Node;
use eqx::edit::{self, Cursor, Template};
use eqx::font::Font;
use eqx::latex::parse_latex;
use eqx::layout::{layout, Style};

fn main() {
    // 1) 从零拼一个求根公式：分式模板 + 根式模板 + 上下标
    let mut root = Node::Row(vec![]);
    let mut cur = Cursor::default();
    edit::insert_template(&mut root, &mut cur, Template::Frac);
    // 光标应在分子：输入 -b
    for ch in ["-", "b"] {
        edit::insert_symbol(&mut root, &mut cur, ch);
    }
    // 右移出分子：应该回到父行、位于分式之后？先看右移到行尾：光标在分子末尾，右移上升至分式之后?
    // 这里测试：上/下移动：从分子 ↓ 到分母
    assert!(edit::move_down(&root, &mut cur), "frac num -> den");
    // 分母：输入 2a
    for ch in ["2", "a"] {
        edit::insert_symbol(&mut root, &mut cur, ch);
    }
    let tex = edit::to_latex(&root);
    println!("step1: {tex}");
    assert_eq!(tex, "\\frac{-b}{2a}");

    // 2) 再在根号里做嵌套：把 root 设为解析出来的式子，点击命中分母
    let mut root = parse_latex("x=\\frac{-b\\pm\\sqrt{b^{2}-4ac}}{2a}");
    let font = Font::shared_math();
    let style = Style::root(true);
    let lb = layout(&root, font, style);
    println!("layout: w={:.2} asc={:.2} desc={:.2} slots={}", lb.width, lb.ascent, lb.descent, lb.slots.len());

    // 命中分子偏右位置（应进分子行）
    let cur = edit::hit(&root, font, style, lb.width * 0.35, lb.ascent * 0.55);
    println!("hit path={:?} off={}", cur.path, cur.offset);
    let g = edit::cursor_geom(&root, &cur, font, style);
    println!("caret: x0={:.2} x1={:.2} top={:.2} bottom={:.2}", g.x0, g.x1, g.top, g.bottom);

    // 3) 在根号里的分子上做模板：新建一个公式，输入 f(x)= 然后分母模板
    let mut root = parse_latex("f(x)=");
    let mut cur = Cursor { path: vec![], offset: 5 };
    edit::insert_template(&mut root, &mut cur, Template::SqrtDeg);
    edit::insert_symbol(&mut root, &mut cur, "3");
    // 从次数槽移动到被开方：↓
    assert!(edit::move_down(&root, &mut cur));
    edit::insert_symbol(&mut root, &mut cur, "x");
    edit::insert_template(&mut root, &mut cur, Template::Sup);
    edit::insert_symbol(&mut root, &mut cur, "2");
    let tex = edit::to_latex(&root);
    println!("step3: {tex}");
    assert_eq!(tex, "f(x)=\\sqrt[3]{x^{2}}");

    // 4) 求和模板 + 上下限
    let mut root = Node::Row(vec![]);
    let mut cur = Cursor::default();
    edit::insert_template(&mut root, &mut cur, Template::Sum);
    edit::insert_symbol(&mut root, &mut cur, "n");
    // 光标现在在下限；右移出到父行（求和之后）
    edit::ascend(&root, &mut cur, true);
    edit::insert_symbol(&mut root, &mut cur, "a");
    edit::insert_symbol(&mut root, &mut cur, "n");
    let tex = edit::to_latex(&root);
    println!("step4: {tex}");
    assert_eq!(tex, "\\sum _{n}an");

    // 5) 往返一致性：常用公式 to_latex(parse(s)) 再 parse 再 to_latex 稳定
    for s in [
        "x=\\frac{-b\\pm\\sqrt{b^{2}-4ac}}{2a}",
        "\\int_{-\\infty}^{\\infty}e^{-x^{2}}\\,dx=\\sqrt{\\pi}",
        "f(x)=\\begin{cases} x^{2} & x\\geq 0 \\\\ -x & x<0 \\end{cases}",
        "\\begin{pmatrix} a & b \\\\ c & d \\end{pmatrix}",
        "\\lim_{x \\to 0}\\frac{\\sin x}{x}=1",
        "e^{i\\pi}+1=0",
    ] {
        let a = parse_latex(s);
        let t1 = edit::to_latex(&a);
        let b = parse_latex(&t1);
        let t2 = edit::to_latex(&b);
        assert_eq!(t1, t2, "roundtrip unstable:\n  in: {s}\n  t1: {t1}\n  t2: {t2}");
        println!("rt ok: {t1}");
    }

    // 6) 退格：删空槽结构
    let mut root = parse_latex("a");
    let mut cur = Cursor { path: vec![], offset: 1 };
    edit::insert_template(&mut root, &mut cur, Template::Frac);
    let tex = edit::to_latex(&root);
    println!("before bs: {tex}");
    assert_eq!(tex, "a\\frac{}{}");
    assert!(edit::backspace(&mut root, &mut cur)); // 删空分式
    let tex = edit::to_latex(&root);
    println!("after bs: {tex}");
    assert_eq!(tex, "a");
    assert_eq!(cur.offset, 1);
    // 7) 退格在“非空槽的槽首”不再越界跳出（之前会跑到结构外，再退格就整块删掉）
    let mut root = parse_latex("x=\\frac{-b}{2a}");
    let mut cur = Cursor { path: vec![], offset: 0 };
    let c0 = edit::hit(&root, font, style, 1.95 + 0.3, 0.25 + 0.45); // 分子区域
    cur = c0.clone();
    assert!(cur.path.iter().any(|k| matches!(k, eqx::layout::SlotKind::FracNum)), "hit should be in numerator: {:?}", cur.path);
    cur.offset = 0;
    let before = edit::to_latex(&root);
    assert!(!edit::backspace(&mut root, &mut cur), "backspace at non-empty slot start must be a no-op");
    assert_eq!(edit::to_latex(&root), before);
    assert_eq!(cur.offset, 0);
    // 删空分子后，再退格才删掉整个分式
    let mut root2 = parse_latex("x=\\frac{-b}{2a}");
    let mut cur2 = Cursor { path: vec![eqx::layout::SlotKind::Item(2), eqx::layout::SlotKind::FracNum], offset: 2 };
    assert!(edit::backspace(&mut root2, &mut cur2)); // 删 b
    assert!(edit::backspace(&mut root2, &mut cur2)); // 删 -
    assert!(edit::backspace(&mut root2, &mut cur2), "empty slot -> removes the whole frac");
    assert_eq!(edit::to_latex(&root2), "x=");

    // 8) 点击分数线/空隙：按最近子槽下钻，不会停在分式节点边界
    let root3 = parse_latex("x=\\frac{-b\\pm}{2a}");
    let lb3 = layout(&root3, font, style);
    let frac = &lb3.slots[2];
    let bar_x = frac.x + frac.w / 2.0;
    let bar_y = 0.25; // 数学轴（分数线附近）
    let c4 = edit::hit(&root3, font, style, bar_x, bar_y);
    assert!(matches!(c4.path.last(), Some(eqx::layout::SlotKind::FracNum) | Some(eqx::layout::SlotKind::FracDen)) || c4.path.len() >= 4, "hit on bar should descend into a slot: {:?}", c4.path);
    // 点分母左下方一定落在分母
    let c5 = edit::hit(&root3, font, style, frac.x + frac.w * 0.55, -0.55);
    assert!(c5.path.iter().any(|k| matches!(k, eqx::layout::SlotKind::FracDen)), "click in denominator -> FracDen: {:?}", c5.path);

    // 9) 空槽占位框
    let empty_root = parse_latex("\\frac{}{}");
    let es = edit::empty_slots(&empty_root, font, style);
    assert_eq!(es.len(), 2, "empty frac should have 2 placeholders");
    let (sum_node, _) = edit::template_node(edit::Template::Sum);
    let root4 = Node::Row(vec![sum_node]);
    let es2 = edit::empty_slots(&root4, font, style);
    assert_eq!(es2.len(), 2, "fresh sum template -> two empty limit placeholders");
    let none = edit::empty_slots(&parse_latex("x=1"), font, style);
    assert!(none.is_empty());
    // 10) 回归：单字符节点被退格删空后（变成空 Row 留在父行），下一次退格必须能把它从父行里删掉
    let mut root5 = parse_latex("\\sqrt{b^{2}-4ac}");
    // 把光标放进根号内被开方里 'a' 这个单字符节点后面，再退格两次
    let mut cur5 = Cursor {
        path: vec![
            eqx::layout::SlotKind::Item(0),
            eqx::layout::SlotKind::SqrtRad,
            eqx::layout::SlotKind::Item(4),
        ],
        offset: 1,
    };
    let pre = edit::to_latex(&root5);
    assert!(edit::backspace(&mut root5, &mut cur5), "delete the single char 'c' node");
    let mid = edit::to_latex(&root5);
    assert!(edit::backspace(&mut root5, &mut cur5), "empty node must be removable on next backspace");
    let post = edit::to_latex(&root5);
    println!("regression: {pre} -> {mid} -> {post}");
    assert_eq!(pre, "\\sqrt{b^{2}-4ac}");
    assert_eq!(mid, "\\sqrt{b^{2}-4a}");
    assert_eq!(post, "\\sqrt{b^{2}-4a}");
    // 第二次退格后光标回到被开方行、空节点已从父行摘掉（行长度从 5 变 4）
    assert_eq!((edit::row_len(&root5, &cur5), cur5.offset), (4, 4), "emptied node removed, caret back in radicand");
    // 11) 视觉二维导航：根行 ← 能停在 c 左边、再继续进入分子；根行 ↑/↓ 进出分子分母；分子左端 ← 退出到分式前
    {
        use eqx::edit::Dir;
        let rootv = parse_latex("x=\\frac{-b\\pm\\sqrt{b^{2}-4ac}}{wx2a}c");
        let mut cv = Cursor { path: vec![], offset: 4 };
        assert!(edit::move_visual(&rootv, &mut cv, Dir::Left, font, style));
        assert_eq!((cv.path.clone(), cv.offset), (vec![], 3), "← from end stops left of c");
        assert!(edit::move_visual(&rootv, &mut cv, Dir::Left, font, style));
        assert_eq!(cv.path, vec![eqx::layout::SlotKind::Item(2), eqx::layout::SlotKind::FracNum], "← enters numerator");
        let mut cm = Cursor { path: vec![], offset: 2 };
        assert!(edit::move_visual(&rootv, &mut cm, Dir::Down, font, style));
        assert_eq!(cm.path, vec![eqx::layout::SlotKind::Item(2), eqx::layout::SlotKind::FracDen], "root ↓ enters denominator");
        let mut cm2 = Cursor { path: vec![], offset: 2 };
        assert!(edit::move_visual(&rootv, &mut cm2, Dir::Up, font, style));
        assert_eq!(cm2.path, vec![eqx::layout::SlotKind::Item(2), eqx::layout::SlotKind::FracNum], "root ↑ enters numerator");
        assert!(edit::move_visual(&rootv, &mut cm2, Dir::Down, font, style));
        assert_eq!(cm2.path, vec![eqx::layout::SlotKind::Item(2), eqx::layout::SlotKind::FracDen], "numerator ↓ goes to denominator sibling");
        let mut cn = Cursor { path: vec![eqx::layout::SlotKind::Item(2), eqx::layout::SlotKind::FracNum], offset: 0 };
        assert!(edit::move_visual(&rootv, &mut cn, Dir::Left, font, style));
        assert_eq!((cn.path, cn.offset), (vec![], 2), "numerator start ← exits before fraction");
    }

    // 12) 二期一批：二项式 / 扩展括号 / 大运算符 / 函数名 / 矩阵与 aligned / 箭头
    {
        use eqx::edit::Dir;
        use eqx::layout::SlotKind;
        // 12.1 往返稳定
        for s in [
            "\\binom{n}{k}",
            "\\binom{12}{3}+\\binom{n}{k}",
            "\\left\\{ x \\right\\} + \\left\\langle y \\right\\rangle + \\left\\| z \\right\\| + \\left\\lfloor a \\right\\rfloor + \\left\\lceil b \\right\\rceil",
            "\\left( \\frac{a}{b} \\right.",
            "\\sum_{i=1}^{n} i + \\prod_{i=1}^{n} i + \\coprod_{i=1}^{n} A_i + \\bigcup_{i=1}^{n} A_i + \\bigcap_{i=1}^{n} A_i + \\bigvee_{i=1}^{n} p_i + \\bigwedge_{i=1}^{n} p_i",
            "\\int_a^b f + \\iint_D f + \\iiint_V f + \\oint_C f",
            "\\overrightarrow{AB} + \\overleftarrow{AB} + \\xrightarrow[a]{b} + \\xleftarrow{f}",
            "\\begin{pmatrix} a & b \\end{pmatrix}",
            "\\begin{bmatrix} a & b \\\\ c & d \\end{bmatrix}",
            "\\begin{vmatrix} a & b \\\\ c & d \\end{vmatrix}",
            "\\log_2 x + \\ln x + \\max_{x} f + \\min_{x} f + \\sup_{x} f + \\inf_{x} f",
        ] {
            let a = parse_latex(s);
            let t1 = edit::to_latex(&a);
            let b = parse_latex(&t1);
            let t2 = edit::to_latex(&b);
            assert_eq!(t1, t2, "roundtrip unstable:\n  in: {s}\n  t1: {t1}\n  t2: {t2}");
        }
        // 12.2 Binom 模板：分子/分母编辑 + 上下移动
        let mut r = Node::Row(vec![]);
        let mut c = Cursor::default();
        edit::insert_template(&mut r, &mut c, Template::Binom);
        edit::insert_symbol(&mut r, &mut c, "n");
        assert!(edit::move_down(&r, &mut c), "binom num -> den");
        edit::insert_symbol(&mut r, &mut c, "k");
        assert_eq!(edit::to_latex(&r), "\\binom{n}{k}");
        // 12.3 括号族模板
        for (t, tex) in [
            (Template::Brace, "\\left\\{ x \\right\\}"),
            (Template::Angle, "\\left\\langle x \\right\\rangle"),
            (Template::Norm, "\\left\\| x \\right\\|"),
            (Template::Floor, "\\left\\lfloor x \\right\\rfloor"),
            (Template::Ceil, "\\left\\lceil x \\right\\rceil"),
            (Template::LeftOnly, "\\left( x \\right."),
        ] {
            let mut r = Node::Row(vec![]);
            let mut c = Cursor::default();
            edit::insert_template(&mut r, &mut c, t);
            edit::insert_symbol(&mut r, &mut c, "x");
            assert_eq!(edit::to_latex(&r), tex, "template {t:?}");
        }
        // 12.4 大运算符模板：进入下限、产出可往返 LaTeX
        for (t, _base) in [
            (Template::Coprod, "∐"),
            (Template::Union, "⋃"),
            (Template::Intersect, "⋂"),
            (Template::Wedge, "⋀"),
            (Template::Vee, "⋁"),
            (Template::Iint, "∬"),
            (Template::Iiint, "∭"),
            (Template::Oint, "∮"),
        ] {
            let (node, enter) = edit::template_node(t);
            assert_eq!(enter, Some(SlotKind::ScriptSub));
            let mut r = Node::Row(vec![node]);
            let mut c = Cursor { path: vec![SlotKind::Item(0), SlotKind::ScriptSub], offset: 0 };
            edit::insert_symbol(&mut r, &mut c, "i");
            let tex = edit::to_latex(&r);
            assert!(tex.ends_with("_{i}") && !tex.starts_with("\\binom"), "template {t:?} -> {tex}");
            let rt = edit::to_latex(&parse_latex(&tex));
            assert_eq!(rt, tex, "template {t:?} roundtrip");
        }
        // 12.5 函数名模板
        let mut r = Node::Row(vec![]);
        let mut c = Cursor::default();
        edit::insert_template(&mut r, &mut c, Template::FnLn);
        assert!(c.path.is_empty() && c.offset == 1, "ln: cursor stays after template, got {:?}/{}", c.path, c.offset);
        edit::insert_symbol(&mut r, &mut c, "x");
        assert_eq!(edit::to_latex(&r), "\\ln x");
        let mut r = Node::Row(vec![]);
        let mut c = Cursor::default();
        edit::insert_template(&mut r, &mut c, Template::FnLog);
        edit::insert_symbol(&mut r, &mut c, "2");
        edit::ascend(&r, &mut c, true);
        edit::insert_symbol(&mut r, &mut c, "x");
        assert_eq!(edit::to_latex(&r), "\\log _{2}x");
        // 12.6 矩阵模板尺寸与空槽数量
        for (t, cells) in [(Template::Mat12, 2), (Template::Mat21, 2), (Template::Mat13, 3), (Template::Mat31, 3), (Template::Mat33, 9), (Template::MatBracket2, 4), (Template::MatDet2, 4), (Template::Aligned, 4), (Template::Matrix2, 4), (Template::Cases, 4)] {
            let (node, enter) = edit::template_node(t);
            assert_eq!(enter, Some(SlotKind::Cell(0, 0)), "template {t:?}");
            let r = Node::Row(vec![node]);
            let es = edit::empty_slots(&r, font, style);
            assert_eq!(es.len(), cells, "template {t:?} empty cells");
        }
        // 12.6b 视觉导航：求和下标 ↑ 应到上标（不被基数组站点抢走）
        {
            let mut r = Node::Row(vec![]);
            let mut c = Cursor::default();
            edit::insert_template(&mut r, &mut c, Template::Sum);
            assert_eq!(c.path, vec![SlotKind::Item(0), SlotKind::ScriptSub]);
            assert!(edit::move_visual(&r, &mut c, Dir::Up, font, style), "sum sub ↑ -> sup");
            assert_eq!(c.path, vec![SlotKind::Item(0), SlotKind::ScriptSup], "sum sub ↑ must reach ScriptSup");
            assert!(edit::move_visual(&r, &mut c, Dir::Down, font, style), "sum sup ↓ -> sub");
            assert_eq!(c.path, vec![SlotKind::Item(0), SlotKind::ScriptSub]);
        }
        // 12.7 箭头模板：override（箭头压在内容上）与可标注箭头
        let mut r = Node::Row(vec![]);
        let mut c = Cursor::default();
        edit::insert_template(&mut r, &mut c, Template::OverRight);
        assert_eq!(c.path, vec![SlotKind::Item(0), SlotKind::ArrowBase]);
        edit::insert_symbol(&mut r, &mut c, "x");
        assert_eq!(edit::to_latex(&r), "\\overrightarrow{x}");
        let mut r = Node::Row(vec![]);
        let mut c = Cursor::default();
        edit::insert_template(&mut r, &mut c, Template::XRight);
        assert_eq!(c.path, vec![SlotKind::Item(0), SlotKind::ArrowAbove]);
        assert_eq!(edit::empty_slots(&r, font, style).len(), 2, "xrightarrow: above+below placeholders");
        edit::insert_symbol(&mut r, &mut c, "b");
        assert!(edit::move_visual(&r, &mut c, Dir::Down, font, style), "arrow above -> below");
        assert_eq!(c.path, vec![SlotKind::Item(0), SlotKind::ArrowBelow]);
        edit::insert_symbol(&mut r, &mut c, "a");
        assert_eq!(edit::to_latex(&r), "\\xrightarrow[a]{b}");
        // 点箭头本体命中到上方标注槽
        let lbx = layout(&r, font, style);
        let h = edit::hit(&r, font, style, lbx.width * 0.5, 0.25);
        assert!(h.path.iter().any(|k| matches!(k, SlotKind::ArrowAbove | SlotKind::ArrowBelow | SlotKind::ArrowBase)), "hit arrow center -> {:?}", h.path);
    }

    // 13) 二期第二批：重音 / 上划线 / 上下花括号 / prescript
    {
        use eqx::edit::Dir;
        use eqx::layout::SlotKind;
        // 13.1 往返稳定
        for s in [
            "\\hat{a}+\\bar{x}+\\vec{v}+\\tilde{n}+\\dot{x}+\\ddot{x}+\\check{c}+\\breve{u}+\\acute{e}+\\grave{a}",
            "\\widehat{abc}+\\widetilde{xyz}+\\hat{A}+\\bar{M}+\\vec{AB}",
            "\\overline{x+y}+\\underline{a+b}+\\overline{\\frac{1}{2}}",
            "\\overbrace{a+b+c}^{n}+\\underbrace{x+y}_{m}",
            "\\overbrace{a+b}+\\underbrace{x}_{m}",
            "{}^{14}_{6}C+{}^{2}_{1}H+{}^{a}_{b}X+Y",
        ] {
            let a = parse_latex(s);
            let t1 = edit::to_latex(&a);
            let b = parse_latex(&t1);
            let t2 = edit::to_latex(&b);
            assert_eq!(t1, t2, "roundtrip unstable:\n  in: {s}\n  t1: {t1}\n  t2: {t2}");
        }
        // 13.2 重音模板：光标进 DecorBase，标签正确
        for (t, tex) in [
            (Template::Hat, "\\hat{x}"),
            (Template::Bar, "\\bar{x}"),
            (Template::Vec, "\\vec{x}"),
            (Template::Tilde, "\\tilde{x}"),
            (Template::Dot, "\\dot{x}"),
            (Template::Ddot, "\\ddot{x}"),
            (Template::Check, "\\check{x}"),
            (Template::Breve, "\\breve{x}"),
            (Template::Acute, "\\acute{x}"),
            (Template::Grave, "\\grave{x}"),
            (Template::WideHat, "\\widehat{x}"),
            (Template::WideTilde, "\\widetilde{x}"),
        ] {
            let mut r = Node::Row(vec![]);
            let mut c = Cursor::default();
            edit::insert_template(&mut r, &mut c, t);
            assert_eq!(c.path, vec![SlotKind::Item(0), SlotKind::DecorBase], "template {t:?}");
            edit::insert_symbol(&mut r, &mut c, "x");
            assert_eq!(edit::to_latex(&r), tex, "template {t:?}");
        }
        // 13.3 上/下划线模板
        for (t, tex) in [(Template::Overline, "\\overline{x}"), (Template::Underline, "\\underline{x}")] {
            let mut r = Node::Row(vec![]);
            let mut c = Cursor::default();
            edit::insert_template(&mut r, &mut c, t);
            edit::insert_symbol(&mut r, &mut c, "x");
            assert_eq!(edit::to_latex(&r), tex);
        }
        // 13.4 上/下花括号模板：DecorBase ↔ BraceLabel（↑/↓）
        let mut r = Node::Row(vec![]);
        let mut c = Cursor::default();
        edit::insert_template(&mut r, &mut c, Template::Overbrace);
        assert_eq!(c.path, vec![SlotKind::Item(0), SlotKind::DecorBase]);
        assert_eq!(edit::empty_slots(&r, font, style).len(), 2, "overbrace: base + label placeholders");
        edit::insert_symbol(&mut r, &mut c, "x");
        assert!(edit::move_up(&r, &mut c), "overbrace base ↑ label");
        assert_eq!(c.path, vec![SlotKind::Item(0), SlotKind::BraceLabel]);
        edit::insert_symbol(&mut r, &mut c, "n");
        assert_eq!(edit::to_latex(&r), "\\overbrace{x}^{n}");
        let mut r = Node::Row(vec![]);
        let mut c = Cursor::default();
        edit::insert_template(&mut r, &mut c, Template::Underbrace);
        edit::insert_symbol(&mut r, &mut c, "x");
        assert!(edit::move_down(&r, &mut c), "underbrace base ↓ label");
        edit::insert_symbol(&mut r, &mut c, "m");
        assert_eq!(edit::to_latex(&r), "\\underbrace{x}_{m}");
        // 13.5 prescript 模板：上面 PreSup → ↓ PreSub → PreBase
        let mut r = Node::Row(vec![]);
        let mut c = Cursor::default();
        edit::insert_template(&mut r, &mut c, Template::Prescript);
        assert_eq!(c.path, vec![SlotKind::Item(0), SlotKind::PreSup]);
        assert_eq!(edit::empty_slots(&r, font, style).len(), 3, "prescript: sup+sub+base placeholders");
        edit::insert_symbol(&mut r, &mut c, "a");
        assert!(edit::move_down(&r, &mut c), "prescript sup ↓ sub");
        assert_eq!(c.path, vec![SlotKind::Item(0), SlotKind::PreSub]);
        edit::insert_symbol(&mut r, &mut c, "b");
        c.path = vec![SlotKind::Item(0), SlotKind::PreBase];
        c.offset = 0;
        edit::insert_symbol(&mut r, &mut c, "X");
        assert_eq!(edit::to_latex(&r), "{}^{a}_{b}{X}");
        // 13.6 视觉导航：prescript 的上下标在 Visual 上可互相切换；二维码与空槽命中正常
        let mut c = Cursor { path: vec![SlotKind::Item(0), SlotKind::PreBase], offset: 0 };
        let ok = edit::move_visual(&r, &mut c, Dir::Left, font, style);
        assert!(ok, "← from prescript base should reach pre-scripts: {:?}", c.path);
        assert!(c.path.iter().any(|k| matches!(k, SlotKind::PreSup | SlotKind::PreSub)), "got {:?}", c.path);
    }

    println!("ALL EDIT TESTS PASSED");
}
