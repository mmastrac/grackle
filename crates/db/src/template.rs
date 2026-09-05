//! String templates for routes, content paths and crumb labels.
//!
//! `{name}` is a token the caller fills. `{name:NN}` pads the value with
//! leading zeros to a minimum width of NN. `{{` and `}}` are literal braces.
//! There is no other syntax.

use anyhow::{anyhow, bail, Result};

enum Piece<'a> {
    Literal(&'a str),
    Token { name: &'a str, pad: Option<usize> },
}

fn scan(tmpl: &str, mut emit: impl FnMut(Piece<'_>) -> Result<()>) -> Result<()> {
    let mut rest = tmpl;
    while let Some(open) = rest.find(['{', '}']) {
        emit(Piece::Literal(&rest[..open]))?;
        let brace = &rest[open..open + 1];
        if rest[open + 1..].starts_with(brace) {
            emit(Piece::Literal(brace))?;
            rest = &rest[open + 2..];
            continue;
        }
        if brace == "}" {
            bail!("unmatched '}}' in template {tmpl:?} (write '}}}}' for a literal one)");
        }
        let close = rest[open..]
            .find('}')
            .ok_or_else(|| anyhow!("unclosed '{{' in template {tmpl:?}"))?
            + open;
        let body = &rest[open + 1..close];
        // A token name can carry a namespace with a colon (`group:month`), so
        // the pad is the last colon segment, and only when it is all digits.
        let (name, pad) = match body.rsplit_once(':') {
            Some((n, spec)) if !spec.is_empty() && spec.bytes().all(|b| b.is_ascii_digit()) => {
                let width: usize = spec
                    .parse()
                    .map_err(|_| anyhow!("bad pad width {spec:?} in template {tmpl:?}"))?;
                (n, Some(width))
            }
            _ => (body, None),
        };
        if name.is_empty() {
            bail!("empty token {{}} in template {tmpl:?}");
        }
        emit(Piece::Token { name, pad })?;
        rest = &rest[close + 1..];
    }
    emit(Piece::Literal(rest))
}

/// Renders `tmpl`, asking `get` for the value of each token.
///
/// `get` receives the token name with any pad removed: `{month:02}` asks for
/// `month`. If `get` returns None, this returns an error naming the token.
/// A pad zero-fills a shorter value to its width, counted in bytes, and
/// leaves a longer value whole.
pub fn render(tmpl: &str, get: impl Fn(&str) -> Option<String>) -> Result<String> {
    let mut out = String::with_capacity(tmpl.len() + 16);
    scan(tmpl, |piece| {
        match piece {
            Piece::Literal(text) => out.push_str(text),
            Piece::Token { name, pad } => {
                let value = get(name).ok_or_else(|| {
                    anyhow!("template {tmpl:?} references unknown token {{{name}}}")
                })?;
                for _ in value.len()..pad.unwrap_or(0) {
                    out.push('0');
                }
                out.push_str(&value);
            }
        }
        Ok(())
    })?;
    Ok(out)
}

/// Returns the token names in `tmpl` in template order, with pads removed.
///
/// Every mention stays, so a name used twice appears twice. This fails on the
/// same templates `render` fails on. Load-time checks use it to find tokens
/// they cannot fill before rendering.
pub fn tokens(tmpl: &str) -> Result<Vec<String>> {
    let mut out = Vec::new();
    scan(tmpl, |piece| {
        if let Piece::Token { name, .. } = piece {
            out.push(name.to_string());
        }
        Ok(())
    })?;
    Ok(out)
}

/// Returns the value paired with `k` in `params`.
///
/// If `k` appears more than once, this returns the first value.
pub fn param(params: &[(String, String)], k: &str) -> Option<String> {
    params.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone())
}

/// Splits a token name at its first colon into a namespace and a bare name.
///
/// `"axis:theme"` gives `(Some("axis"), "theme")` and `"year"` gives
/// `(None, "year")`. Callers recognise the namespaces `axis` and `group` and
/// treat any other namespace as unknown.
pub fn classify(name: &str) -> (Option<&str>, &str) {
    match name.split_once(':') {
        Some((ns, bare)) => (Some(ns), bare),
        None => (None, name),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs(kv: &[(&str, &str)]) -> Vec<(String, String)> {
        kv.iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    #[test]
    fn renders_with_padding() {
        let p = pairs(&[
            ("year", "2014"),
            ("month", "12"),
            ("day", "6"),
            ("slug", "foo"),
        ]);
        let url = render("/blog/{year}/{month:02}/{day:02}/{slug}/", |k| param(&p, k)).unwrap();
        assert_eq!(url, "/blog/2014/12/06/foo/");
    }

    #[test]
    fn padding_is_a_minimum_not_a_width() {
        let p = pairs(&[("n", "12345")]);
        assert_eq!(render("{n:02}", |k| param(&p, k)).unwrap(), "12345");
    }

    #[test]
    fn unknown_token_is_an_error() {
        let e = render("/x/{nope}/", |_| None).unwrap_err().to_string();
        assert!(e.contains("unknown token {nope}"), "{e}");
    }

    #[test]
    fn reports_tokens_in_order_with_duplicates() {
        assert_eq!(
            tokens("/{a}/{b:02}/{a}").unwrap(),
            vec!["a", "b", "a"],
            "a caller checking what it can supply needs every mention"
        );
    }

    #[test]
    fn doubled_braces_are_literal() {
        assert_eq!(render("{{{x}}}", |_| Some("v".into())).unwrap(), "{v}");
        assert_eq!(render("{{}}", |_| None).unwrap(), "{}");
        assert!(
            tokens("{{x}}").unwrap().is_empty(),
            "an escaped brace names no token"
        );
    }

    #[test]
    fn malformed_templates_fail_the_same_way_in_both() {
        for bad in ["{unclosed", "closed}", "{}"] {
            assert!(render(bad, |_| Some("v".into())).is_err(), "render {bad:?}");
            assert!(tokens(bad).is_err(), "tokens {bad:?}");
        }
    }

    #[test]
    fn a_non_numeric_colon_is_a_namespace_not_a_pad() {
        assert_eq!(tokens("{axis:theme}").unwrap(), vec!["axis:theme"]);
        assert_eq!(
            render("/{axis:theme}/", |k| (k == "axis:theme")
                .then(|| "ledger".into()))
            .unwrap(),
            "/ledger/"
        );
    }

    #[test]
    fn a_trailing_numeric_colon_is_still_the_pad() {
        assert_eq!(render("{month:02}", |_| Some("3".into())).unwrap(), "03");
        assert_eq!(tokens("{group:month:02}").unwrap(), vec!["group:month"]);
        assert_eq!(
            render("{group:month:02}", |k| (k == "group:month")
                .then(|| "3".into()))
            .unwrap(),
            "03"
        );
    }

    #[test]
    fn classify_splits_on_the_first_colon() {
        assert_eq!(classify("year"), (None, "year"));
        assert_eq!(classify("axis:theme"), (Some("axis"), "theme"));
        assert_eq!(classify("group:month"), (Some("group"), "month"));
    }
}
