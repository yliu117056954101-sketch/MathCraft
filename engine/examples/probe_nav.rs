use eqx::edit::{self, Cursor, Dir};
use eqx::font::Font;
use eqx::latex::parse_latex;
use eqx::layout::Style;

fn show(root: &eqx::ast::Node, cur: &Cursor, label: &str) {
    let font = Font::shared_math();
    let style = Style::root(true);
    let g = edit::cursor_geom(root, cur, font, style);
    println!("{label}: path={:?} off={} x={:.2} tex={}", cur.path, cur.offset, g.x0, edit::to_latex(root));
}

fn main() {
    let font = Font::shared_math();
    let style = Style::root(true);
    let root = parse_latex("x=\\frac{-b\\pm \\sqrt{b^{2}-4ac}}{wx2a}c");
    let mut cur = Cursor { path: vec![], offset: 4 };
    show(&root, &cur, "start(root end)");
    for i in 1..=6 {
        let m = edit::move_visual(&root, &mut cur, Dir::Left, font, style);
        show(&root, &cur, &format!("Left#{i} moved={m}"));
        if !m { break; }
    }
    // 回根行中间：重置到 root offset 2
    let mid = Cursor { path: vec![], offset: 2 };
    let mut c2 = mid.clone();
    let m = edit::move_visual(&root, &mut c2, Dir::Down, font, style);
    show(&root, &c2, &format!("root@2 Down moved={m}"));
    let mut c3 = mid.clone();
    let m = edit::move_visual(&root, &mut c3, Dir::Up, font, style);
    show(&root, &c3, &format!("root@2 Up moved={m}"));
    // 分子里 Down 应到分母
    let mut c4 = c3.clone();
    let m = edit::move_visual(&root, &mut c4, Dir::Down, font, style);
    show(&root, &c4, &format!("num Down moved={m}"));
    // 分母里 Up 应回分子
    let mut c5 = c4.clone();
    let m = edit::move_visual(&root, &mut c5, Dir::Up, font, style);
    show(&root, &c5, &format!("den Up moved={m}"));
    // 根号内：从分子末尾往左走应能进根式
    let mut c6 = c3.clone();
    for i in 1..=8 {
        let m = edit::move_visual(&root, &mut c6, Dir::Left, font, style);
        show(&root, &c6, &format!("num Left#{i} moved={m}"));
        if !m { break; }
    }
}
