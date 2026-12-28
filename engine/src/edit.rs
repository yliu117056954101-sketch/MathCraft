//! 结构化编辑（二维光标）：MathType 式的模板插入、槽间移动、删改、LaTeX 序列化，
//! 以及光标的几何定位与点击命中（基于排版层的槽解析）。
//!
//! 光标模型：`Cursor { path, offset }`——`path` 是从根到“当前容器节点”的槽路径
//! （穿过 Row 的 `Item(i)` 与结构槽如 `FracNum`），容器按“一串节点”（Row）看待，
//! `offset` 是这串节点里的插入位置（0..=len）。

use crate::ast::{AccentKind, Node};
use crate::font::Font;
use crate::layout::{layout, SlotBox, SlotKind, Style};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cursor {
    pub path: Vec<SlotKind>,
    pub offset: usize,
}

/// 模板面板上的结构模板
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Template {
    Frac,
    Binom,
    Sqrt,
    SqrtDeg,
    Sup,
    Sub,
    SupSub,
    Sum,
    Prod,
    Coprod,
    Union,
    Intersect,
    Wedge,
    Vee,
    Int,
    Iint,
    Iiint,
    Oint,
    Limit,
    FnLog,
    FnLn,
    FnMax,
    FnMin,
    FnSup,
    FnInf,
    Paren,
    Bracket,
    Brace,
    Angle,
    Norm,
    Abs,
    Floor,
    Ceil,
    LeftOnly,
    Matrix2,
    Mat12,
    Mat21,
    Mat13,
    Mat31,
    Mat33,
    MatBracket2,
    MatDet2,
    Cases,
    Aligned,
    OverRight,
    OverLeft,
    XRight,
    XLeft,
    Prescript,
    Overline,
    Underline,
    Overbrace,
    Underbrace,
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

fn empty_matrix(rows: usize, cols: usize, left: &str, right: &str, aligned: bool) -> Node {
    Node::Matrix {
        rows: (0..rows).map(|_| (0..cols).map(|_| Node::Row(Vec::new())).collect()).collect(),
        left: left.to_string(),
        right: right.to_string(),
        aligned,
        cases: false,
    }
}

/// 模板对应的节点与默认进入的槽
pub fn template_node(t: Template) -> (Node, Option<SlotKind>) {
    let empty = || Node::Row(Vec::new());
    let big = |ch: &str| -> (Node, Option<SlotKind>) {
        (
            Node::Script {
                base: Box::new(Node::Sym(ch.into())),
                sub: Some(Box::new(empty())),
                sup: Some(Box::new(empty())),
            },
            Some(SlotKind::ScriptSub),
        )
    };
    let func = |name: &str| -> (Node, Option<SlotKind>) {
        (
            Node::Script {
                base: Box::new(Node::Upright(name.into())),
                sub: Some(Box::new(empty())),
                sup: None,
            },
            Some(SlotKind::ScriptSub),
        )
    };
    let delim = |l: &str, r: &str| -> (Node, Option<SlotKind>) {
        (Node::Delim { left: l.into(), right: r.into(), inner: Box::new(empty()) }, Some(SlotKind::DelimInner))
    };
    let mat = |node: Node| -> (Node, Option<SlotKind>) { (node, Some(SlotKind::Cell(0, 0))) };
    let acc = |kind: AccentKind| -> (Node, Option<SlotKind>) {
        (Node::Accent { base: Box::new(empty()), kind }, Some(SlotKind::DecorBase))
    };
    match t {
        Template::Frac => (
            Node::Frac { num: Box::new(empty()), den: Box::new(empty()) },
            Some(SlotKind::FracNum),
        ),
        Template::Binom => (
            Node::Binom { num: Box::new(empty()), den: Box::new(empty()) },
            Some(SlotKind::FracNum),
        ),
        Template::Sqrt => (
            Node::Sqrt { radicand: Box::new(empty()), degree: None },
            Some(SlotKind::SqrtRad),
        ),
        Template::SqrtDeg => (
            Node::Sqrt { radicand: Box::new(empty()), degree: Some(Box::new(empty())) },
            Some(SlotKind::SqrtDeg),
        ),
        Template::Sup => (
            Node::Script { base: Box::new(empty()), sub: None, sup: Some(Box::new(empty())) },
            Some(SlotKind::ScriptSup),
        ),
        Template::Sub => (
            Node::Script { base: Box::new(empty()), sub: Some(Box::new(empty())), sup: None },
            Some(SlotKind::ScriptSub),
        ),
        Template::SupSub => (
            Node::Script { base: Box::new(empty()), sub: Some(Box::new(empty())), sup: Some(Box::new(empty())) },
            Some(SlotKind::ScriptBase),
        ),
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
        Template::Limit => (
            Node::Script {
                base: Box::new(Node::Upright("lim".into())),
                sub: Some(Box::new(empty())),
                sup: None,
            },
            Some(SlotKind::ScriptSub),
        ),
        Template::FnLog => func("log"),
        Template::FnLn => (Node::Upright("ln".into()), None),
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
        Template::Matrix2 => mat(empty_matrix(2, 2, "(", ")", false)),
        Template::Mat12 => mat(empty_matrix(1, 2, "(", ")", false)),
        Template::Mat21 => mat(empty_matrix(2, 1, "(", ")", false)),
        Template::Mat13 => mat(empty_matrix(1, 3, "(", ")", false)),
        Template::Mat31 => mat(empty_matrix(3, 1, "(", ")", false)),
        Template::Mat33 => mat(empty_matrix(3, 3, "(", ")", false)),
        Template::MatBracket2 => mat(empty_matrix(2, 2, "[", "]", false)),
        Template::MatDet2 => mat(empty_matrix(2, 2, "|", "|", false)),
        Template::Cases => (
            Node::Matrix {
                rows: vec![vec![empty(), empty()], vec![empty(), empty()]],
                left: "{".into(),
                right: String::new(),
                aligned: false,
                cases: true,
            },
            Some(SlotKind::Cell(0, 0)),
        ),
        Template::Aligned => mat(empty_matrix(2, 2, "", "", true)),
        Template::OverRight => (
            Node::Arrow { base: Box::new(empty()), above: None, below: None, left: false },
            Some(SlotKind::ArrowBase),
        ),
        Template::OverLeft => (
            Node::Arrow { base: Box::new(empty()), above: None, below: None, left: true },
            Some(SlotKind::ArrowBase),
        ),
        Template::XRight => (
            Node::Arrow {
                base: Box::new(empty()),
                above: Some(Box::new(empty())),
                below: Some(Box::new(empty())),
                left: false,
            },
            Some(SlotKind::ArrowAbove),
        ),
        Template::XLeft => (
            Node::Arrow {
                base: Box::new(empty()),
                above: Some(Box::new(empty())),
                below: Some(Box::new(empty())),
                left: true,
            },
            Some(SlotKind::ArrowAbove),
        ),
        Template::Prescript => (
            Node::Prescript {
                base: Box::new(empty()),
                sub: Some(Box::new(empty())),
                sup: Some(Box::new(empty())),
            },
            Some(SlotKind::PreSup),
        ),
        Template::Overline => (Node::Overline { base: Box::new(empty()), under: false }, Some(SlotKind::DecorBase)),
        Template::Underline => (Node::Overline { base: Box::new(empty()), under: true }, Some(SlotKind::DecorBase)),
        Template::Overbrace => (
            Node::Brace { base: Box::new(empty()), label: Some(Box::new(empty())), over: true },
            Some(SlotKind::DecorBase),
        ),
        Template::Underbrace => (
            Node::Brace { base: Box::new(empty()), label: Some(Box::new(empty())), over: false },
            Some(SlotKind::DecorBase),
        ),
        Template::Hat => acc(AccentKind::Hat),
        Template::Bar => acc(AccentKind::Bar),
        Template::Vec => acc(AccentKind::Vec),
        Template::Tilde => acc(AccentKind::Tilde),
        Template::Dot => acc(AccentKind::Dot),
        Template::Ddot => acc(AccentKind::Ddot),
        Template::Check => acc(AccentKind::Check),
        Template::Breve => acc(AccentKind::Breve),
        Template::Acute => acc(AccentKind::Acute),
        Template::Grave => acc(AccentKind::Grave),
        Template::WideHat => acc(AccentKind::WideHat),
        Template::WideTilde => acc(AccentKind::WideTilde),
    }
}

// ---------- AST 寻址 ----------

fn resolve<'a>(node: &'a Node, path: &[SlotKind]) -> Option<&'a Node> {
    let Some((&first, rest)) = path.split_first() else { return Some(node) };
    let child: &Node = match (node, first) {
        (Node::Row(items), SlotKind::Item(i)) => items.get(i)?,
        (Node::Frac { num, .. }, SlotKind::FracNum) => num,
        (Node::Frac { den, .. }, SlotKind::FracDen) => den,
        (Node::Binom { num, .. }, SlotKind::FracNum) => num,
        (Node::Binom { den, .. }, SlotKind::FracDen) => den,
        (Node::Arrow { base, .. }, SlotKind::ArrowBase) => base,
        (Node::Arrow { above, .. }, SlotKind::ArrowAbove) => above.as_deref()?,
        (Node::Arrow { below, .. }, SlotKind::ArrowBelow) => below.as_deref()?,
        (Node::Accent { base, .. }, SlotKind::DecorBase) => base,
        (Node::Overline { base, .. }, SlotKind::DecorBase) => base,
        (Node::Brace { base, .. }, SlotKind::DecorBase) => base,
        (Node::Brace { label, .. }, SlotKind::BraceLabel) => label.as_deref()?,
        (Node::Prescript { base, .. }, SlotKind::PreBase) => base,
        (Node::Prescript { sub, .. }, SlotKind::PreSub) => sub.as_deref()?,
        (Node::Prescript { sup, .. }, SlotKind::PreSup) => sup.as_deref()?,
        (Node::Sqrt { radicand, .. }, SlotKind::SqrtRad) => radicand,
        (Node::Sqrt { degree, .. }, SlotKind::SqrtDeg) => degree.as_deref()?,
        (Node::Script { base, .. }, SlotKind::ScriptBase) => base,
        (Node::Script { sub, .. }, SlotKind::ScriptSub) => sub.as_deref()?,
        (Node::Script { sup, .. }, SlotKind::ScriptSup) => sup.as_deref()?,
        (Node::Delim { inner, .. }, SlotKind::DelimInner) => inner,
        (Node::Matrix { rows, .. }, SlotKind::Cell(r, c)) => rows.get(r)?.get(c)?,
        (Node::Multline { rows }, SlotKind::Cell(r, _)) => rows.get(r)?.get(0)?,
        (Node::Fancy { body, .. }, SlotKind::DecorBase) => body,
        (Node::Boxed { base }, SlotKind::DecorBase) => base,
        (Node::Phantom { base }, SlotKind::DecorBase) => base,
        (Node::Color { body, .. }, SlotKind::DecorBase) => body,
        (Node::Stack { base, .. }, SlotKind::DecorBase) => base,
        (Node::Stack { above, .. }, SlotKind::StackAbove) => above.as_deref()?,
        (Node::Stack { below, .. }, SlotKind::StackBelow) => below.as_deref()?,
        (Node::Tagged { body, .. }, SlotKind::DecorBase) => body,
        _ => return None,
    };
    resolve(child, rest)
}

fn resolve_mut<'a>(node: &'a mut Node, path: &[SlotKind]) -> Option<&'a mut Node> {
    let Some((&first, rest)) = path.split_first() else { return Some(node) };
    let child: &mut Node = match (node, first) {
        (Node::Row(items), SlotKind::Item(i)) => items.get_mut(i)?,
        (Node::Frac { num, .. }, SlotKind::FracNum) => &mut **num,
        (Node::Frac { den, .. }, SlotKind::FracDen) => &mut **den,
        (Node::Binom { num, .. }, SlotKind::FracNum) => &mut **num,
        (Node::Binom { den, .. }, SlotKind::FracDen) => &mut **den,
        (Node::Arrow { base, .. }, SlotKind::ArrowBase) => &mut **base,
        (Node::Arrow { above, .. }, SlotKind::ArrowAbove) => above.as_deref_mut()?,
        (Node::Arrow { below, .. }, SlotKind::ArrowBelow) => below.as_deref_mut()?,
        (Node::Accent { base, .. }, SlotKind::DecorBase) => &mut **base,
        (Node::Overline { base, .. }, SlotKind::DecorBase) => &mut **base,
        (Node::Brace { base, .. }, SlotKind::DecorBase) => &mut **base,
        (Node::Brace { label, .. }, SlotKind::BraceLabel) => label.as_deref_mut()?,
        (Node::Prescript { base, .. }, SlotKind::PreBase) => &mut **base,
        (Node::Prescript { sub, .. }, SlotKind::PreSub) => sub.as_deref_mut()?,
        (Node::Prescript { sup, .. }, SlotKind::PreSup) => sup.as_deref_mut()?,
        (Node::Sqrt { radicand, .. }, SlotKind::SqrtRad) => &mut **radicand,
        (Node::Sqrt { degree, .. }, SlotKind::SqrtDeg) => degree.as_deref_mut()?,
        (Node::Script { base, .. }, SlotKind::ScriptBase) => &mut **base,
        (Node::Script { sub, .. }, SlotKind::ScriptSub) => sub.as_deref_mut()?,
        (Node::Script { sup, .. }, SlotKind::ScriptSup) => sup.as_deref_mut()?,
        (Node::Delim { inner, .. }, SlotKind::DelimInner) => &mut **inner,
        (Node::Matrix { rows, .. }, SlotKind::Cell(r, c)) => rows.get_mut(r)?.get_mut(c)?,
        (Node::Multline { rows }, SlotKind::Cell(r, _)) => rows.get_mut(r)?.get_mut(0)?,
        (Node::Fancy { body, .. }, SlotKind::DecorBase) => body,
        (Node::Boxed { base }, SlotKind::DecorBase) => base,
        (Node::Phantom { base }, SlotKind::DecorBase) => base,
        (Node::Color { body, .. }, SlotKind::DecorBase) => body,
        (Node::Stack { base, .. }, SlotKind::DecorBase) => base,
        (Node::Stack { above, .. }, SlotKind::StackAbove) => above.as_deref_mut()?,
        (Node::Stack { below, .. }, SlotKind::StackBelow) => below.as_deref_mut()?,
        (Node::Tagged { body, .. }, SlotKind::DecorBase) => body,
        _ => return None,
    };
    resolve_mut(child, rest)
}

/// 把容器节点保证为 Row（单节点/空时包装），返回其条目数与偏移
fn row_mut(n: &mut Node) -> &mut Vec<Node> {
    if !matches!(n, Node::Row(_)) {
        let old = std::mem::replace(n, Node::Row(Vec::new()));
        *n = Node::Row(vec![old]);
    }
    match n {
        Node::Row(v) => v,
        _ => unreachable!(),
    }
}

fn len_of(n: &Node) -> usize {
    match n {
        Node::Row(v) => v.len(),
        _ => 1,
    }
}

/// 当前光标所在容器（行）的节点数，供 Home/End 等使用
pub fn row_len(root: &Node, cur: &Cursor) -> usize {
    resolve(root, &cur.path).map(len_of).unwrap_or(0)
}

// ---------- 编辑操作 ----------

/// 在光标处插入一个文本/符号原子（空串忽略）
pub fn insert_symbol(root: &mut Node, cur: &mut Cursor, s: &str) {
    if s.is_empty() {
        return;
    }
    let Some(node) = resolve_mut(root, &cur.path) else { return };
    let off = cur.offset;
    let row = row_mut(node);
    let off = off.min(row.len());
    row.insert(off, Node::Sym(s.to_string()));
    cur.offset = off + 1;
}

/// 在光标处插入 \text{...}（正体文本）
pub fn insert_text(root: &mut Node, cur: &mut Cursor, s: &str) {
    if s.is_empty() {
        return;
    }
    let Some(node) = resolve_mut(root, &cur.path) else { return };
    let off = cur.offset;
    let row = row_mut(node);
    let off = off.min(row.len());
    row.insert(off, Node::Text(s.to_string()));
    cur.offset = off + 1;
}

/// 在光标处插入模板，并把光标放进它默认的槽。
/// 上下标模板会“接管”光标前的一个节点作为底数（像 MathType 的 x^□）。
pub fn insert_template(root: &mut Node, cur: &mut Cursor, t: Template) {
    let (mut node, enter) = template_node(t);
    let Some(container) = resolve_mut(root, &cur.path) else { return };
    let row = row_mut(container);
    let off = cur.offset.min(row.len());
    let mut at = off;
    if matches!(t, Template::Sup | Template::Sub | Template::SupSub) && off > 0 {
        let prev = row.remove(off - 1);
        if let Node::Script { base, .. } = &mut node {
            **base = prev;
        }
        at = off - 1;
    }
    row.insert(at, node);
    if let Some(slot) = enter {
        cur.path.push(SlotKind::Item(at));
        cur.path.push(slot);
        cur.offset = 0;
    } else {
        // 无默认槽的模板（如 ln）：光标留在原行、紧跟模板之后
        cur.offset = at + 1;
    }
}

/// 光标左移（到达行首时上升到父层，位于结构之前）
pub fn move_left(root: &Node, cur: &mut Cursor) -> bool {
    if cur.offset > 0 {
        cur.offset -= 1;
        return true;
    }
    ascend(root, cur, false)
}

/// 光标右移（到达行尾时上升到父层，位于结构之后）
pub fn move_right(root: &Node, cur: &mut Cursor) -> bool {
    let len = resolve(root, &cur.path).map(len_of).unwrap_or(0);
    if cur.offset < len {
        cur.offset += 1;
        return true;
    }
    ascend(root, cur, true)
}

pub fn ascend(root: &Node, cur: &mut Cursor, after: bool) -> bool {
    let _ = root;
    while let Some(step) = cur.path.pop() {
        if let SlotKind::Item(k) = step {
            cur.offset = if after { k + 1 } else { k };
            return true;
        }
    }
    cur.offset = 0;
    false
}

/// 当前容器所属的结构节点与槽
fn parent_slot<'a>(root: &'a Node, cur: &Cursor) -> Option<(&'a Node, SlotKind)> {
    let &slot = cur.path.last()?;
    if matches!(slot, SlotKind::Item(_)) {
        return None;
    }
    let parent = resolve(root, &cur.path[..cur.path.len() - 1])?;
    Some((parent, slot))
}

/// 上移：分母→分子、下标→上标/基、矩阵上一行、根号被开方→次数
pub fn move_up(root: &Node, cur: &mut Cursor) -> bool {
    let Some((node, slot)) = parent_slot(root, cur) else { return false };
    let next = match (node, slot) {
        (Node::Frac { .. } | Node::Binom { .. }, SlotKind::FracDen) => SlotKind::FracNum,
        (Node::Prescript { sup: Some(_), .. }, SlotKind::PreSub) => SlotKind::PreSup,
        (Node::Brace { over: true, label: Some(_), .. }, SlotKind::DecorBase) => SlotKind::BraceLabel,
        (Node::Brace { over: false, label: Some(_), .. }, SlotKind::BraceLabel) => SlotKind::DecorBase,
        (Node::Script { sup: Some(_), .. }, SlotKind::ScriptSub) => SlotKind::ScriptSup,
        (Node::Script { .. }, SlotKind::ScriptSub) => SlotKind::ScriptBase,
        (Node::Script { sup: Some(_), .. }, SlotKind::ScriptBase) => SlotKind::ScriptSup,
        (Node::Sqrt { degree: Some(_), .. }, SlotKind::SqrtRad) => SlotKind::SqrtDeg,
        (Node::Matrix { rows, .. }, SlotKind::Cell(r, c)) if r > 0 && rows.get(r - 1).is_some_and(|row| row.len() > c) => {
            SlotKind::Cell(r - 1, c)
        }
        _ => return false,
    };
    *cur.path.last_mut().unwrap() = next;
    cur.offset = 0;
    true
}

/// 下移：分子→分母、上标→下标/基、矩阵下一行、次数→被开方
pub fn move_down(root: &Node, cur: &mut Cursor) -> bool {
    let Some((node, slot)) = parent_slot(root, cur) else { return false };
    let next = match (node, slot) {
        (Node::Frac { .. } | Node::Binom { .. }, SlotKind::FracNum) => SlotKind::FracDen,
        (Node::Prescript { sub: Some(_), .. }, SlotKind::PreSup) => SlotKind::PreSub,
        (Node::Brace { over: true, label: Some(_), .. }, SlotKind::BraceLabel) => SlotKind::DecorBase,
        (Node::Brace { over: false, label: Some(_), .. }, SlotKind::DecorBase) => SlotKind::BraceLabel,
        (Node::Script { sub: Some(_), .. }, SlotKind::ScriptSup) => SlotKind::ScriptSub,
        (Node::Script { .. }, SlotKind::ScriptSup) => SlotKind::ScriptBase,
        (Node::Script { sub: Some(_), .. }, SlotKind::ScriptBase) => SlotKind::ScriptSub,
        (Node::Sqrt { .. }, SlotKind::SqrtDeg) => SlotKind::SqrtRad,
        (Node::Matrix { rows, .. }, SlotKind::Cell(r, c)) if r + 1 < rows.len() && rows[r + 1].len() > c => SlotKind::Cell(r + 1, c),
        _ => return false,
    };
    *cur.path.last_mut().unwrap() = next;
    cur.offset = 0;
    true
}

/// 从父行里删掉“当前容器所在的节点”，光标回到父行该位置。
/// 两种情况：容器是某个结构槽（FracNum 等）里的空 Row → 删掉整个结构节点；
/// 或者容器本身就是父行里的某个 Item 节点（例如被删空的单字符/子结构）→ 直接删掉这个节点。
fn remove_self(root: &mut Node, cur: &mut Cursor) -> bool {
    if cur.path.is_empty() {
        return false;
    }
    let last = *cur.path.last().unwrap();
    let (p, k) = if let SlotKind::Item(k) = last {
        (cur.path[..cur.path.len() - 1].to_vec(), k)
    } else {
        let slot_parent = &cur.path[..cur.path.len() - 1];
        let Some(&SlotKind::Item(k)) = slot_parent.last() else { return false };
        (slot_parent[..slot_parent.len() - 1].to_vec(), k)
    };
    let Some(parent) = resolve_mut(root, &p) else { return false };
    let row = row_mut(parent);
    if k < row.len() {
        row.remove(k);
        cur.path = p;
        cur.offset = k;
        return true;
    }
    false
}

/// 退格：行内有前一个节点则删掉它；行首时，当前槽为空则删整个结构，否则退回父行结构之前
pub fn backspace(root: &mut Node, cur: &mut Cursor) -> bool {
    let path = cur.path.clone();
    let off = cur.offset;
    let Some(container) = resolve_mut(root, &path) else { return false };
    if off > 0 {
        if matches!(container, Node::Row(_)) {
            let row = row_mut(container);
            if row.is_empty() {
                return false;
            }
            let k = (off - 1).min(row.len() - 1);
            row.remove(k);
            cur.offset = k;
            return true;
        }
        // 单节点容器（如一个 Sym）：删掉即清空
        *container = Node::Row(Vec::new());
        cur.offset = 0;
        return true;
    }
    if path.is_empty() {
        return false;
    }
    if len_of(container) == 0 {
        // 空槽：删掉整个结构，光标回父层
        return remove_self(root, cur);
    }
    // 槽内非空但光标已在槽首：原地不动。
    // 以前这里会“跳到结构外面”，紧接着再按一次退格就把整个分式/根号删掉了，很容易觉得公式“变形”。
    false
}

/// 向前删除（Delete）：删掉光标后的节点；在结构槽末尾则删结构
pub fn delete(root: &mut Node, cur: &mut Cursor) -> bool {
    let path = cur.path.clone();
    let off = cur.offset;
    let Some(container) = resolve_mut(root, &path) else { return false };
    let len = len_of(container);
    if off < len {
        if matches!(container, Node::Row(_)) {
            let row = row_mut(container);
            row.remove(off.min(row.len() - 1));
            return true;
        }
        *container = Node::Row(Vec::new());
        return true;
    }
    // 末尾：空槽时删结构；非空槽的槽尾同样原地不动（避免误跳出、误删结构）
    if path.is_empty() {
        return false;
    }
    if len == 0 {
        return remove_self(root, cur);
    }
    false
}

// ---------- LaTeX 序列化 ----------

const SYM_TABLE: &[(&str, char)] = &[
    ("alpha", 'α'), ("beta", 'β'), ("gamma", 'γ'), ("delta", 'δ'), ("epsilon", 'ϵ'), ("varepsilon", 'ε'),
    ("zeta", 'ζ'), ("eta", 'η'), ("theta", 'θ'), ("vartheta", 'ϑ'), ("iota", 'ι'), ("kappa", 'κ'),
    ("lambda", 'λ'), ("mu", 'μ'), ("nu", 'ν'), ("xi", 'ξ'), ("pi", 'π'), ("varpi", 'ϖ'), ("rho", 'ρ'),
    ("varrho", 'ϱ'), ("sigma", 'σ'), ("varsigma", 'ς'), ("tau", 'τ'), ("upsilon", 'υ'), ("phi", 'ϕ'),
    ("varphi", 'φ'), ("chi", 'χ'), ("psi", 'ψ'), ("omega", 'ω'), ("Gamma", 'Γ'), ("Delta", 'Δ'),
    ("Theta", 'Θ'), ("Lambda", 'Λ'), ("Xi", 'Ξ'), ("Pi", 'Π'), ("Sigma", 'Σ'), ("Upsilon", 'Υ'),
    ("Phi", 'Φ'), ("Psi", 'Ψ'), ("Omega", 'Ω'), ("pm", '±'), ("mp", '∓'), ("times", '×'), ("div", '÷'),
    ("cdot", '⋅'), ("circ", '∘'), ("le", '≤'), ("ge", '≥'), ("ne", '≠'), ("approx", '≈'),
    ("equiv", '≡'), ("sim", '∼'), ("propto", '∝'), ("infty", '∞'), ("partial", '∂'), ("nabla", '∇'),
    ("to", '→'), ("leftarrow", '←'), ("Rightarrow", '⇒'), ("Leftarrow", '⇐'), ("Leftrightarrow", '⇔'),
    ("leftrightarrow", '↔'), ("in", '∈'), ("notin", '∉'), ("subset", '⊂'), ("subseteq", '⊆'),
    ("cup", '∪'), ("cap", '∩'), ("emptyset", '∅'), ("forall", '∀'), ("exists", '∃'), ("ast", '∗'),
    ("prime", '′'), ("ldots", '…'), ("cdots", '⋯'), ("vdots", '⋮'), ("ddots", '⋱'), ("angle", '∠'),
    ("perp", '⊥'), ("parallel", '∥'), ("sum", '∑'), ("prod", '∏'), ("coprod", '∐'), ("int", '∫'),
    ("iint", '∬'), ("iiint", '∭'), ("oint", '∮'), ("bigcup", '⋃'), ("bigcap", '⋂'),
    ("bigvee", '⋁'), ("bigwedge", '⋀'),
    ("otimes", '⊗'), ("bigotimes", '⨂'), ("oplus", '⊕'), ("bigoplus", '⨁'), ("ominus", '⊖'),
    ("odot", '⊙'), ("bigodot", '⨀'), ("oslash", '⊘'), ("boxtimes", '⊠'), ("boxplus", '⊞'),
    ("boxminus", '⊟'), ("boxdot", '⊡'), ("ltimes", '⋉'), ("rtimes", '⋊'), ("bowtie", '⋈'),
    ("wedge", '∧'), ("vee", '∨'), ("neg", '¬'), ("top", '⊤'), ("star", '⋆'), ("vdash", '⊢'),
    ("models", '⊨'), ("therefore", '∴'), ("because", '∵'), ("cong", '≅'), ("simeq", '≃'),
    ("asymp", '≍'), ("ll", '≪'), ("gg", '≫'), ("prec", '≺'), ("succ", '≻'), ("preceq", '⪯'),
    ("succeq", '⪰'), ("supset", '⊃'), ("supseteq", '⊇'), ("subsetneq", '⊊'), ("supsetneq", '⊋'),
    ("ni", '∋'),
];

const UPRIGHT_NAMES: &[&str] = &[
    "sin", "cos", "tan", "cot", "sec", "csc", "arcsin", "arccos", "arctan", "sinh", "cosh", "tanh",
    "log", "ln", "lg", "exp", "lim", "max", "min", "sup", "inf", "det", "gcd", "mod", "deg", "dim",
    "ker", "Pr",
];

fn sym_to_latex(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    if chars.len() > 1 {
        return format!("\\mathrm{{{s}}}");
    }
    let mut out = String::new();
    for ch in chars {
        if let Some((cmd, _)) = SYM_TABLE.iter().find(|(_, c)| *c == ch) {
            out.push('\\');
            out.push_str(cmd);
            out.push(' ');
            continue;
        }
        match ch {
            '{' => out.push_str("\\{"),
            '}' => out.push_str("\\}"),
            '%' => out.push_str("\\%"),
            '&' => out.push_str("\\&"),
            '#' => out.push_str("\\#"),
            '_' => out.push_str("\\_"),
            '$' => out.push_str("\\$"),
            '‖' => out.push_str("\\|"),
            '⟨' => out.push_str("\\langle "),
            '⟩' => out.push_str("\\rangle "),
            '⌊' => out.push_str("\\lfloor "),
            '⌋' => out.push_str("\\rfloor "),
            '⌈' => out.push_str("\\lceil "),
            '⌉' => out.push_str("\\rceil "),
            _ => out.push(ch),
        }
    }
    out
}

fn delim_to_latex(d: &str) -> String {
    if d.is_empty() {
        return ".".into();
    }
    match d {
        "{" => "\\{".into(),
        "}" => "\\}".into(),
        "‖" => "\\|".into(),
        "⟨" => "\\langle".into(),
        "⟩" => "\\rangle".into(),
        "⌊" => "\\lfloor".into(),
        "⌋" => "\\rfloor".into(),
        "⌈" => "\\lceil".into(),
        "⌉" => "\\rceil".into(),
        other => other.to_string(),
    }
}

/// AST → LaTeX（供写回 `formula:v1` 元数据；可被解析器无损再读）
pub fn to_latex(node: &Node) -> String {
    match node {
        Node::Row(items) => items.iter().map(to_latex).collect::<Vec<_>>().join(""),
        Node::Sym(s) => sym_to_latex(s),
        Node::Upright(u) => {
            if u.starts_with('\\') {
                format!("{u} ")
            } else if UPRIGHT_NAMES.contains(&u.as_str()) {
                format!("\\{u} ")
            } else {
                format!("\\mathrm{{{u}}}")
            }
        }
        Node::Text(t) => format!("\\text{{{t}}}"),
        Node::Frac { num, den } => format!("\\frac{{{}}}{{{}}}", to_latex(num), to_latex(den)),
        Node::Binom { num, den } => format!("\\binom{{{}}}{{{}}}", to_latex(num), to_latex(den)),
        Node::Arrow { base, above, below, left } => match (above, below) {
            (None, None) => format!(
                "\\over{}arrow{{{}}}",
                if *left { "left" } else { "right" },
                to_latex(base)
            ),
            _ => {
                let cmd = if *left { "xleftarrow" } else { "xrightarrow" };
                let b = below.as_ref().map(|n| format!("[{}]", to_latex(n))).unwrap_or_default();
                let a = above.as_ref().map(|n| to_latex(n)).unwrap_or_default();
                format!("\\{cmd}{b}{{{a}}}")
            }
        },
        Node::Sqrt { radicand, degree } => match degree {
            Some(d) => format!("\\sqrt[{}]{{{}}}", to_latex(d), to_latex(radicand)),
            None => format!("\\sqrt{{{}}}", to_latex(radicand)),
        },
        Node::Script { base, sub, sup } => {
            let base_s = to_latex(base);
            let base_s = match base.as_ref() {
                Node::Sym(s) if s.chars().count() == 1 => base_s,
                Node::Upright(u) if !u.starts_with('\\') && UPRIGHT_NAMES.contains(&u.as_str()) => base_s,
                _ => format!("{{{base_s}}}"),
            };
            let mut out = base_s;
            if let Some(sb) = sub {
                let t = to_latex(sb);
                if !t.is_empty() {
                    out.push_str(&format!("_{{{t}}}"));
                }
            }
            if let Some(sp) = sup {
                let t = to_latex(sp);
                if !t.is_empty() {
                    out.push_str(&format!("^{{{t}}}"));
                }
            }
            out
        }
        Node::Accent { base, kind } => format!("\\{}{{{}}}", kind.command(), to_latex(base)),
        Node::Overline { base, under } => {
            format!("\\{}{{{}}}", if *under { "underline" } else { "overline" }, to_latex(base))
        }
        Node::Brace { base, label, over } => {
            let name = if *over { "overbrace" } else { "underbrace" };
            match label {
                Some(l) => format!(
                    "\\{name}{{{}}}{}{{{}}}",
                    to_latex(base),
                    if *over { "^" } else { "_" },
                    to_latex(l)
                ),
                None => format!("\\{name}{{{}}}", to_latex(base)),
            }
        }
        Node::Prescript { base, sub, sup } => {
            let sp = sup.as_ref().map(|n| to_latex(n)).unwrap_or_default();
            let sb = sub.as_ref().map(|n| to_latex(n)).unwrap_or_default();
            let bs = to_latex(base);
            format!("{{}}^{{{sp}}}_{{{sb}}}{{{bs}}}")
        }
        Node::Delim { left, right, inner } => {
            format!("\\left{} {} \\right{}", delim_to_latex(left), to_latex(inner), delim_to_latex(right))
        }
        Node::Matrix { rows, left, right, aligned, cases } => {
            let body = rows
                .iter()
                .map(|r| r.iter().map(to_latex).collect::<Vec<_>>().join(" & "))
                .collect::<Vec<_>>()
                .join(" \\\\ ");
            if *cases {
                return format!("\\begin{{cases}} {body} \\end{{cases}}");
            }
            let env = match (left.as_str(), right.as_str()) {
                ("(", ")") if !*aligned => Some("pmatrix"),
                ("[", "]") if !*aligned => Some("bmatrix"),
                ("{", "}") if !*aligned => Some("Bmatrix"),
                ("|", "|") if !*aligned => Some("vmatrix"),
                ("‖", "‖") if !*aligned => Some("Vmatrix"),
                ("", "") if !*aligned => Some("matrix"),
                _ => None,
            };
            match env {
                Some(e) => format!("\\begin{{{e}}} {body} \\end{{{e}}}"),
                None => {
                    let inner_env = if *aligned { "aligned" } else { "matrix" };
                    format!(
                        "\\left{} \\begin{{{inner_env}}} {body} \\end{{{inner_env}}} \\right{}",
                        delim_to_latex(left),
                        delim_to_latex(right)
                    )
                }
            }
        }
        Node::Fancy { variant, body } => format!("\\{}{{{}}}", variant.command(), to_latex(body)),
        Node::Stack { base, above, below } => match (above, below) {
            (Some(a), None) => format!("\\overset{{{}}}{{{}}}", to_latex(a), to_latex(base)),
            (None, Some(b)) => format!("\\underset{{{}}}{{{}}}", to_latex(b), to_latex(base)),
            (Some(a), Some(b)) => format!("\\overset{{{}}}{{{}}}", to_latex(a), to_latex(base)),
            (None, None) => to_latex(base),
        },
        Node::Boxed { base } => format!("\\boxed{{{}}}", to_latex(base)),
        Node::Phantom { base } => format!("\\phantom{{{}}}", to_latex(base)),
        Node::BigDelim { ch, level } => {
            let cmd = ["big", "Big", "bigg", "Bigg"][(*level as usize).min(3)];
            format!("\\{cmd}{}", delim_to_latex(ch))
        }
        Node::Color { color, body } => format!(
            "\\textcolor{{#{:02x}{:02x}{:02x}}}{{{}}}",
            color[0], color[1], color[2], to_latex(body)
        ),
        Node::Multline { rows } => {
            let body = rows
                .iter()
                .map(|r| r.iter().map(to_latex).collect::<Vec<_>>().join(" & "))
                .collect::<Vec<_>>()
                .join(" \\\\ ");
            format!("\\begin{{multline}} {body} \\end{{multline}}")
        }
        Node::Label { name } => format!("\\label{{{name}}}"),
        Node::Tagged { body, tag, star } => {
            format!("{}\\tag{}{{{}}}", to_latex(body), if *star { "*" } else { "" }, tag)
        }
        Node::Space(em) => {
            let e = *em;
            if (e - 3.0 / 18.0).abs() < 0.01 {
                "\\,".into()
            } else if (e - 4.0 / 18.0).abs() < 0.01 {
                "\\:".into()
            } else if (e - 5.0 / 18.0).abs() < 0.01 {
                "\\;".into()
            } else if (e - 1.0).abs() < 0.01 {
                "\\quad ".into()
            } else if (e - 2.0).abs() < 0.01 {
                "\\qquad ".into()
            } else if e < 0.0 {
                "\\!".into()
            } else {
                "\\,".into()
            }
        }
    }
}

// ---------- 光标几何与命中 ----------

/// 光标方块（排版坐标系：x 向右、y 向上为正，基线 y=0，单位 em）
#[derive(Clone, Copy, Debug)]
pub struct CaretGeom {
    pub x0: f32,
    pub x1: f32,
    pub top: f32,
    pub bottom: f32,
}

/// 在某层槽里按路径下钻，返回 (最终槽列表, 相对整体原点的偏移 x/y, 容器宽/上/下)
fn walk<'a>(root_slots: &'a [SlotBox], root: &'a LayoutBoxView, path: &[SlotKind]) -> (&'a [SlotBox], f32, f32, f32, f32, f32) {
    let mut slots: &'a [SlotBox] = root_slots;
    let (mut ox, mut oy) = (0.0f32, 0.0f32);
    let (mut w, mut asc, mut desc) = (root.width, root.ascent, root.descent);
    for &step in path {
        let Some(sb) = slots.iter().find(|s| s.kind == step) else { break };
        ox += sb.x;
        oy += sb.y;
        w = sb.w;
        asc = sb.ascent;
        desc = sb.descent;
        slots = &sb.inner;
    }
    (slots, ox, oy, w, asc, desc)
}

/// 借 LayoutBox 的四个字段做视图（避免 walk 依赖整个结构）
pub struct LayoutBoxView {
    pub width: f32,
    pub ascent: f32,
    pub descent: f32,
}

/// 光标所在容器的局部字号（分式/上下标/次数会缩小）
fn local_size(root: &Node, path: &[SlotKind], style: Style, script: f32) -> f32 {
    let mut size = style.size;
    let mut display = style.display;
    let mut node = root;
    for &step in path {
        let next: Option<&Node> = match step {
            SlotKind::Item(i) => match node {
                Node::Row(v) => v.get(i),
                _ => None,
            },
            SlotKind::FracNum | SlotKind::FracDen => {
                if !display {
                    size *= script;
                }
                display = false;
                child_of(node, step)
            }
            SlotKind::ScriptSup | SlotKind::ScriptSub => {
                size *= script;
                display = false;
                child_of(node, step)
            }
            SlotKind::SqrtDeg => {
                size *= script * 0.85;
                display = false;
                child_of(node, step)
            }
            SlotKind::ArrowAbove | SlotKind::ArrowBelow => {
                size *= script;
                display = false;
                child_of(node, step)
            }
            SlotKind::BraceLabel | SlotKind::PreSub | SlotKind::PreSup => {
                size *= script;
                display = false;
                child_of(node, step)
            }
            _ => child_of(node, step),
        };
        match next {
            Some(n) => node = n,
            None => break,
        }
    }
    size
}

/// 计算光标在整条公式里的位置（em）
pub fn cursor_geom(root: &Node, cur: &Cursor, font: &Font, style: Style) -> CaretGeom {
    let lb = layout(root, font, style);
    let view = LayoutBoxView { width: lb.width, ascent: lb.ascent, descent: lb.descent };
    let (slots, ox, oy, w, _asc, _desc) = walk(&lb.slots, &view, &cur.path);
    let items: Vec<&SlotBox> = slots.iter().filter(|s| matches!(s.kind, SlotKind::Item(_))).collect();
    // 光标高度按“当前容器局部字号”算，而不是容器的整盒高度
    // （否则根行上的光标会因为分式很高而拉成一整根长条）
    let sz = local_size(root, &cur.path, style, font.consts.script_scale.max(0.5));
    let x = if items.is_empty() {
        if cur.offset == 0 { ox } else { ox + w }
    } else {
        let n = items.len();
        if cur.offset < n {
            let bx = ox + items[cur.offset].x;
            if cur.offset > 0 {
                // 两个符号之间有大间距（关系符/二元运算符的原子间距）时，光标放在间隙中间，
                // 而不是贴在下一个字形上（否则 f(x)|=0 看起来像 f(x)≠0）
                let prev = items[cur.offset - 1];
                let prev_end = ox + prev.x + prev.w;
                let gap = bx - prev_end;
                if gap > 0.08 * sz { prev_end + gap * 0.5 } else { bx }
            } else {
                bx
            }
        } else {
            ox + w.max(items.iter().map(|s| s.x + s.w).fold(0.0f32, f32::max))
        }
    };
    let half = (0.035 * sz).max(0.02);
    let top = oy + 0.74 * sz;
    let bottom = oy - 0.22 * sz;
    CaretGeom { x0: x - half, x1: x + half, top, bottom }
}

fn hit_slots(slots: &[SlotBox], ox: f32, oy: f32, px: f32, py: f32, path: &mut Vec<SlotKind>) {
    for s in slots {
        let tol = 0.06;
        let x0 = ox + s.x - tol;
        let x1 = ox + s.x + s.w + tol;
        let y1 = oy + s.y + s.ascent.max(0.35) + tol;
        let y0 = oy + s.y - s.descent.max(0.2) - tol;
        if px >= x0 && px <= x1 && py <= y1 && py >= y0 {
            path.push(s.kind);
            // 内层原点必须用精确的盒左缘（之前传了 x0，带上了容差偏移，越深越偏）
            hit_slots(&s.inner, ox + s.x, oy + s.y, px, py, path);
            return;
        }
    }
}

/// 点到槽盒的距离平方（盒内为 0）
fn slot_dist2(s: &SlotBox, ox: f32, oy: f32, px: f32, py: f32) -> f32 {
    let x0 = ox + s.x;
    let x1 = x0 + s.w;
    let y1 = oy + s.y + s.ascent.max(0.35);
    let y0 = oy + s.y - s.descent.max(0.2);
    let dx = if px < x0 { x0 - px } else if px > x1 { px - x1 } else { 0.0 };
    let dy = if py < y0 { y0 - py } else if py > y1 { py - y1 } else { 0.0 };
    dx * dx + dy * dy
}

/// 点击命中：把整条公式的坐标 (px, py)（em，基线 y=0 向上）换算成光标。
/// 总是落在“行”或叶子节点上：点到分数线/根号横线/上下标缝这类结构空隙时，
/// 按最近的子槽下钻（分式→分子或分母，上下标→对应槽），不会停在结构节点的边界上。
pub fn hit(root: &Node, font: &Font, style: Style, px: f32, py: f32) -> Cursor {
    let lb = layout(root, font, style);
    let view = LayoutBoxView { width: lb.width, ascent: lb.ascent, descent: lb.descent };
    let mut path: Vec<SlotKind> = Vec::new();
    hit_slots(&lb.slots, 0.0, 0.0, px, py, &mut path);
    loop {
        let Some(node) = resolve(root, &path) else { break };
        if matches!(node, Node::Row(_) | Node::Sym(_) | Node::Upright(_) | Node::Text(_) | Node::Space(_)) {
            break;
        }
        let (slots, ox, oy, _, _, _) = walk(&lb.slots, &view, &path);
        let Some(best) = slots
            .iter()
            .min_by(|a, b| slot_dist2(a, ox, oy, px, py).partial_cmp(&slot_dist2(b, ox, oy, px, py)).unwrap_or(std::cmp::Ordering::Equal))
        else {
            break;
        };
        path.push(best.kind);
        if path.len() > 40 {
            break;
        }
    }
    let (slots, ox, _, w, _, _) = walk(&lb.slots, &view, &path);
    let items: Vec<&SlotBox> = slots.iter().filter(|s| matches!(s.kind, SlotKind::Item(_))).collect();
    let offset = if items.is_empty() {
        if px > ox + w * 0.5 { 1 } else { 0 }
    } else {
        items.iter().filter(|s| px > ox + s.x + s.w * 0.5).count()
    };
    Cursor { path, offset }
}




// ---------- 视觉二维导航（MathType 式方向键） ----------

/// 方向键方向
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir {
    Left,
    Right,
    Up,
    Down,
}

/// 一个可放光标的“站点”：某容器（Row 或叶子槽）里的一个插入位置，带排版坐标
#[derive(Clone, Debug)]
struct Site {
    cur: Cursor,
    x: f32,
    baseline: f32,
    top: f32,
    bottom: f32,
    size: f32,
}

impl Site {
    /// 视觉中心高度（大约在 x-height 中部），用来判定“同一行 / 上一行 / 下一行”
    fn center_y(&self) -> f32 {
        self.baseline + 0.30 * self.size
    }
}

fn is_leaf(n: &Node) -> bool {
    matches!(n, Node::Sym(_) | Node::Upright(_) | Node::Text(_) | Node::Space(_) | Node::BigDelim { .. } | Node::Label { .. })
}

/// 递归枚举公式里所有光标站点（排版坐标：x 右、y 上，单位 em）
#[allow(clippy::too_many_arguments)]
fn enum_sites(
    node: &Node,
    slots: &[SlotBox],
    ox: f32,
    oy: f32,
    w: f32,
    asc: f32,
    desc: f32,
    size: f32,
    script: f32,
    display: bool,
    path: &mut Vec<SlotKind>,
    out: &mut Vec<Site>,
) {
    match node {
        Node::Row(items) => {
            let mut item_slots: Vec<Option<&SlotBox>> = vec![None; items.len()];
            for s in slots {
                if let SlotKind::Item(k) = s.kind {
                    if k < items.len() {
                        item_slots[k] = Some(s);
                    }
                }
            }
            let max_right = item_slots.iter().flatten().map(|s| s.x + s.w).fold(w, f32::max);
            for o in 0..=items.len() {
                let x = match item_slots.get(o).and_then(|s| *s) {
                    Some(s) => ox + s.x,
                    None => ox + max_right,
                };
                out.push(Site {
                    cur: Cursor { path: path.clone(), offset: o },
                    x,
                    baseline: oy,
                    top: oy + asc.max(0.55 * size),
                    bottom: oy - desc.max(0.18 * size),
                    size,
                });
            }
            // 只递归结构节点；叶子由上面的行内 offset 表示（避免重复站点）
            for (k, child) in items.iter().enumerate() {
                if is_leaf(child) {
                    continue;
                }
                if let Some(s) = item_slots[k] {
                    path.push(SlotKind::Item(k));
                    enum_sites(child, &s.inner, ox + s.x, oy + s.y, s.w, s.ascent, s.descent, size, script, display, path, out);
                    path.pop();
                }
            }
        }
        Node::Sym(_) | Node::Upright(_) | Node::Text(_) | Node::Space(_) | Node::BigDelim { .. } | Node::Label { .. } => {
            let top = oy + asc.max(0.75 * size);
            let bottom = oy - desc.max(0.22 * size);
            out.push(Site { cur: Cursor { path: path.clone(), offset: 0 }, x: ox, baseline: oy, top, bottom, size });
            out.push(Site { cur: Cursor { path: path.clone(), offset: 1 }, x: ox + w, baseline: oy, top, bottom, size });
        }
        Node::Frac { .. } | Node::Binom { .. } => {
            let csize = if display { size } else { size * script };
            for s in slots {
                if !matches!(s.kind, SlotKind::FracNum | SlotKind::FracDen) {
                    continue;
                }
                if let Some(child) = child_of(node, s.kind) {
                    path.push(s.kind);
                    enum_sites(child, &s.inner, ox + s.x, oy + s.y, s.w, s.ascent, s.descent, csize, script, false, path, out);
                    path.pop();
                }
            }
        }
        Node::Sqrt { .. } => {
            for s in slots {
                let Some(child) = child_of(node, s.kind) else { continue };
                let (cs, disp) = match s.kind {
                    SlotKind::SqrtRad => (size, display),
                    SlotKind::SqrtDeg => (size * script * 0.85, false),
                    _ => continue,
                };
                path.push(s.kind);
                enum_sites(child, &s.inner, ox + s.x, oy + s.y, s.w, s.ascent, s.descent, cs, script, disp, path, out);
                path.pop();
            }
        }
        Node::Script { .. } => {
            for s in slots {
                let Some(child) = child_of(node, s.kind) else { continue };
                let cs = if matches!(s.kind, SlotKind::ScriptBase) { size } else { size * script };
                path.push(s.kind);
                enum_sites(child, &s.inner, ox + s.x, oy + s.y, s.w, s.ascent, s.descent, cs, script, false, path, out);
                path.pop();
            }
        }
        Node::Delim { .. } => {
            for s in slots {
                if !matches!(s.kind, SlotKind::DelimInner) {
                    continue;
                }
                if let Some(child) = child_of(node, s.kind) {
                    path.push(s.kind);
                    enum_sites(child, &s.inner, ox + s.x, oy + s.y, s.w, s.ascent, s.descent, size, script, display, path, out);
                    path.pop();
                }
            }
        }
        Node::Matrix { rows, .. } => {
            let _ = rows;
            for s in slots {
                if !matches!(s.kind, SlotKind::Cell(_, _)) {
                    continue;
                }
                if let Some(child) = child_of(node, s.kind) {
                    path.push(s.kind);
                    enum_sites(child, &s.inner, ox + s.x, oy + s.y, s.w, s.ascent, s.descent, size, script, false, path, out);
                    path.pop();
                }
            }
        }
        Node::Arrow { .. } => {
            for s in slots {
                let Some(child) = child_of(node, s.kind) else { continue };
                let (cs, disp) = match s.kind {
                    SlotKind::ArrowBase => (size, display),
                    SlotKind::ArrowAbove | SlotKind::ArrowBelow => (size * script, false),
                    _ => continue,
                };
                path.push(s.kind);
                enum_sites(child, &s.inner, ox + s.x, oy + s.y, s.w, s.ascent, s.descent, cs, script, disp, path, out);
                path.pop();
            }
        }
        Node::Accent { .. } | Node::Overline { .. } => {
            for s in slots {
                if s.kind != SlotKind::DecorBase {
                    continue;
                }
                if let Some(child) = child_of(node, s.kind) {
                    path.push(s.kind);
                    enum_sites(child, &s.inner, ox + s.x, oy + s.y, s.w, s.ascent, s.descent, size, script, display, path, out);
                    path.pop();
                }
            }
        }
        Node::Brace { .. } => {
            for s in slots {
                let Some(child) = child_of(node, s.kind) else { continue };
                let (cs, disp) = match s.kind {
                    SlotKind::DecorBase => (size, display),
                    SlotKind::BraceLabel => (size * script, false),
                    _ => continue,
                };
                path.push(s.kind);
                enum_sites(child, &s.inner, ox + s.x, oy + s.y, s.w, s.ascent, s.descent, cs, script, disp, path, out);
                path.pop();
            }
        }
        Node::Prescript { .. } => {
            for s in slots {
                let Some(child) = child_of(node, s.kind) else { continue };
                let (cs, disp) = match s.kind {
                    SlotKind::PreBase => (size, display),
                    SlotKind::PreSub | SlotKind::PreSup => (size * script, false),
                    _ => continue,
                };
                path.push(s.kind);
                enum_sites(child, &s.inner, ox + s.x, oy + s.y, s.w, s.ascent, s.descent, cs, script, disp, path, out);
                path.pop();
            }
        }
        // 字体变体 / 边框 / 占位 / 颜色：内容槽沿用 DecorBase（字号与风格不变）
        Node::Fancy { .. } | Node::Boxed { .. } | Node::Phantom { .. } | Node::Color { .. } | Node::Tagged { .. } => {
            for s in slots {
                if s.kind != SlotKind::DecorBase {
                    continue;
                }
                if let Some(child) = child_of(node, s.kind) {
                    path.push(s.kind);
                    enum_sites(child, &s.inner, ox + s.x, oy + s.y, s.w, s.ascent, s.descent, size, script, display, path, out);
                    path.pop();
                }
            }
        }
        Node::Stack { .. } => {
            for s in slots {
                let Some(child) = child_of(node, s.kind) else { continue };
                let (cs, disp) = match s.kind {
                    SlotKind::DecorBase => (size, display),
                    SlotKind::StackAbove | SlotKind::StackBelow => (size * script, false),
                    _ => continue,
                };
                path.push(s.kind);
                enum_sites(child, &s.inner, ox + s.x, oy + s.y, s.w, s.ascent, s.descent, cs, script, disp, path, out);
                path.pop();
            }
        }
        Node::Multline { .. } => {
            for s in slots {
                if !matches!(s.kind, SlotKind::Cell(_, _)) {
                    continue;
                }
                if let Some(child) = child_of(node, s.kind) {
                    path.push(s.kind);
                    enum_sites(child, &s.inner, ox + s.x, oy + s.y, s.w, s.ascent, s.descent, size, script, false, path, out);
                    path.pop();
                }
            }
        }
    }
}

fn all_sites(root: &Node, font: &Font, style: Style) -> Vec<Site> {
    let lb = layout(root, font, style);
    let mut out = Vec::new();
    let mut path = Vec::new();
    let script = font.consts.script_scale.max(0.5);
    enum_sites(root, &lb.slots, 0.0, 0.0, lb.width, lb.ascent, lb.descent, style.size, script, style.display, &mut path, &mut out);
    out
}

fn locate_site(sites: &[Site], cur: &Cursor) -> Option<usize> {
    if let Some(i) = sites.iter().position(|s| s.cur == *cur) {
        return Some(i);
    }
    let same_row: Vec<usize> = sites.iter().enumerate().filter(|(_, s)| s.cur.path == cur.path).map(|(i, _)| i).collect();
    if same_row.is_empty() {
        return None;
    }
    same_row.into_iter().min_by_key(|&i| (sites[i].cur.offset as isize - cur.offset as isize).unsigned_abs())
}

/// 结构节点的“入口”站点：Right 取左边最近的入口，Left 取右边最近的入口
fn entry_site(sites: &[Site], path: &[SlotKind], item: usize, rightward: bool) -> Option<usize> {
    let mut prefix = path.to_vec();
    prefix.push(SlotKind::Item(item));
    // 按结构类型决定优先进入哪个槽
    let pick = |filter: &dyn Fn(SlotKind) -> bool| -> Option<usize> {
        let candidates: Vec<usize> = sites
            .iter()
            .enumerate()
            .filter(|(_, s)| {
                s.cur.path.len() > prefix.len() && s.cur.path[..prefix.len()] == prefix[..] && filter(s.cur.path[prefix.len()])
            })
            .map(|(i, _)| i)
            .collect();
        if candidates.is_empty() {
            return None;
        }
        let target_x = |i: usize| sites[i].x;
        if rightward {
            candidates.into_iter().min_by(|&a, &b| target_x(a).partial_cmp(&target_x(b)).unwrap_or(std::cmp::Ordering::Equal))
        } else {
            candidates.into_iter().max_by(|&a, &b| target_x(a).partial_cmp(&target_x(b)).unwrap_or(std::cmp::Ordering::Equal))
        }
    };
    // 先看首要槽，其次任意子槽
    let primary = pick(&|k| {
        matches!(
            k,
            SlotKind::FracNum
                | SlotKind::SqrtRad
                | SlotKind::ScriptBase
                | SlotKind::DelimInner
                | SlotKind::Cell(0, 0)
                | SlotKind::ArrowBase
                | SlotKind::ArrowAbove
                | SlotKind::ArrowBelow
                | SlotKind::DecorBase
                | SlotKind::PreBase
        )
    });
    if primary.is_some() {
        return primary;
    }
    pick(&|_| true)
}

/// 视觉二维导航：按排版位置移动光标（MathType 式）。
/// - ←/→：先在同一行里走到相邻光标位；跨过结构节点时优先进入/离开它的槽（分式→分子、根式→被开方…），
///   行尾/行首可退回到父行的分式前后位置（例如分式右侧、`c` 的左边）。
/// - ↑/↓：按“视觉中心最近 + 水平最近”选择上一行/下一行的光标位（分子↔分母、上下标、上下限、矩阵行等）。
pub fn move_visual(root: &Node, cur: &mut Cursor, dir: Dir, font: &Font, style: Style) -> bool {
    let sites = all_sites(root, font, style);
    let Some(ci) = locate_site(&sites, cur) else { return false };
    let c = sites[ci].clone();
    let target: Option<usize> = match dir {
        Dir::Left | Dir::Right => {
            let rightward = dir == Dir::Right;
            let sign = if rightward { 1.0 } else { -1.0 };
            // 1) 若下一步要跨过（或从旁边进入）一个结构节点，优先进入它的槽
            if let Some(node) = resolve(root, &cur.path) {
                if let Node::Row(items) = node {
                    let cross_item = if rightward {
                        if cur.offset < items.len() && !is_leaf(&items[cur.offset]) { Some(cur.offset) } else { None }
                    } else if cur.offset > 0 && cur.offset <= items.len() && !is_leaf(&items[cur.offset - 1]) {
                        Some(cur.offset - 1)
                    } else {
                        None
                    };
                    if let Some(item) = cross_item {
                        if let Some(t) = entry_site(&sites, &cur.path, item, rightward) {
                            return set_cur(cur, &sites[t]);
                        }
                    }
                }
            }
            // 2) 同一行内最近的相邻光标位
            let mut best: Option<(f32, usize)> = None;
            for (i, s) in sites.iter().enumerate() {
                if i == ci || s.cur.path != cur.path {
                    continue;
                }
                let dx = s.x - c.x;
                if dx * sign > 0.02 {
                    let d = dx.abs();
                    if best.is_none_or(|(bd, _)| d < bd) {
                        best = Some((d, i));
                    }
                }
            }
            if let Some((_, i)) = best {
                Some(i)
            } else if let Some(i) = {
                // 2.4) 同一结构内的跨槽水平移动（如 prescript 的 base ↔ 左侧上下标）
                if cur.path.len() < 2 {
                    None
                } else {
                    let parent_len = cur.path.len() - 2;
                    let prefix = &cur.path[..parent_len];
                    let mut b: Option<(f32, usize)> = None;
                    for (i, s) in sites.iter().enumerate() {
                        if i == ci || s.cur.path.len() <= parent_len {
                            continue;
                        }
                        if s.cur.path[..parent_len] != *prefix || s.cur.path.last() == cur.path.last() {
                            continue;
                        }
                        let dx = s.x - c.x;
                        if dx * sign <= 0.02 {
                            continue;
                        }
                        let overlap = s.top >= c.bottom - 0.08 && s.bottom <= c.top + 0.08;
                        if !overlap {
                            continue;
                        }
                        let d = dx.abs();
                        if b.is_none_or(|(bd, _)| d < bd) {
                            b = Some((d, i));
                        }
                    }
                    b.map(|(_, i)| i)
                }
            } {
                Some(i)
            } else if let Some(i) = exit_boundary(&sites, cur, rightward) {
                // 2.5) 行首/行尾：退出到父行里该结构的前/后边界（分子末尾 → 分式右侧 c 左边；分子开头 → 分式前）
                Some(i)
            } else {
                // 3) 视觉上相邻（纵向有重叠）的结构外光标位
                let mut best2: Option<(f32, usize)> = None;
                for (i, s) in sites.iter().enumerate() {
                    if i == ci {
                        continue;
                    }
                    let dx = s.x - c.x;
                    if dx * sign <= 0.02 {
                        continue;
                    }
                    let overlap = s.top >= c.bottom - 0.08 && s.bottom <= c.top + 0.08;
                    if !overlap {
                        continue;
                    }
                    let d = dx.abs();
                    if best2.is_none_or(|(bd, _)| d < bd) {
                        best2 = Some((d, i));
                    }
                }
                best2.map(|(_, i)| i)
            }
        }
        Dir::Up | Dir::Down => {
            // 同一结构内的兄弟槽优先：上标↔下标、分子↔分母、次数↔被开方、矩阵上下行、∑ 上下限等
            if let Some(i) = sibling_vertical(&sites, ci, dir) {
                return set_cur(cur, &sites[i]);
            }
            let upward = dir == Dir::Up;
            let cc = c.center_y();
            let thr = 0.26 * c.size;
            let mut best: Option<(f32, usize)> = None;
            for (i, s) in sites.iter().enumerate() {
                if i == ci {
                    continue;
                }
                let sy = s.center_y();
                let dy = sy - cc;
                if upward {
                    if dy <= thr {
                        continue;
                    }
                } else if -dy <= thr {
                    continue;
                }
                let dx = (s.x - c.x).abs();
                let cost = dy.abs() + 1.15 * dx;
                if best.is_none_or(|(bc, _)| cost < bc - 1e-4) {
                    best = Some((cost, i));
                }
            }
            best.map(|(_, i)| i)
        }
    };
    match target {
        Some(i) => {
            let t = sites[i].clone();
            set_cur(cur, &t)
        }
        None => false,
    }
}


/// 退出当前槽：回到父行里“该结构节点”的前（←）/ 后（→）边界站点
fn exit_boundary(sites: &[Site], cur: &Cursor, rightward: bool) -> Option<usize> {
    if cur.path.len() < 2 {
        return None;
    }
    let SlotKind::Item(k) = cur.path[cur.path.len() - 2] else { return None };
    let parent_path = &cur.path[..cur.path.len() - 2];
    let off = if rightward { k + 1 } else { k };
    sites.iter().position(|s| s.cur.path == parent_path && s.cur.offset == off)
}

/// 同一结构内的兄弟槽上下切换（优先级高于普通视觉最近）
fn sibling_vertical(sites: &[Site], ci: usize, dir: Dir) -> Option<usize> {
    let c = &sites[ci];
    let cur = &c.cur;
    if cur.path.is_empty() || matches!(cur.path.last(), Some(SlotKind::Item(_))) {
        return None;
    }
    let upward = dir == Dir::Up;
    let prefix = &cur.path[..cur.path.len() - 1];
    let cc = c.center_y();
    let thr = 0.15 * c.size;
    // 同一结构内的成对槽直连：下标 ↑ 上标、上标 ↓ 下标（避免被基数组的站点抢走）
    let prefer = match (cur.path.last(), upward) {
        (Some(SlotKind::ScriptSub), true) => Some(SlotKind::ScriptSup),
        (Some(SlotKind::ScriptSup), false) => Some(SlotKind::ScriptSub),
        (Some(SlotKind::PreSub), true) => Some(SlotKind::PreSup),
        (Some(SlotKind::PreSup), false) => Some(SlotKind::PreSub),
        _ => None,
    };
    if let Some(pk) = prefer {
        let mut best: Option<(f32, usize)> = None;
        for (i, s) in sites.iter().enumerate() {
            if s.cur.path.len() != cur.path.len() || s.cur.path.last() != Some(&pk) {
                continue;
            }
            if s.cur.path[..prefix.len()] != *prefix {
                continue;
            }
            let dy = s.center_y() - cc;
            if upward && dy <= thr {
                continue;
            }
            if !upward && -dy <= thr {
                continue;
            }
            let cost = dy.abs() + 1.15 * (s.x - c.x).abs();
            if best.is_none_or(|(bc, _)| cost < bc - 1e-4) {
                best = Some((cost, i));
            }
        }
        if let Some((_, i)) = best {
            return Some(i);
        }
    }
    let mut best: Option<(f32, usize)> = None;
    for (i, s) in sites.iter().enumerate() {
        if i == ci || s.cur.path.len() != cur.path.len() {
            continue;
        }
        if s.cur.path[..prefix.len()] != *prefix {
            continue;
        }
        if s.cur.path.last() == cur.path.last() {
            continue; // 同一槽（含其内部各 offset）不参与兄弟槽切换
        }
        let dy = s.center_y() - cc;
        if upward && dy <= thr {
            continue;
        }
        if !upward && -dy <= thr {
            continue;
        }
        let cost = dy.abs() + 1.15 * (s.x - c.x).abs();
        if best.is_none_or(|(bc, _)| cost < bc - 1e-4) {
            best = Some((cost, i));
        }
    }
    best.map(|(_, i)| i)
}

fn set_cur(cur: &mut Cursor, s: &Site) -> bool {
    if *cur == s.cur {
        return false;
    }
    *cur = s.cur.clone();
    true
}


// ---------- 空槽（占位框） ----------

/// 空槽占位框（排版坐标：x 右、y 上，基线 y=0，em 单位）
#[derive(Clone, Copy, Debug)]
pub struct EmptySlot {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub asc: f32,
    pub desc: f32,
}

fn child_of<'a>(node: &'a Node, kind: SlotKind) -> Option<&'a Node> {
    match (node, kind) {
        (Node::Row(items), SlotKind::Item(i)) => items.get(i),
        (Node::Frac { num, .. }, SlotKind::FracNum) => Some(num),
        (Node::Frac { den, .. }, SlotKind::FracDen) => Some(den),
        (Node::Binom { num, .. }, SlotKind::FracNum) => Some(num),
        (Node::Binom { den, .. }, SlotKind::FracDen) => Some(den),
        (Node::Arrow { base, .. }, SlotKind::ArrowBase) => Some(base),
        (Node::Arrow { above, .. }, SlotKind::ArrowAbove) => above.as_deref(),
        (Node::Arrow { below, .. }, SlotKind::ArrowBelow) => below.as_deref(),
        (Node::Accent { base, .. }, SlotKind::DecorBase) => Some(base),
        (Node::Overline { base, .. }, SlotKind::DecorBase) => Some(base),
        (Node::Brace { base, .. }, SlotKind::DecorBase) => Some(base),
        (Node::Brace { label, .. }, SlotKind::BraceLabel) => label.as_deref(),
        (Node::Prescript { base, .. }, SlotKind::PreBase) => Some(base),
        (Node::Prescript { sub, .. }, SlotKind::PreSub) => sub.as_deref(),
        (Node::Prescript { sup, .. }, SlotKind::PreSup) => sup.as_deref(),
        (Node::Sqrt { radicand, .. }, SlotKind::SqrtRad) => Some(radicand),
        (Node::Sqrt { degree, .. }, SlotKind::SqrtDeg) => degree.as_deref(),
        (Node::Script { base, .. }, SlotKind::ScriptBase) => Some(base),
        (Node::Script { sub, .. }, SlotKind::ScriptSub) => sub.as_deref(),
        (Node::Script { sup, .. }, SlotKind::ScriptSup) => sup.as_deref(),
        (Node::Delim { inner, .. }, SlotKind::DelimInner) => Some(inner),
        (Node::Matrix { rows, .. }, SlotKind::Cell(r, c)) => rows.get(r).and_then(|row| row.get(c)),
        (Node::Multline { rows }, SlotKind::Cell(r, _)) => rows.get(r).and_then(|row| row.first()),
        (Node::Fancy { body, .. }, SlotKind::DecorBase) => Some(body),
        (Node::Boxed { base }, SlotKind::DecorBase) => Some(base),
        (Node::Phantom { base }, SlotKind::DecorBase) => Some(base),
        (Node::Color { body, .. }, SlotKind::DecorBase) => Some(body),
        (Node::Stack { base, .. }, SlotKind::DecorBase) => Some(base),
        (Node::Stack { above, .. }, SlotKind::StackAbove) => above.as_deref(),
        (Node::Stack { below, .. }, SlotKind::StackBelow) => below.as_deref(),
        (Node::Tagged { body, .. }, SlotKind::DecorBase) => Some(body),
        _ => None,
    }
}

fn collect_empty(node: &Node, slots: &[SlotBox], ox: f32, oy: f32, out: &mut Vec<EmptySlot>) {
    for s in slots {
        let (x, y) = (ox + s.x, oy + s.y);
        match s.kind {
            SlotKind::Item(_) => {
                if let Some(child) = child_of(node, s.kind) {
                    collect_empty(child, &s.inner, x, y, out);
                }
            }
            kind => {
                let Some(child) = child_of(node, kind) else { continue };
                if matches!(child, Node::Row(v) if v.is_empty()) {
                    out.push(EmptySlot { x, y, w: s.w.max(0.42), asc: s.ascent.max(0.55), desc: s.descent.max(0.15) });
                } else {
                    collect_empty(child, &s.inner, x, y, out);
                }
            }
        }
    }
}

/// 列出当前公式里的空槽（供界面画 MathType 式虚线占位框）
pub fn empty_slots(root: &Node, font: &Font, style: Style) -> Vec<EmptySlot> {
    let lb = layout(root, font, style);
    let mut out = Vec::new();
    collect_empty(root, &lb.slots, 0.0, 0.0, &mut out);
    out
}
