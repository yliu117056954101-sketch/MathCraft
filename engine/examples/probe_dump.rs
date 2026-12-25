fn main() {
    for s in std::env::args().skip(1) {
        let n = eqx::latex::parse_latex(&s);
        println!("{s}\n  => {n:?}\n  latex: {}", eqx::edit::to_latex(&n));
    }
}
