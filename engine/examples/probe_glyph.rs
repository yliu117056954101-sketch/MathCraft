use eqx::font::Font;
fn main() {
    let f = Font::shared_math();
    for ch in ['□', '▫', '◻', '·', '?', 'x', '∑', '√'] {
        println!("{ch} -> {:?}", f.glyph(ch, false));
    }
}
