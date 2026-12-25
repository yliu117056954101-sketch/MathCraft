use eqx::font::Font;

fn main() {
    let f = Font::shared_math();
    let marks: &[(&str, char)] = &[
        ("hat", '\u{0302}'),
        ("bar", '\u{0304}'),
        ("vec", '\u{20D7}'),
        ("tilde", '\u{0303}'),
        ("dot", '\u{0307}'),
        ("ddot", '\u{0308}'),
        ("check", '\u{030C}'),
        ("breve", '\u{0306}'),
        ("acute", '\u{0301}'),
        ("grave", '\u{0300}'),
    ];
    for (name, ch) in marks {
        match f.glyph(*ch, false) {
            Some(g) => println!(
                "{name} U+{:04X}: gid={} adv={:.3} bbox={:?}",
                *ch as u32,
                g.0,
                f.advance_em(g),
                f.bbox_em(g)
            ),
            None => println!("{name} U+{:04X}: MISSING", *ch as u32),
        }
    }
    println!("== braces ==");
    for (name, ch) in [("top_brace", '\u{23DE}'), ("bot_brace", '\u{23DF}'), ("top", '\u{23DC}'), ("bot", '\u{23DD}'), ("ovb", '\u{23B4}'), ("unb", '\u{23B5}')] {
        match f.glyph(ch, false) {
            Some(g) => println!(
                "{name} U+{:04X}: gid={} adv={:.3} bbox={:?}",
                ch as u32,
                g.0,
                f.advance_em(g),
                f.bbox_em(g)
            ),
            None => println!("{name} U+{:04X}: MISSING", ch as u32),
        }
    }
    println!("== base letters: bbox, top_accent ==");
    for ch in ['A', 'x', 'f', 'C', 'i', 'j', 'M'] {
        let g = f.glyph(ch, true).unwrap();
        println!(
            "{ch}: gid={} adv={:.3} bbox={:?} top_acc={:?}",
            g.0,
            f.advance_em(g),
            f.bbox_em(g),
            f.top_accent_attachment_em(g)
        );
    }
    println!("consts: accent_base_h={:.3} overbar_gap={:.3} overbar_t={:.3} underbar_gap={:.3} underbar_t={:.3}",
        f.consts.accent_base_height, f.consts.overbar_vertical_gap, f.consts.overbar_rule_thickness,
        f.consts.underbar_vertical_gap, f.consts.underbar_rule_thickness);
}
