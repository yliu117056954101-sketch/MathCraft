//! eqx 的 WASM 包装（WPS 加载项 / 网页编辑器用）：
//! - 渲染：LaTeX → PNG、模板图标、符号图标（透明 PNG）
//! - 编辑：与原生 FormulaPad 同一套 eqx 编辑内核（模板插入/符号/退格/二维光标/撤销重做/命中）

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

use eqx::ast::{AccentKind, Node};
use eqx::edit::{self, Cursor, Template};
use eqx::font::Font;
use eqx::layout::{self, Style};

struct Editor {
    root: Node,
    cursor: Cursor,
    display: bool,
    undo: Vec<(Node, Cursor)>,
    redo: Vec<(Node, Cursor)>,
}

static LAST_LEN: AtomicUsize = AtomicUsize::new(0);

fn ed_lock() -> &'static Mutex<Editor> {
    static ED: OnceLock<Mutex<Editor>> = OnceLock::new();
    ED.get_or_init(|| {
        Mutex::new(Editor {
            root: Node::Row(Vec::new()),
            cursor: Cursor::default(),
            display: false,
            undo: Vec::new(),
            redo: Vec::new(),
        })
    })
}

fn put_bytes(v: Vec<u8>) -> *mut u8 {
    // 统一按 into_boxed_slice 的精确容量返回，JS 才能用 free_buf(ptr, len) 以 (len,len) 正确释放
    let mut b = v.into_boxed_slice();
    LAST_LEN.store(b.len(), Ordering::SeqCst);
    let ptr = b.as_mut_ptr();
    std::mem::forget(b);
    ptr
}

fn put_str(s: String) -> *mut u8 {
    put_bytes(s.into_bytes())
}

unsafe fn read_str(ptr: *const u8, len: usize) -> String {
    if ptr.is_null() || len == 0 {
        return String::new();
    }
    let b = unsafe { std::slice::from_raw_parts(ptr, len) };
    String::from_utf8_lossy(b).into_owned()
}

#[unsafe(no_mangle)]
pub extern "C" fn alloc(len: usize) -> *mut u8 {
    put_bytes(vec![0u8; len])
}

#[unsafe(no_mangle)]
pub extern "C" fn last_len() -> usize {
    LAST_LEN.load(Ordering::SeqCst)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn free_buf(ptr: *mut u8, len: usize) {
    if !ptr.is_null() && len > 0 {
        unsafe {
            drop(Vec::from_raw_parts(ptr, len, len));
        }
    }
}

// ---------- 模板名表（与原生 formula_editor / edit.rs 的 Template 对应） ----------

fn tpl_by_name(name: &str) -> Option<Template> {
    Some(match name {
        "Frac" => Template::Frac,
        "Binom" => Template::Binom,
        "Sqrt" => Template::Sqrt,
        "SqrtDeg" => Template::SqrtDeg,
        "Sup" => Template::Sup,
        "Sub" => Template::Sub,
        "SupSub" => Template::SupSub,
        "Sum" => Template::Sum,
        "Prod" => Template::Prod,
        "Coprod" => Template::Coprod,
        "Union" => Template::Union,
        "Intersect" => Template::Intersect,
        "Wedge" => Template::Wedge,
        "Vee" => Template::Vee,
        "Int" => Template::Int,
        "Iint" => Template::Iint,
        "Iiint" => Template::Iiint,
        "Oint" => Template::Oint,
        "Limit" => Template::Limit,
        "FnLog" => Template::FnLog,
        "FnLn" => Template::FnLn,
        "FnMax" => Template::FnMax,
        "FnMin" => Template::FnMin,
        "FnSup" => Template::FnSup,
        "FnInf" => Template::FnInf,
        "Paren" => Template::Paren,
        "Bracket" => Template::Bracket,
        "Brace" => Template::Brace,
        "Angle" => Template::Angle,
        "Norm" => Template::Norm,
        "Abs" => Template::Abs,
        "Floor" => Template::Floor,
        "Ceil" => Template::Ceil,
        "LeftOnly" => Template::LeftOnly,
        "Matrix2" => Template::Matrix2,
        "Mat12" => Template::Mat12,
        "Mat21" => Template::Mat21,
        "Mat13" => Template::Mat13,
        "Mat31" => Template::Mat31,
        "Mat33" => Template::Mat33,
        "MatBracket2" => Template::MatBracket2,
        "MatDet2" => Template::MatDet2,
        "Cases" => Template::Cases,
        "Aligned" => Template::Aligned,
        "OverRight" => Template::OverRight,
        "OverLeft" => Template::OverLeft,
        "XRight" => Template::XRight,
        "XLeft" => Template::XLeft,
        "Prescript" => Template::Prescript,
        "Overline" => Template::Overline,
        "Underline" => Template::Underline,
        "Overbrace" => Template::Overbrace,
        "Underbrace" => Template::Underbrace,
        "Hat" => Template::Hat,
        "Bar" => Template::Bar,
        "Vec" => Template::Vec,
        "Tilde" => Template::Tilde,
        "Dot" => Template::Dot,
        "Ddot" => Template::Ddot,
        "Check" => Template::Check,
        "Breve" => Template::Breve,
        "Acute" => Template::Acute,
        "Grave" => Template::Grave,
        "WideHat" => Template::WideHat,
        "WideTilde" => Template::WideTilde,
        _ => return None,
    })
}

const TPL_CATS: &[(&str, &[&str])] = &[
    ("分式与根式", &["Frac", "Binom", "Sqrt", "SqrtDeg"]),
    ("上下标", &["Sup", "Sub", "SupSub", "Prescript"]),
    (
        "括号",
        &[
            "Paren", "Bracket", "Brace", "Angle", "Norm", "Abs", "Floor", "Ceil", "LeftOnly",
            "Overline", "Underline", "Overbrace", "Underbrace",
        ],
    ),
    ("求和", &["Sum", "Prod", "Coprod", "Union", "Intersect", "Wedge", "Vee"]),
    ("积分", &["Int", "Iint", "Iiint", "Oint"]),
    (
        "矩阵与分段",
        &["Matrix2", "Mat12", "Mat21", "Mat13", "Mat31", "Mat33", "MatBracket2", "MatDet2", "Cases", "Aligned"],
    ),
    ("极限与对数", &["Limit", "FnLog", "FnLn", "FnMax", "FnMin", "FnSup", "FnInf"]),
    ("箭头", &["OverRight", "OverLeft", "XRight", "XLeft"]),
    (
        "重音",
        &["Hat", "Bar", "Vec", "Tilde", "Dot", "Ddot", "Check", "Breve", "Acute", "Grave", "WideHat", "WideTilde"],
    ),
];

const TPL_TIPS: &[(&str, &str)] = &[
    ("Frac", "分式"),
    ("Binom", "二项式系数"),
    ("Sqrt", "根式"),
    ("SqrtDeg", "n 次根式"),
    ("Sup", "上标"),
    ("Sub", "下标"),
    ("SupSub", "上下标"),
    ("Sum", "求和 ∑"),
    ("Prod", "连乘 ∏"),
    ("Coprod", "连加 ∐"),
    ("Union", "并集 ⋃"),
    ("Intersect", "交集 ⋂"),
    ("Wedge", "合取 ⋀"),
    ("Vee", "析取 ⋁"),
    ("Int", "积分 ∫"),
    ("Iint", "二重积分 ∬"),
    ("Iiint", "三重积分 ∭"),
    ("Oint", "环路积分 ∮"),
    ("Limit", "极限 lim"),
    ("FnLog", "对数 log"),
    ("FnLn", "自然对数 ln"),
    ("FnMax", "最大值 max"),
    ("FnMin", "最小值 min"),
    ("FnSup", "上确界 sup"),
    ("FnInf", "下确界 inf"),
    ("Paren", "圆括号 ( )"),
    ("Bracket", "方括号 [ ]"),
    ("Brace", "大括号 { }"),
    ("Angle", "尖括号 ⟨ ⟩"),
    ("Norm", "范数 ‖ ‖"),
    ("Abs", "绝对值 | |"),
    ("Floor", "向下取整 ⌊ ⌋"),
    ("Ceil", "向上取整 ⌈ ⌉"),
    ("LeftOnly", "单侧左括号 ("),
    ("Matrix2", "2×2 矩阵"),
    ("Mat12", "1×2 矩阵"),
    ("Mat21", "2×1 矩阵"),
    ("Mat13", "1×3 矩阵"),
    ("Mat31", "3×1 矩阵"),
    ("Mat33", "3×3 矩阵"),
    ("MatBracket2", "方括号 2×2"),
    ("MatDet2", "行列式 2×2"),
    ("Cases", "分段函数"),
    ("Aligned", "多行对齐 aligned"),
    ("OverRight", "右向量箭头 overrightarrow"),
    ("OverLeft", "左向量箭头 overleftarrow"),
    ("XRight", "可标注右箭头 xrightarrow"),
    ("XLeft", "可标注左箭头 xleftarrow"),
    ("Prescript", "左侧上下标 prescript"),
    ("Overline", "上划线 overline"),
    ("Underline", "下划线 underline"),
    ("Overbrace", "上花括号 overbrace"),
    ("Underbrace", "下花括号 underbrace"),
    ("Hat", "重音 hat ^"),
    ("Bar", "上横线 bar"),
    ("Vec", "向量箭头 vec"),
    ("Tilde", "波浪 tilde"),
    ("Dot", "单点 dot"),
    ("Ddot", "双点 ddot"),
    ("Check", "抑扬符 check"),
    ("Breve", "短音符 breve"),
    ("Acute", "锐音符 acute"),
    ("Grave", "钝音符 grave"),
    ("WideHat", "宽帽 widehat"),
    ("WideTilde", "宽波浪 widetilde"),
];

const SYM_CATS: &[(&str, &str)] = &[
    ("关系", "=≠<>≤≥≈≡∼≅∝≃≍≪≫≺≻"),
    ("运算", "+−±∓×÷·∘∗√∂∇∑∏∫∬∭∮"),
    ("箭头", "→←↔↑↓⇒⇐⇔↕↦⟶⟵⟹⟸"),
    ("逻辑", "∧∨¬∀∃∴∵"),
    ("集合", "∈∉∋∅∪∩⊂⊃⊆⊇⊊⊋"),
    ("希腊小写", "αβγδεζηθικλμνξοπρστυφχψω"),
    ("希腊大写", "ΓΔΘΛΞΠΣΥΦΨΩ"),
    ("杂项", "∞ℵ□◊∠°′″⊥∥ℓℏ⊤⋯…ℜℑ"),
];

fn build_meta_json() -> String {
    let mut s = String::from("{\"tplCats\":[");
    for (ci, (name, items)) in TPL_CATS.iter().enumerate() {
        if ci > 0 {
            s.push(',');
        }
        s.push_str(&format!("{{\"name\":\"{name}\",\"items\":["));
        for (ii, id) in items.iter().enumerate() {
            if ii > 0 {
                s.push(',');
            }
            let tip = TPL_TIPS.iter().find(|(k, _)| k == id).map(|(_, v)| *v).unwrap_or(id);
            s.push_str(&format!("{{\"id\":\"{id}\",\"tip\":\"{tip}\"}}"));
        }
        s.push_str("]}");
    }
    s.push_str("],\"symCats\":[");
    for (ci, (name, chars)) in SYM_CATS.iter().enumerate() {
        if ci > 0 {
            s.push(',');
        }
        s.push_str(&format!("{{\"name\":\"{name}\",\"symbols\":\"{chars}\"}}"));
    }
    s.push_str("]}");
    s
}

/// 调色板元数据（分类/模板/符号表；单一来源，前端按此渲染调色板）
#[unsafe(no_mangle)]
pub extern "C" fn meta_json() -> *mut u8 {
    put_str(build_meta_json())
}

// ---------- 模板/符号图标 ----------

fn icon_node(t: Template) -> Node {
    let ph = || Box::new(Node::Sym("□".into()));
    let x = || Box::new(Node::Sym("x".into()));
    let op = |c: &str| Box::new(Node::Sym(c.into()));
    let big = |c: &str| Node::Script { base: op(c), sub: Some(ph()), sup: Some(ph()) };
    let func = |n: &str| Node::Script { base: Box::new(Node::Upright(n.into())), sub: Some(ph()), sup: None };
    let mat = |rows: usize, cols: usize, left: &str, right: &str, aligned: bool| Node::Matrix {
        rows: vec![vec![Node::Sym("□".into()); cols]; rows],
        left: left.into(),
        right: right.into(),
        aligned,
        cases: false,
    };
    let delim = |l: &str, r: &str| Node::Delim { left: l.into(), right: r.into(), inner: ph() };
    match t {
        Template::Frac => Node::Frac { num: ph(), den: ph() },
        Template::Binom => Node::Binom { num: ph(), den: ph() },
        Template::Sqrt => Node::Sqrt { radicand: ph(), degree: None },
        Template::SqrtDeg => Node::Sqrt { radicand: ph(), degree: Some(Box::new(Node::Sym("n".into()))) },
        Template::Sup => Node::Script { base: x(), sub: None, sup: Some(ph()) },
        Template::Sub => Node::Script { base: x(), sub: Some(ph()), sup: None },
        Template::SupSub => Node::Script { base: x(), sub: Some(ph()), sup: Some(ph()) },
        Template::Sum => big("∑"),
        Template::Prod => big("∏"),
        Template::Coprod => big("∐"),
        Template::Union => big("⋃"),
        Template::Intersect => big("⋂"),
        Template::Wedge => big("⋀"),
        Template::Vee => big("⋁"),
        Template::Int => big("∫"),
        Template::Iint => big("∬"),
        Template::Iiint => big("∭"),
        Template::Oint => big("∮"),
        Template::Limit => func("lim"),
        Template::FnLog => func("log"),
        Template::FnLn => Node::Row(vec![Node::Upright("ln".into()), Node::Sym("□".into())]),
        Template::FnMax => func("max"),
        Template::FnMin => func("min"),
        Template::FnSup => func("sup"),
        Template::FnInf => func("inf"),
        Template::Paren => delim("(", ")"),
        Template::Bracket => delim("[", "]"),
        Template::Brace => delim("{", "}"),
        Template::Angle => delim("⟨", "⟩"),
        Template::Norm => delim("‖", "‖"),
        Template::Abs => delim("|", "|"),
        Template::Floor => delim("⌊", "⌋"),
        Template::Ceil => delim("⌈", "⌉"),
        Template::LeftOnly => delim("(", ""),
        Template::Matrix2 => mat(2, 2, "(", ")", false),
        Template::Mat12 => mat(1, 2, "(", ")", false),
        Template::Mat21 => mat(2, 1, "(", ")", false),
        Template::Mat13 => mat(1, 3, "(", ")", false),
        Template::Mat31 => mat(3, 1, "(", ")", false),
        Template::Mat33 => mat(3, 3, "(", ")", false),
        Template::MatBracket2 => mat(2, 2, "[", "]", false),
        Template::MatDet2 => mat(2, 2, "|", "|", false),
        Template::Cases => Node::Matrix {
            rows: vec![vec![Node::Sym("□".into()), Node::Sym("□".into())], vec![Node::Sym("□".into()), Node::Sym("□".into())]],
            left: "{".into(),
            right: String::new(),
            aligned: false,
            cases: true,
        },
        Template::Aligned => mat(2, 2, "", "", true),
        Template::OverRight => Node::Arrow { base: ph(), above: None, below: None, left: false },
        Template::OverLeft => Node::Arrow { base: ph(), above: None, below: None, left: true },
        Template::XRight => Node::Arrow { base: Box::new(Node::Row(vec![])), above: Some(ph()), below: None, left: false },
        Template::XLeft => Node::Arrow { base: Box::new(Node::Row(vec![])), above: Some(ph()), below: None, left: true },
        Template::Prescript => Node::Prescript { base: x(), sub: Some(ph()), sup: Some(ph()) },
        Template::Overline => Node::Overline { base: x(), under: false },
        Template::Underline => Node::Overline { base: x(), under: true },
        Template::Overbrace => Node::Brace { base: x(), label: Some(ph()), over: true },
        Template::Underbrace => Node::Brace { base: x(), label: Some(ph()), over: false },
        Template::Hat => Node::Accent { base: x(), kind: AccentKind::Hat },
        Template::Bar => Node::Accent { base: x(), kind: AccentKind::Bar },
        Template::Vec => Node::Accent { base: x(), kind: AccentKind::Vec },
        Template::Tilde => Node::Accent { base: x(), kind: AccentKind::Tilde },
        Template::Dot => Node::Accent { base: x(), kind: AccentKind::Dot },
        Template::Ddot => Node::Accent { base: x(), kind: AccentKind::Ddot },
        Template::Check => Node::Accent { base: x(), kind: AccentKind::Check },
        Template::Breve => Node::Accent { base: x(), kind: AccentKind::Breve },
        Template::Acute => Node::Accent { base: x(), kind: AccentKind::Acute },
        Template::Grave => Node::Accent { base: x(), kind: AccentKind::Grave },
        Template::WideHat => Node::Accent { base: x(), kind: AccentKind::WideHat },
        Template::WideTilde => Node::Accent { base: x(), kind: AccentKind::WideTilde },
    }
}

/// 模板图标（透明 PNG）
#[unsafe(no_mangle)]
pub unsafe extern "C" fn tpl_icon(ptr: *const u8, len: usize, px: f32) -> *mut u8 {
    let name = unsafe { read_str(ptr, len) };
    let Some(t) = tpl_by_name(&name) else {
        return put_bytes(Vec::new());
    };
    let node = icon_node(t);
    let font = Font::shared_math();
    match eqx::render::render_node_png_transparent(&node, font, px, false, 4.0) {
        Ok(png) => put_bytes(png),
        Err(_) => put_bytes(Vec::new()),
    }
}

/// 符号图标（透明 PNG）
#[unsafe(no_mangle)]
pub unsafe extern "C" fn sym_icon(ptr: *const u8, len: usize, px: f32) -> *mut u8 {
    let s = unsafe { read_str(ptr, len) };
    let Some(ch) = s.chars().next() else {
        return put_bytes(Vec::new());
    };
    let node = Node::Sym(ch.to_string());
    let font = Font::shared_math();
    match eqx::render::render_node_png_transparent(&node, font, px, false, 3.0) {
        Ok(png) => put_bytes(png),
        Err(_) => put_bytes(Vec::new()),
    }
}

/// LaTeX → 白底 PNG（px_per_em 为每 em 像素；文档导出用 288）
#[unsafe(no_mangle)]
pub unsafe extern "C" fn render_latex(ptr: *const u8, len: usize, px: f32, display: i32) -> *mut u8 {
    let s = unsafe { read_str(ptr, len) };
    let node = eqx::latex::parse_latex(&s);
    let font = Font::shared_math();
    match eqx::render::render_node_png(&node, font, px, display != 0, 12.0) {
        Ok(img) => put_bytes(img.png),
        Err(_) => put_bytes(Vec::new()),
    }
}

/// LaTeX → 尺寸/基线 JSON（与 render_latex 同参数渲染）：{width,height,belowBaselinePx}
/// 行内公式对齐正文基线用：图片底边默认坐在文字基线上，需要按 belowBaselinePx 把图片下移。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn render_metrics(ptr: *const u8, len: usize, px: f32, display: i32) -> *mut u8 {
    let s = unsafe { read_str(ptr, len) };
    let node = eqx::latex::parse_latex(&s);
    let font = Font::shared_math();
    match eqx::render::render_node_png(&node, font, px, display != 0, 12.0) {
        Ok(img) => put_str(format!(
            "{{\"width\":{},\"height\":{},\"belowBaselinePx\":{:.3}}}",
            img.width, img.height, img.below_baseline_px
        )),
        Err(_) => put_str(String::from("{}")),
    }
}

/// LaTeX → SVG 矢量图（透明底；UTF-8 SVG 文本，字形轮廓已转 path，不依赖查看端字体）
#[unsafe(no_mangle)]
pub unsafe extern "C" fn render_svg(ptr: *const u8, len: usize, px: f32, display: i32) -> *mut u8 {
    let s = unsafe { read_str(ptr, len) };
    let node = eqx::latex::parse_latex(&s);
    let font = Font::shared_math();
    let img = eqx::render::render_node_svg(&node, font, px, display != 0, 12.0);
    put_str(img.svg)
}

// ---------- 编辑器状态 ----------

fn style_of(display: bool) -> Style {
    Style::root(display)
}

fn ed_undo_impl(ed: &mut Editor) -> bool {
    let Some((root, cur)) = ed.undo.pop() else { return false };
    let old_root = std::mem::replace(&mut ed.root, root);
    let old_cur = std::mem::replace(&mut ed.cursor, cur);
    ed.redo.push((old_root, old_cur));
    true
}

fn ed_redo_impl(ed: &mut Editor) -> bool {
    let Some((root, cur)) = ed.redo.pop() else { return false };
    let old_root = std::mem::replace(&mut ed.root, root);
    let old_cur = std::mem::replace(&mut ed.cursor, cur);
    ed.undo.push((old_root, old_cur));
    true
}

#[unsafe(no_mangle)]
pub extern "C" fn ed_reset() {
    if let Ok(mut ed) = ed_lock().lock() {
        ed.root = Node::Row(Vec::new());
        ed.cursor = Cursor::default();
        ed.undo.clear();
        ed.redo.clear();
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ed_set_latex(ptr: *const u8, len: usize) {
    let s = unsafe { read_str(ptr, len) };
    if let Ok(mut ed) = ed_lock().lock() {
        ed.root = eqx::latex::parse_latex(&s);
        let end = match &ed.root {
            Node::Row(v) => v.len(),
            _ => 0,
        };
        ed.cursor = Cursor { path: Vec::new(), offset: end };
        ed.undo.clear();
        ed.redo.clear();
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn ed_set_display(d: i32) {
    if let Ok(mut ed) = ed_lock().lock() {
        ed.display = d != 0;
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn ed_get_display() -> i32 {
    ed_lock().lock().map(|e| e.display as i32).unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn ed_latex() -> *mut u8 {
    let tex = ed_lock().lock().map(|e| edit::to_latex(&e.root)).unwrap_or_default();
    put_str(tex)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ed_insert_template(ptr: *const u8, len: usize) -> i32 {
    let name = unsafe { read_str(ptr, len) };
    let Some(t) = tpl_by_name(&name) else { return 0 };
    let Ok(mut ed) = ed_lock().lock() else { return 0 };
    let mut root = std::mem::replace(&mut ed.root, Node::Row(vec![]));
    let mut cur = std::mem::take(&mut ed.cursor);
    let prev_root = root.clone();
    let prev_cur = cur.clone();
    edit::insert_template(&mut root, &mut cur, t);
    ed.root = root;
    ed.cursor = cur;
    ed.undo.push((prev_root, prev_cur));
    if ed.undo.len() > 120 {
        ed.undo.remove(0);
    }
    ed.redo.clear();
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ed_insert_symbol(ptr: *const u8, len: usize) -> i32 {
    let s = unsafe { read_str(ptr, len) };
    if s.is_empty() {
        return 0;
    }
    let Ok(mut ed) = ed_lock().lock() else { return 0 };
    let mut root = std::mem::replace(&mut ed.root, Node::Row(vec![]));
    let mut cur = std::mem::take(&mut ed.cursor);
    let prev_root = root.clone();
    let prev_cur = cur.clone();
    // 多字符（如键盘连续输入）逐个作为独立 Sym 插入，与原生 handle_keys 一致
    let mut any = false;
    for ch in s.chars() {
        if ch.is_control() {
            continue;
        }
        edit::insert_symbol(&mut root, &mut cur, &ch.to_string());
        any = true;
    }
    ed.root = root;
    ed.cursor = cur;
    if any {
        ed.undo.push((prev_root, prev_cur));
        if ed.undo.len() > 120 {
            ed.undo.remove(0);
        }
        ed.redo.clear();
        1
    } else {
        0
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn ed_backspace() -> i32 {
    let Ok(mut ed) = ed_lock().lock() else { return 0 };
    let mut root = std::mem::replace(&mut ed.root, Node::Row(vec![]));
    let mut cur = std::mem::take(&mut ed.cursor);
    let prev_root = root.clone();
    let prev_cur = cur.clone();
    let ok = edit::backspace(&mut root, &mut cur);
    ed.root = root;
    ed.cursor = cur;
    if ok {
        ed.undo.push((prev_root, prev_cur));
        if ed.undo.len() > 120 {
            ed.undo.remove(0);
        }
        ed.redo.clear();
        1
    } else {
        0
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn ed_delete() -> i32 {
    let Ok(mut ed) = ed_lock().lock() else { return 0 };
    let mut root = std::mem::replace(&mut ed.root, Node::Row(vec![]));
    let mut cur = std::mem::take(&mut ed.cursor);
    let prev_root = root.clone();
    let prev_cur = cur.clone();
    let ok = edit::delete(&mut root, &mut cur);
    ed.root = root;
    ed.cursor = cur;
    if ok {
        ed.undo.push((prev_root, prev_cur));
        if ed.undo.len() > 120 {
            ed.undo.remove(0);
        }
        ed.redo.clear();
        1
    } else {
        0
    }
}

/// 方向键移动（0=左 1=右 2=上 3=下），与原生 move_visual 一致
#[unsafe(no_mangle)]
pub extern "C" fn ed_move(dir: i32) -> i32 {
    let d = match dir {
        0 => edit::Dir::Left,
        1 => edit::Dir::Right,
        2 => edit::Dir::Up,
        _ => edit::Dir::Down,
    };
    let Ok(mut ed) = ed_lock().lock() else { return 0 };
    let font = Font::shared_math();
    let style = style_of(ed.display);
    let ed = &mut *ed;
    if edit::move_visual(&ed.root, &mut ed.cursor, d, font, style) {
        1
    } else {
        0
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn ed_undo() -> i32 {
    let Ok(mut ed) = ed_lock().lock() else { return 0 };
    ed_undo_impl(&mut ed) as i32
}

#[unsafe(no_mangle)]
pub extern "C" fn ed_redo() -> i32 {
    let Ok(mut ed) = ed_lock().lock() else { return 0 };
    ed_redo_impl(&mut ed) as i32
}

/// 点击命中：em 坐标（相对公式原点，y 向上）
#[unsafe(no_mangle)]
pub extern "C" fn ed_hit(x: f32, y: f32) -> i32 {
    let Ok(mut ed) = ed_lock().lock() else { return 0 };
    let font = Font::shared_math();
    let style = style_of(ed.display);
    ed.cursor = edit::hit(&ed.root, font, style, x, y);
    1
}

/// 排版度量：width/ascent/descent（em）
#[unsafe(no_mangle)]
pub extern "C" fn ed_metrics() -> *mut u8 {
    let Ok(ed) = ed_lock().lock() else { return put_str("{}".into()) };
    let font = Font::shared_math();
    let lb = layout::layout(&ed.root, font, style_of(ed.display));
    put_str(format!("{{\"width\":{:.4},\"ascent\":{:.4},\"descent\":{:.4}}}", lb.width, lb.ascent, lb.descent))
}

/// 空槽占位框列表（em）
#[unsafe(no_mangle)]
pub extern "C" fn ed_empty_slots() -> *mut u8 {
    let Ok(ed) = ed_lock().lock() else { return put_str("[]".into()) };
    let font = Font::shared_math();
    let style = style_of(ed.display);
    let slots = edit::empty_slots(&ed.root, font, style);
    let mut s = String::from("[");
    for (i, e) in slots.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        s.push_str(&format!(
            "{{\"x\":{:.4},\"y\":{:.4},\"w\":{:.4},\"asc\":{:.4},\"desc\":{:.4}}}",
            e.x, e.y, e.w, e.asc, e.desc
        ));
    }
    s.push(']');
    put_str(s)
}

/// 光标几何（em）；无光标返回 {}（空对象）
#[unsafe(no_mangle)]
pub extern "C" fn ed_cursor() -> *mut u8 {
    let Ok(ed) = ed_lock().lock() else { return put_str("{}".into()) };
    let font = Font::shared_math();
    let style = style_of(ed.display);
    let g = edit::cursor_geom(&ed.root, &ed.cursor, font, style);
    put_str(format!(
        "{{\"x0\":{:.4},\"x1\":{:.4},\"top\":{:.4},\"bottom\":{:.4}}}",
        g.x0, g.x1, g.top, g.bottom
    ))
}
