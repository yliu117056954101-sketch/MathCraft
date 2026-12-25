use eqx::render::render_latex_png;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 3 {
        eprintln!("用法: render \"<latex>\" <out.png> [px_per_em=96] [display|inline]");
        std::process::exit(2);
    }
    let latex = &args[1];
    let out = &args[2];
    let px: f32 = args.get(3).map(|s| s.parse().unwrap_or(96.0)).unwrap_or(96.0);
    let display = args.get(4).map(|s| s != "inline").unwrap_or(true);
    match render_latex_png(latex, px, display) {
        Ok(img) => {
            std::fs::write(out, &img.png).expect("写文件失败");
            println!("{}x{} -> {}", img.width, img.height, out);
        }
        Err(e) => {
            eprintln!("渲染失败: {e}");
            std::process::exit(1);
        }
    }
}
