use anyhow::{anyhow, bail, Result};
use std::collections::BTreeMap;
use std::fmt;

mod check;
mod content;
mod funcs;
mod parse;

use check::*;
pub use content::*;
use funcs::*;
use parse::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Type {
    Bool,
    Int,
    Double,
    Str,
    List,
    Content,
    Outline,
    Embedding,
    Rank,
    Map,
    Any,
}

impl Type {
    fn is_numeric(self) -> bool {
        matches!(self, Type::Int | Type::Double)
    }
}

impl fmt::Display for Type {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Type::Bool => "bool",
            Type::Int => "int",
            Type::Double => "double",
            Type::Str => "string",
            Type::List => "list",
            Type::Content => "content",
            Type::Outline => "outline",
            Type::Embedding => "embedding",
            Type::Rank => "rank",
            Type::Map => "map",
            Type::Any => "any",
        })
    }
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(untagged)]
pub enum Value {
    Bool(bool),
    Int(i64),
    Double(f64),
    Str(String),
    List(Vec<Value>),
    Content(Content),
    Outline(Vec<OutlineNode>),
    Embedding(String),
    Rank(Vec<(u32, Value, bool)>),
    Map(Vec<(Value, Value)>),
    Null,
}

impl Value {
    pub fn str_list(items: impl IntoIterator<Item = String>) -> Self {
        Value::List(items.into_iter().map(Value::Str).collect())
    }

    pub fn as_str_list(&self) -> Vec<String> {
        match self {
            Value::List(items) => items
                .iter()
                .filter_map(|v| match v {
                    Value::Str(s) => Some(s.clone()),
                    _ => None,
                })
                .collect(),
            _ => Vec::new(),
        }
    }

    pub fn type_name(&self) -> &'static str {
        match self {
            Value::Bool(_) => "a bool",
            Value::Int(_) => "an int",
            Value::Double(_) => "a double",
            Value::Str(_) => "a string",
            Value::List(_) => "a list",
            Value::Content(_) => "content",
            Value::Outline(_) => "an outline",
            Value::Embedding(_) => "an embedding",
            Value::Rank(_) => "an ordering",
            Value::Map(_) => "a map",
            Value::Null => "null",
        }
    }

    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Value::Int(i) => Some(*i as f64),
            Value::Double(d) => Some(*d),
            _ => None,
        }
    }

    pub fn order(&self, other: &Value, desc: bool) -> std::cmp::Ordering {
        use std::cmp::Ordering::*;
        let ord = match (self, other) {
            (Value::Null, Value::Null) => return Equal,
            (Value::Null, _) => return Greater,
            (_, Value::Null) => return Less,
            (Value::Str(x), Value::Str(y)) => x.cmp(y),
            (Value::Int(x), Value::Int(y)) => x.cmp(y),
            (Value::Double(x), Value::Double(y)) => x.total_cmp(y),
            (Value::Bool(x), Value::Bool(y)) => x.cmp(y),
            (Value::List(x), Value::List(y)) => cmp_str_lists(x, y),
            _ => Equal,
        };
        if desc {
            ord.reverse()
        } else {
            ord
        }
    }

    fn truthy(&self) -> bool {
        match self {
            Value::Bool(b) => *b,
            Value::Int(i) => *i != 0,
            Value::Double(d) => *d != 0.0,
            Value::Str(s) => !s.is_empty(),
            Value::List(v) => !v.is_empty(),
            Value::Content(_)
            | Value::Outline(_)
            | Value::Embedding(_)
            | Value::Rank(_)
            | Value::Map(_) => false,
            Value::Null => false,
        }
    }
}

fn cmp_str_lists(a: &[Value], b: &[Value]) -> std::cmp::Ordering {
    use std::cmp::Ordering::*;
    let all_str = |v: &[Value]| v.iter().all(|x| matches!(x, Value::Str(_)));
    if !all_str(a) || !all_str(b) {
        return Equal;
    }
    for (x, y) in a.iter().zip(b) {
        let (Value::Str(u), Value::Str(v)) = (x, y) else {
            unreachable!();
        };
        match u.cmp(v) {
            Equal => continue,
            o => return o,
        }
    }
    a.len().cmp(&b.len())
}

pub type Schema = BTreeMap<&'static str, Type>;

pub trait Row {
    fn field(&self, name: &str) -> Value;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Op {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

impl Op {
    fn is_ordering(self) -> bool {
        !matches!(self, Op::Eq | Op::Ne)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Lit {
    Int(i64),
    Double(f64),
    Str(String),
    Bool(bool),
}

impl Lit {
    fn ty(&self) -> Type {
        match self {
            Lit::Int(_) => Type::Int,
            Lit::Double(_) => Type::Double,
            Lit::Str(_) => Type::Str,
            Lit::Bool(_) => Type::Bool,
        }
    }
    fn value(&self) -> Value {
        match self {
            Lit::Int(i) => Value::Int(*i),
            Lit::Double(d) => Value::Double(*d),
            Lit::Str(s) => Value::Str(s.clone()),
            Lit::Bool(b) => Value::Bool(*b),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ArithOp {
    Add,
    Sub,
    Mul,
    Div,
    Rem,
}

impl ArithOp {
    fn apply(self, a: f64, b: f64) -> f64 {
        match self {
            ArithOp::Add => a + b,
            ArithOp::Sub => a - b,
            ArithOp::Mul => a * b,
            ArithOp::Div => a / b,
            ArithOp::Rem => a % b,
        }
    }

    fn apply_int(self, a: i64, b: i64) -> Option<i64> {
        match self {
            ArithOp::Add => a.checked_add(b),
            ArithOp::Sub => a.checked_sub(b),
            ArithOp::Mul => a.checked_mul(b),
            ArithOp::Div => None,
            ArithOp::Rem => a.checked_rem(b),
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            ArithOp::Add => "+",
            ArithOp::Sub => "-",
            ArithOp::Mul => "*",
            ArithOp::Div => "/",
            ArithOp::Rem => "%",
        }
    }
}

#[derive(Debug, Clone)]
pub(crate) enum Operand {
    Field(String),
    Lit(Lit),
    Call(&'static Func, Vec<Operand>, Prepared),
    Neg(Box<Operand>),
    Arith(Box<Operand>, ArithOp, Box<Operand>),
    Map(Vec<(Operand, Operand)>),
    Index(Box<Operand>, Box<Operand>),
    Cond(Box<Expr>, Box<Operand>, Box<Operand>),
}

#[derive(Debug, Clone)]
pub(crate) enum Expr {
    True,
    Truthy(Operand),
    Not(Box<Expr>),
    And(Box<Expr>, Box<Expr>),
    Or(Box<Expr>, Box<Expr>),
    Cmp(Operand, Op, Operand),
    In(Operand, Operand),
}

pub(crate) struct Func {
    name: &'static str,
    params: &'static [Type],
    rest: Option<Type>,
    opt: Option<Type>,
    returns: Type,
    prepare: fn(&[Operand]) -> Result<Prepared>,
    eval: fn(&Prepared, &[Value], &dyn Ctx) -> Value,
}

pub trait Ctx {
    fn similarity(&self, _a: &str, _b: &str) -> Option<f64> {
        None
    }
    fn year_gap(&self, _a: &str, _b: &str) -> Option<f64> {
        None
    }
}

pub(crate) struct NoCtx;
impl Ctx for NoCtx {}

pub fn levenshtein(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut cur = vec![0; b.len() + 1];
    for i in 1..=a.len() {
        cur[0] = i;
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            cur[j] = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + cost);
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    prev[b.len()]
}

impl fmt::Display for Operand {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Operand::Field(name) => f.write_str(name),
            Operand::Lit(Lit::Str(s)) => write!(f, "{s:?}"),
            Operand::Lit(Lit::Int(i)) => write!(f, "{i}"),
            Operand::Lit(Lit::Double(d)) => write!(f, "{d}"),
            Operand::Lit(Lit::Bool(b)) => write!(f, "{b}"),
            Operand::Neg(o) => write!(f, "-{o}"),
            Operand::Arith(a, op, b) => write!(f, "{a} {} {b}", op.as_str()),
            Operand::Call(func, args, _) => {
                write!(f, "{}(", func.name)?;
                for (i, a) in args.iter().enumerate() {
                    if i > 0 {
                        f.write_str(", ")?;
                    }
                    write!(f, "{a}")?;
                }
                f.write_str(")")
            }
            Operand::Map(entries) => {
                f.write_str("{")?;
                for (i, (k, v)) in entries.iter().enumerate() {
                    if i > 0 {
                        f.write_str(", ")?;
                    }
                    write!(f, "{k}: {v}")?;
                }
                f.write_str("}")
            }
            Operand::Index(base, idx) => write!(f, "{base}[{idx}]"),
            Operand::Cond(_, t, e) => write!(f, "... ? {t} : {e}"),
        }
    }
}

#[derive(Debug, Clone)]
pub struct Filter {
    ast: Expr,
}

impl Filter {
    pub fn and(self, other: Filter) -> Filter {
        Filter {
            ast: Expr::And(Box::new(self.ast), Box::new(other.ast)),
        }
    }

    pub fn parse(src: &str, schema: &Schema) -> Result<Self> {
        let toks = lex(src)?;
        if toks.is_empty() {
            return Ok(Filter { ast: Expr::True });
        }
        let mut p = Parser { toks, pos: 0 };
        let ast = p.parse_or()?;
        if p.pos != p.toks.len() {
            bail!("trailing tokens after a complete expression");
        }
        check(&ast, schema)?;
        Ok(Filter { ast })
    }

    pub fn always() -> Self {
        Filter { ast: Expr::True }
    }

    pub fn referenced_fields(&self) -> Vec<String> {
        let mut out = Vec::new();
        collect_fields_expr(&self.ast, &mut out);
        out
    }

    pub fn eval(&self, row: &impl Row) -> bool {
        eval(&self.ast, row, &NoCtx)
    }

    pub fn eval_ctx(&self, row: &impl Row, ctx: &dyn Ctx) -> bool {
        eval(&self.ast, row, ctx)
    }
}

#[derive(Debug, Clone)]
pub struct Rank {
    op: Operand,
    keyed: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Score {
    Num(f64),
    Key { entries: Vec<(u32, Value, bool)> },
}

impl Score {
    pub fn best_first(&self, other: &Self) -> std::cmp::Ordering {
        match (self, other) {
            (Score::Num(a), Score::Num(b)) => b.partial_cmp(a).unwrap_or(std::cmp::Ordering::Equal),
            (Score::Key { entries: a }, Score::Key { entries: b }) => {
                let dims: std::collections::BTreeSet<u32> =
                    a.iter().chain(b).map(|(d, _, _)| *d).collect();
                for d in dims {
                    let (ka, ra) = key_at(a, d);
                    let (kb, rb) = key_at(b, d);
                    let ascending = ra.or(rb).unwrap_or(false);
                    let ord = ka.order(kb, !ascending);
                    if ord != std::cmp::Ordering::Equal {
                        return ord;
                    }
                }
                std::cmp::Ordering::Equal
            }
            _ => std::cmp::Ordering::Equal,
        }
    }

    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Score::Num(x) => Some(*x),
            Score::Key { .. } => None,
        }
    }
}

fn rank_dims(op: &Operand) -> Result<Vec<(u32, String)>> {
    Ok(match op {
        Operand::Call(f, _, prep) if f.name == "rank" && f.returns == Type::Rank => {
            let d = match prep {
                Prepared::Dim(d) => *d,
                _ => 0,
            };
            vec![(d, op.to_string())]
        }
        Operand::Neg(x) => rank_dims(x)?,
        Operand::Arith(a, ArithOp::Add, b) => {
            let mut dims = rank_dims(a)?;
            for (d, disp) in rank_dims(b)? {
                if let Some((_, prev)) = dims.iter().find(|(pd, _)| *pd == d) {
                    bail!(
                        "dimension {d} is ranked twice (`{prev}` and `{disp}`) — \
                         each tiebreak level takes one key; the next is {}",
                        d + 1
                    );
                }
                dims.push((d, disp));
            }
            dims
        }
        Operand::Cond(_, t, e) => {
            let mut dims = rank_dims(t)?;
            for x in rank_dims(e)? {
                if !dims.iter().any(|(d, _)| *d == x.0) {
                    dims.push(x);
                }
            }
            dims
        }
        _ => Vec::new(),
    })
}

fn key_at(entries: &[(u32, Value, bool)], dim: u32) -> (&Value, Option<bool>) {
    entries
        .iter()
        .find(|(d, _, _)| *d == dim)
        .map(|(_, k, rev)| (k, Some(*rev)))
        .unwrap_or((&Value::Null, None))
}

impl Rank {
    pub fn parse(src: &str, schema: &Schema) -> Result<Self> {
        let toks = lex(src)?;
        if toks.is_empty() {
            bail!("a rank expression cannot be empty");
        }
        let mut p = Parser { toks, pos: 0 };
        let op = parse_field_operand(&mut p)?;
        if p.pos != p.toks.len() {
            bail!("trailing tokens after a complete expression");
        }
        let t = operand_type(&op, schema)?;
        if !t.is_numeric() && t != Type::Rank {
            bail!(
                "a rank must be a number or an ordering, but `{op}` is {t} — \
                 wrap it in rank(...) to order by the value directly"
            );
        }
        if t == Type::Rank {
            rank_dims(&op)?;
        }
        Ok(Rank {
            op,
            keyed: t == Type::Rank,
        })
    }

    pub fn numeric(&self) -> bool {
        !self.keyed
    }

    pub fn eval(&self, row: &impl Row, ctx: &dyn Ctx) -> Option<Score> {
        match operand_value(&self.op, row, ctx) {
            Value::Rank(entries) => Some(Score::Key { entries }),
            v => v.as_f64().map(Score::Num),
        }
    }

    pub fn referenced_fields(&self) -> Vec<String> {
        let mut out = Vec::new();
        collect_fields_operand(&self.op, &mut out);
        out
    }
}

#[derive(Debug, Clone)]
pub struct Text {
    op: Operand,
}

impl Text {
    pub fn parse(src: &str, schema: &Schema) -> Result<Self> {
        let toks = lex(src)?;
        if toks.is_empty() {
            bail!("a text expression cannot be empty");
        }
        let mut p = Parser { toks, pos: 0 };
        let op = parse_field_operand(&mut p)?;
        if p.pos != p.toks.len() {
            bail!("trailing tokens after a complete expression");
        }
        let t = operand_type(&op, schema)?;
        if t != Type::Str && t != Type::Any {
            bail!("a text expression must be a string, but `{op}` is {t}");
        }
        Ok(Text { op })
    }

    pub fn eval(&self, row: &impl Row) -> String {
        match operand_value(&self.op, row, &NoCtx) {
            Value::Str(s) => s,
            Value::Int(i) => i.to_string(),
            Value::Double(d) => d.to_string(),
            Value::Bool(b) => b.to_string(),
            _ => String::new(),
        }
    }

    pub fn referenced_fields(&self) -> Vec<String> {
        let mut out = Vec::new();
        collect_fields_operand(&self.op, &mut out);
        out
    }
}

#[derive(Debug, Clone)]
pub struct FieldExpr {
    op: Operand,
    returns: Type,
}

impl FieldExpr {
    pub fn infer(src: &str, schema: &Schema) -> Result<Self> {
        let toks = lex(src)?;
        if toks.is_empty() {
            bail!("a field expression cannot be empty");
        }
        let mut p = Parser { toks, pos: 0 };
        let op = parse_field_operand(&mut p)?;
        if p.pos != p.toks.len() {
            bail!("trailing tokens after a complete expression");
        }
        let returns = operand_type(&op, schema)?;
        Ok(FieldExpr { op, returns })
    }

    pub fn parse(src: &str, schema: &Schema, want: Type) -> Result<Self> {
        let e = Self::infer(src, schema)?;
        if e.returns != Type::Any && e.returns != want {
            bail!(
                "a field expression must be {want}, but `{}` is {}",
                e.op,
                e.returns
            );
        }
        Ok(FieldExpr {
            op: e.op,
            returns: want,
        })
    }

    pub fn returns(&self) -> Type {
        self.returns
    }

    pub fn eval(&self, row: &impl Row) -> Value {
        operand_value(&self.op, row, &NoCtx)
    }

    pub fn referenced_fields(&self) -> Vec<String> {
        let mut out = Vec::new();
        collect_fields_operand(&self.op, &mut out);
        out
    }
}

fn parse_field_operand(p: &mut Parser) -> Result<Operand> {
    let start = p.pos;
    if let Ok(cond) = p.parse_or() {
        if p.eat(&Tok::Question) {
            let then = p.parse_arith()?;
            if !p.eat(&Tok::Colon) {
                bail!("a conditional needs `:` — `cond ? a : b`");
            }
            let otherwise = parse_field_operand(p)?;
            return Ok(Operand::Cond(
                Box::new(cond),
                Box::new(then),
                Box::new(otherwise),
            ));
        }
    }
    p.pos = start;
    p.parse_arith()
}

pub fn field_schema() -> Schema {
    let mut s = Schema::new();
    s.insert("content", Type::Content);
    s
}

fn collect_fields_expr(e: &Expr, out: &mut Vec<String>) {
    match e {
        Expr::True => {}
        Expr::Truthy(o) => collect_fields_operand(o, out),
        Expr::Not(x) => collect_fields_expr(x, out),
        Expr::And(a, b) | Expr::Or(a, b) => {
            collect_fields_expr(a, out);
            collect_fields_expr(b, out);
        }
        Expr::Cmp(a, _, b) | Expr::In(a, b) => {
            collect_fields_operand(a, out);
            collect_fields_operand(b, out);
        }
    }
}

fn collect_fields_operand(o: &Operand, out: &mut Vec<String>) {
    match o {
        Operand::Field(name) => out.push(name.clone()),
        Operand::Lit(_) => {}
        Operand::Neg(x) => collect_fields_operand(x, out),
        Operand::Arith(a, _, b) => {
            collect_fields_operand(a, out);
            collect_fields_operand(b, out);
        }
        Operand::Call(_, args, _) => {
            for a in args {
                collect_fields_operand(a, out);
            }
        }
        Operand::Map(entries) => {
            for (k, v) in entries {
                collect_fields_operand(k, out);
                collect_fields_operand(v, out);
            }
        }
        Operand::Index(base, idx) => {
            collect_fields_operand(base, out);
            collect_fields_operand(idx, out);
        }
        Operand::Cond(cond, then, otherwise) => {
            collect_fields_expr(cond, out);
            collect_fields_operand(then, out);
            collect_fields_operand(otherwise, out);
        }
    }
}

fn cmp_values(a: &Value, op: Op, b: &Value) -> bool {
    use std::cmp::Ordering;
    let ord = match (a, b) {
        (Value::Null, _) | (_, Value::Null) => {
            return matches!(op, Op::Ne);
        }
        (Value::Str(x), Value::Str(y)) => x.partial_cmp(y),
        (Value::Bool(x), Value::Bool(y)) => x.partial_cmp(y),
        (Value::List(x), Value::List(y)) => Some(cmp_str_lists(x, y)),
        _ => match (a.as_f64(), b.as_f64()) {
            (Some(x), Some(y)) => x.partial_cmp(&y),
            _ => None,
        },
    };
    match ord {
        Some(o) => match op {
            Op::Eq => o == Ordering::Equal,
            Op::Ne => o != Ordering::Equal,
            Op::Lt => o == Ordering::Less,
            Op::Le => o != Ordering::Greater,
            Op::Gt => o == Ordering::Greater,
            Op::Ge => o != Ordering::Less,
        },
        None => false,
    }
}

pub(crate) fn operand_value(o: &Operand, row: &impl Row, ctx: &dyn Ctx) -> Value {
    match o {
        Operand::Field(name) => row.field(name),
        Operand::Lit(lit) => lit.value(),
        Operand::Call(func, args, prep) => {
            let vals: Vec<Value> = args.iter().map(|a| operand_value(a, row, ctx)).collect();
            (func.eval)(prep, &vals, ctx)
        }
        Operand::Neg(o) => match operand_value(o, row, ctx) {
            Value::Rank(entries) => Value::Rank(
                entries
                    .into_iter()
                    .map(|(d, k, rev)| (d, k, !rev))
                    .collect(),
            ),
            v => match v.as_f64() {
                Some(x) => Value::Double(-x),
                None => Value::Null,
            },
        },
        Operand::Arith(a, op, b) => {
            let (l, r) = (operand_value(a, row, ctx), operand_value(b, row, ctx));
            if matches!(op, ArithOp::Add) {
                match (&l, &r) {
                    (Value::Str(x), Value::Str(y)) => return Value::Str(format!("{x}{y}")),
                    (Value::Str(x), Value::Null) => return Value::Str(x.clone()),
                    (Value::Null, Value::Str(y)) => return Value::Str(y.clone()),
                    (Value::Rank(_), _) | (_, Value::Rank(_)) => return merge_ranks(l, r),
                    _ => {}
                }
            }
            if let (Value::Int(x), Value::Int(y)) = (&l, &r) {
                if !matches!(op, ArithOp::Div) {
                    return op.apply_int(*x, *y).map_or(Value::Null, Value::Int);
                }
            }
            match (l.as_f64(), r.as_f64()) {
                (Some(x), Some(y)) => {
                    let v = op.apply(x, y);
                    if v.is_finite() {
                        Value::Double(v)
                    } else {
                        Value::Null
                    }
                }
                _ => Value::Null,
            }
        }
        Operand::Map(entries) => {
            let mut out = Vec::with_capacity(entries.len());
            for (k, v) in entries {
                let key = operand_value(k, row, ctx);
                if !matches!(key, Value::Str(_) | Value::Int(_) | Value::Bool(_)) {
                    return Value::Null;
                }
                if out.iter().any(|(s, _)| *s == key) {
                    return Value::Null;
                }
                out.push((key, operand_value(v, row, ctx)));
            }
            Value::Map(out)
        }
        Operand::Index(base, idx) => {
            let list = operand_value(base, row, ctx);
            let i = match operand_value(idx, row, ctx) {
                Value::Int(n) if n >= 0 => n as usize,
                _ => return Value::Null,
            };
            match list {
                Value::List(items) => items.get(i).cloned().unwrap_or(Value::Null),
                _ => Value::Null,
            }
        }
        Operand::Cond(cond, then, otherwise) => {
            let branch = if eval(cond, row, ctx) {
                then
            } else {
                otherwise
            };
            operand_value(branch, row, ctx)
        }
    }
}

fn merge_ranks(l: Value, r: Value) -> Value {
    let (Value::Rank(a), Value::Rank(b)) = (l, r) else {
        return Value::Null;
    };
    let mut merged = a;
    for e in b {
        if merged.iter().any(|(d, _, _)| *d == e.0) {
            return Value::Null;
        }
        merged.push(e);
    }
    merged.sort_by_key(|(d, _, _)| *d);
    Value::Rank(merged)
}

fn eval(e: &Expr, row: &impl Row, ctx: &dyn Ctx) -> bool {
    match e {
        Expr::True => true,
        Expr::Truthy(o) => operand_value(o, row, ctx).truthy(),
        Expr::Not(x) => !eval(x, row, ctx),
        Expr::And(a, b) => eval(a, row, ctx) && eval(b, row, ctx),
        Expr::Or(a, b) => eval(a, row, ctx) || eval(b, row, ctx),
        Expr::Cmp(l, op, r) => cmp_values(
            &operand_value(l, row, ctx),
            *op,
            &operand_value(r, row, ctx),
        ),
        Expr::In(l, r) => match (operand_value(l, row, ctx), operand_value(r, row, ctx)) {
            (Value::Str(s), Value::List(items)) => {
                items.iter().any(|v| matches!(v, Value::Str(t) if t == &s))
            }
            _ => false,
        },
    }
}

#[cfg(test)]
mod content_test;
#[cfg(test)]
mod filter_test;
