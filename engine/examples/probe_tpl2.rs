use eqx::font::Font;

fn main() {
    let f = Font::shared_math();
    println!("== coverage ==");
    for ch in "∐∬∭∮⋃⋂⋀⋁⌈⌉⌊⌋⟨⟩‖{}[]()|←→⟶⟵□".chars() {
        let g = f.glyph(ch, false);
        println!("{ch}: {:?} adv={:?}", g, g.map(|g| f.advance_em(g)));
    }
    println!("== vertical variants (advance_em per chosen height need) ==");
    for ch in "()[]{}|‖⟨⟩⌊⌋⌈⌉".chars() {
        let base = f.glyph(ch, false).unwrap();
        print!("{ch}:");
        for need in [1.0f32, 1.5, 2.0, 2.5, 3.0, 4.0] {
            let (g, h) = f.vertical_variant(base, need);
            print!(" {need}->g{}:{h:.2}", g.0);
        }
        println!();
    }
    println!("== horizontal variants ==");
    for ch in "→←↔⟶".chars() {
        let base = f.glyph(ch, false).unwrap();
        print!("{ch}:");
        for need in [1.0f32, 1.5, 2.0, 3.0, 4.0] {
            let (g, w) = f.horizontal_variant(base, need);
            print!(" {need}->g{}:{w:.2}", g.0);
        }
        println!();
    }
    println!("== arrow bbox ==");
    for ch in "→←⟶".chars() {
        let g = f.glyph(ch, false).unwrap();
        println!("{ch} bbox={:?} adv={:.2}", f.bbox_em(g), f.advance_em(g));
    }
}
