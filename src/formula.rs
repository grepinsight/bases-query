//! Bases formulas: the `formulas:` block of a base, evaluated per note.
//!
//! A view column named `formula.<name>` shows the value of the expression the
//! base declares under that name. Obsidian computes it on the fly; without this
//! module the column read as a frontmatter key that no note has, and rendered
//! blank.
//!
//! The language is a small expression grammar, parsed once per base:
//!
//! ```text
//! expr    := or
//! or      := and ( "||" and )*
//! and     := equal ( "&&" equal )*
//! equal   := compare ( ("==" | "!=") compare )*
//! compare := sum ( ("<" | "<=" | ">" | ">=") sum )*
//! sum     := product ( ("+" | "-") product )*
//! product := unary ( ("*" | "/" | "%") unary )*
//! unary   := ("!" | "-") unary | postfix
//! postfix := primary ( "." name [ "(" args ")" ] | "[" expr "]" )*
//! primary := literal | "(" expr ")" | name "(" args ")" | property
//! ```
//!
//! A formula that fails to parse is reported once on stderr and its column
//! stays blank, the way one broken base costs its own views and not the run.
//! A formula that fails on one note (a number method on a string, say) is
//! blank for that note only.

use crate::models::{Note, PropertyValue};
use chrono::{DateTime, Datelike, Local, TimeZone, Timelike};
use std::collections::HashMap;
use std::time::SystemTime;
use tracing::{debug, warn};

/// Prefix that marks a view column as a formula rather than a property.
pub const FORMULA_PREFIX: &str = "formula.";

/// Formulas that refer to formulas can loop; past this depth the chain is
/// treated as a cycle and the cell is blank.
const MAX_DEPTH: usize = 32;

/// The global functions a formula may call.
const FUNCTIONS: &[&str] = &["if", "today", "now", "number", "min", "max"];

/// Every method name the evaluator knows, on any receiver type. Checked at
/// parse time so a typo is reported once instead of blanking every row silently.
const METHODS: &[&str] = &[
    // any value
    "toString",
    "isEmpty",
    "isTruthy",
    // strings
    "contains",
    "startsWith",
    "endsWith",
    "replace",
    "lower",
    "upper",
    "title",
    "trim",
    "split",
    "slice",
    "repeat",
    // lists
    "containsAny",
    "containsAll",
    "join",
    // numbers
    "toFixed",
    "round",
    "abs",
    "floor",
    "ceil",
    // the `file` object
    "hasTag",
    "inFolder",
    "hasProperty",
];

/// The compiled `formulas:` block of one base.
#[derive(Debug, Default)]
pub struct Formulas {
    compiled: HashMap<String, Expr>,
}

impl Formulas {
    /// Parse every formula a base declares. A formula that does not parse is
    /// warned about here, once, and left out: its column renders blank.
    pub fn compile(sources: &HashMap<String, serde_yaml::Value>) -> Self {
        let mut compiled = HashMap::new();
        for (name, source) in sources {
            let text = match source {
                serde_yaml::Value::String(s) => s.clone(),
                serde_yaml::Value::Number(n) => n.to_string(),
                serde_yaml::Value::Bool(b) => b.to_string(),
                other => {
                    warn!(formula = %name, "formula is not an expression ({other:?}); its column will be blank");
                    continue;
                }
            };
            match parse(&text) {
                Ok(expr) => {
                    compiled.insert(name.clone(), expr);
                }
                Err(e) => {
                    warn!(formula = %name, expression = %text, "{e}; its column will be blank")
                }
            }
        }
        Self { compiled }
    }

    /// The value of `column` for `note`: a formula when the column is
    /// `formula.<name>`, otherwise the note's own property.
    pub fn property(&self, note: &Note, column: &str) -> Option<PropertyValue> {
        match column.strip_prefix(FORMULA_PREFIX) {
            Some(name) => self.evaluate(note, name, 0).and_then(Value::into_property),
            None => note.get_property(column),
        }
    }

    fn evaluate(&self, note: &Note, name: &str, depth: usize) -> Option<Value> {
        let expr = self.compiled.get(name)?;
        let context = Context {
            note,
            formulas: self,
            depth,
        };
        match context.eval(expr) {
            Ok(value) => Some(value),
            Err(e) => {
                debug!(formula = %name, note = %note.path.display(), "{e}");
                None
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Values

#[derive(Debug, Clone, PartialEq)]
enum Value {
    Null,
    Str(String),
    Num(f64),
    Bool(bool),
    List(Vec<Value>),
    Time(SystemTime),
}

impl Value {
    fn from_property(prop: PropertyValue) -> Self {
        match prop {
            PropertyValue::String(s) => Value::Str(s),
            PropertyValue::Array(items) => Value::List(items.into_iter().map(Value::Str).collect()),
            PropertyValue::Bool(b) => Value::Bool(b),
            PropertyValue::Time(t) => Value::Time(t),
        }
    }

    /// Back to the type the output formats already render. Numbers become
    /// strings, matching how frontmatter numbers already arrive.
    fn into_property(self) -> Option<PropertyValue> {
        match self {
            Value::Null => None,
            Value::Str(s) => Some(PropertyValue::String(s)),
            Value::Num(n) => Some(PropertyValue::String(format_number(n))),
            Value::Bool(b) => Some(PropertyValue::Bool(b)),
            Value::List(items) => Some(PropertyValue::Array(
                items.iter().map(Value::display).collect(),
            )),
            Value::Time(t) => Some(PropertyValue::Time(t)),
        }
    }

    fn truthy(&self) -> bool {
        match self {
            Value::Null => false,
            Value::Str(s) => !s.is_empty(),
            Value::Num(n) => *n != 0.0 && !n.is_nan(),
            Value::Bool(b) => *b,
            Value::List(items) => !items.is_empty(),
            Value::Time(_) => true,
        }
    }

    fn is_empty(&self) -> bool {
        match self {
            Value::Null => true,
            Value::Str(s) => s.is_empty(),
            Value::List(items) => items.is_empty(),
            _ => false,
        }
    }

    /// A number, or a string that reads as one: frontmatter numbers arrive as
    /// strings, so `priority > 2` has to look through them.
    fn as_number(&self) -> Option<f64> {
        match self {
            Value::Num(n) => Some(*n),
            Value::Str(s) => s.trim().parse().ok(),
            _ => None,
        }
    }

    fn display(&self) -> String {
        match self {
            Value::Null => String::new(),
            Value::Str(s) => s.clone(),
            Value::Num(n) => format_number(*n),
            Value::Bool(b) => b.to_string(),
            Value::List(items) => items
                .iter()
                .map(Value::display)
                .collect::<Vec<_>>()
                .join(", "),
            Value::Time(t) => PropertyValue::Time(*t).as_string().unwrap_or_default(),
        }
    }

    fn type_name(&self) -> &'static str {
        match self {
            Value::Null => "null",
            Value::Str(_) => "string",
            Value::Num(_) => "number",
            Value::Bool(_) => "boolean",
            Value::List(_) => "list",
            Value::Time(_) => "date",
        }
    }

    fn loosely_equals(&self, other: &Value) -> bool {
        match (self, other) {
            (Value::Num(_), Value::Str(_)) | (Value::Str(_), Value::Num(_)) => {
                match (self.as_number(), other.as_number()) {
                    (Some(a), Some(b)) => a == b,
                    _ => false,
                }
            }
            (Value::List(a), Value::List(b)) => {
                a.len() == b.len() && a.iter().zip(b).all(|(x, y)| x.loosely_equals(y))
            }
            _ => self == other,
        }
    }

    fn compare(&self, other: &Value) -> Option<std::cmp::Ordering> {
        match (self, other) {
            (Value::Str(a), Value::Str(b)) => match (self.as_number(), other.as_number()) {
                (Some(x), Some(y)) => x.partial_cmp(&y),
                _ => Some(a.cmp(b)),
            },
            (Value::Time(a), Value::Time(b)) => Some(a.cmp(b)),
            _ => self.as_number()?.partial_cmp(&other.as_number()?),
        }
    }
}

/// `3`, not `3.0`: whole numbers read the way a person typed them.
fn format_number(n: f64) -> String {
    if n.fract() == 0.0 && n.abs() < 1e15 {
        format!("{}", n as i64)
    } else {
        n.to_string()
    }
}

// ---------------------------------------------------------------------------
// Syntax

/// Where a property name is looked up.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Root {
    /// `file.folder`: a field of the note's file.
    File,
    /// `status` or `note.status`: a frontmatter property.
    Note,
    /// `formula.other`: another formula of the same base.
    Formula,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum BinaryOp {
    Or,
    And,
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
    Add,
    Sub,
    Mul,
    Div,
    Rem,
}

#[derive(Debug, Clone, PartialEq)]
enum Expr {
    Literal(Value),
    Property(Root, String),
    /// The bare `file` object, only ever the receiver of `hasTag` and friends.
    File,
    Call(String, Vec<Expr>),
    Method(Box<Expr>, String, Vec<Expr>),
    Member(Box<Expr>, String),
    Index(Box<Expr>, Box<Expr>),
    Not(Box<Expr>),
    Negate(Box<Expr>),
    Binary(BinaryOp, Box<Expr>, Box<Expr>),
}

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Name(String),
    Str(String),
    Num(f64),
    Op(&'static str),
}

const OPERATORS: &[&str] = &[
    "==", "!=", "<=", ">=", "&&", "||", "<", ">", "!", "+", "-", "*", "/", "%", "(", ")", ",", ".",
    "[", "]",
];

fn tokenize(source: &str) -> Result<Vec<Token>, String> {
    let chars: Vec<char> = source.chars().collect();
    let mut tokens = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_whitespace() {
            i += 1;
        } else if c == '"' || c == '\'' {
            let mut text = String::new();
            i += 1;
            loop {
                match chars.get(i) {
                    None => return Err(format!("unclosed {c} string")),
                    Some(&q) if q == c => break,
                    Some('\\') => {
                        let escaped = chars.get(i + 1).ok_or("string ends in a backslash")?;
                        text.push(match escaped {
                            'n' => '\n',
                            't' => '\t',
                            other => *other,
                        });
                        i += 2;
                        continue;
                    }
                    Some(&ch) => text.push(ch),
                }
                i += 1;
            }
            i += 1;
            tokens.push(Token::Str(text));
        } else if c.is_ascii_digit() {
            let start = i;
            while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.') {
                // A dot not followed by a digit is a method call on the number.
                if chars[i] == '.' && !chars.get(i + 1).is_some_and(char::is_ascii_digit) {
                    break;
                }
                i += 1;
            }
            let text: String = chars[start..i].iter().collect();
            tokens.push(Token::Num(
                text.parse().map_err(|_| format!("bad number {text}"))?,
            ));
        } else if c.is_alphabetic() || c == '_' {
            let start = i;
            while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            tokens.push(Token::Name(chars[start..i].iter().collect()));
        } else {
            let rest: String = chars[i..chars.len().min(i + 2)].iter().collect();
            let op = OPERATORS
                .iter()
                .find(|op| rest.starts_with(**op))
                .ok_or_else(|| {
                    if c == '/' {
                        "regex literals are not supported".to_string()
                    } else {
                        format!("unexpected character '{c}'")
                    }
                })?;
            tokens.push(Token::Op(op));
            i += op.chars().count();
        }
    }
    Ok(tokens)
}

fn parse(source: &str) -> Result<Expr, String> {
    let mut parser = Parser {
        tokens: tokenize(source)?,
        pos: 0,
    };
    let expr = parser.expression()?;
    match parser.peek() {
        None => Ok(expr),
        Some(token) => Err(format!("unexpected {token:?} after a complete expression")),
    }
}

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
}

/// Binary operators by precedence, loosest first.
const LEVELS: &[&[(&str, BinaryOp)]] = &[
    &[("||", BinaryOp::Or)],
    &[("&&", BinaryOp::And)],
    &[("==", BinaryOp::Eq), ("!=", BinaryOp::Ne)],
    &[
        ("<=", BinaryOp::Le),
        (">=", BinaryOp::Ge),
        ("<", BinaryOp::Lt),
        (">", BinaryOp::Gt),
    ],
    &[("+", BinaryOp::Add), ("-", BinaryOp::Sub)],
    &[
        ("*", BinaryOp::Mul),
        ("/", BinaryOp::Div),
        ("%", BinaryOp::Rem),
    ],
];

impl Parser {
    fn peek(&self) -> Option<&Token> {
        self.tokens.get(self.pos)
    }

    fn next(&mut self) -> Option<Token> {
        let token = self.tokens.get(self.pos).cloned();
        self.pos += 1;
        token
    }

    fn eat(&mut self, op: &str) -> bool {
        if self.peek() == Some(&Token::Op(op_static(op))) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    fn expect(&mut self, op: &str) -> Result<(), String> {
        if self.eat(op) {
            Ok(())
        } else {
            Err(format!("expected '{op}', found {:?}", self.peek()))
        }
    }

    fn name(&mut self) -> Result<String, String> {
        match self.next() {
            Some(Token::Name(name)) => Ok(name),
            other => Err(format!("expected a name, found {other:?}")),
        }
    }

    fn expression(&mut self) -> Result<Expr, String> {
        self.binary(0)
    }

    fn binary(&mut self, level: usize) -> Result<Expr, String> {
        if level == LEVELS.len() {
            return self.unary();
        }
        let mut left = self.binary(level + 1)?;
        'operators: loop {
            for (symbol, op) in LEVELS[level] {
                if self.eat(symbol) {
                    let right = self.binary(level + 1)?;
                    left = Expr::Binary(*op, Box::new(left), Box::new(right));
                    continue 'operators;
                }
            }
            return Ok(left);
        }
    }

    fn unary(&mut self) -> Result<Expr, String> {
        if self.eat("!") {
            return Ok(Expr::Not(Box::new(self.unary()?)));
        }
        if self.eat("-") {
            return Ok(Expr::Negate(Box::new(self.unary()?)));
        }
        self.postfix()
    }

    fn postfix(&mut self) -> Result<Expr, String> {
        let mut expr = self.primary()?;
        loop {
            if self.eat(".") {
                let name = self.name()?;
                if self.eat("(") {
                    if !METHODS.contains(&name.as_str()) {
                        return Err(format!("unknown method {name}()"));
                    }
                    expr = Expr::Method(Box::new(expr), name, self.arguments()?);
                } else {
                    expr = Expr::Member(Box::new(expr), name);
                }
            } else if self.eat("[") {
                let index = self.expression()?;
                self.expect("]")?;
                expr = Expr::Index(Box::new(expr), Box::new(index));
            } else {
                return Ok(expr);
            }
        }
    }

    /// Arguments after an opening parenthesis, through the closing one.
    fn arguments(&mut self) -> Result<Vec<Expr>, String> {
        let mut args = Vec::new();
        if self.eat(")") {
            return Ok(args);
        }
        loop {
            args.push(self.expression()?);
            if self.eat(")") {
                return Ok(args);
            }
            self.expect(",")?;
        }
    }

    fn primary(&mut self) -> Result<Expr, String> {
        match self.next() {
            Some(Token::Str(s)) => Ok(Expr::Literal(Value::Str(s))),
            Some(Token::Num(n)) => Ok(Expr::Literal(Value::Num(n))),
            Some(Token::Op("(")) => {
                let expr = self.expression()?;
                self.expect(")")?;
                Ok(expr)
            }
            Some(Token::Name(name)) => self.named(name),
            other => Err(format!("expected a value, found {other:?}")),
        }
    }

    /// A name: a literal keyword, a function call, or a property reference.
    fn named(&mut self, name: String) -> Result<Expr, String> {
        match name.as_str() {
            "true" => return Ok(Expr::Literal(Value::Bool(true))),
            "false" => return Ok(Expr::Literal(Value::Bool(false))),
            "null" => return Ok(Expr::Literal(Value::Null)),
            "this" => return Err("`this` (the embedding note) is not supported".into()),
            _ => {}
        }
        if self.eat("(") {
            if !FUNCTIONS.contains(&name.as_str()) {
                return Err(format!("unknown function {name}()"));
            }
            return Ok(Expr::Call(name, self.arguments()?));
        }
        let root = match name.as_str() {
            "file" => Root::File,
            "note" => Root::Note,
            "formula" => Root::Formula,
            // A bare name is a frontmatter property: `status` means `note.status`.
            _ => return Ok(Expr::Property(Root::Note, name)),
        };
        // `file.folder` or `file["folder"]`: the first step names the field;
        // anything after it (`.replace(...)`, `.length`) acts on its value.
        if self.peek() == Some(&Token::Op(".")) {
            if let (Some(Token::Name(field)), next) =
                (self.tokens.get(self.pos + 1), self.tokens.get(self.pos + 2))
            {
                let is_call = next == Some(&Token::Op("("));
                if !(is_call && root == Root::File) {
                    let field = field.clone();
                    self.pos += 2;
                    return Ok(Expr::Property(root, field));
                }
                // `file.hasTag(...)`: a method of the file object itself.
                return Ok(Expr::File);
            }
        }
        if self.peek() == Some(&Token::Op("[")) {
            if let Some(Token::Str(field)) = self.tokens.get(self.pos + 1).cloned() {
                if self.tokens.get(self.pos + 2) == Some(&Token::Op("]")) {
                    self.pos += 3;
                    return Ok(Expr::Property(root, field));
                }
            }
        }
        Err(format!("`{name}` needs a field, e.g. {name}.name"))
    }
}

/// Map a borrowed operator back to its entry in `OPERATORS`, so tokens can be
/// compared without allocating.
fn op_static(op: &str) -> &'static str {
    OPERATORS
        .iter()
        .find(|candidate| **candidate == op)
        .copied()
        .unwrap_or("")
}

// ---------------------------------------------------------------------------
// Evaluation

struct Context<'a> {
    note: &'a Note,
    formulas: &'a Formulas,
    depth: usize,
}

type Outcome = Result<Value, String>;

impl Context<'_> {
    fn eval(&self, expr: &Expr) -> Outcome {
        match expr {
            Expr::Literal(value) => Ok(value.clone()),
            Expr::Property(Root::Formula, name) => {
                if self.depth >= MAX_DEPTH {
                    return Err(format!("formula.{name} refers back to itself"));
                }
                Ok(self
                    .formulas
                    .evaluate(self.note, name, self.depth + 1)
                    .unwrap_or(Value::Null))
            }
            Expr::Property(root, name) => {
                let path = match root {
                    Root::File => format!("file.{name}"),
                    _ => name.clone(),
                };
                Ok(self
                    .note
                    .get_property(&path)
                    .map(Value::from_property)
                    .unwrap_or(Value::Null))
            }
            Expr::File => Err("`file` needs a field, e.g. file.name".into()),
            Expr::Call(name, args) => self.call(name, args),
            Expr::Method(receiver, name, args) => {
                if **receiver == Expr::File {
                    return self.file_method(name, args);
                }
                let receiver = self.eval(receiver)?;
                let args = args
                    .iter()
                    .map(|a| self.eval(a))
                    .collect::<Result<Vec<_>, _>>()?;
                method(receiver, name, &args)
            }
            Expr::Member(receiver, name) => member(self.eval(receiver)?, name),
            Expr::Index(receiver, index) => {
                match (self.eval(receiver)?, self.eval(index)?.as_number()) {
                    (Value::List(items), Some(i)) => {
                        Ok(items.get(i as usize).cloned().unwrap_or(Value::Null))
                    }
                    (Value::Null, _) => Ok(Value::Null),
                    (value, _) => Err(format!("cannot index a {}", value.type_name())),
                }
            }
            Expr::Not(inner) => Ok(Value::Bool(!self.eval(inner)?.truthy())),
            Expr::Negate(inner) => match self.eval(inner)?.as_number() {
                Some(n) => Ok(Value::Num(-n)),
                None => Err("cannot negate a non-number".into()),
            },
            Expr::Binary(op, left, right) => self.binary(*op, left, right),
        }
    }

    fn binary(&self, op: BinaryOp, left: &Expr, right: &Expr) -> Outcome {
        // `||` and `&&` short-circuit and yield an operand, as in JavaScript.
        match op {
            BinaryOp::Or => {
                let l = self.eval(left)?;
                return if l.truthy() { Ok(l) } else { self.eval(right) };
            }
            BinaryOp::And => {
                let l = self.eval(left)?;
                return if l.truthy() { self.eval(right) } else { Ok(l) };
            }
            _ => {}
        }
        let (l, r) = (self.eval(left)?, self.eval(right)?);
        use std::cmp::Ordering::*;
        let ordered = |accept: &[std::cmp::Ordering]| {
            Value::Bool(l.compare(&r).is_some_and(|o| accept.contains(&o)))
        };
        Ok(match op {
            BinaryOp::Eq => Value::Bool(l.loosely_equals(&r)),
            BinaryOp::Ne => Value::Bool(!l.loosely_equals(&r)),
            BinaryOp::Lt => ordered(&[Less]),
            BinaryOp::Le => ordered(&[Less, Equal]),
            BinaryOp::Gt => ordered(&[Greater]),
            BinaryOp::Ge => ordered(&[Greater, Equal]),
            BinaryOp::Add => match (&l, &r) {
                (Value::Num(a), Value::Num(b)) => Value::Num(a + b),
                (Value::Str(_), _) | (_, Value::Str(_)) => Value::Str(l.display() + &r.display()),
                (Value::List(a), Value::List(b)) => Value::List([a.clone(), b.clone()].concat()),
                _ => {
                    return Err(format!(
                        "cannot add {} and {}",
                        l.type_name(),
                        r.type_name()
                    ))
                }
            },
            _ => {
                let (a, b) = l.as_number().zip(r.as_number()).ok_or_else(|| {
                    format!(
                        "arithmetic needs numbers, got {} and {}",
                        l.type_name(),
                        r.type_name()
                    )
                })?;
                Value::Num(match op {
                    BinaryOp::Sub => a - b,
                    BinaryOp::Mul => a * b,
                    BinaryOp::Div => a / b,
                    _ => a % b,
                })
            }
        })
    }

    fn call(&self, name: &str, args: &[Expr]) -> Outcome {
        if name == "if" {
            // Only the branch taken is evaluated, so the other may be one
            // that would fail on this note.
            return match args {
                [cond, then] => {
                    if self.eval(cond)?.truthy() {
                        self.eval(then)
                    } else {
                        Ok(Value::Null)
                    }
                }
                [cond, then, otherwise] => {
                    if self.eval(cond)?.truthy() {
                        self.eval(then)
                    } else {
                        self.eval(otherwise)
                    }
                }
                _ => Err("if() takes a condition, a value, and an optional else value".into()),
            };
        }
        let args = args
            .iter()
            .map(|a| self.eval(a))
            .collect::<Result<Vec<_>, _>>()?;
        match (name, args.as_slice()) {
            ("today", []) => {
                let midnight = Local::now().date_naive().and_hms_opt(0, 0, 0).unwrap();
                let today = Local
                    .from_local_datetime(&midnight)
                    .earliest()
                    .ok_or("local midnight does not exist today")?;
                Ok(Value::Time(today.into()))
            }
            ("now", []) => Ok(Value::Time(SystemTime::now())),
            ("number", [value]) => match value {
                Value::Bool(b) => Ok(Value::Num(if *b { 1.0 } else { 0.0 })),
                other => other
                    .as_number()
                    .map(Value::Num)
                    .ok_or_else(|| format!("number() cannot read {other:?}")),
            },
            ("min" | "max", values) if !values.is_empty() => {
                let numbers = values
                    .iter()
                    .map(|v| v.as_number().ok_or(format!("{name}() takes numbers")))
                    .collect::<Result<Vec<_>, _>>()?;
                let pick = if name == "min" { f64::min } else { f64::max };
                Ok(Value::Num(numbers.into_iter().reduce(pick).unwrap()))
            }
            _ => Err(format!("{name}() was called with {} arguments", args.len())),
        }
    }

    fn file_method(&self, name: &str, args: &[Expr]) -> Outcome {
        let args = args
            .iter()
            .map(|a| self.eval(a).map(|v| v.display()))
            .collect::<Result<Vec<_>, _>>()?;
        let note = self.note;
        Ok(Value::Bool(match name {
            "hasTag" => args.iter().any(|tag| {
                let tag = tag.trim_start_matches('#');
                note.tags.iter().any(|t| t.trim_start_matches('#') == tag)
            }),
            "inFolder" => args.iter().any(|folder| {
                let folder = folder.trim_end_matches('/');
                note.folder == folder || note.folder.starts_with(&format!("{folder}/"))
            }),
            "hasProperty" => args
                .iter()
                .any(|key| note.get_property(key).is_some() || note.metadata.contains_key(key)),
            _ => return Err(format!("file.{name}() is not a file method")),
        }))
    }
}

fn member(receiver: Value, name: &str) -> Outcome {
    match (&receiver, name) {
        (Value::Null, _) => Ok(Value::Null),
        (Value::Str(s), "length") => Ok(Value::Num(s.chars().count() as f64)),
        (Value::List(items), "length") => Ok(Value::Num(items.len() as f64)),
        (Value::Time(t), field) => {
            let local: DateTime<Local> = (*t).into();
            let n = match field {
                "year" => local.year() as f64,
                "month" => local.month() as f64,
                "day" => local.day() as f64,
                "hour" => local.hour() as f64,
                "minute" => local.minute() as f64,
                "second" => local.second() as f64,
                _ => return Err(format!("a date has no field {field}")),
            };
            Ok(Value::Num(n))
        }
        _ => Err(format!("a {} has no field {name}", receiver.type_name())),
    }
}

fn method(receiver: Value, name: &str, args: &[Value]) -> Outcome {
    // Methods every value answers, including a missing one.
    match name {
        "toString" => return Ok(Value::Str(receiver.display())),
        "isEmpty" => return Ok(Value::Bool(receiver.is_empty())),
        "isTruthy" => return Ok(Value::Bool(receiver.truthy())),
        _ => {}
    }
    let text = |i: usize| -> Result<String, String> {
        args.get(i)
            .map(Value::display)
            .ok_or_else(|| format!("{name}() needs argument {}", i + 1))
    };
    let number = |i: usize| -> Result<f64, String> {
        args.get(i)
            .and_then(Value::as_number)
            .ok_or_else(|| format!("{name}() needs a number as argument {}", i + 1))
    };
    // Number methods first: frontmatter numbers arrive as strings.
    if NUMBER_METHODS.contains(&name) {
        if let Some(n) = receiver.as_number() {
            return number_method(n, name, args);
        }
    }
    match receiver {
        // A property the note lacks stays blank through any chain of methods.
        Value::Null => Ok(Value::Null),
        Value::Str(s) => Ok(match name {
            "contains" => Value::Bool(s.contains(&text(0)?)),
            "startsWith" => Value::Bool(s.starts_with(&text(0)?)),
            "endsWith" => Value::Bool(s.ends_with(&text(0)?)),
            // Bases replaces every occurrence of a string pattern.
            "replace" => Value::Str(s.replace(&text(0)?, &text(1)?)),
            "lower" => Value::Str(s.to_lowercase()),
            "upper" => Value::Str(s.to_uppercase()),
            "title" => Value::Str(title_case(&s)),
            "trim" => Value::Str(s.trim().to_string()),
            "split" => {
                let sep = text(0)?;
                Value::List(s.split(&sep).map(|p| Value::Str(p.into())).collect())
            }
            "slice" => {
                let chars: Vec<char> = s.chars().collect();
                let (start, end) = slice_bounds(chars.len(), args)?;
                Value::Str(chars[start..end].iter().collect())
            }
            "repeat" => Value::Str(s.repeat(number(0)?.max(0.0) as usize)),
            _ => return Err(format!("a string has no method {name}()")),
        }),
        Value::List(items) => Ok(match name {
            "contains" => {
                let needle = args.first().ok_or("contains() needs a value")?;
                Value::Bool(items.iter().any(|i| i.loosely_equals(needle)))
            }
            "containsAny" => Value::Bool(
                args.iter()
                    .any(|a| items.iter().any(|i| i.loosely_equals(a))),
            ),
            "containsAll" => Value::Bool(
                args.iter()
                    .all(|a| items.iter().any(|i| i.loosely_equals(a))),
            ),
            "join" => Value::Str(
                items
                    .iter()
                    .map(Value::display)
                    .collect::<Vec<_>>()
                    .join(&args.first().map(Value::display).unwrap_or(",".into())),
            ),
            "slice" => {
                let (start, end) = slice_bounds(items.len(), args)?;
                Value::List(items[start..end].to_vec())
            }
            _ => return Err(format!("a list has no method {name}()")),
        }),
        other => Err(format!("a {} has no method {name}()", other.type_name())),
    }
}

const NUMBER_METHODS: &[&str] = &["toFixed", "round", "abs", "floor", "ceil"];

fn number_method(n: f64, name: &str, args: &[Value]) -> Outcome {
    let digits = args
        .first()
        .and_then(Value::as_number)
        .unwrap_or(0.0)
        .max(0.0);
    Ok(match name {
        "toFixed" => Value::Str(format!("{:.*}", digits as usize, n)),
        "round" => {
            let scale = 10f64.powi(digits as i32);
            Value::Num((n * scale).round() / scale)
        }
        "abs" => Value::Num(n.abs()),
        "floor" => Value::Num(n.floor()),
        _ => Value::Num(n.ceil()),
    })
}

/// JavaScript `slice` bounds: negative counts from the end, the end is optional.
fn slice_bounds(len: usize, args: &[Value]) -> Result<(usize, usize), String> {
    let resolve = |v: &Value| -> Result<usize, String> {
        let n = v.as_number().ok_or("slice() takes numbers")? as i64;
        Ok(if n < 0 {
            (len as i64 + n).max(0) as usize
        } else {
            (n as usize).min(len)
        })
    };
    let start = args.first().map(resolve).transpose()?.unwrap_or(0);
    let end = args.get(1).map(resolve).transpose()?.unwrap_or(len);
    Ok((start, end.max(start)))
}

fn title_case(s: &str) -> String {
    s.split(' ')
        .map(|word| {
            let mut chars = word.chars();
            match chars.next() {
                Some(first) => {
                    first.to_uppercase().collect::<String>() + &chars.as_str().to_lowercase()
                }
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
#[path = "formula_test.rs"]
mod formula_test;
