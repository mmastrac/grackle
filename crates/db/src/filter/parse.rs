use super::*;

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Tok {
    Ident(String),
    Int(i64),
    Float(f64),
    Str(String),
    Star,
    Plus,
    Minus,
    Slash,
    Percent,
    Bang,
    And,
    Or,
    Cmp(Op),
    In,
    LParen,
    RParen,
    Comma,
    Question,
    Colon,
    LBrace,
    RBrace,
    LBracket,
    RBracket,
}

pub(crate) fn lex(src: &str) -> Result<Vec<Tok>> {
    let b: Vec<char> = src.chars().collect();
    let mut i = 0;
    let mut out = Vec::new();
    while i < b.len() {
        let c = b[i];
        match c {
            c if c.is_whitespace() => i += 1,
            '(' | ')' | '{' | '}' | '[' | ']' | ',' | '?' | ':' | '*' | '+' | '/' | '%' => {
                out.push(match c {
                    '(' => Tok::LParen,
                    ')' => Tok::RParen,
                    '{' => Tok::LBrace,
                    '}' => Tok::RBrace,
                    '[' => Tok::LBracket,
                    ']' => Tok::RBracket,
                    ',' => Tok::Comma,
                    '?' => Tok::Question,
                    ':' => Tok::Colon,
                    '*' => Tok::Star,
                    '/' => Tok::Slash,
                    '%' => Tok::Percent,
                    _ => Tok::Plus,
                });
                i += 1;
            }
            '-' => {
                out.push(Tok::Minus);
                i += 1;
            }
            '!' => {
                if b.get(i + 1) == Some(&'=') {
                    out.push(Tok::Cmp(Op::Ne));
                    i += 2;
                } else {
                    out.push(Tok::Bang);
                    i += 1;
                }
            }
            '=' => {
                if b.get(i + 1) == Some(&'=') {
                    out.push(Tok::Cmp(Op::Eq));
                    i += 2;
                } else {
                    bail!("expected `==` at offset {i}, found a single `=`");
                }
            }
            '<' | '>' => {
                let eq = b.get(i + 1) == Some(&'=');
                let op = match (c, eq) {
                    ('<', false) => Op::Lt,
                    ('<', true) => Op::Le,
                    ('>', false) => Op::Gt,
                    _ => Op::Ge,
                };
                out.push(Tok::Cmp(op));
                i += if eq { 2 } else { 1 };
            }
            '&' => {
                if b.get(i + 1) == Some(&'&') {
                    out.push(Tok::And);
                    i += 2;
                } else {
                    bail!("expected `&&` at offset {i}");
                }
            }
            '|' => {
                if b.get(i + 1) == Some(&'|') {
                    out.push(Tok::Or);
                    i += 2;
                } else {
                    bail!("expected `||` at offset {i}");
                }
            }
            '"' | '\'' => {
                let quote = c;
                i += 1;
                let start = i;
                while i < b.len() && b[i] != quote {
                    i += 1;
                }
                if i >= b.len() {
                    bail!("unterminated string starting at offset {}", start - 1);
                }
                out.push(Tok::Str(b[start..i].iter().collect()));
                i += 1;
            }
            c if c.is_ascii_digit() => {
                let start = i;
                while i < b.len() && b[i].is_ascii_digit() {
                    i += 1;
                }
                let is_float =
                    b.get(i) == Some(&'.') && b.get(i + 1).is_some_and(|d| d.is_ascii_digit());
                if is_float {
                    i += 1;
                    while i < b.len() && b[i].is_ascii_digit() {
                        i += 1;
                    }
                    let s: String = b[start..i].iter().collect();
                    out.push(Tok::Float(s.parse()?));
                } else {
                    let s: String = b[start..i].iter().collect();
                    out.push(Tok::Int(s.parse()?));
                }
            }
            c if c.is_alphabetic() || c == '_' => {
                let start = i;
                while i < b.len() && (b[i].is_alphanumeric() || b[i] == '_' || b[i] == '.') {
                    i += 1;
                }
                let s: String = b[start..i].iter().collect();
                out.push(match s.as_str() {
                    "in" => Tok::In,
                    "true" => Tok::Ident("true".into()),
                    "false" => Tok::Ident("false".into()),
                    _ => Tok::Ident(s),
                });
            }
            _ => bail!("unexpected character {c:?} at offset {i}"),
        }
    }
    Ok(out)
}

pub(crate) struct Parser {
    pub(crate) toks: Vec<Tok>,
    pub(crate) pos: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.pos)
    }
    fn next(&mut self) -> Option<Tok> {
        let t = self.toks.get(self.pos).cloned();
        self.pos += 1;
        t
    }
    pub(crate) fn eat(&mut self, t: &Tok) -> bool {
        if self.peek() == Some(t) {
            self.pos += 1;
            true
        } else {
            false
        }
    }

    pub(crate) fn parse_or(&mut self) -> Result<Expr> {
        let mut lhs = self.parse_and()?;
        while self.eat(&Tok::Or) {
            let rhs = self.parse_and()?;
            lhs = Expr::Or(Box::new(lhs), Box::new(rhs));
        }
        Ok(lhs)
    }

    fn parse_and(&mut self) -> Result<Expr> {
        let mut lhs = self.parse_unary()?;
        while self.eat(&Tok::And) {
            let rhs = self.parse_unary()?;
            lhs = Expr::And(Box::new(lhs), Box::new(rhs));
        }
        Ok(lhs)
    }

    fn parse_unary(&mut self) -> Result<Expr> {
        if self.eat(&Tok::Bang) {
            return Ok(Expr::Not(Box::new(self.parse_unary()?)));
        }
        self.parse_primary()
    }

    fn parse_primary(&mut self) -> Result<Expr> {
        if matches!(self.peek(), Some(Tok::LParen)) {
            let start = self.pos;
            if let Ok(left) = self.parse_arith() {
                match self.peek().cloned() {
                    Some(Tok::Cmp(op)) => {
                        self.pos += 1;
                        let right = self.parse_arith()?;
                        return Ok(Expr::Cmp(left, op, right));
                    }
                    Some(Tok::In) => {
                        self.pos += 1;
                        let right = self.parse_atom()?;
                        return Ok(Expr::In(left, right));
                    }
                    _ => {}
                }
            }
            self.pos = start;
        }
        if self.eat(&Tok::LParen) {
            let e = self.parse_or()?;
            if !self.eat(&Tok::RParen) {
                bail!("expected `)`");
            }
            return Ok(e);
        }
        match self.peek() {
            Some(Tok::Star) => {
                self.pos += 1;
                return Ok(Expr::True);
            }
            Some(Tok::Ident(n)) if n == "true" => {
                self.pos += 1;
                return Ok(Expr::True);
            }
            Some(Tok::Ident(n)) if n == "false" => {
                self.pos += 1;
                return Ok(Expr::Not(Box::new(Expr::True)));
            }
            None => bail!("unexpected end of expression"),
            _ => {}
        }
        let left = self.parse_arith()?;
        match self.peek().cloned() {
            Some(Tok::Cmp(op)) => {
                self.pos += 1;
                let right = self.parse_arith()?;
                Ok(Expr::Cmp(left, op, right))
            }
            Some(Tok::In) => {
                self.pos += 1;
                let right = self.parse_atom()?;
                Ok(Expr::In(left, right))
            }
            _ => match left {
                Operand::Field(_) | Operand::Call(..) | Operand::Index(..) => {
                    Ok(Expr::Truthy(left))
                }
                Operand::Lit(_) => {
                    bail!("a literal is only valid on the left of `in` (as in `\"rust\" in tags`)")
                }
                _ => bail!("an arithmetic expression is not a condition on its own"),
            },
        }
    }

    pub(crate) fn parse_arith(&mut self) -> Result<Operand> {
        let mut lhs = self.parse_mul()?;
        loop {
            let op = match self.peek() {
                Some(Tok::Plus) => ArithOp::Add,
                Some(Tok::Minus) => ArithOp::Sub,
                _ => break,
            };
            self.pos += 1;
            let rhs = self.parse_mul()?;
            lhs = Operand::Arith(Box::new(lhs), op, Box::new(rhs));
        }
        Ok(lhs)
    }

    fn parse_mul(&mut self) -> Result<Operand> {
        let mut lhs = self.parse_neg()?;
        loop {
            let op = match self.peek() {
                Some(Tok::Star) => ArithOp::Mul,
                Some(Tok::Slash) => ArithOp::Div,
                Some(Tok::Percent) => ArithOp::Rem,
                _ => break,
            };
            self.pos += 1;
            let rhs = self.parse_neg()?;
            lhs = Operand::Arith(Box::new(lhs), op, Box::new(rhs));
        }
        Ok(lhs)
    }

    fn parse_neg(&mut self) -> Result<Operand> {
        if self.eat(&Tok::Minus) {
            return Ok(Operand::Neg(Box::new(self.parse_neg()?)));
        }
        self.parse_atom()
    }

    fn parse_atom(&mut self) -> Result<Operand> {
        let mut base = match self.next() {
            Some(Tok::LParen) => {
                let e = parse_field_operand(self)?;
                if !self.eat(&Tok::RParen) {
                    bail!("expected `)`");
                }
                e
            }
            Some(Tok::Ident(name)) if name == "true" || name == "false" => {
                Operand::Lit(Lit::Bool(name == "true"))
            }
            Some(Tok::Ident(name)) => self.parse_call_or_field(name)?,
            Some(Tok::Str(s)) => Operand::Lit(Lit::Str(s)),
            Some(Tok::Int(i)) => Operand::Lit(Lit::Int(i)),
            Some(Tok::Float(f)) => Operand::Lit(Lit::Double(f)),
            Some(Tok::LBrace) => self.parse_map()?,
            Some(t) => bail!("expected a field, literal or call, found {t:?}"),
            None => bail!("expected an operand"),
        };
        while self.eat(&Tok::LBracket) {
            let idx = self.parse_arith()?;
            if !self.eat(&Tok::RBracket) {
                bail!("expected `]` after an index");
            }
            base = Operand::Index(Box::new(base), Box::new(idx));
        }
        Ok(base)
    }

    fn parse_map(&mut self) -> Result<Operand> {
        let mut entries = Vec::new();
        if self.eat(&Tok::RBrace) {
            return Ok(Operand::Map(entries));
        }
        loop {
            let key = self.parse_arith()?;
            if !self.eat(&Tok::Colon) {
                bail!("expected `:` between a map key and its value");
            }
            let val = self.parse_arith()?;
            entries.push((key, val));
            if self.eat(&Tok::RBrace) {
                break;
            }
            if !self.eat(&Tok::Comma) {
                bail!("expected `,` or `}}` in a map literal");
            }
            if self.eat(&Tok::RBrace) {
                break;
            }
        }
        Ok(Operand::Map(entries))
    }

    fn parse_call_or_field(&mut self, name: String) -> Result<Operand> {
        if !self.eat(&Tok::LParen) {
            return Ok(Operand::Field(name));
        }
        let func = lookup_func(&name)?;
        let mut args = Vec::new();
        if !self.eat(&Tok::RParen) {
            loop {
                args.push(self.parse_arith()?);
                if self.eat(&Tok::RParen) {
                    break;
                }
                if !self.eat(&Tok::Comma) {
                    bail!("expected `,` or `)` in the arguments to `{name}`");
                }
            }
        }
        let min = func.params.len() + usize::from(func.rest.is_some());
        let ok = if func.rest.is_some() {
            args.len() >= min
        } else if func.opt.is_some() {
            args.len() == func.params.len() || args.len() == func.params.len() + 1
        } else {
            args.len() == func.params.len()
        };
        if !ok {
            let want = match (func.rest, func.opt) {
                (Some(_), _) => format!("at least {min}"),
                (None, Some(_)) => {
                    format!("{} or {}", func.params.len(), func.params.len() + 1)
                }
                (None, None) => format!("{}", func.params.len()),
            };
            bail!(
                "`{name}` takes {want} argument{}, but {} were given",
                if min == 1 && func.rest.is_none() {
                    ""
                } else {
                    "s"
                },
                args.len()
            );
        }
        let prep = (func.prepare)(&args)?;
        Ok(Operand::Call(func, args, prep))
    }
}
