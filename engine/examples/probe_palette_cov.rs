use eqx::font::Font;

fn main() {
    let f = Font::shared_math();
    let groups: &[(&str, &str)] = &[
        ("关系", "=≠<>≤≥≈≡∼≅∝≃≍≪≫≺≻"),
        ("运算", "+−±∓×÷·∘∗√∂∇∑∏∫∬∭∮"),
        ("箭头", "→←↔↑↓⇒⇐⇔↕↦⟶⟵⟹⟸"),
        ("逻辑", "∧∨¬∀∃∴∵"),
        ("集合", "∈∉∋∅∪∩⊂⊃⊆⊇⊊⊋"),
        ("希腊小写", "αβγδεζηθικλμνξοπρστυφχψω"),
        ("希腊大写", "ΓΔΘΛΞΠΣΥΦΨΩ"),
        ("杂项", "∞ℵ□◊∠°′″⊥∥ℓℏ⊤⋯…ℜℑ"),
    ];
    for (name, s) in groups {
        let mut ok = String::new();
        let mut miss = String::new();
        for ch in s.chars() {
            let italic = matches!(ch, 'α'..='ω');
            let has = f.glyph(ch, italic).is_some() && f.glyph(ch, italic).map(|g| f.advance_em(g) > 0.0).unwrap_or(false);
            if has { ok.push(ch) } else { miss.push(ch) }
        }
        println!("{name}: ok=[{ok}] miss=[{miss}]");
    }
}
