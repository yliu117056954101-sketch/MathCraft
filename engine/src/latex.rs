//! LaTeX 子集解析器（P0）。
//! 支持：字母/数字/运算符、\frac、\sqrt[n]、^、_、\left...\right、\text、常见希腊字母与符号命令、
//! 间距命令、大运算符（\sum \prod \int \oint）、函数名（\sin \cos \lim ...）。

use crate::ast::Node;

/// 解析诊断（1.8.4 起）：未知命令与字体不支持的文本字符不再完全静默。
/// `unknown_commands` 记形如 `\foo` 的命令名，`warnings` 给人看的一行提示。
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ParseDiag {
    pub unknown_commands: Vec<String>,
    pub warnings: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Cmd(String),
    LBrace,
    RBrace,
    LBracket,
    RBracket,
    Sup,
    Sub,
    Amp,
    Char(char),
}

fn tokenize(src: &str) -> Vec<Tok> {
    let mut out = Vec::new();
    let mut it = src.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '\\' => {
                let mut name = String::new();
                while let Some(&n) = it.peek() {
                    if n.is_ascii_alphabetic() {
                        name.push(n);
                        it.next();
                    } else {
                        break;
                    }
                }
                if name.is_empty() {
                    if let Some(&n) = it.peek() {
                        name.push(n);
                        it.next();
                    }
                }
                out.push(Tok::Cmd(name));
            }
            '{' => out.push(Tok::LBrace),
            '}' => out.push(Tok::RBrace),
            '[' => out.push(Tok::LBracket),
            ']' => out.push(Tok::RBracket),
            '^' => out.push(Tok::Sup),
            '_' => out.push(Tok::Sub),
            '&' => out.push(Tok::Amp),
            ' ' | '\r' | '\n' | '\t' => {}
            _ => out.push(Tok::Char(c)),
        }
    }
    out
}

pub struct Parser {
    toks: Vec<Tok>,
    pos: usize,
    diag: ParseDiag,
}

impl Parser {
    pub fn new(src: &str) -> Self {
        Parser { toks: tokenize(src), pos: 0, diag: ParseDiag::default() }
    }

    fn note_unknown(&mut self, cmd: &str) {
        let name = format!("\\{cmd}");
        if !self.diag.unknown_commands.contains(&name) {
            self.diag.warnings.push(format!("未知命令 {name}：已按字面文本输出"));
            self.diag.unknown_commands.push(name);
        }
    }

    /// \text{...} 等正体文本里出现中文字符时给告警（字体无 CJK 字形，会显示成空白）
    fn note_unsupported_text(&mut self, cmd: &str, s: &str) {
        let bad: String = {
            let mut seen = Vec::new();
            for c in s.chars() {
                let in_cjk = matches!(c as u32, 0x2E80..=0x9FFF | 0xAC00..=0xD7AF | 0xF900..=0xFAFF | 0xFF00..=0xFFEF);
                if in_cjk && !seen.contains(&c) {
                    seen.push(c);
                }
            }
            seen.into_iter().collect()
        };
        if !bad.is_empty() {
            self.diag.warnings.push(format!(
                "\\{cmd}{{{s}}} 含当前数学字体不支持的字符「{bad}」：会显示为空白"
            ));
        }
    }

    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos)
    }

    fn next(&mut self) -> Option<Tok> {
        let t = self.toks.get(self.pos).cloned();
        if t.is_some() {
            self.pos += 1;
        }
        t
    }

    /// 解析到遇到 \right 或结尾（不消费 \right）
    fn parse_seq(&mut self, stop_right: bool) -> Vec<Node> {
        let mut items = Vec::new();
        while let Some(t) = self.peek().cloned() {
            match &t {
                Tok::RBrace => break,
                Tok::Cmd(c) if c == "right" => {
                    if stop_right {
                        break;
                    }
                    // 不配对的 \right：跳过
                    self.next();
                    continue;
                }
                Tok::Sup | Tok::Sub => {
                    // 没有基的上下标：忽略符号本身
                    self.next();
                    continue;
                }
                _ => {}
            }
            if let Some(node) = self.parse_scripted() {
                items.push(node);
            }
        }
        items
    }

    /// 一个原子 + 可选上下标
    fn parse_scripted(&mut self) -> Option<Node> {
        let mut base = self.parse_atom()?;
        let mut sub: Option<Box<Node>> = None;
        let mut sup: Option<Box<Node>> = None;
        loop {
            match self.peek() {
                Some(Tok::Sup) => {
                    self.next();
                    let n = self.parse_arg();
                    sup = Some(Box::new(n));
                }
                Some(Tok::Sub) => {
                    self.next();
                    let n = self.parse_arg();
                    sub = Some(Box::new(n));
                }
                _ => break,
            }
        }
        // \overbrace{X}^{a} / \underbrace{X}_{b}：上下标挂成花括号外侧标注
        if let Node::Brace { label, over, .. } = &mut base {
            if label.is_none() {
                let take = if *over { sup.take() } else { sub.take() };
                *label = take;
            }
        }
        if sub.is_none() && sup.is_none() {
            return Some(base);
        }
        // 空底数 + 后续原子 = 左侧上下标 prescript（{}^{a}_{b} X，同位素/张量写法）
        if matches!(&base, Node::Row(v) if v.is_empty()) && self.next_is_base() {
            if let Some(real) = self.parse_atom() {
                return Some(Node::Prescript { base: Box::new(real), sub, sup });
            }
        }
        Some(Node::Script { base: Box::new(base), sub, sup })
    }

    /// 空底数上下标之后是否还跟着另一个原子（决定按 prescript 还是空底 Script 处理）
    fn next_is_base(&self) -> bool {
        match self.peek() {
            None
            | Some(Tok::RBrace)
            | Some(Tok::RBracket)
            | Some(Tok::Amp)
            | Some(Tok::Sup)
            | Some(Tok::Sub) => false,
            Some(Tok::Cmd(c)) if matches!(c.as_str(), "right" | "end" | "\\") => false,
            _ => true,
        }
    }

    /// 解析一个参数：花括号组或单个原子
    fn parse_arg(&mut self) -> Node {
        match self.peek() {
            Some(Tok::LBrace) => {
                self.next();
                let items = self.parse_seq(false);
                if matches!(self.peek(), Some(Tok::RBrace)) {
                    self.next();
                }
                Node::Row(items)
            }
            _ => self.parse_atom().unwrap_or(Node::Row(vec![])),
        }
    }

    fn parse_raw_group(&mut self) -> String {
        // 消费 { 后，原样读取到配对的 }（保留 LaTeX 原文里的字符）
        let mut depth = 0usize;
        let mut s = String::new();
        while let Some(t) = self.next() {
            match t {
                Tok::LBrace => {
                    depth += 1;
                    s.push('{');
                }
                Tok::RBrace => {
                    if depth == 0 {
                        break;
                    }
                    depth -= 1;
                    s.push('}');
                }
                Tok::Char(c) => s.push(c),
                Tok::Cmd(c) => {
                    s.push('\\');
                    s.push_str(&c);
                    // 命令名后紧跟字母时必须留空格，否则原文回放会粘连（\cdot + m → "\cdotm" 被当成未知命令）
                    if matches!(self.peek(), Some(Tok::Char(n)) if n.is_ascii_alphabetic()) {
                        s.push(' ');
                    }
                }
                _ => {}
            }
        }
        s
    }

    /// 读一个花括号参数原文（不解析，用于颜色名等）；没有 { 时返回空串
    fn parse_raw_arg(&mut self) -> String {
        if matches!(self.peek(), Some(Tok::LBrace)) {
            self.next();
            self.parse_raw_group()
        } else {
            String::new()
        }
    }

    fn parse_delim(&mut self) -> String {
        match self.next() {
            Some(Tok::LBracket) => "[".into(),
            Some(Tok::RBracket) => "]".into(),
            Some(Tok::Char(c)) => match c {
                '.' => String::new(),
                _ => c.to_string(),
            },
            Some(Tok::Cmd(c)) => match c.as_str() {
                "{" => "{".into(),
                "}" => "}".into(),
                "|" => "‖".into(),
                "lbrace" => "{".into(),
                "rbrace" => "}".into(),
                "langle" => "⟨".into(),
                "rangle" => "⟩".into(),
                "vert" => "|".into(),
                "Vert" => "‖".into(),
                "lfloor" => "⌊".into(),
                "rfloor" => "⌋".into(),
                "lceil" => "⌈".into(),
                "rceil" => "⌉".into(),
                _ => String::new(),
            },
            _ => String::new(),
        }
    }

    /// 解析 \begin{env} ... \end{env}（矩阵 / cases / aligned）
    fn parse_env(&mut self, env: &str) -> Node {
        let mut rows: Vec<Vec<Node>> = Vec::new();
        let mut cur_row: Vec<Node> = Vec::new();
        let mut cur_cell: Vec<Node> = Vec::new();
        loop {
            match self.peek().cloned() {
                None => break,
                Some(Tok::Amp) => {
                    self.next();
                    cur_row.push(Node::Row(std::mem::take(&mut cur_cell)));
                }
                Some(Tok::Cmd(c)) if c == "\\" => {
                    self.next();
                    cur_row.push(Node::Row(std::mem::take(&mut cur_cell)));
                    rows.push(std::mem::take(&mut cur_row));
                }
                Some(Tok::Cmd(c)) if c == "end" => {
                    self.next();
                    if matches!(self.peek(), Some(Tok::LBrace)) {
                        self.next();
                        let _ = self.parse_raw_group();
                    }
                    break;
                }
                _ => {
                    if let Some(n) = self.parse_scripted() {
                        cur_cell.push(n);
                    }
                }
            }
        }
        if !cur_cell.is_empty() || !cur_row.is_empty() {
            cur_row.push(Node::Row(cur_cell));
            rows.push(cur_row);
        }
        // 去掉只含空白的末尾空行
        while let Some(last) = rows.last() {
            if last.len() == 1 && matches!(&last[0], Node::Row(v) if v.is_empty()) {
                rows.pop();
            } else {
                break;
            }
        }
        if matches!(env, "multline" | "multline*") {
            return Node::Multline { rows };
        }
        let aligned = matches!(env, "aligned" | "align" | "align*" | "array" | "split" | "eqnarray" | "eqnarray*");
        // gather / gather*：多行居中（不按列对齐，走 Matrix 的居中布局）
        if matches!(env, "gather" | "gather*") {
            return Node::Matrix {
                rows,
                left: String::new(),
                right: String::new(),
                aligned: false,
                cases: false,
            };
        }
        let (left, right): (&str, &str) = match env {
            "pmatrix" => ("(", ")"),
            "bmatrix" => ("[", "]"),
            "Bmatrix" => ("{", "}"),
            "vmatrix" => ("|", "|"),
            "Vmatrix" => ("‖", "‖"),
            "cases" => ("{", ""),
            _ => ("", ""),
        };
        Node::Matrix {
            rows,
            left: left.to_string(),
            right: right.to_string(),
            aligned,
            cases: env == "cases",
        }
    }

    fn parse_atom(&mut self) -> Option<Node> {
        let t = self.next()?;
        match t {
            Tok::LBrace => {
                let items = self.parse_seq(false);
                if matches!(self.peek(), Some(Tok::RBrace)) {
                    self.next();
                }
                Some(Node::Row(items))
            }
            Tok::Char(c) => {
                // 每个普通字符单独成原子，便于排版层按 TeX 原子类加间距
                Some(Node::Sym(c.to_string()))
            }
            Tok::Cmd(cmd) => self.parse_command(&cmd),
            Tok::LBracket => Some(Node::Char_unused_or_sym('[')),
            Tok::RBracket => Some(Node::Sym("]".into())),
            _ => None,
        }
    }

    fn parse_command(&mut self, cmd: &str) -> Option<Node> {
        match cmd {
            "frac" | "dfrac" | "tfrac" => {
                let num = self.parse_arg();
                let den = self.parse_arg();
                Some(Node::Frac { num: Box::new(num), den: Box::new(den) })
            }
            "binom" | "dbinom" | "tbinom" => {
                let num = self.parse_arg();
                let den = self.parse_arg();
                Some(Node::Binom { num: Box::new(num), den: Box::new(den) })
            }
            "overrightarrow" | "overleftarrow" | "overleftrightarrow" => {
                let base = self.parse_arg();
                Some(Node::Arrow {
                    base: Box::new(base),
                    above: None,
                    below: None,
                    left: cmd != "overrightarrow",
                })
            }
            "xrightarrow" | "xleftarrow" => {
                let mut below: Option<Box<Node>> = None;
                if matches!(self.peek(), Some(Tok::LBracket)) {
                    self.next();
                    let mut items = Vec::new();
                    while let Some(t) = self.peek().cloned() {
                        if t == Tok::RBracket {
                            self.next();
                            break;
                        }
                        if let Some(n) = self.parse_scripted() {
                            items.push(n);
                        }
                    }
                    below = Some(Box::new(Node::Row(items)));
                }
                let above = self.parse_arg();
                Some(Node::Arrow {
                    base: Box::new(Node::Row(Vec::new())),
                    above: Some(Box::new(above)),
                    below,
                    left: cmd == "xleftarrow",
                })
            }
            "sqrt" => {
                let mut degree = None;
                if matches!(self.peek(), Some(Tok::LBracket)) {
                    self.next();
                    let mut items = Vec::new();
                    while let Some(t) = self.peek().cloned() {
                        if t == Tok::RBracket {
                            self.next();
                            break;
                        }
                        if let Some(n) = self.parse_scripted() {
                            items.push(n);
                        }
                    }
                    degree = Some(Box::new(Node::Row(items)));
                }
                let radicand = self.parse_arg();
                Some(Node::Sqrt { radicand: Box::new(radicand), degree })
            }
            "left" => {
                let ld = self.parse_delim();
                let items = self.parse_seq(true);
                // 消费 \right 与其定界符
                if let Some(Tok::Cmd(c)) = self.peek().cloned() {
                    if c == "right" {
                        self.next();
                    }
                }
                let rd = self.parse_delim();
                Some(Node::Delim { left: ld, right: rd, inner: Box::new(Node::Row(items)) })
            }
            "begin" => {
                let env = if matches!(self.peek(), Some(Tok::LBrace)) {
                    self.next();
                    self.parse_raw_group()
                } else {
                    String::new()
                };
                Some(self.parse_env(&env))
            }
            "end" => {
                // 不配对的 \end：吞掉 {env}
                if matches!(self.peek(), Some(Tok::LBrace)) {
                    self.next();
                    let _ = self.parse_raw_group();
                }
                None
            }
            "text" | "mathrm" | "operatorname" | "textrm" => {
                if matches!(self.peek(), Some(Tok::LBrace)) {
                    self.next();
                    let s = self.parse_raw_group();
                    if cmd == "mathrm" {
                        // 正体字母（\mathrm{abc}）：不能走 Sym（Sym 的字母默认斜体）。
                        // 若括号内含命令或上下标（如 \mathrm{MN\cdot m}、\mathrm{m^2}），按数学子表达式解析后
                        // 再把字母换成正体（Text）；否则原实现会把 "\cdot" 当普通字符原样画出来。
                        if s.contains('\\') || s.contains('^') || s.contains('_') {
                            let mut sub = Parser::new(&s);
                            let items = sub.parse_seq(false);
                            for u in sub.diag.unknown_commands {
                                if !self.diag.unknown_commands.contains(&u) {
                                    self.diag.unknown_commands.push(u);
                                }
                            }
                            for w in sub.diag.warnings {
                                if !self.diag.warnings.contains(&w) {
                                    self.diag.warnings.push(w);
                                }
                            }
                            Some(uprightize_mathrm(Node::Row(items)))
                        } else {
                            Some(Node::Upright(s))
                        }
                    } else {
                        self.note_unsupported_text(cmd, &s);
                        Some(Node::Text(s))
                    }
                } else {
                    None
                }
            }
            "mathbf" | "mathit" | "mathbb" | "mathcal" | "mathfrak" | "mathsf" | "mathtt" | "boldsymbol" | "bm" => {
                let variant = match cmd {
                    "mathbf" => crate::ast::Variant::Bold,
                    "mathit" => crate::ast::Variant::Italic,
                    "mathbb" => crate::ast::Variant::DoubleStruck,
                    "mathcal" => crate::ast::Variant::Script,
                    "mathfrak" => crate::ast::Variant::Fraktur,
                    "mathsf" => crate::ast::Variant::SansSerif,
                    "mathtt" => crate::ast::Variant::Monospace,
                    _ => crate::ast::Variant::BoldItalic,
                };
                let body = self.parse_arg();
                Some(Node::Fancy { variant, body: Box::new(body) })
            }
            "overset" | "underset" | "stackrel" => {
                let label = self.parse_arg();
                let base = self.parse_arg();
                if cmd == "underset" {
                    Some(Node::Stack { base: Box::new(base), above: None, below: Some(Box::new(label)) })
                } else {
                    Some(Node::Stack { base: Box::new(base), above: Some(Box::new(label)), below: None })
                }
            }
            "boxed" => {
                let base = self.parse_arg();
                Some(Node::Boxed { base: Box::new(base) })
            }
            "phantom" | "hphantom" | "vphantom" => {
                let base = self.parse_arg();
                Some(Node::Phantom { base: Box::new(base) })
            }
            "big" | "bigl" | "bigr" | "bigm" | "Big" | "Bigl" | "Bigr" | "Bigm" | "bigg" | "biggl"
            | "biggr" | "biggm" | "Bigg" | "Biggl" | "Biggr" | "Biggm" => {
                let level = if cmd.starts_with("Bigg") {
                    3
                } else if cmd.starts_with("bigg") {
                    2
                } else if cmd.starts_with("Big") {
                    1
                } else {
                    0
                };
                let ch = self.parse_delim();
                Some(Node::BigDelim { ch, level })
            }
            "textcolor" => {
                let name = self.parse_raw_arg();
                let body = self.parse_arg();
                Some(Node::Color { color: parse_color(&name), body: Box::new(body) })
            }
            "color" => {
                let name = self.parse_raw_arg();
                let body = if matches!(self.peek(), Some(Tok::LBrace)) {
                    self.parse_arg()
                } else {
                    self.parse_atom().unwrap_or(Node::Row(vec![]))
                };
                Some(Node::Color { color: parse_color(&name), body: Box::new(body) })
            }
            "substack" => {
                if matches!(self.peek(), Some(Tok::LBrace)) {
                    self.next();
                    let raw = self.parse_raw_group();
                    let rows: Vec<Vec<Node>> = raw
                        .split("\\\\")
                        .map(|part| vec![parse_latex(part)])
                        .collect();
                    Some(Node::Matrix { rows, left: String::new(), right: String::new(), aligned: false, cases: false })
                } else {
                    None
                }
            }
            "notag" | "nonumber" => None,
            "label" => {
                let name = self.parse_raw_arg();
                Some(Node::Label { name })
            }
            "tag" => {
                // 编号由行间编号功能处理；这里吞掉参数避免把 \tag 文字画进公式
                if matches!(self.peek(), Some(Tok::Char('*'))) {
                    self.next();
                }
                if matches!(self.peek(), Some(Tok::LBrace)) {
                    self.next();
                    let _ = self.parse_raw_group();
                }
                None
            }
            "," => Some(Node::Space(3.0 / 18.0)),
            // 转义字符：\{ \} 输出花括号本身（不是字面反斜杠），其余为 LaTeX 常见转义
            "{" => Some(Node::Sym("{".into())),
            "}" => Some(Node::Sym("}".into())),
            "%" => Some(Node::Sym("%".into())),
            "$" => Some(Node::Sym("$".into())),
            "&" => Some(Node::Sym("&".into())),
            "#" => Some(Node::Sym("#".into())),
            "_" => Some(Node::Sym("_".into())),
            "backslash" => Some(Node::Sym("\\".into())),
            ":" | ">" => Some(Node::Space(4.0 / 18.0)),
            ";" => Some(Node::Space(5.0 / 18.0)),
            "!" => Some(Node::Space(-3.0 / 18.0)),
            " " => Some(Node::Space(0.25)),
            "quad" => Some(Node::Space(1.0)),
            "qquad" => Some(Node::Space(2.0)),
            "limits" | "nolimits" | "displaystyle" | "textstyle" => None,
            _ if crate::ast::AccentKind::from_command(cmd).is_some() => {
                let kind = crate::ast::AccentKind::from_command(cmd).unwrap();
                let base = self.parse_arg();
                Some(Node::Accent { base: Box::new(base), kind })
            }
            "overline" | "underline" => {
                let base = self.parse_arg();
                Some(Node::Overline { base: Box::new(base), under: cmd == "underline" })
            }
            "overbrace" | "underbrace" => {
                let base = self.parse_arg();
                Some(Node::Brace { base: Box::new(base), label: None, over: cmd == "overbrace" })
            }
            _ => {
                if let Some(u) = command_upright(cmd) {
                    return Some(Node::Upright(u.to_string()));
                }
                if let Some(s) = command_symbol(cmd) {
                    return Some(Node::Sym(s.to_string()));
                }
                // 未知命令：保留字面文本（兼容旧图），但写入诊断供 CLI/调用方拦截
                self.note_unknown(cmd);
                Some(Node::Upright(format!("\\{cmd}")))
            }
        }
    }
}

impl Node {
    // 小工具：解析 `[` 这种出现在参数位置的字符
    #[allow(non_snake_case)]
    fn Char_unused_or_sym(c: char) -> Node {
        Node::Sym(c.to_string())
    }
}

fn command_upright(cmd: &str) -> Option<&'static str> {
    Some(match cmd {
        "sin" => "sin",
        "cos" => "cos",
        "tan" => "tan",
        "cot" => "cot",
        "sec" => "sec",
        "csc" => "csc",
        "arcsin" => "arcsin",
        "arccos" => "arccos",
        "arctan" => "arctan",
        "sinh" => "sinh",
        "cosh" => "cosh",
        "tanh" => "tanh",
        "log" => "log",
        "ln" => "ln",
        "lg" => "lg",
        "exp" => "exp",
        "lim" => "lim",
        "max" => "max",
        "min" => "min",
        "sup" => "sup",
        "inf" => "inf",
        "det" => "det",
        "gcd" => "gcd",
        "bmod" | "mod" => "mod",
        "deg" => "deg",
        "dim" => "dim",
        "ker" => "ker",
        "Pr" => "Pr",
        _ => return None,
    })
}

fn command_symbol(cmd: &str) -> Option<&'static str> {
    Some(match cmd {
        // 希腊字母（小写）
        "alpha" => "α",
        "beta" => "β",
        "gamma" => "γ",
        "delta" => "δ",
        "epsilon" => "ϵ",
        "varepsilon" => "ε",
        "zeta" => "ζ",
        "eta" => "η",
        "theta" => "θ",
        "vartheta" => "ϑ",
        "iota" => "ι",
        "kappa" => "κ",
        "lambda" => "λ",
        "mu" => "μ",
        "nu" => "ν",
        "xi" => "ξ",
        "pi" => "π",
        "varpi" => "ϖ",
        "rho" => "ρ",
        "varrho" => "ϱ",
        "sigma" => "σ",
        "varsigma" => "ς",
        "tau" => "τ",
        "upsilon" => "υ",
        "phi" => "ϕ",
        "varphi" => "φ",
        "chi" => "χ",
        "psi" => "ψ",
        "omega" => "ω",
        // 大写希腊
        "Gamma" => "Γ",
        "Delta" => "Δ",
        "Theta" => "Θ",
        "Lambda" => "Λ",
        "Xi" => "Ξ",
        "Pi" => "Π",
        "Sigma" => "Σ",
        "Upsilon" => "Υ",
        "Phi" => "Φ",
        "Psi" => "Ψ",
        "Omega" => "Ω",
        // 运算符与关系
        "pm" => "±",
        "mp" => "∓",
        "times" => "×",
        "div" => "÷",
        "cdot" => "⋅",
        "circ" => "∘",
        "le" | "leq" => "≤",
        "ge" | "geq" => "≥",
        "ne" | "neq" => "≠",
        "approx" => "≈",
        "equiv" => "≡",
        "sim" => "∼",
        "cong" => "≅",
        "simeq" => "≃",
        "asymp" => "≍",
        "propto" => "∝",
        "ll" => "≪",
        "gg" => "≫",
        "prec" => "≺",
        "succ" => "≻",
        "preceq" => "⪯",
        "succeq" => "⪰",
        // 二元运算（1.8.4：张量积/直和/圈运算等）
        "otimes" => "⊗",
        "bigotimes" => "⨂",
        "oplus" => "⊕",
        "bigoplus" => "⨁",
        "ominus" => "⊖",
        "odot" => "⊙",
        "bigodot" => "⨀",
        "oslash" => "⊘",
        "boxtimes" => "⊠",
        "boxplus" => "⊞",
        "boxminus" => "⊟",
        "boxdot" => "⊡",
        "ltimes" => "⋉",
        "rtimes" => "⋊",
        "bowtie" => "⋈",
        "wedge" | "land" => "∧",
        "vee" | "lor" => "∨",
        "neg" | "lnot" => "¬",
        "top" => "⊤",
        "star" => "⋆",
        "vdash" => "⊢",
        "models" => "⊨",
        "therefore" => "∴",
        "because" => "∵",
        "infty" => "∞",
        "partial" => "∂",
        "nabla" => "∇",
        "to" | "rightarrow" => "→",
        "leftarrow" => "←",
        "Rightarrow" => "⇒",
        "Leftarrow" => "⇐",
        "Leftrightarrow" => "⇔",
        "leftrightarrow" => "↔",
        "in" => "∈",
        "notin" => "∉",
        "subset" => "⊂",
        "subseteq" => "⊆",
        "cup" => "∪",
        "cap" => "∩",
        "emptyset" => "∅",
        "forall" => "∀",
        "exists" => "∃",
        "cdotp" => "⋅",
        "ast" => "∗",
        "prime" => "′",
        "ldots" | "dots" => "…",
        "cdots" => "⋯",
        "vdots" => "⋮",
        "ddots" => "⋱",
        "angle" => "∠",
        "perp" => "⊥",
        "parallel" => "∥",
        "mid" => "∣",
        "langle" => "⟨",
        "rangle" => "⟩",
        // 花括号/方括号/竖线的“有名字的”命令（与 \{ \} \| 等价，普通位置可用；\left..\right 之外）
        "lbrace" => "{",
        "rbrace" => "}",
        "lbrack" => "[",
        "rbrack" => "]",
        "vert" | "|" => "|",
        "Vert" => "‖",
        // 大运算符
        "sum" => "∑",
        "prod" => "∏",
        "coprod" => "∐",
        "int" => "∫",
        "iint" => "∬",
        "iiint" => "∭",
        "oint" => "∮",
        "bigcup" => "⋃",
        "bigcap" => "⋂",
        "bigvee" => "⋁",
        "bigwedge" => "⋀",
        _ => return None,
    })
}

/// 解析颜色名（xcolor 常用名）或 #RRGGBB / RRGGBB；未识别时用默认墨色 #000000
fn parse_color(name: &str) -> [u8; 3] {
    let s = name.trim();
    let hex = s.strip_prefix('#').unwrap_or(s);
    if hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        if let Ok(v) = u32::from_str_radix(hex, 16) {
            return [((v >> 16) & 0xff) as u8, ((v >> 8) & 0xff) as u8, (v & 0xff) as u8];
        }
    }
    match s.to_ascii_lowercase().as_str() {
        "red" => [220, 38, 38],
        "blue" => [37, 99, 235],
        "green" => [22, 163, 74],
        "orange" => [234, 88, 12],
        "purple" | "violet" => [147, 51, 234],
        "cyan" => [8, 145, 178],
        "magenta" => [219, 39, 119],
        "yellow" => [202, 138, 4],
        "teal" => [13, 148, 136],
        "brown" => [120, 53, 15],
        "navy" => [30, 58, 138],
        "olive" => [101, 163, 13],
        "maroon" => [127, 29, 29],
        "lime" => [101, 163, 13],
        "pink" => [219, 39, 119],
        "gray" | "grey" => [107, 114, 128],
        "white" => [255, 255, 255],
        "black" => [0, 0, 0],
        _ => [0, 0, 0],
    }
}


/// \mathrm{...} 内含命令/上下标时的处理：把子表达式里的字母字形改成正体（Text），
/// 运算符（如 \cdot 解析出的 "⋅"）保持 Sym 以保留二元运算符间距。
fn uprightize_mathrm(node: Node) -> Node {
    match node {
        Node::Sym(s) => split_upright_sym(&s),
        Node::Row(items) => Node::Row(items.into_iter().map(uprightize_mathrm).collect()),
        Node::Frac { num, den } => Node::Frac { num: Box::new(uprightize_mathrm(*num)), den: Box::new(uprightize_mathrm(*den)) },
        Node::Binom { num, den } => Node::Binom { num: Box::new(uprightize_mathrm(*num)), den: Box::new(uprightize_mathrm(*den)) },
        Node::Arrow { base, above, below, left } => Node::Arrow {
            base: Box::new(uprightize_mathrm(*base)),
            above: above.map(|n| Box::new(uprightize_mathrm(*n))),
            below: below.map(|n| Box::new(uprightize_mathrm(*n))),
            left,
        },
        Node::Sqrt { radicand, degree } => Node::Sqrt {
            radicand: Box::new(uprightize_mathrm(*radicand)),
            degree: degree.map(|n| Box::new(uprightize_mathrm(*n))),
        },
        Node::Script { base, sub, sup } => Node::Script {
            base: Box::new(uprightize_mathrm(*base)),
            sub: sub.map(|n| Box::new(uprightize_mathrm(*n))),
            sup: sup.map(|n| Box::new(uprightize_mathrm(*n))),
        },
        Node::Delim { left, right, inner } => Node::Delim { left, right, inner: Box::new(uprightize_mathrm(*inner)) },
        Node::Accent { base, kind } => Node::Accent { base: Box::new(uprightize_mathrm(*base)), kind },
        Node::Overline { base, under } => Node::Overline { base: Box::new(uprightize_mathrm(*base)), under },
        Node::Brace { base, label, over } => Node::Brace {
            base: Box::new(uprightize_mathrm(*base)),
            label: label.map(|n| Box::new(uprightize_mathrm(*n))),
            over,
        },
        Node::Prescript { base, sub, sup } => Node::Prescript {
            base: Box::new(uprightize_mathrm(*base)),
            sub: sub.map(|n| Box::new(uprightize_mathrm(*n))),
            sup: sup.map(|n| Box::new(uprightize_mathrm(*n))),
        },
        Node::Matrix { rows, left, right, aligned, cases } => Node::Matrix {
            rows: rows.into_iter().map(|r| r.into_iter().map(uprightize_mathrm).collect()).collect(),
            left, right, aligned, cases,
        },
        Node::Fancy { variant, body } => Node::Fancy { variant, body: Box::new(uprightize_mathrm(*body)) },
        Node::Stack { base, above, below } => Node::Stack {
            base: Box::new(uprightize_mathrm(*base)),
            above: above.map(|n| Box::new(uprightize_mathrm(*n))),
            below: below.map(|n| Box::new(uprightize_mathrm(*n))),
        },
        Node::Boxed { base } => Node::Boxed { base: Box::new(uprightize_mathrm(*base)) },
        Node::Phantom { base } => Node::Phantom { base: Box::new(uprightize_mathrm(*base)) },
        Node::Color { color, body } => Node::Color { color, body: Box::new(uprightize_mathrm(*body)) },
        Node::Multline { rows } => Node::Multline { rows: rows.into_iter().map(|r| r.into_iter().map(uprightize_mathrm).collect()).collect() },
        Node::Tagged { body, tag, star } => Node::Tagged { body: Box::new(uprightize_mathrm(*body)), tag, star },
        other => other,
    }
}

/// 把 Sym 里的字母段变成正体 Text，数字/运算符段保持 Sym（保留二元运算符间距）。
fn split_upright_sym(s: &str) -> Node {
    let mut parts: Vec<Node> = Vec::new();
    let mut cur = String::new();
    let mut cur_alpha = false;
    for ch in s.chars() {
        let alpha = ch.is_alphabetic();
        if cur.is_empty() {
            cur.push(ch);
            cur_alpha = alpha;
        } else if alpha == cur_alpha {
            cur.push(ch);
        } else {
            parts.push(if cur_alpha { Node::Text(std::mem::take(&mut cur)) } else { Node::Sym(std::mem::take(&mut cur)) });
            cur.push(ch);
            cur_alpha = alpha;
        }
    }
    if !cur.is_empty() {
        parts.push(if cur_alpha { Node::Text(cur) } else { Node::Sym(cur) });
    }
    match parts.len() {
        0 => Node::Row(vec![]),
        1 => parts.pop().unwrap(),
        _ => Node::Row(parts),
    }
}

/// 把 LaTeX 解析为 AST，并返回诊断（未知命令 / 字体不支持的文本字符）。
/// 遇到无法识别的命令仍不报错（保持旧图兼容），但会记入 `diag.unknown_commands` 与 `diag.warnings`。
/// 顶层出现 \tag{...} / \tag*{...} 时摘出并包裹整条公式为 Node::Tagged（编号渲染在右侧）。
pub fn parse_latex_checked(src: &str) -> (Node, ParseDiag) {
    let toks = tokenize(src);
    let (toks2, tag) = take_top_level_tag(toks);
    let mut p = Parser { toks: toks2, pos: 0, diag: ParseDiag::default() };
    let items = p.parse_seq(false);
    let body = Node::Row(items);
    let node = match tag {
        Some((t, star)) => Node::Tagged { body: Box::new(body), tag: t, star },
        None => body,
    };
    (node, p.diag)
}

/// 把 LaTeX 解析为 AST（不返回诊断的旧接口，行为兼容）。
pub fn parse_latex(src: &str) -> Node {
    parse_latex_checked(src).0
}

/// 从 token 流中摘出顶层 \tag / \tag*{文本}（跳过花括号与 \begin..\end 环境内部）
fn take_top_level_tag(toks: Vec<Tok>) -> (Vec<Tok>, Option<(String, bool)>) {
    let mut out: Vec<Tok> = Vec::with_capacity(toks.len());
    let mut tag: Option<(String, bool)> = None;
    let mut i = 0usize;
    let mut brace = 0i32;
    let mut env = 0i32;
    while i < toks.len() {
        match &toks[i] {
            Tok::LBrace => {
                brace += 1;
                out.push(toks[i].clone());
                i += 1;
            }
            Tok::RBrace => {
                brace -= 1;
                out.push(toks[i].clone());
                i += 1;
            }
            Tok::Cmd(c) if brace == 0 && env == 0 && c == "begin" => {
                env += 1;
                out.push(toks[i].clone());
                i += 1;
            }
            Tok::Cmd(c) if brace == 0 && env == 0 && c == "end" => {
                env -= 1;
                out.push(toks[i].clone());
                i += 1;
            }
            Tok::Cmd(c) if brace == 0 && env == 0 && c == "tag" => {
                let mut j = i + 1;
                let mut star = false;
                if matches!(toks.get(j), Some(Tok::Char('*'))) {
                    star = true;
                    j += 1;
                }
                let mut txt = String::new();
                if matches!(toks.get(j), Some(Tok::LBrace)) {
                    j += 1;
                    let mut depth = 1i32;
                    while j < toks.len() {
                        match &toks[j] {
                            Tok::LBrace => {
                                depth += 1;
                                txt.push('{');
                            }
                            Tok::RBrace => {
                                depth -= 1;
                                if depth == 0 {
                                    j += 1;
                                    break;
                                }
                                txt.push('}');
                            }
                            Tok::Char(ch) => txt.push(*ch),
                            Tok::Cmd(cc) => {
                                txt.push('\\');
                                txt.push_str(cc);
                            }
                            _ => {}
                        }
                        j += 1;
                    }
                }
                let t = txt.trim().to_string();
                if !t.is_empty() {
                    tag = Some((t, star));
                }
                i = j;
            }
            t => {
                out.push(t.clone());
                i += 1;
            }
        }
    }
    (out, tag)
}
