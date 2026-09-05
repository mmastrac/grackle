//! Scanner for the Liquid tag shapes `{% name args %}` and `{{ expr }}`.
//!
//! The engine runs this over source text before the markdown render, so what
//! a handler returns is source text and may hold markdown. The handlers live
//! in `crate::tags`.

use anyhow::{bail, Result};
use grackle_source::config::WidgetDef;
use std::collections::{BTreeMap, BTreeSet};

fn split_name(inner: &str) -> (&str, &str) {
    match inner.split_once(char::is_whitespace) {
        Some((n, a)) => (n, a.trim()),
        None => (inner, ""),
    }
}

/// A quoted value is `Literal`. A bare value is `Expr`, and the caller's
/// `eval_arg` decides what language it is in.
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

/// `{body}` is spliced unescaped because it is already expanded source text.
/// Argument values are escaped because they are text headed for attributes.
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
        s = s.replace(&format!("{{{k}}}"), &esc(&value));
    }
    Ok(s)
}

/// Also escapes `'`, which `crate::render::esc` leaves alone, because a widget
/// template may put an argument inside a single-quoted attribute.
fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

/// The first `{% endNAME %}` closes the tag. There is no depth count, so a
/// widget cannot nest inside itself.
fn find_end_tag(s: &str, name: &str) -> Option<(usize, usize)> {
    let want = format!("end{name}");
    let mut idx = 0;
    while let Some(start) = s[idx..].find("{%") {
        let start = idx + start;
        let close = s[start + 2..].find("%}")? + start + 2;
        if s[start + 2..close].trim() == want {
            return Some((start, close + 2));
        }
        // Resume just past the opener: a degenerate `{%}` borrows the next
        // tag's close, and skipping to it would swallow that tag.
        idx = start + 2;
    }
    None
}

/// Expands every `{% name args %}` and `{{ expr }}` in `body`.
///
/// A `{% name %}` whose name is in `widgets` fills that widget's template.
/// Any other tag goes to `on_tag`, and `{{ expr }}` goes to `on_var`. If a
/// handler returns `None`, the construct stays verbatim. `eval_arg` runs on
/// each bare widget argument. `used` collects the name of every widget that
/// fired, and the caller turns it into head fragments. `source` appears only
/// in error messages.
///
/// A widget template holding `{body}` needs a matching `{% endname %}`. The
/// text between is trimmed and expanded recursively before it is spliced in.
/// An opener with no closer ends the scan and the rest copies verbatim.
///
/// Errors: a handler error, a malformed widget argument, or a paired widget
/// with no `{% endname %}`.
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

/// Takes `dyn` closures so the recursive call for a paired body has one
/// instantiation. With `impl FnMut` the recursion would nest `&mut &mut ...`
/// without bound.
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
        // The close is searched past the opener, so `{%}` is not a tag.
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

#[cfg(test)]
mod tests {
    use super::*;

    fn go(body: &str, w: Option<&BTreeMap<String, WidgetDef>>) -> String {
        expand(
            body,
            "t",
            w,
            &mut BTreeSet::new(),
            |_, _| Ok(None),
            |_| None,
            |e| Ok(format!("[{e}]")),
        )
        .unwrap()
    }

    /// The close was found inside the opener, so the slice ran backwards.
    #[test]
    fn a_degenerate_tag_stays_verbatim() {
        assert_eq!(go("a {%} b", None), "a {%} b");
        assert_eq!(go("{%}", None), "{%}");
    }

    /// `find_end_tag` sliced backwards the same way.
    #[test]
    fn a_degenerate_tag_inside_a_body() {
        let w = widgets(&[("box", "<b>{body}</b>")]);
        assert_eq!(
            go("{% box %}a {%} b{% endbox %}", Some(&w)),
            "<b>a {%} b</b>"
        );
    }

    fn widgets(pairs: &[(&str, &str)]) -> BTreeMap<String, WidgetDef> {
        pairs
            .iter()
            .map(|(k, v)| {
                (
                    k.to_string(),
                    WidgetDef {
                        template: v.to_string(),
                        head: None,
                    },
                )
            })
            .collect()
    }

    #[test]
    fn unknown_stays_verbatim() {
        assert_eq!(
            go("a {% foo %} b {{ bar }} c", None),
            "a {% foo %} b {{ bar }} c"
        );
    }

    #[test]
    fn tag_and_var_handlers_fire() {
        let out = expand(
            "{% hi there %} / {{ x }}",
            "t",
            None,
            &mut BTreeSet::new(),
            |name, arg| {
                assert_eq!(name, "hi");
                Ok(Some(format!("<{arg}>")))
            },
            |inner| {
                assert_eq!(inner, "x");
                Some("X".into())
            },
            |_| Ok(String::new()),
        )
        .unwrap();
        assert_eq!(out, "<there> / X");
    }

    #[test]
    fn paired_widget_takes_args_and_body() {
        let w = widgets(&[(
            "figure",
            "<figure><img src=\"{src}\" alt=\"{caption}\">{body}</figure>",
        )]);
        assert_eq!(
            go(
                r#"{% figure src="cat.png" caption="A cat" %}A caption{% endfigure %}"#,
                Some(&w)
            ),
            r#"<figure><img src="cat.png" alt="A cat">A caption</figure>"#
        );
    }

    #[test]
    fn self_closing_widget_has_no_body_and_no_end_tag() {
        let w = widgets(&[("youtube", r#"<iframe src="https://x/{id}"></iframe>"#)]);
        assert_eq!(
            go(r#"a {% youtube id="abc" %} b"#, Some(&w)),
            r#"a <iframe src="https://x/abc"></iframe> b"#
        );
    }

    #[test]
    fn arg_values_are_html_escaped() {
        let w = widgets(&[("q", "<b>{x}</b>")]);
        assert_eq!(
            go(r#"{% q x="<script>&" %}"#, Some(&w)),
            "<b>&lt;script&gt;&amp;</b>"
        );
    }

    #[test]
    fn bodyless_argless_widget_still_works() {
        let w = widgets(&[("hr", "<hr class=fancy>")]);
        assert_eq!(go("{% hr %}", Some(&w)), "<hr class=fancy>");
    }

    #[test]
    fn used_records_the_widgets_that_fired() {
        let w = widgets(&[("a", "A{body}"), ("b", "B"), ("c", "C")]);
        let mut used = BTreeSet::new();
        expand(
            "{% a %}x{% enda %} {% b %}",
            "t",
            Some(&w),
            &mut used,
            |_, _| Ok(None),
            |_| None,
            |_| Ok(String::new()),
        )
        .unwrap();
        assert_eq!(used.iter().cloned().collect::<Vec<_>>(), ["a", "b"]);
    }

    #[test]
    fn bare_arg_is_an_expression_quoted_is_literal() {
        let w = widgets(&[("t", "<i>{a}</i><i>{b}</i>")]);
        assert_eq!(
            go(r#"{% t a=title b="raw" %}"#, Some(&w)),
            "<i>[title]</i><i>raw</i>"
        );
    }
}
