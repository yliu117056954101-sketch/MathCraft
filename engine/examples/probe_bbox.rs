use eqx::font::Font;
fn main() {
    let f = Font::shared_math();
    for ch in ['=', '0', '(', ')', 'f', '+', '−'] {
        let g = f.glyph(ch, false).unwrap_or_else(|| f.glyph(ch, true).unwrap());
        println!("{ch}: adv={:.3} bbox={:?}", f.advance_em(g), f.bbox_em(g));
    }
}
