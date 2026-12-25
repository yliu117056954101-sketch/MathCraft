use eqx::edit::{self, Cursor};
use eqx::font::Font;
use eqx::latex::parse_latex;
use eqx::layout::{SlotKind, Style};

fn main() {
    let mut root = parse_latex("x=\\frac{-b\\pm\\sqrt{b^{2}-4ac}}{x2a}c");
    let mut cur = Cursor { path: vec![SlotKind::Item(2), SlotKind::FracNum, SlotKind::Item(3), SlotKind::SqrtRad], offset: 4 };
    for i in 0..5 {
        let r = edit::backspace(&mut root, &mut cur);
        println!("bs#{i} -> {r} off={} path={:?} tex={}", cur.offset, cur.path, edit::to_latex(&root));
    }
    let _ = (Font::shared_math(), Style::root(true));
}
