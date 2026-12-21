use super::*;

fn resolve(schema: &Schema, name: &str) -> Result<Type> {
    if let Some(t) = schema.get(name) {
        return Ok(*t);
    }
    let mut known: Vec<&str> = schema.keys().copied().collect();
    known.sort_unstable();
    Err(anyhow!(
        "unknown field `{name}`{}\n  known fields: {}",
        suggest(name, &known),
        known.join(", ")
    ))
}

pub(crate) fn operand_type(o: &Operand, schema: &Schema) -> Result<Type> {
    match o {
        Operand::Field(name) => resolve(schema, name),
        Operand::Lit(lit) => Ok(lit.ty()),
        Operand::Call(func, args, _) => {
            for (i, (arg, want)) in args.iter().zip(func.params).enumerate() {
                check_arg(func, i, arg, *want, schema)?;
            }
            if let Some(want) = func.rest {
                for (i, arg) in args.iter().enumerate().skip(func.params.len()) {
                    check_arg(func, i, arg, want, schema)?;
                }
            }
            if let (None, Some(want), Some(arg)) =
                (func.rest, func.opt, args.get(func.params.len()))
            {
                check_arg(func, func.params.len(), arg, want, schema)?;
            }
            Ok(func.returns)
        }
        Operand::Neg(o) => {
            let t = operand_type(o, schema)?;
            if t == Type::Rank {
                return Ok(Type::Rank);
            }
            if !t.is_numeric() {
                bail!("`-{o}` negates {t}, but only a number can be negated");
            }
            Ok(t)
        }
        Operand::Arith(a, op, b) => {
            let (at, bt) = (operand_type(a, schema)?, operand_type(b, schema)?);
            if at == Type::Str && bt == Type::Str && *op == ArithOp::Add {
                return Ok(Type::Str);
            }
            if at == Type::Rank && bt == Type::Rank && *op == ArithOp::Add {
                return Ok(Type::Rank);
            }
            for (side, t) in [(a, at), (b, bt)] {
                if !t.is_numeric() {
                    bail!("`{side}` is {t}, but `{}` needs numbers", op.as_str());
                }
            }
            Ok(
                if *op == ArithOp::Div || at == Type::Double || bt == Type::Double {
                    Type::Double
                } else {
                    Type::Int
                },
            )
        }
        Operand::Map(entries) => {
            let mut seen_keys = Vec::new();
            for (k, v) in entries {
                let kt = operand_type(k, schema)?;
                match kt {
                    Type::Int | Type::Bool | Type::Str => {}
                    _ => bail!("map keys must be int, bool, or string, but `{k}` is {kt}"),
                }
                if let Operand::Lit(lit) = k {
                    let key = lit.value();
                    if seen_keys.iter().any(|s| s == &key) {
                        bail!("duplicate map key `{k}`");
                    }
                    seen_keys.push(key);
                }
                let _ = operand_type(v, schema)?;
            }
            Ok(Type::Map)
        }
        Operand::Index(base, idx) => {
            let bt = operand_type(base, schema)?;
            if bt != Type::List {
                bail!("`{base}` is {bt}, but only a list can be indexed");
            }
            let it = operand_type(idx, schema)?;
            if it != Type::Int {
                bail!("list index `{idx}` is {it}, but must be int");
            }
            Ok(Type::Any)
        }
        Operand::Cond(cond, then, otherwise) => {
            check(cond, schema)?;
            let tt = operand_type(then, schema)?;
            let et = operand_type(otherwise, schema)?;
            match (tt, et) {
                (Type::Any, t) | (t, Type::Any) => Ok(t),
                (a, b) if a == b => Ok(tt),
                (a, b) if a.is_numeric() && b.is_numeric() => Ok(Type::Double),
                _ => bail!(
                    "conditional branches must match, but `{then}` is {tt} and `{otherwise}` is {et}"
                ),
            }
        }
    }
}

fn check_arg(func: &Func, i: usize, arg: &Operand, want: Type, schema: &Schema) -> Result<()> {
    let got = operand_type(arg, schema)?;
    if want != Type::Any && got != want {
        bail!(
            "`{}` argument {} is {want}, but `{arg}` is {got}",
            func.name,
            i + 1
        );
    }
    Ok(())
}

fn check_cmp(l: &Operand, op: Op, r: &Operand, schema: &Schema) -> Result<()> {
    let (lt, rt) = (operand_type(l, schema)?, operand_type(r, schema)?);
    if lt == Type::List || rt == Type::List {
        let (list, other) = if lt == Type::List { (l, r) } else { (r, l) };
        bail!("`{list}` is a list; use `{other} in {list}` instead of a comparison");
    }
    if lt == Type::Rank || rt == Type::Rank {
        bail!(
            "an ordering key is not comparable — `rank(...)` exists to BE a \
             rank; compare the values themselves instead"
        );
    }
    let ok = lt == rt || (lt.is_numeric() && rt.is_numeric());
    if !ok {
        if let Operand::Lit(_) = r {
            bail!("`{l}` is {lt}, but it is compared to a {rt} literal");
        }
        bail!("`{l}` is {lt}, but `{r}` is {rt} — a comparison needs matching types");
    }
    if op.is_ordering() && lt == Type::Bool {
        bail!("`{l}` is bool; ordering comparisons are not meaningful");
    }
    Ok(())
}

pub(crate) fn check(e: &Expr, schema: &Schema) -> Result<()> {
    match e {
        Expr::True => Ok(()),
        Expr::Truthy(o) => operand_type(o, schema).map(|_| ()),
        Expr::Not(x) => check(x, schema),
        Expr::And(a, b) | Expr::Or(a, b) => {
            check(a, schema)?;
            check(b, schema)
        }
        Expr::Cmp(l, op, r) => check_cmp(l, *op, r, schema),
        Expr::In(l, r) => {
            let rt = operand_type(r, schema)?;
            if rt != Type::List {
                bail!("`in` needs a list on the right, but `{r}` is {rt}");
            }
            let lt = operand_type(l, schema)?;
            if lt != Type::Str {
                bail!("`in` needs a string on the left, but `{l}` is {lt}");
            }
            Ok(())
        }
    }
}
