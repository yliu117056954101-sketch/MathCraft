//! 光栅化：LayoutBox → PNG / RGBA 像素（tiny-skia）。

use crate::ast::Node;
use crate::font::Font;
use crate::layout::{Item, Style, layout};
use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, Rect, Transform};
use ttf_parser::GlyphId;

pub struct PngImage {
    pub width: u32,
    pub height: u32,
    pub png: Vec<u8>,
    /// 公式基线到图片底边的像素距离（含底部留白与基线以下的下伸部分）。
    /// 排版时把图片下移 `below_baseline_px * 字号 / px_per_em` 点，即可让公式基线与正文基线对齐。
    pub below_baseline_px: f32,
}

pub struct RgbaImage {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

/// 核心光栅化：把节点排好并画出来（bg 为 None 时透明底），返回像素图
fn rasterize(node: &Node, font: &Font, px_per_em: f32, display: bool, pad: f32, bg: Option<[u8; 4]>) -> Result<Pixmap, String> {
    let style = Style::root(display);
    let lb = layout(node, font, style);
    let scale = px_per_em;
    let w = ((lb.width * scale) + 2.0 * pad).ceil().max(1.0) as u32;
    let h = (((lb.ascent + lb.descent) * scale) + 2.0 * pad).ceil().max(1.0) as u32;
    let mut pix = Pixmap::new(w, h).ok_or("pixmap 分配失败")?;
    pix.fill(match bg {
        Some([r, g, b, a]) => Color::from_rgba8(r, g, b, a),
        None => Color::from_rgba8(0, 0, 0, 0),
    });
    let base_x = pad;
    let base_y = pad + lb.ascent * scale;
    let mut paint = Paint::default();
    paint.set_color_rgba8(17, 20, 28, 255);
    paint.anti_alias = true;

    for it in &lb.items {
        let col = match it {
            Item::Glyph { color, .. } | Item::Rule { color, .. } => *color,
        };
        match col {
            Some([r, g, b]) => paint.set_color_rgba8(r, g, b, 255),
            None => paint.set_color_rgba8(17, 20, 28, 255),
        }
        match *it {
            Item::Glyph { gid, x, y, size, sx, .. } => {
                let gx = base_x + x * scale;
                let gy = base_y - y * scale;
                let mut pb = PathBuilder::new();
                if font.outline_to_path_sx(GlyphId(gid), gx, gy, size * scale, sx, &mut pb) {
                    if let Some(path) = pb.finish() {
                        pix.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
                    }
                }
            }
            Item::Rule { x, y, w: rw, h: rh, .. } => {
                let rx = base_x + x * scale;
                let rb = base_y - y * scale; // 下缘
                if let Some(rect) = Rect::from_xywh(rx, rb - rh * scale, (rw * scale).max(0.0), (rh * scale).max(0.0)) {
                    let mut pb = PathBuilder::new();
                    pb.push_rect(rect);
                    if let Some(path) = pb.finish() {
                        pix.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
                    }
                }
            }
        }
    }
    Ok(pix)
}

/// 把一个节点渲染成 PNG。`px_per_em` 是字号像素（1em = 多少像素），`pad` 是四周边距（像素）。
pub fn render_node_png(node: &Node, font: &Font, px_per_em: f32, display: bool, pad: f32) -> Result<PngImage, String> {
    let pix = rasterize(node, font, px_per_em, display, pad, Some([255, 255, 255, 255]))?;
    let png = pix.encode_png().map_err(|e| format!("PNG 编码失败: {e:?}"))?;
    let (width, height) = (pix.width(), pix.height());
    // 基线在图片里的 y（自顶向下）：pad + ascent * scale；到图片底边的距离就是 height - 它
    let lb = layout(node, font, Style::root(display));
    let base_y = pad + lb.ascent * px_per_em;
    let below_baseline_px = (height as f32 - base_y).max(0.0);
    Ok(PngImage { width, height, png, below_baseline_px })
}

/// 透明底 PNG 字节（WPS 加载项/Web 图标贴图用）
pub fn render_node_png_transparent(node: &Node, font: &Font, px_per_em: f32, display: bool, pad: f32) -> Result<Vec<u8>, String> {
    let pix = rasterize(node, font, px_per_em, display, pad, None)?;
    pix.encode_png().map_err(|e| format!("PNG 编码失败: {e:?}"))
}

/// 把一个节点渲染成 RGBA 像素（不透明，白底；给 egui 贴图直接用）。
pub fn render_node_rgba(node: &Node, font: &Font, px_per_em: f32, display: bool, pad: f32) -> RgbaImage {
    render_node_rgba_bg(node, font, px_per_em, display, pad, Some([255, 255, 255, 255]))
}

/// 透明底 RGBA（给面板图标贴图用，可叠在任意背景上）
pub fn render_node_rgba_transparent(node: &Node, font: &Font, px_per_em: f32, display: bool, pad: f32) -> RgbaImage {
    render_node_rgba_bg(node, font, px_per_em, display, pad, None)
}

fn render_node_rgba_bg(node: &Node, font: &Font, px_per_em: f32, display: bool, pad: f32, bg: Option<[u8; 4]>) -> RgbaImage {
    match rasterize(node, font, px_per_em, display, pad, bg) {
        Ok(pix) => {
            let mut rgba = Vec::with_capacity((pix.width() * pix.height() * 4) as usize);
            for p in pix.pixels() {
                rgba.extend_from_slice(&[p.red(), p.green(), p.blue(), p.alpha()]);
            }
            RgbaImage { width: pix.width() as usize, height: pix.height() as usize, rgba }
        }
        Err(_) => RgbaImage { width: 1, height: 1, rgba: vec![255, 255, 255, 255] },
    }
}

/// 便捷入口：LaTeX 字符串 → PNG
pub fn render_latex_png(latex: &str, px_per_em: f32, display: bool) -> Result<PngImage, String> {
    let font = Font::default_math();
    let node = crate::latex::parse_latex(latex);
    render_node_png(&node, &font, px_per_em, display, 16.0)
}
