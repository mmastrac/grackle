use super::*;

fn url_pair(args: &[Value]) -> Option<(&str, &str)> {
    match (args.first(), args.get(1)) {
        (Some(Value::Str(a)), Some(Value::Str(b))) => Some((a, b)),
        _ => None,
    }
}

fn str_arg(args: &[Value]) -> Option<&str> {
    match args.first() {
        Some(Value::Str(s)) => Some(s),
        _ => None,
    }
}

fn content_arg(args: &[Value]) -> Option<&Content> {
    match args.first() {
        Some(Value::Content(c)) => Some(c),
        _ => None,
    }
}

fn content_int_arg(args: &[Value]) -> Option<(&Content, i64)> {
    match (args.first(), args.get(1)) {
        (Some(Value::Content(c)), Some(Value::Int(n))) => Some((c, *n)),
        _ => None,
    }
}

fn eval_embedding_similarity(_: &Prepared, args: &[Value], ctx: &dyn Ctx) -> Value {
    url_pair(args)
        .and_then(|(a, b)| ctx.similarity(a, b))
        .map_or(Value::Null, Value::Double)
}

fn eval_year_gap(_: &Prepared, args: &[Value], ctx: &dyn Ctx) -> Value {
    url_pair(args)
        .and_then(|(a, b)| ctx.year_gap(a, b))
        .map_or(Value::Null, Value::Double)
}

fn eval_levenshtein(_: &Prepared, args: &[Value], _: &dyn Ctx) -> Value {
    url_pair(args).map_or(Value::Null, |(a, b)| Value::Int(levenshtein(a, b) as i64))
}

fn eval_relative(_: &Prepared, args: &[Value], _: &dyn Ctx) -> Value {
    let Some(s) = str_arg(args) else {
        return Value::Null;
    };
    let Some(i) = s.find("://") else {
        return Value::Str(s.to_string());
    };
    let rest = &s[i + 3..];
    Value::Str(match rest.find('/') {
        Some(j) => rest[j..].to_string(),
        None => "/".to_string(),
    })
}

fn eval_rank(prep: &Prepared, args: &[Value], _: &dyn Ctx) -> Value {
    let dim = match prep {
        Prepared::Dim(d) => *d,
        _ => 0,
    };
    match args.first() {
        Some(v @ (Value::Str(_) | Value::Int(_) | Value::Double(_) | Value::Bool(_))) => {
            Value::Rank(vec![(dim, v.clone(), false)])
        }
        Some(v @ Value::Rank(_)) => v.clone(),
        _ => Value::Null,
    }
}

fn prepare_rank(args: &[Operand]) -> Result<Prepared> {
    match args.get(1) {
        None => Ok(Prepared::Dim(0)),
        Some(Operand::Lit(Lit::Int(n))) if *n >= 0 => Ok(Prepared::Dim(*n as u32)),
        Some(other) => bail!(
            "`rank` takes a literal dimension (0 is primary, 1 the first \
             tiebreak), but `{other}` is not one"
        ),
    }
}

fn eval_embed(_: &Prepared, args: &[Value], _: &dyn Ctx) -> Value {
    str_arg(args).map_or(Value::Null, |s| Value::Embedding(s.to_string()))
}

fn eval_join(_: &Prepared, args: &[Value], _: &dyn Ctx) -> Value {
    match args.first() {
        Some(v @ Value::List(_)) => Value::Str(v.as_str_list().join(", ")),
        _ => Value::Null,
    }
}

fn eval_plain(_: &Prepared, args: &[Value], _: &dyn Ctx) -> Value {
    content_arg(args)
        .and_then(|c| c.as_text())
        .and_then(|c| match c.body {
            ContentBody::Text(s) => Some(Value::Str(s)),
            _ => None,
        })
        .unwrap_or(Value::Null)
}

fn eval_truncate_blocks(_: &Prepared, args: &[Value], _: &dyn Ctx) -> Value {
    content_int_arg(args)
        .and_then(|(c, n)| c.truncate_blocks(n.max(0) as usize))
        .map_or(Value::Null, Value::Content)
}

fn eval_truncate_chars(_: &Prepared, args: &[Value], _: &dyn Ctx) -> Value {
    content_int_arg(args)
        .and_then(|(c, n)| c.truncate_chars(n.max(0) as usize))
        .map_or(Value::Null, Value::Content)
}

fn eval_outline(_: &Prepared, args: &[Value], _: &dyn Ctx) -> Value {
    content_int_arg(args)
        .filter(|(c, _)| c.blocks().is_some())
        .map_or(Value::Null, |(c, n)| {
            Value::Outline(c.outline(n.clamp(1, 6) as u8))
        })
}

fn eval_html(_: &Prepared, args: &[Value], _: &dyn Ctx) -> Value {
    str_arg(args).map_or(Value::Null, |s| {
        Value::Content(Content::from_html_document(s))
    })
}

fn eval_markdown(_: &Prepared, args: &[Value], _: &dyn Ctx) -> Value {
    str_arg(args).map_or(Value::Null, |s| {
        Value::Content(Content::markdown(s.to_string()))
    })
}

fn eval_text_ctor(_: &Prepared, args: &[Value], _: &dyn Ctx) -> Value {
    str_arg(args).map_or(Value::Null, |s| {
        Value::Content(Content::text(s.to_string()))
    })
}

fn eval_kind(_: &Prepared, args: &[Value], _: &dyn Ctx) -> Value {
    content_arg(args).map_or(Value::Null, |c| Value::Str(c.kind_name().into()))
}

fn eval_as_html(_: &Prepared, args: &[Value], _: &dyn Ctx) -> Value {
    content_arg(args)
        .and_then(Content::as_html)
        .map_or(Value::Null, Value::Content)
}

fn eval_as_markdown(_: &Prepared, args: &[Value], _: &dyn Ctx) -> Value {
    content_arg(args)
        .and_then(Content::as_markdown)
        .map_or(Value::Null, Value::Content)
}

fn eval_as_text(_: &Prepared, args: &[Value], _: &dyn Ctx) -> Value {
    content_arg(args)
        .and_then(Content::as_text)
        .map_or(Value::Null, Value::Content)
}

fn eval_word_count(_: &Prepared, args: &[Value], _: &dyn Ctx) -> Value {
    content_arg(args)
        .and_then(Content::word_count)
        .map_or(Value::Null, Value::Int)
}

fn eval_links(_: &Prepared, args: &[Value], _: &dyn Ctx) -> Value {
    content_arg(args).map_or(Value::Null, |c| Value::str_list(c.links()))
}

fn eval_images(_: &Prepared, args: &[Value], _: &dyn Ctx) -> Value {
    content_arg(args).map_or(Value::Null, |c| Value::str_list(c.images()))
}

fn eval_filter_blocks(_: &Prepared, args: &[Value], _: &dyn Ctx) -> Value {
    let Some(c) = content_arg(args) else {
        return Value::Null;
    };
    let tags = str_args_from(1, args);
    if tags.is_empty() {
        return Value::Null;
    }
    let tag_refs: Vec<&str> = tags.iter().map(|s| s.as_str()).collect();
    Value::List(
        c.filter_blocks(&tag_refs)
            .into_iter()
            .map(Value::Content)
            .collect(),
    )
}

fn eval_keep_blocks(_: &Prepared, args: &[Value], _: &dyn Ctx) -> Value {
    let Some(c) = content_arg(args) else {
        return Value::Null;
    };
    let tags = str_args_from(1, args);
    if tags.is_empty() {
        return Value::Null;
    }
    let tag_refs: Vec<&str> = tags.iter().map(|s| s.as_str()).collect();
    Value::Content(c.keep_blocks(&tag_refs))
}

fn str_args_from(start: usize, args: &[Value]) -> Vec<String> {
    args[start..]
        .iter()
        .filter_map(|v| match v {
            Value::Str(s) => Some(s.clone()),
            _ => None,
        })
        .collect()
}

fn eval_to_json(_: &Prepared, args: &[Value], _: &dyn Ctx) -> Value {
    match args.first() {
        Some(v) => Value::Str(value_to_json(v)),
        None => Value::Null,
    }
}

fn value_to_json(v: &Value) -> String {
    serde_json::to_string(&value_to_json_value(v)).unwrap_or_else(|_| "null".into())
}

fn value_to_json_value(v: &Value) -> serde_json::Value {
    use serde_json::{json, Map as JsonMap, Value as J};
    match v {
        Value::Bool(b) => J::Bool(*b),
        Value::Int(i) => json!(i),
        Value::Double(d) => json!(d),
        Value::Str(s) => J::String(s.clone()),
        Value::List(items) => J::Array(items.iter().map(value_to_json_value).collect()),
        Value::Map(entries) => {
            let mut m = JsonMap::new();
            for (k, val) in entries {
                m.insert(map_key_json(k), value_to_json_value(val));
            }
            J::Object(m)
        }
        Value::Content(c) => json!({
            "kind": c.kind_name(),
            "truncated": c.truncated,
        }),
        Value::Outline(_) => J::String("<outline>".into()),
        Value::Embedding(_) => J::String("<embedding>".into()),
        Value::Rank(_) => J::String("<rank>".into()),
        Value::Null => J::Null,
    }
}

fn map_key_json(k: &Value) -> String {
    match k {
        Value::Str(s) => s.clone(),
        Value::Int(i) => i.to_string(),
        Value::Bool(b) => b.to_string(),
        other => other.type_name().to_string(),
    }
}

#[derive(Debug, Clone)]
pub(crate) enum Prepared {
    None,
    Glob(globset::GlobMatcher),
    Dim(u32),
}

fn no_prep(_: &[Operand]) -> Result<Prepared> {
    Ok(Prepared::None)
}

fn literal_arg<'a>(args: &'a [Operand], i: usize, func: &str) -> Result<&'a str> {
    match args.get(i) {
        Some(Operand::Lit(Lit::Str(s))) => Ok(s),
        _ => bail!("`{func}` argument {} must be a literal string", i + 1),
    }
}

impl fmt::Debug for Func {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name)
    }
}

fn path_under(p: &str, base: &str) -> bool {
    let base = base.trim_matches('/');
    if base.is_empty() {
        return true;
    }
    let mut parts = p.trim_matches('/').split('/');
    base.split('/').all(|b| parts.next() == Some(b))
}

impl Func {
    const fn simple(
        name: &'static str,
        params: &'static [Type],
        returns: Type,
        eval: fn(&Prepared, &[Value], &dyn Ctx) -> Value,
    ) -> Func {
        Func {
            name,
            params,
            rest: None,
            opt: None,
            returns,
            prepare: no_prep,
            eval,
        }
    }

    const fn simple_rest(
        name: &'static str,
        params: &'static [Type],
        rest: Type,
        returns: Type,
        eval: fn(&Prepared, &[Value], &dyn Ctx) -> Value,
    ) -> Func {
        Func {
            name,
            params,
            rest: Some(rest),
            opt: None,
            returns,
            prepare: no_prep,
            eval,
        }
    }
}

const FUNCS: &[Func] = &[
    Func {
        name: "under",
        params: &[Type::Str, Type::Str],
        rest: None,
        opt: None,
        returns: Type::Bool,
        prepare: no_prep,
        eval: |_, args, _| match (&args[0], &args[1]) {
            (Value::Str(p), Value::Str(base)) => Value::Bool(path_under(p, base)),
            _ => Value::Bool(false),
        },
    },
    Func {
        name: "glob",
        params: &[Type::Str, Type::Str],
        rest: None,
        opt: None,
        returns: Type::Bool,
        prepare: |args| {
            let pat = literal_arg(args, 1, "glob")?;
            Ok(Prepared::Glob(
                globset::Glob::new(pat)
                    .map_err(|e| anyhow!("bad glob {pat:?}: {e}"))?
                    .compile_matcher(),
            ))
        },
        eval: |prep, args, _| match (prep, &args[0]) {
            (Prepared::Glob(m), Value::Str(p)) => Value::Bool(m.is_match(p)),
            _ => Value::Bool(false),
        },
    },
    Func::simple(
        "embedding_similarity",
        &[Type::Str, Type::Str],
        Type::Double,
        eval_embedding_similarity,
    ),
    Func::simple(
        "year_gap",
        &[Type::Str, Type::Str],
        Type::Double,
        eval_year_gap,
    ),
    Func::simple(
        "levenshtein",
        &[Type::Str, Type::Str],
        Type::Int,
        eval_levenshtein,
    ),
    Func::simple("relative", &[Type::Str], Type::Str, eval_relative),
    Func::simple(
        "truncate_blocks",
        &[Type::Content, Type::Int],
        Type::Content,
        eval_truncate_blocks,
    ),
    Func::simple(
        "truncate_chars",
        &[Type::Content, Type::Int],
        Type::Content,
        eval_truncate_chars,
    ),
    Func::simple(
        "outline",
        &[Type::Content, Type::Int],
        Type::Outline,
        eval_outline,
    ),
    Func::simple("html", &[Type::Str], Type::Content, eval_html),
    Func::simple("markdown", &[Type::Str], Type::Content, eval_markdown),
    Func::simple("text", &[Type::Str], Type::Content, eval_text_ctor),
    Func::simple("kind", &[Type::Content], Type::Str, eval_kind),
    Func::simple("as_html", &[Type::Content], Type::Content, eval_as_html),
    Func::simple(
        "as_markdown",
        &[Type::Content],
        Type::Content,
        eval_as_markdown,
    ),
    Func::simple("as_text", &[Type::Content], Type::Content, eval_as_text),
    Func::simple("plain", &[Type::Content], Type::Str, eval_plain),
    Func::simple("join", &[Type::List], Type::Str, eval_join),
    Func::simple("embed", &[Type::Str], Type::Embedding, eval_embed),
    Func {
        name: "rank",
        params: &[Type::Any],
        rest: None,
        opt: Some(Type::Int),
        returns: Type::Rank,
        prepare: prepare_rank,
        eval: eval_rank,
    },
    Func::simple("word_count", &[Type::Content], Type::Int, eval_word_count),
    Func::simple("links", &[Type::Content], Type::List, eval_links),
    Func::simple("images", &[Type::Content], Type::List, eval_images),
    Func::simple_rest(
        "filter_blocks",
        &[Type::Content],
        Type::Str,
        Type::List,
        eval_filter_blocks,
    ),
    Func::simple_rest(
        "keep_blocks",
        &[Type::Content],
        Type::Str,
        Type::Content,
        eval_keep_blocks,
    ),
    Func::simple(
        "index_of",
        &[Type::List, Type::Any],
        Type::Int,
        |_, args, _| match (&args[0], &args[1]) {
            (Value::List(items), needle) if !matches!(needle, Value::Null) => items
                .iter()
                .position(|v| v == needle)
                .map_or(Value::Null, |i| Value::Int(i as i64)),
            _ => Value::Null,
        },
    ),
    Func::simple("to_json", &[Type::Any], Type::Str, eval_to_json),
];

pub(crate) fn lookup_func(name: &str) -> Result<&'static Func> {
    if let Some(f) = FUNCS.iter().find(|f| f.name == name) {
        return Ok(f);
    }
    let known: Vec<&str> = FUNCS.iter().map(|f| f.name).collect();
    Err(anyhow!(
        "unknown function `{name}`{}\n  known functions: {}",
        suggest(name, &known),
        known.join(", ")
    ))
}

pub(crate) fn suggest(name: &str, known: &[&str]) -> String {
    known
        .iter()
        .map(|k| (levenshtein(name, k), *k))
        .filter(|(d, _)| *d <= 2)
        .min_by_key(|(d, _)| *d)
        .map(|(_, k)| format!(" (did you mean `{k}`?)"))
        .unwrap_or_default()
}
