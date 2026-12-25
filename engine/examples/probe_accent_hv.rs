use eqx::font::Font;
fn main() {
    let f = Font::shared_math();
    for (name, ch) in [("hat", '\u{0302}'), ("tilde", '\u{0303}'), ("vec", '\u{20D7}'), ("top_brace", '\u{23DE}'), ("bot_brace", '\u{23DF}'), ("top", '\u{23DC}'), ("bot", '\u{23DD}')] {
        let g = f.glyph(ch, false).unwrap();
        print!("{name}:");
        for need in [0.5f32, 1.0, 1.5, 2.0, 3.0, 4.0] {
            let (vg, w) = f.horizontal_variant(g, need);
            print!(" {need}->g{}:{w:.2}", vg.0);
        }
        println!();
    }
    // ASCII alternatives
    for ch in ['^', '~', '¯', '→', '←', '\u{203E}', '\u{00AF}'] {
        println!("{ch:?} U+{:04X} -> {:?} bbox={:?}", ch as u32, f.glyph(ch, false), f.glyph(ch, false).and_then(|g| f.bbox_em(g)));
    }
}
