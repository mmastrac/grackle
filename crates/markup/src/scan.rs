use anyhow::{bail, Result};
use grackle_source::config::WidgetDef;
use std::collections::{BTreeMap, BTreeSet};

fn split_name(inner: &str) -> (&str, &str) {
    match inner.split_once(char::is_whitespace) {
        Some((n, a)) => (n, a.trim()),
        None => (inner, ""),
    }
}

enum Arg {
    Literal(String),
    Expr(String),
}

fn parse_args(mut rest: &str) -> Result<Vec<(String, Arg)>, String> {
    let mut args = Vec::new();
    rest = rest.trim_start();
    while !rest.is_empty() {
        let eq = rest
            .find('=')
            .ok_or_else(|| format!("expected name=value, got {rest:?}"))?;
        let key = rest[..eq].trim();
        if key.is_empty() || !key.chars().all(|c| c.is_alphanumeric() || c == '_') {
            return Err(format!("{key:?} is not an argument name"));
        }
        let after = rest[eq + 1..].trim_start();
        let (arg, tail) = match after.chars().next() {
            Some(quote @ ('"' | '\'')) => {
                let val = &after[1..];
                let end = val
                    .find(quote)
                    .ok_or_else(|| format!("unterminated value for `{key}`"))?;
                (Arg::Literal(val[..end].to_string()), &val[end + 1..])
            }
            None => return Err(format!("argument `{key}` has no value")),
            _ => {
                let end = after.find(char::is_whitespace).unwrap_or(after.len());
                (Arg::Expr(after[..end].to_string()), &after[end..])
            }
        };
        args.push((key.to_string(), arg));
        rest = tail.trim_start();
    }
    Ok(args)
}

fn fill(
    tmpl: &str,
    args: &[(String, Arg)],
    body: Option<&str>,
    eval_arg: &mut dyn FnMut(&str) -> Result<String>,
) -> Result<String> {
    let mut s = tmpl.to_string();
    if let Some(b) = body {
        s = s.replace("{body}", b);
    }
    for (k, v) in args {
        let value = match v {
            Arg::Literal(v) => v.clone(),
            Arg::Expr(e) => eval_arg(e)?,
        };
        s = s.replace(&format!("{{{k}}}"), &esc_with_apostrophe(&value));
    }
    Ok(s)
}

fn esc_with_apostrophe(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn find_end_tag(s: &str, name: &str) -> Option<(usize, usize)> {
    let want = format!("end{name}");
    let mut idx = 0;
    while let Some(start) = s[idx..].find("{%") {
        let start = idx + start;
        let close = s[start + 2..].find("%}")? + start + 2;
        if s[start + 2..close].trim() == want {
            return Some((start, close + 2));
        }
        idx = start + 2;
    }
    None
}

pub fn expand(
    body: &str,
    source: &str,
    widgets: Option<&BTreeMap<String, WidgetDef>>,
    used: &mut BTreeSet<String>,
    mut on_tag: impl FnMut(&str, &str) -> Result<Option<String>>,
    mut on_var: impl FnMut(&str) -> Option<String>,
    mut eval_arg: impl FnMut(&str) -> Result<String>,
) -> Result<String> {
    expand_inner(
        body,
        source,
        widgets,
        used,
        &mut on_tag,
        &mut on_var,
        &mut eval_arg,
    )
}

fn expand_inner(
    body: &str,
    source: &str,
    widgets: Option<&BTreeMap<String, WidgetDef>>,
    used: &mut BTreeSet<String>,
    on_tag: &mut dyn FnMut(&str, &str) -> Result<Option<String>>,
    on_var: &mut dyn FnMut(&str) -> Option<String>,
    eval_arg: &mut dyn FnMut(&str) -> Result<String>,
) -> Result<String> {
    let mut out = String::with_capacity(body.len() + 256);
    let mut rest = body;

    loop {
        let tag = rest.find("{%");
        let var = rest.find("{{");
        let next = match (tag, var) {
            (None, None) => break,
            (Some(a), None) => a,
            (None, Some(b)) => b,
            (Some(a), Some(b)) => a.min(b),
        };
        let is_tag = rest[next..].starts_with("{%");
        let close = if is_tag { "%}" } else { "}}" };
        let Some(end) = rest[next + 2..].find(close).map(|e| e + 2) else {
            break;
        };
        let inner = rest[next + 2..next + end].trim().to_string();
        let after = &rest[next + end + close.len()..];
        out.push_str(&rest[..next]);

        if is_tag {
            let (name, args_str) = split_name(&inner);
            if let Some(def) = widgets.and_then(|w| w.get(name)) {
                used.insert(name.to_string());
                let tmpl = def.template.as_str();
                let args = parse_args(args_str)
                    .map_err(|e| anyhow::anyhow!("{source}: {{% {name} %}}: {e}"))?;
                if tmpl.contains("{body}") {
                    let Some((body_end, resume)) = find_end_tag(after, name) else {
                        bail!("{source}: {{% {name} %}} has no matching {{% end{name} %}}");
                    };
                    let nested = expand_inner(
                        after[..body_end].trim(),
                        source,
                        widgets,
                        used,
                        on_tag,
                        on_var,
                        eval_arg,
                    )?;
                    out.push_str(&fill(tmpl, &args, Some(&nested), eval_arg)?);
                    rest = &after[resume..];
                } else {
                    out.push_str(&fill(tmpl, &args, None, eval_arg)?);
                    rest = after;
                }
                continue;
            }
        }

        let replacement = if is_tag {
            let (name, arg) = split_name(&inner);
            on_tag(name, arg)?
        } else {
            on_var(&inner)
        };

        match replacement {
            Some(r) => out.push_str(&r),
            None => out.push_str(&rest[next..next + end + close.len()]),
        }
        rest = after;
    }
    out.push_str(rest);
    Ok(out)
}
