//! 字体：OpenType MATH 常量、字形度量、轮廓 → tiny-skia Path。
//! P0 使用 Latin Modern Math（OFL）。

use ttf_parser::{Face, GlyphId, OutlineBuilder};
use tiny_skia::PathBuilder;

pub struct Font {
    #[allow(dead_code)]
    data: &'static [u8],
    face: Face<'static>,
    pub upem: f32,
    pub consts: MathConsts,
}

#[derive(Clone, Copy, Debug)]
pub struct MathConsts {
    pub script_scale: f32,
    pub script_script_scale: f32,
    pub axis_height: f32,
    pub frac_rule_thickness: f32,
    pub frac_num_shift_up: f32,
    pub frac_num_display_shift_up: f32,
    pub frac_den_shift_down: f32,
    pub frac_den_display_shift_down: f32,
    pub frac_num_gap_min: f32,
    pub frac_num_display_gap_min: f32,
    pub frac_den_gap_min: f32,
    pub frac_den_display_gap_min: f32,
    pub sup_shift_up: f32,
    pub sup_shift_up_cramped: f32,
    pub sub_shift_down: f32,
    pub sub_sup_gap_min: f32,
    pub sup_bottom_min: f32,
    pub sub_top_max: f32,
    pub sub_baseline_drop_min: f32,
    pub sup_baseline_drop_max: f32,
    pub radical_vertical_gap: f32,
    pub radical_display_vertical_gap: f32,
    pub radical_rule_thickness: f32,
    pub radical_extra_ascender: f32,
    pub upper_limit_gap_min: f32,
    pub upper_limit_baseline_rise_min: f32,
    pub lower_limit_gap_min: f32,
    pub lower_limit_baseline_drop_min: f32,
    pub display_operator_min_height: f32,
    pub accent_base_height: f32,
    pub overbar_vertical_gap: f32,
    pub overbar_rule_thickness: f32,
    pub overbar_extra_ascender: f32,
    pub underbar_vertical_gap: f32,
    pub underbar_rule_thickness: f32,
    pub underbar_extra_descender: f32,
}

impl Default for MathConsts {
    fn default() -> Self {
        // Latin Modern Math / TeX 近似默认值（em）
        MathConsts {
            script_scale: 0.7,
            script_script_scale: 0.5,
            axis_height: 0.25,
            frac_rule_thickness: 0.04,
            frac_num_shift_up: 0.676,
            frac_num_display_shift_up: 0.677,
            frac_den_shift_down: 0.686,
            frac_den_display_shift_down: 0.686,
            frac_num_gap_min: 0.12,
            frac_num_display_gap_min: 0.394,
            frac_den_gap_min: 0.12,
            frac_den_display_gap_min: 0.345,
            sup_shift_up: 0.413,
            sup_shift_up_cramped: 0.289,
            sub_shift_down: 0.15,
            sub_sup_gap_min: 0.1,
            sup_bottom_min: 0.2,
            sub_top_max: 0.35,
            sub_baseline_drop_min: 0.1,
            sup_baseline_drop_max: 0.3,
            radical_vertical_gap: 0.08,
            radical_display_vertical_gap: 0.25,
            radical_rule_thickness: 0.04,
            radical_extra_ascender: 0.2,
            upper_limit_gap_min: 0.1,
            accent_base_height: 0.527,
            overbar_vertical_gap: 0.12,
            overbar_rule_thickness: 0.04,
            overbar_extra_ascender: 0.2,
            underbar_vertical_gap: 0.12,
            underbar_rule_thickness: 0.04,
            underbar_extra_descender: 0.2,
            upper_limit_baseline_rise_min: 0.27,
            lower_limit_gap_min: 0.1,
            lower_limit_baseline_drop_min: 0.3,
            display_operator_min_height: 0.9,
        }
    }
}

impl Font {
    pub fn from_bytes(bytes: Vec<u8>) -> Result<Font, String> {
        let data: &'static [u8] = Box::leak(bytes.into_boxed_slice());
        let face = Face::parse(data, 0).map_err(|e| format!("解析字体失败: {e:?}"))?;
        let upem = face.units_per_em() as f32;
        let consts = read_consts(&face, upem);
        Ok(Font { data, face, upem, consts })
    }

    pub fn from_file(path: &str) -> Result<Font, String> {
        let bytes = std::fs::read(path).map_err(|e| format!("读取字体失败 {path}: {e}"))?;
        Self::from_bytes(bytes)
    }

    /// 默认内置字体（编译期嵌入 assets/fonts/latinmodern-math.otf）
    pub fn default_math() -> Font {
        const BYTES: &[u8] = include_bytes!("../assets/fonts/latinmodern-math.otf");
        Self::from_bytes(BYTES.to_vec()).expect("内置字体损坏")
    }

    /// 进程内共享的字体实例（避免每帧重复解析/泄漏）。
    pub fn shared_math() -> &'static Font {
        static FONT: std::sync::OnceLock<Font> = std::sync::OnceLock::new();
        FONT.get_or_init(Font::default_math)
    }

    /// 把数学字符解析到实际字形码位：字母与希腊字母斜体走 Mathematical Italic 区块。
    pub fn resolve_char(ch: char, italic: bool) -> char {
        if !italic {
            return ch;
        }
        match ch {
            'A'..='Z' => {
                if ch == 'h' {
                    '\u{210E}'
                } else {
                    char::from_u32(0x1D434 + (ch as u32 - 'A' as u32)).unwrap_or(ch)
                }
            }
            'a'..='z' => {
                if ch == 'h' {
                    '\u{210E}'
                } else {
                    char::from_u32(0x1D44E + (ch as u32 - 'a' as u32)).unwrap_or(ch)
                }
            }
            // 小写希腊字母 → Mathematical Italic 区块
            'α' => '\u{1D6FC}', 'β' => '\u{1D6FD}', 'γ' => '\u{1D6FE}', 'δ' => '\u{1D6FF}',
            'ε' => '\u{1D700}', 'ζ' => '\u{1D701}', 'η' => '\u{1D702}', 'θ' => '\u{1D703}',
            'ι' => '\u{1D704}', 'κ' => '\u{1D705}', 'λ' => '\u{1D706}', 'μ' => '\u{1D707}',
            'ν' => '\u{1D708}', 'ξ' => '\u{1D709}', 'ο' => '\u{1D70A}', 'π' => '\u{1D70B}',
            'ρ' => '\u{1D70C}', 'ς' => '\u{1D70D}', 'σ' => '\u{1D70E}', 'τ' => '\u{1D70F}',
            'υ' => '\u{1D710}', 'φ' => '\u{1D711}', 'χ' => '\u{1D712}', 'ψ' => '\u{1D713}',
            'ω' => '\u{1D714}', '∂' => '\u{1D715}', 'ϵ' => '\u{1D716}', 'ϑ' => '\u{1D717}',
            'ϰ' => '\u{1D718}', 'ϕ' => '\u{1D719}', 'ϱ' => '\u{1D71A}', 'ϖ' => '\u{1D71B}',
            _ => ch,
        }
    }

    pub fn glyph(&self, ch: char, italic: bool) -> Option<GlyphId> {
        let c = Self::resolve_char(ch, italic);
        self.face.glyph_index(c)
            .or_else(|| self.face.glyph_index(ch))
    }

    pub fn advance_em(&self, gid: GlyphId) -> f32 {
        self.face.glyph_hor_advance(gid).unwrap_or(0) as f32 / self.upem
    }

    /// 字形边界（font units）→ (xmin, ymin, xmax, ymax) em
    pub fn bbox_em(&self, gid: GlyphId) -> Option<(f32, f32, f32, f32)> {
        let bb = self.face.glyph_bounding_box(gid)?;
        let u = self.upem;
        Some((bb.x_min as f32 / u, bb.y_min as f32 / u, bb.x_max as f32 / u, bb.y_max as f32 / u))
    }

    /// 按高度需求选择可伸缩字形的尺寸变体（行内：返回 glyph + 其 advance 高度）
    pub fn vertical_variant(&self, base: GlyphId, needed_height_em: f32) -> (GlyphId, f32) {
        let mut best = base;
        let mut best_h = self.advance_em(base);
        if let Some(math) = self.face.tables().math {
            if let Some(variants) = math.variants {
                if let Some(construction) = variants.vertical_constructions.get(base) {
                    for v in construction.variants {
                        let h = v.advance_measurement as f32 / self.upem;
                        best = v.variant_glyph;
                        best_h = h;
                        if h >= needed_height_em {
                            break;
                        }
                    }
                }
            }
        }
        (best, best_h)
    }

    /// 按宽度需求选择可水平伸缩的字形变体（行内：返回 glyph + 其 advance 宽）
    pub fn horizontal_variant(&self, base: GlyphId, needed_width_em: f32) -> (GlyphId, f32) {
        let mut best = base;
        let mut best_w = self.advance_em(base);
        if let Some(math) = self.face.tables().math {
            if let Some(variants) = math.variants {
                if let Some(construction) = variants.horizontal_constructions.get(base) {
                    for v in construction.variants {
                        let w = v.advance_measurement as f32 / self.upem;
                        best = v.variant_glyph;
                        best_w = w;
                        if w >= needed_width_em {
                            break;
                        }
                    }
                }
            }
        }
        (best, best_w)
    }

    /// 字形顶部重音附着点的水平位置（em，相对字形原点；来自 MATH MathGlyphInfo.topAccentAttachment）
    pub fn top_accent_attachment_em(&self, gid: GlyphId) -> Option<f32> {
        let math = self.face.tables().math?;
        let info = math.glyph_info?;
        let vals = info.top_accent_attachments?;
        vals.get(gid).map(|v| v.value as f32 / self.upem)
    }

    /// 把字形轮廓追加到 PathBuilder。
    /// `origin_x/origin_y` 是像素坐标的基线原点；`size_px` 是字号像素；y 轴翻转。
    pub fn outline_to_path(&self, gid: GlyphId, origin_x: f32, origin_y: f32, size_px: f32, pb: &mut PathBuilder) -> bool {
        self.outline_to_path_sx(gid, origin_x, origin_y, size_px, 1.0, pb)
    }

    /// 同上，但可对字形做水平缩放 `sx`（拉伸箭头等水平伸缩符号用）。
    pub fn outline_to_path_sx(&self, gid: GlyphId, origin_x: f32, origin_y: f32, size_px: f32, sx: f32, pb: &mut PathBuilder) -> bool {
        let scale = size_px / self.upem;
        struct B<'a> {
            pb: &'a mut PathBuilder,
            ox: f32,
            oy: f32,
            s: f32,
            sx: f32,
        }
        impl<'a> OutlineBuilder for B<'a> {
            fn move_to(&mut self, x: f32, y: f32) {
                self.pb.move_to(self.ox + x * self.s * self.sx, self.oy - y * self.s);
            }
            fn line_to(&mut self, x: f32, y: f32) {
                self.pb.line_to(self.ox + x * self.s * self.sx, self.oy - y * self.s);
            }
            fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
                self.pb.quad_to(
                    self.ox + x1 * self.s * self.sx,
                    self.oy - y1 * self.s,
                    self.ox + x * self.s * self.sx,
                    self.oy - y * self.s,
                );
            }
            fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
                self.pb.cubic_to(
                    self.ox + x1 * self.s * self.sx,
                    self.oy - y1 * self.s,
                    self.ox + x2 * self.s * self.sx,
                    self.oy - y2 * self.s,
                    self.ox + x * self.s * self.sx,
                    self.oy - y * self.s,
                );
            }
            fn close(&mut self) {
                self.pb.close();
            }
        }
        let mut b = B { pb, ox: origin_x, oy: origin_y, s: scale, sx };
        self.face.outline_glyph(gid, &mut b).is_some()
    }
}

fn mv(v: ttf_parser::math::MathValue, upem: f32) -> f32 {
    v.value as f32 / upem
}

fn read_consts(face: &Face<'static>, upem: f32) -> MathConsts {
    let mut c = MathConsts::default();
    let Some(math) = face.tables().math else { return c };
    let Some(k) = math.constants else { return c };
    c.script_scale = k.script_percent_scale_down() as f32 / 100.0;
    c.script_script_scale = k.script_script_percent_scale_down() as f32 / 100.0;
    c.axis_height = mv(k.axis_height(), upem);
    c.frac_rule_thickness = mv(k.fraction_rule_thickness(), upem);
    c.frac_num_shift_up = mv(k.fraction_numerator_shift_up(), upem);
    c.frac_num_display_shift_up = mv(k.fraction_numerator_display_style_shift_up(), upem);
    c.frac_den_shift_down = mv(k.fraction_denominator_shift_down(), upem);
    c.frac_den_display_shift_down = mv(k.fraction_denominator_display_style_shift_down(), upem);
    c.frac_num_gap_min = mv(k.fraction_numerator_gap_min(), upem);
    c.frac_num_display_gap_min = mv(k.fraction_num_display_style_gap_min(), upem);
    c.frac_den_gap_min = mv(k.fraction_denominator_gap_min(), upem);
    c.frac_den_display_gap_min = mv(k.fraction_denom_display_style_gap_min(), upem);
    c.sup_shift_up = mv(k.superscript_shift_up(), upem);
    c.sup_shift_up_cramped = mv(k.superscript_shift_up_cramped(), upem);
    c.sub_shift_down = mv(k.subscript_shift_down(), upem);
    c.sub_sup_gap_min = mv(k.sub_superscript_gap_min(), upem);
    c.sup_bottom_min = mv(k.superscript_bottom_min(), upem);
    c.sub_top_max = mv(k.subscript_top_max(), upem);
    c.sub_baseline_drop_min = mv(k.subscript_baseline_drop_min(), upem);
    c.sup_baseline_drop_max = mv(k.superscript_baseline_drop_max(), upem);
    c.radical_vertical_gap = mv(k.radical_vertical_gap(), upem);
    c.radical_display_vertical_gap = mv(k.radical_display_style_vertical_gap(), upem);
    c.radical_rule_thickness = mv(k.radical_rule_thickness(), upem);
    c.radical_extra_ascender = mv(k.radical_extra_ascender(), upem);
    c.upper_limit_gap_min = mv(k.upper_limit_gap_min(), upem);
    c.upper_limit_baseline_rise_min = mv(k.upper_limit_baseline_rise_min(), upem);
    c.lower_limit_gap_min = mv(k.lower_limit_gap_min(), upem);
    c.lower_limit_baseline_drop_min = mv(k.lower_limit_baseline_drop_min(), upem);
    c.display_operator_min_height = k.display_operator_min_height() as f32 / upem;
    c.accent_base_height = mv(k.accent_base_height(), upem);
    c.overbar_vertical_gap = mv(k.overbar_vertical_gap(), upem);
    c.overbar_rule_thickness = mv(k.overbar_rule_thickness(), upem);
    c.overbar_extra_ascender = mv(k.overbar_extra_ascender(), upem);
    c.underbar_vertical_gap = mv(k.underbar_vertical_gap(), upem);
    c.underbar_rule_thickness = mv(k.underbar_rule_thickness(), upem);
    c.underbar_extra_descender = mv(k.underbar_extra_descender(), upem);
    c
}
