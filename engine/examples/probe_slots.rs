use eqx::ast::Node;
use eqx::edit::{self, Cursor};
use eqx::font::Font;
use eqx::latex::parse_latex;
use eqx::layout::{layout, SlotBox, Style};

fn dump(slots: &[SlotBox], ox: f32, oy: f32, depth: usize) {
    for s in slots {
        println!("{}{:?} x={:.2} y={:.2} w={:.2} asc={:.2} desc={:.2}", "  ".repeat(depth), s.kind, ox + s.x, oy + s.y, s.w, s.ascent, s.descent);
        dump(&s.inner, ox + s.x, oy + s.y, depth + 1);
    }
}

fn main() {
    let root = parse_latex("x=\\frac{-b\\pm\\sqrt{b^{2}-4ac}}{2a}");
    let font = Font::shared_math();
    let style = Style::root(true);
    let lb = layout(&root, font, style);
    println!("lb w={:.2} asc={:.2} desc={:.2}", lb.width, lb.ascent, lb.descent);
    dump(&lb.slots, 0.0, 0.0, 0);
    // 模拟点击分母右端（2a 之后一点）
    let frac = &lb.slots[2];
    let den = frac.inner.iter().find(|s| format!("{:?}", s.kind) == "FracDen").unwrap();
    let px = frac.x + den.x + den.w * 0.9;
    let py = frac.y + den.y - 0.1;
    let c = edit::hit(&root, font, style, px, py);
    println!("hit({px:.2},{py:.2}) -> path={:?} off={}", c.path, c.offset);
    // 中部下方（分母中央）
    let py2 = frac.y + den.y;
    let c2 = edit::hit(&root, font, style, px, py2);
    println!("hit2 -> {:?} off={}", c2.path, c2.offset);
    // 分子中央
    let num = frac.inner.iter().find(|s| format!("{:?}", s.kind) == "FracNum").unwrap();
    let c3 = edit::hit(&root, font, style, frac.x + num.x + num.w * 0.5, frac.y + num.y + 0.2);
    println!("hit3 -> {:?} off={}", c3.path, c3.offset);
    let _ = Cursor::default();
    let _ = Node::Row(vec![]);
}
