//! 公式语义树（唯一真相源）。
//! P0 子集：Row / Symbol / Text / Frac / Sqrt / Script / Delim / Space。

#[derive(Clone, Debug, PartialEq)]
pub enum Node {
    /// 水平排列的一组节点
    Row(Vec<Node>),
    /// 一串数学符号/字母/数字/运算符（排版时逐字符取字形；字母默认斜体）
    Sym(String),
    /// 正体算子/函数名（\sin \lim \det 等）
    Upright(String),
    /// \text{...}：正体文本
    Text(String),
    /// 分式
    Frac { num: Box<Node>, den: Box<Node> },
    /// 二项式系数 \binom{n}{k}：无分数线的上下堆叠 + 圆括号（编辑槽沿用 FracNum/FracDen）
    Binom { num: Box<Node>, den: Box<Node> },
    /// 箭头结构：
    /// - \overrightarrow{X} / \overleftarrow{X}：base 上方带箭头（above/below 为 None）
    /// - \xrightarrow[below]{above} / \xleftarrow[below]{above}：可标注箭头（base 为空的 Row）
    Arrow { base: Box<Node>, above: Option<Box<Node>>, below: Option<Box<Node>>, left: bool },
    /// 根式：radicand 被开方，degree 为可选次数
    Sqrt { radicand: Box<Node>, degree: Option<Box<Node>> },
    /// 上下标（可同时有）
    Script { base: Box<Node>, sub: Option<Box<Node>>, sup: Option<Box<Node>> },
    /// \left...\right 定界符
    Delim { left: String, right: String, inner: Box<Node> },
    /// 重音（\hat \bar \vec \tilde \dot \ddot \check \breve \acute \grave \widehat \widetilde）
    Accent { base: Box<Node>, kind: AccentKind },
    /// 上/下划线（\overline / \underline）
    Overline { base: Box<Node>, under: bool },
    /// 上/下花括号（\overbrace / \underbrace）；label 为花括号外侧的标注（script 字号）
    Brace { base: Box<Node>, label: Option<Box<Node>>, over: bool },
    /// 左侧上下标（prescript）：{}^{a}_{b} X / 同位素、张量
    Prescript { base: Box<Node>, sub: Option<Box<Node>>, sup: Option<Box<Node>> },
    /// 多行多列结构：矩阵 / cases / aligned
    Matrix {
        rows: Vec<Vec<Node>>,
        /// 左定界符（空串表示没有）
        left: String,
        /// 右定界符
        right: String,
        /// true = aligned 风格（列交替右/左对齐）；false = 居中
        aligned: bool,
        /// true = cases 风格（条件列与表达式列之间留 \quad，左大括号更高）
        cases: bool,
    },
    /// 显式空白（em）
    Space(f32),
    /// 字体变体：\mathbf \mathit \mathbb \mathcal \mathfrak \mathsf \mathtt \boldsymbol \bm
    Fancy { variant: Variant, body: Box<Node> },
    /// 上下堆叠标注：\overset{above}{base} / \underset{below}{base} / \stackrel{above}{base}
    Stack { base: Box<Node>, above: Option<Box<Node>>, below: Option<Box<Node>> },
    /// \boxed{...}：带边框
    Boxed { base: Box<Node> },
    /// \phantom{...}：占位（宽高保留、不绘制）
    Phantom { base: Box<Node> },
    /// 手动尺寸定界符：\big \Big \bigg \Bigg（及 l/r/m 变体），level 0..=3 → 1.2/1.8/2.4/3.0 倍
    BigDelim { ch: String, level: u8 },
    /// \color{red}{...} / \textcolor{red}{...}：RGB 颜色
    Color { color: [u8; 3], body: Box<Node> },
    /// multline 环境：首行左对齐、末行右对齐、中间行居中
    Multline { rows: Vec<Vec<Node>> },
    /// \label{name}：零尺寸标签（编号/交叉引用用；不绘制、不占位）
    Label { name: String },
    /// 带编号公式：\tag{编号} / \tag*{编号}（顶层把 \tag 摘出并包裹整条公式；默认右侧画 (编号)）
    Tagged { body: Box<Node>, tag: String, star: bool },
}

impl Node {
    pub fn row(items: Vec<Node>) -> Node {
        Node::Row(items)
    }
}

/// 重音种类（mark 为字体里的组合重音符）
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AccentKind {
    Hat,
    Bar,
    Vec,
    Tilde,
    Dot,
    Ddot,
    Check,
    Breve,
    Acute,
    Grave,
    WideHat,
    WideTilde,
}

impl AccentKind {
    pub fn mark(self) -> char {
        match self {
            AccentKind::Hat | AccentKind::WideHat => '\u{0302}',
            AccentKind::Bar => '\u{0304}',
            AccentKind::Vec => '\u{20D7}',
            AccentKind::Tilde | AccentKind::WideTilde => '\u{0303}',
            AccentKind::Dot => '\u{0307}',
            AccentKind::Ddot => '\u{0308}',
            AccentKind::Check => '\u{030C}',
            AccentKind::Breve => '\u{0306}',
            AccentKind::Acute => '\u{0301}',
            AccentKind::Grave => '\u{0300}',
        }
    }

    pub fn is_wide(self) -> bool {
        matches!(self, AccentKind::WideHat | AccentKind::WideTilde)
    }

    pub fn command(self) -> &'static str {
        match self {
            AccentKind::Hat => "hat",
            AccentKind::Bar => "bar",
            AccentKind::Vec => "vec",
            AccentKind::Tilde => "tilde",
            AccentKind::Dot => "dot",
            AccentKind::Ddot => "ddot",
            AccentKind::Check => "check",
            AccentKind::Breve => "breve",
            AccentKind::Acute => "acute",
            AccentKind::Grave => "grave",
            AccentKind::WideHat => "widehat",
            AccentKind::WideTilde => "widetilde",
        }
    }

    pub fn from_command(cmd: &str) -> Option<AccentKind> {
        Some(match cmd {
            "hat" => AccentKind::Hat,
            "bar" => AccentKind::Bar,
            "vec" => AccentKind::Vec,
            "tilde" => AccentKind::Tilde,
            "dot" => AccentKind::Dot,
            "ddot" => AccentKind::Ddot,
            "check" => AccentKind::Check,
            "breve" => AccentKind::Breve,
            "acute" => AccentKind::Acute,
            "grave" => AccentKind::Grave,
            "widehat" => AccentKind::WideHat,
            "widetilde" => AccentKind::WideTilde,
            _ => return None,
        })
    }
}

/// 数学字母字体变体（Unicode Mathematical Alphanumeric Symbols）
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Variant {
    Normal,
    Bold,
    Italic,
    BoldItalic,
    DoubleStruck,
    Script,
    Fraktur,
    SansSerif,
    Monospace,
}

impl Variant {
    pub fn command(self) -> &'static str {
        match self {
            Variant::Normal => "",
            Variant::Bold => "mathbf",
            Variant::Italic => "mathit",
            Variant::BoldItalic => "boldsymbol",
            Variant::DoubleStruck => "mathbb",
            Variant::Script => "mathcal",
            Variant::Fraktur => "mathfrak",
            Variant::SansSerif => "mathsf",
            Variant::Monospace => "mathtt",
        }
    }
}
