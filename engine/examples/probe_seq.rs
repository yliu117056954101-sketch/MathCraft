use eqx::edit::{self, Cursor};
use eqx::font::Font;
use eqx::latex::parse_latex;
use eqx::layout::Style;
fn main() {
    let font = Font::shared_math();
    let style = Style::root(true);
    let root = parse_latex("f(x)=0");
    println!("root: {:?}", root);
    let end = match &root { eqx::ast::Node::Row(v) => v.len(), _ => 0 };
    for off in [0, end] {
        let cur = Cursor { path: vec![], offset: off };
        let g = edit::cursor_geom(&root, &cur, font, style);
        let lb = eqx::layout::layout(&root, font, style);
        println!("off={off} x={:.2}..{:.2} w={:.2}", g.x0, g.x1, lb.width);
    }
}
