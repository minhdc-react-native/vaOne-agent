//! Công thức trong `{…}`: phép tính, so sánh, IF, ghép chữ, tổng hợp danh sách, STT().
//!
//! Bản TypeScript tương ứng là `pdf/expr.ts` của designer. Hai bên phải cho cùng kết quả:
//! `tests/fixtures/expr.cases.json` giống hệt `pdf/expr.cases.json`.

use crate::template::tag::break_lines;
use std::cell::RefCell;
use std::cmp::Ordering;
use std::collections::HashMap;
use std::rc::Rc;

use serde_json::{json, Value};

use crate::template::{formatter::FORMATTERS, models::FormatterContext};

// ---------------------------------------------------------------- cú pháp

#[derive(Debug, Clone, Copy, PartialEq)]
enum Op {
    Or,
    And,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    Join,
    Add,
    Sub,
    Mul,
    Div,
    Rem,
    Pow,
}

#[derive(Debug, Clone, PartialEq)]
enum Node {
    Null,
    Bool(bool),
    Num(f64),
    /// Chữ và có phải viết trong nháy kép không (bộ tính cũ chỉ hiểu nháy kép).
    Str(String, bool),
    Path(Vec<String>),
    Neg(Box<Node>),
    Not(Box<Node>),
    Bin(Op, Box<Node>, Box<Node>),
    /// `src` là chuỗi gốc của lời gọi, dùng làm khóa nhớ kết quả tổng hợp.
    Call {
        name: String,
        args: Vec<Node>,
        src: String,
    },
}

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Num(f64),
    Str(String, bool),
    Word(String),
    Sym(&'static str),
}

const SYMBOLS: [&str; 23] = [
    "&&", "||", "==", "!=", "<>", "<=", ">=", "&", "=", "<", ">", "+", "-", "*", "/", "%", "^",
    "(", ")", ",", ";", "!", "|",
];
const MAX_DEPTH: usize = 60;

fn word_start(c: char) -> bool {
    c.is_alphabetic() || c == '_' || c == '$'
}

/// Trả về từng mảnh kèm vị trí đầu, cuối trong chuỗi ký tự.
fn scan(chars: &[char]) -> Option<Vec<(Tok, usize, usize)>> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let (c, start) = (chars[i], i);
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        let digit = |i: usize| chars.get(i).is_some_and(|c| c.is_ascii_digit());
        let tok = if c.is_ascii_digit() || (c == '.' && digit(i + 1)) {
            while digit(i) {
                i += 1;
            }
            if chars.get(i) == Some(&'.') {
                i += 1;
                while digit(i) {
                    i += 1;
                }
            }
            if matches!(chars.get(i), Some('e' | 'E')) {
                let sign = usize::from(matches!(chars.get(i + 1), Some('+' | '-')));
                if digit(i + 1 + sign) {
                    i += 1 + sign;
                    while digit(i) {
                        i += 1;
                    }
                }
            }
            Tok::Num(chars[start..i].iter().collect::<String>().parse().ok()?)
        } else if c == '"' || c == '\'' {
            let end = (i + 1..chars.len()).find(|&j| chars[j] == c)?;
            i = end + 1;
            Tok::Str(chars[start + 1..end].iter().collect(), c == '"')
        } else if word_start(c) {
            while i < chars.len()
                && (word_start(chars[i]) || chars[i].is_numeric() || (chars[i] == '.' && i + 1 < chars.len() && (word_start(chars[i + 1]) || chars[i + 1].is_numeric())))
            {
                i += 1;
            }
            Tok::Word(chars[start..i].iter().collect())
        } else {
            let sym = SYMBOLS
                .iter()
                .find(|s| s.chars().enumerate().all(|(k, ch)| chars.get(i + k) == Some(&ch)))?;
            i += sym.len();
            Tok::Sym(sym)
        };
        out.push((tok, start, i));
    }
    Some(out)
}

struct Reader<'t> {
    chars: &'t [char],
    toks: Vec<(Tok, usize, usize)>,
    i: usize,
    depth: usize,
}

impl Reader<'_> {
    fn sym(&self) -> &'static str {
        match self.toks.get(self.i) {
            Some((Tok::Sym(s), ..)) => s,
            _ => "",
        }
    }

    fn word(&self, w: &str) -> bool {
        matches!(self.toks.get(self.i), Some((Tok::Word(s), ..)) if s.eq_ignore_ascii_case(w))
    }

    fn eat(&mut self, s: &str) -> Option<()> {
        (self.sym() == s).then(|| self.i += 1)
    }

    fn bin(op: Op, l: Node, r: Node) -> Node {
        Node::Bin(op, Box::new(l), Box::new(r))
    }

    fn expr(&mut self) -> Option<Node> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return None;
        }
        let mut l = self.all()?;
        while self.sym() == "||" || self.word("or") {
            self.i += 1;
            l = Self::bin(Op::Or, l, self.all()?);
        }
        self.depth -= 1;
        Some(l)
    }

    fn all(&mut self) -> Option<Node> {
        let mut l = self.not()?;
        while self.sym() == "&&" || self.word("and") {
            self.i += 1;
            l = Self::bin(Op::And, l, self.not()?);
        }
        Some(l)
    }

    fn not(&mut self) -> Option<Node> {
        let mut count = 0;
        while self.word("not") {
            self.i += 1;
            count += 1;
        }
        let mut n = self.compare()?;
        for _ in 0..count {
            n = Node::Not(Box::new(n));
        }
        Some(n)
    }

    fn compare(&mut self) -> Option<Node> {
        let mut l = self.join()?;
        loop {
            let op = match self.sym() {
                "=" | "==" => Op::Eq,
                "!=" | "<>" => Op::Ne,
                "<" => Op::Lt,
                "<=" => Op::Le,
                ">" => Op::Gt,
                ">=" => Op::Ge,
                _ => return Some(l),
            };
            self.i += 1;
            l = Self::bin(op, l, self.join()?);
        }
    }

    fn join(&mut self) -> Option<Node> {
        let mut l = self.sum()?;
        while self.sym() == "&" {
            self.i += 1;
            l = Self::bin(Op::Join, l, self.sum()?);
        }
        Some(l)
    }

    fn sum(&mut self) -> Option<Node> {
        let mut l = self.product()?;
        loop {
            let op = match self.sym() {
                "+" => Op::Add,
                "-" => Op::Sub,
                _ => return Some(l),
            };
            self.i += 1;
            l = Self::bin(op, l, self.product()?);
        }
    }

    fn product(&mut self) -> Option<Node> {
        let mut l = self.unary()?;
        loop {
            let op = match self.sym() {
                "*" => Op::Mul,
                "/" => Op::Div,
                "%" => Op::Rem,
                _ => return Some(l),
            };
            self.i += 1;
            l = Self::bin(op, l, self.unary()?);
        }
    }

    fn unary(&mut self) -> Option<Node> {
        let mut signs = Vec::new();
        while matches!(self.sym(), "-" | "!" | "+") {
            signs.push(self.sym());
            self.i += 1;
        }
        let mut n = self.power()?;
        for s in signs.iter().rev() {
            n = match *s {
                "-" => Node::Neg(Box::new(n)),
                "!" => Node::Not(Box::new(n)),
                _ => n,
            };
        }
        Some(n)
    }

    fn power(&mut self) -> Option<Node> {
        let mut l = self.atom()?;
        while self.sym() == "^" {
            self.i += 1;
            let negative = self.eat("-").is_some();
            let r = self.atom()?;
            l = Self::bin(Op::Pow, l, if negative { Node::Neg(Box::new(r)) } else { r });
        }
        Some(l)
    }

    fn atom(&mut self) -> Option<Node> {
        let (tok, start, _) = self.toks.get(self.i)?.clone();
        self.i += 1;
        match tok {
            Tok::Num(n) => Some(Node::Num(n)),
            Tok::Str(s, double) => Some(Node::Str(s, double)),
            Tok::Sym("(") => {
                let n = self.expr()?;
                self.eat(")")?;
                Some(n)
            }
            Tok::Sym(_) => None,
            Tok::Word(name) if self.sym() == "(" => {
                self.i += 1;
                let mut args = Vec::new();
                if self.sym() != ")" {
                    loop {
                        args.push(self.expr()?);
                        if !matches!(self.sym(), "," | ";") {
                            break;
                        }
                        self.i += 1;
                    }
                }
                let end = self.toks.get(self.i)?.2;
                self.eat(")")?;
                let src = self.chars[start..end].iter().collect();
                Some(Node::Call { name, args, src })
            }
            Tok::Word(w) => Some(match w.to_ascii_lowercase().as_str() {
                "true" => Node::Bool(true),
                "false" => Node::Bool(false),
                "null" => Node::Null,
                "and" | "or" | "not" => return None,
                _ => Node::Path(w.split('.').map(str::to_string).collect()),
            }),
        }
    }
}

fn parse(expr: &str) -> Option<Node> {
    let chars: Vec<char> = expr.chars().collect();
    let toks = scan(&chars)?;
    let mut r = Reader { chars: &chars, toks, i: 0, depth: 0 };
    let n = r.expr()?;
    (r.i == r.toks.len()).then_some(n)
}

// ---------------------------------------------------------------- cú pháp cũ hay mới

const FORMATS: [&str; 5] = ["moneyToWords", "formatDate", "dateMonthYear", "formatNumber", "checkbox"];

/// Phép tính mà bộ tính cũ làm được: chỉ số, trường ở cấp ngoài cùng và round/floor/ceil.
fn legacy_math(n: &Node) -> bool {
    match n {
        Node::Num(_) => true,
        Node::Path(p) => p.len() == 1,
        Node::Neg(a) => legacy_math(a),
        Node::Bin(op, a, b) => {
            matches!(op, Op::Add | Op::Sub | Op::Mul | Op::Div | Op::Rem | Op::Pow) && legacy_math(a) && legacy_math(b)
        }
        Node::Call { name, args, .. } => {
            matches!(name.as_str(), "round" | "floor" | "ceil") && args.len() == 1 && legacy_math(&args[0])
        }
        _ => false,
    }
}

/// Mẫu cũ phải in y như trước, nên biểu thức nào bộ tính cũ làm được thì vẫn để bộ tính cũ làm.
fn is_legacy(n: &Node, expr: &str) -> bool {
    match n {
        Node::Path(_) => true,
        Node::Call { name, args, .. } if FORMATS.contains(&name.as_str()) => {
            !expr.contains(';') && args.iter().all(|a| matches!(a, Node::Path(_) | Node::Str(_, true)) || legacy_math(a))
        }
        _ => false,
    }
}

// ---------------------------------------------------------------- giá trị

#[derive(Debug, Clone)]
enum Val<'a> {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    List(Vec<&'a Value>),
    /// Không tính được: ô in ra trống.
    Err,
}

fn from_json(v: &Value) -> Val<'_> {
    match v {
        Value::Null => Val::Null,
        Value::Bool(b) => Val::Bool(*b),
        Value::Number(n) => n.as_f64().map_or(Val::Err, Val::Num),
        Value::String(s) => Val::Str(s.clone()),
        Value::Array(a) => Val::List(a.iter().collect()),
        Value::Object(_) => Val::Err,
    }
}

/// Chuỗi viết như một số ("500", "-1.5").
fn numeric(s: &str) -> Option<f64> {
    let s = s.trim();
    let ok = s.chars().any(|c| c.is_ascii_digit()) && s.chars().all(|c| c.is_ascii_digit() || "+-.eE".contains(c));
    if ok { s.parse::<f64>().ok().filter(|v| v.is_finite()) } else { None }
}

pub fn number_text(v: f64) -> String {
    let text = format!("{:.10}", v);
    let text = text.trim_end_matches('0').trim_end_matches('.');
    if text == "-0" { "0".into() } else { text.into() }
}

fn same(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-9 * a.abs().max(b.abs()).max(1.0)
}

impl<'a> Val<'a> {
    fn num(v: f64) -> Val<'a> {
        if v.is_finite() { Val::Num(v) } else { Val::Err }
    }

    /// Trống tính là 0, chữ không phải số thì không tính được.
    fn number(&self) -> Option<f64> {
        match self {
            Val::Null => Some(0.0),
            Val::Bool(b) => Some(f64::from(u8::from(*b))),
            Val::Num(n) => Some(*n),
            Val::Str(s) if s.trim().is_empty() => Some(0.0),
            Val::Str(s) => numeric(s),
            Val::List(_) | Val::Err => None,
        }
    }

    fn blank(&self) -> bool {
        matches!(self, Val::Null) || matches!(self, Val::Str(s) if s.trim().is_empty())
    }

    fn text(&self) -> Option<String> {
        match self {
            Val::Null => Some(String::new()),
            Val::Bool(b) => Some(b.to_string()),
            Val::Num(n) => Some(number_text(*n)),
            Val::Str(s) => Some(s.clone()),
            Val::List(_) | Val::Err => None,
        }
    }

    fn truthy(&self) -> Option<bool> {
        match self {
            Val::Null => Some(false),
            Val::Bool(b) => Some(*b),
            Val::Num(n) => Some(*n != 0.0),
            Val::Str(s) => {
                let s = s.trim();
                Some(!(s.is_empty() || s == "0" || s.eq_ignore_ascii_case("false")))
            }
            Val::List(l) => Some(!l.is_empty()),
            Val::Err => None,
        }
    }

    fn compare(&self, other: &Val, equality: bool) -> Option<Ordering> {
        let by_number = |a: f64, b: f64| if same(a, b) { Some(Ordering::Equal) } else { a.partial_cmp(&b) };
        if self.text().is_none() || other.text().is_none() {
            return None;
        }
        // Trống bằng "", 0 và false.
        if self.blank() || other.blank() {
            if self.blank() && other.blank() {
                return Some(Ordering::Equal);
            }
            let value = if self.blank() { other } else { self };
            if !matches!(value, Val::Str(_)) {
                return by_number(self.number()?, other.number()?);
            }
        }
        if let (Val::Str(a), Val::Str(b)) = (self, other) {
            return match (numeric(a), numeric(b)) {
                // Mã "0123" khác "123", nhưng xét lớn nhỏ thì tính như số.
                (Some(x), Some(y)) if !equality => by_number(x, y),
                _ => Some(a.cmp(b)),
            };
        }
        if let (Some(a), Some(b)) = (self.number(), other.number()) {
            return by_number(a, b);
        }
        Some(self.text()?.cmp(&other.text()?))
    }

    fn json(&self) -> Value {
        match self {
            Val::Bool(b) => json!(b),
            Val::Num(n) => json!(n),
            Val::Str(s) => json!(s),
            _ => Value::Null,
        }
    }
}

/// Làm tròn nửa ra xa số 0. Nhân thêm một chút để 1.005 thành 1.01 như người dùng mong đợi.
fn round_to(v: f64, places: f64) -> f64 {
    let n = places.clamp(-12.0, 12.0).trunc() as i32;
    let p = (0..n.abs()).fold(1.0, |a, _| a * 10.0);
    let scaled = if n < 0 { v.abs() / p } else { v.abs() * p };
    let rounded = (scaled * (1.0 + 8.881784197001252e-16)).round();
    v.signum() * if n < 0 { rounded * p } else { rounded / p }
}

/// Đường dẫn thường, số trong đường dẫn là vị trí trong danh sách.
fn find<'a>(root: &'a Value, path: &str) -> Option<&'a Value> {
    path.split('.').try_fold(root, |v, key| match v {
        Value::Array(items) => items.get(key.parse::<usize>().ok()?),
        _ => v.get(key),
    })
}

/// Đi theo đường dẫn; gặp danh sách thì gom giá trị của mọi dòng trong đó.
fn walk<'a>(base: &'a Value, path: &[String]) -> Val<'a> {
    let Some((key, rest)) = path.split_first() else {
        return from_json(base);
    };
    match base {
        Value::Object(map) => map.get(key).map_or(Val::Null, |v| walk(v, rest)),
        Value::Array(items) => {
            if let Ok(i) = key.parse::<usize>() {
                return items.get(i).map_or(Val::Null, |v| walk(v, rest));
            }
            let mut out = Vec::new();
            for item in items {
                collect(item, path, &mut out);
            }
            Val::List(out)
        }
        _ => Val::Null,
    }
}

fn collect<'a>(base: &'a Value, path: &[String], out: &mut Vec<&'a Value>) {
    match (base, path.split_first()) {
        (Value::Array(items), _) => items.iter().for_each(|v| collect(v, path, out)),
        (_, None) => out.push(base),
        (Value::Object(map), Some((key, rest))) => {
            if let Some(v) = map.get(key) {
                collect(v, rest, out)
            }
        }
        _ => {}
    }
}

// ---------------------------------------------------------------- tính

/// Dữ liệu chung khi tính công thức của một đối tượng.
pub struct Scope<'a> {
    root: &'a Value,
    /// Giá trị của trường chính, gọi bằng tên `value`.
    value: Option<&'a Value>,
    ctx: FormatterContext,
    /// Tổng của cả danh sách chỉ tính một lần dù công thức nằm ở từng dòng.
    totals: RefCell<HashMap<String, Val<'a>>>,
    parsed: RefCell<HashMap<String, Option<Rc<Node>>>>,
}

/// Dòng đang tính và số thứ tự từ 0.
type Row<'a> = Option<(&'a Value, usize)>;

impl<'a> Scope<'a> {
    pub fn new(root: &'a Value, ctx: &FormatterContext) -> Self {
        Self { root, value: None, ctx: ctx.clone(), totals: Default::default(), parsed: Default::default() }
    }

    pub fn with_value(mut self, field: Option<&str>) -> Self {
        self.value = field.map(|f| find(self.root, f).unwrap_or(&Value::Null));
        self
    }

    pub fn root(&self) -> &'a Value {
        self.root
    }

    fn node(&self, expr: &str) -> Option<Rc<Node>> {
        self.parsed.borrow_mut().entry(expr.to_string()).or_insert_with(|| parse(expr).map(Rc::new)).clone()
    }

    fn has(row: Row, key: &str) -> bool {
        row.is_some_and(|(v, _)| v.get(key).is_some())
    }

    fn path(&self, path: &[String], row: Row<'a>) -> Val<'a> {
        if let Some((item, _)) = row {
            if Self::has(row, &path[0]) {
                return walk(item, path);
            }
        }
        match self.value {
            Some(v) if path[0] == "value" => walk(v, &path[1..]),
            _ => walk(self.root, path),
        }
    }

    fn eval(&self, n: &Node, row: Row<'a>) -> Val<'a> {
        match n {
            Node::Null => Val::Null,
            Node::Bool(b) => Val::Bool(*b),
            Node::Num(v) => Val::Num(*v),
            Node::Str(s, _) => Val::Str(s.clone()),
            Node::Path(p) => self.path(p, row),
            Node::Neg(a) => match self.eval(a, row) {
                Val::Null => Val::Null,
                v => v.number().map_or(Val::Err, |v| Val::Num(-v)),
            },
            Node::Not(a) => self.eval(a, row).truthy().map_or(Val::Err, |b| Val::Bool(!b)),
            Node::Bin(op, a, b) => self.binary(*op, a, b, row),
            Node::Call { name, args, src } => self.call(name, args, src, row),
        }
    }

    fn binary(&self, op: Op, a: &Node, b: &Node, row: Row<'a>) -> Val<'a> {
        let l = self.eval(a, row);
        if matches!(op, Op::And | Op::Or) {
            return match l.truthy() {
                None => Val::Err,
                Some(v) if v == (op == Op::Or) => Val::Bool(v),
                _ => self.eval(b, row).truthy().map_or(Val::Err, Val::Bool),
            };
        }
        let r = self.eval(b, row);
        match op {
            Op::Join => match (l.text(), r.text()) {
                (Some(a), Some(b)) => Val::Str(a + &b),
                _ => Val::Err,
            },
            Op::Eq | Op::Ne | Op::Lt | Op::Le | Op::Gt | Op::Ge => {
                let Some(o) = l.compare(&r, matches!(op, Op::Eq | Op::Ne)) else {
                    return Val::Err;
                };
                Val::Bool(match op {
                    Op::Eq => o.is_eq(),
                    Op::Ne => o.is_ne(),
                    Op::Lt => o.is_lt(),
                    Op::Le => o.is_le(),
                    Op::Gt => o.is_gt(),
                    _ => o.is_ge(),
                })
            }
            _ => {
                // Cả hai vế đều không có dữ liệu thì để trống chứ không in số 0.
                if matches!((&l, &r), (Val::Null, Val::Null)) {
                    return Val::Null;
                }
                let (Some(a), Some(b)) = (l.number(), r.number()) else {
                    return Val::Err;
                };
                Val::num(match op {
                    Op::Add => a + b,
                    Op::Sub => a - b,
                    Op::Mul => a * b,
                    Op::Div => a / b,
                    Op::Rem => a % b,
                    _ => a.powf(b),
                })
            }
        }
    }

    fn call(&self, name: &str, args: &[Node], src: &str, row: Row<'a>) -> Val<'a> {
        let arg = |i: usize| args.get(i).map_or(Val::Null, |a| self.eval(a, row));
        let upper = name.to_ascii_uppercase();
        let count = |min: usize, max: usize| (min..=max).contains(&args.len());
        match upper.as_str() {
            "IF" if count(2, 3) => match arg(0).truthy() {
                None => Val::Err,
                Some(yes) => arg(if yes { 1 } else { 2 }),
            },
            "AND" | "OR" if count(1, 99) => {
                let or = upper == "OR";
                for a in args {
                    match self.eval(a, row).truthy() {
                        None => return Val::Err,
                        Some(v) if v == or => return Val::Bool(or),
                        _ => {}
                    }
                }
                Val::Bool(!or)
            }
            "NOT" if count(1, 1) => arg(0).truthy().map_or(Val::Err, |v| Val::Bool(!v)),
            "EMPTY" if count(1, 1) => match arg(0) {
                Val::Err => Val::Err,
                v => Val::Bool(v.blank() || matches!(v, Val::Num(n) if n == 0.0) || matches!(v, Val::List(ref l) if l.is_empty())),
            },
            "STT" if count(0, 0) => row.map_or(Val::Err, |(_, i)| Val::Num(i as f64 + 1.0)),
            "CONCAT" if count(1, 99) => {
                let mut out = String::new();
                for i in 0..args.len() {
                    match arg(i).text() {
                        Some(s) => out += &s,
                        None => return Val::Err,
                    }
                }
                Val::Str(out)
            }
            "JOIN" if count(1, 2) => {
                let items = match arg(0) {
                    Val::List(l) => l.into_iter().map(from_json).collect(),
                    v => vec![v],
                };
                let sep = if args.len() > 1 { arg(1).text() } else { Some(", ".into()) };
                let Some(sep) = sep else { return Val::Err };
                let texts: Vec<_> = items.iter().filter_map(Val::text).filter(|s| !s.trim().is_empty()).collect();
                Val::Str(texts.join(&sep))
            }
            "UPPER" | "LOWER" | "TRIM" if count(1, 1) => arg(0).text().map_or(Val::Err, |s| {
                Val::Str(match upper.as_str() {
                    "UPPER" => s.to_uppercase(),
                    "LOWER" => s.to_lowercase(),
                    _ => s.trim().to_string(),
                })
            }),
            "ROUND" | "FLOOR" | "CEIL" | "ABS" if count(1, if upper == "ROUND" { 2 } else { 1 }) => {
                let value = arg(0);
                if matches!(value, Val::Null) {
                    return Val::Null;
                }
                let (Some(v), Some(places)) = (value.number(), arg(1).number()) else {
                    return Val::Err;
                };
                Val::num(match upper.as_str() {
                    "ROUND" => round_to(v, places),
                    "FLOOR" => v.floor(),
                    "CEIL" => v.ceil(),
                    _ => v.abs(),
                })
            }
            "SUM" | "COUNT" | "AVG" | "MIN" | "MAX" if count(1, 99) => self.total(&upper, args, src, row),
            _ => match FORMATS.iter().find(|f| f.eq_ignore_ascii_case(name)) {
                Some(f) if count(1, 2) => {
                    let first = arg(0);
                    let first = match *f {
                        "formatNumber" | "moneyToWords" => match first.number() {
                            Some(v) => json!(v),
                            None => return Val::Err,
                        },
                        _ if matches!(first, Val::Err | Val::List(_)) => return Val::Err,
                        _ => first.json(),
                    };
                    let mut values = vec![first];
                    if args.len() > 1 {
                        values.push(arg(1).json());
                    }
                    Val::Str(FORMATTERS.call(&self.ctx, f, &values).unwrap_or_default())
                }
                _ => Val::Err,
            },
        }
    }

    /// `SUM(list.field)`, `SUM(list, công thức từng dòng)` hoặc `SUM(a, b, c)`.
    fn total(&self, name: &str, args: &[Node], src: &str, row: Row<'a>) -> Val<'a> {
        let list = match &args[0] {
            Node::Path(p) if args.len() <= 2 => match self.path(p, row) {
                Val::List(l) => Some((l, !Self::has(row, &p[0]))),
                _ => None,
            },
            _ => None,
        };
        let shared = row.is_some() && matches!(list, Some((_, true)));
        if shared {
            if let Some(v) = self.totals.borrow().get(src) {
                return v.clone();
            }
        }
        let result = self.reduce(name, args, list.map(|l| l.0), row);
        if shared {
            self.totals.borrow_mut().insert(src.to_string(), result.clone());
        }
        result
    }

    fn reduce(&self, name: &str, args: &[Node], list: Option<Vec<&'a Value>>, row: Row<'a>) -> Val<'a> {
        let mut values: Vec<Val> = Vec::new();
        match list {
            Some(items) if args.len() == 2 => {
                for (i, item) in items.into_iter().enumerate() {
                    match self.eval(&args[1], Some((item, i))) {
                        Val::Err | Val::List(_) => return Val::Err,
                        v => values.push(v),
                    }
                }
                if name == "COUNT" {
                    return Val::Num(values.iter().filter(|v| v.truthy() == Some(true)).count() as f64);
                }
            }
            Some(items) => {
                if name == "COUNT" {
                    return Val::Num(items.iter().filter(|v| match v {
                        Value::Null => false,
                        Value::String(s) => !s.trim().is_empty(),
                        _ => true,
                    }).count() as f64);
                }
                values.extend(items.into_iter().map(from_json));
            }
            None => {
                for a in args {
                    match self.eval(a, row) {
                        Val::Err => return Val::Err,
                        Val::List(l) => values.extend(l.into_iter().map(from_json)),
                        v => values.push(v),
                    }
                }
                if name == "COUNT" {
                    return Val::Num(values.iter().filter(|v| !v.blank()).count() as f64);
                }
            }
        }
        let numbers: Vec<f64> = values.iter().filter(|v| !v.blank()).filter_map(Val::number).collect();
        let sum = numbers.iter().fold(0.0, |a, b| a + b);
        match name {
            "SUM" => Val::num(sum),
            _ if numbers.is_empty() => Val::Null,
            "AVG" => Val::num(sum / numbers.len() as f64),
            "MIN" => Val::Num(numbers.into_iter().fold(f64::INFINITY, f64::min)),
            _ => Val::Num(numbers.into_iter().fold(f64::NEG_INFINITY, f64::max)),
        }
    }

    // ------------------------------------------------------------ thay vào nội dung

    /// Kết quả của biểu thức kiểu mới; `None` khi đây là biểu thức mà bộ tính cũ vẫn làm.
    pub fn advanced(&self, expr: &str) -> Option<String> {
        if find(self.root, expr).is_some() {
            return None;
        }
        let node = self.node(expr)?;
        if is_legacy(&node, expr) {
            return None;
        }
        Some(self.eval(&node, None).text().unwrap_or_default())
    }

    /// Thay mọi `{…}` trong một ô của bảng. `format` là định dạng của ô, áp cho từng kết quả.
    pub fn expand_cell(&self, content: &str, row: Row<'a>, format: impl Fn(&str, bool) -> String) -> String {
        replace(content, |expr| {
            let value = match self.node(expr) {
                Some(n) => self.eval(&n, row),
                None => Val::Err,
            };
            if value.blank() {
                return Some(String::new());
            }
            let is_number = value.number().is_some() && !matches!(value, Val::Bool(_));
            Some(value.text().map(|t| format(&t, is_number)).unwrap_or_default())
        }, value_text)
    }

    /// Nội dung không có thẻ định dạng (ảnh, mã vạch): thay mọi `{…}` bằng đúng giá trị,
    /// giữ cả xuống dòng.
    pub fn expand_plain(&self, content: &str, row: Row<'a>) -> String {
        let value = |expr: &str| self.node(expr).and_then(|n| self.eval(&n, row).text());
        unescape_literal(&replace(content, |expr| Some(value(expr).unwrap_or_default()), |v| v.to_string()))
    }

    /// Chỉ thay các biểu thức kiểu mới, phần còn lại để bộ đọc cũ xử lý.
    pub fn expand_text(&self, content: &str) -> String {
        replace(content, |expr| self.advanced(expr), value_text)
    }
}

/// Dấu thay cho `<` và `{` trong kết quả để chúng in ra nguyên văn, xem `Tokenizer`.
pub const LITERAL_LT: char = '\u{E000}';
pub const LITERAL_BRACE: char = '\u{E001}';

/// Chữ in ra nguyên văn dù có chứa `<` hoặc `{`.
pub fn literal(text: &str) -> String {
    text.replace('<', "\u{E000}").replace('{', "\u{E001}")
}

/// Giá trị đặt vào nội dung có thẻ: in nguyên văn, xuống dòng thành dòng mới.
fn value_text(value: &str) -> String {
    literal(&break_lines(value))
}

pub fn unescape_literal(text: &str) -> String {
    text.replace(LITERAL_LT, "<").replace(LITERAL_BRACE, "{")
}

/// Duyệt `{…}` giống `Tokenizer`: bỏ qua phần nằm trong thẻ `<…>`.
fn replace(content: &str, mut with: impl FnMut(&str) -> Option<String>, write: impl Fn(&str) -> String) -> String {
    let mut out = String::with_capacity(content.len());
    let mut rest = content;
    while let Some(start) = rest.find(['<', '{']) {
        let brace = rest[start..].starts_with('{');
        let end = rest[start..].find(if brace { '}' } else { '>' }).map_or(rest.len(), |e| start + e + 1);
        out.push_str(&rest[..start]);
        let inner = rest[start + 1..end].trim_end_matches('}').trim();
        match if brace { with(inner) } else { None } {
            Some(v) => out.push_str(&write(&v)),
            None => out.push_str(&rest[start..end]),
        }
        rest = &rest[end..];
    }
    out + rest
}
