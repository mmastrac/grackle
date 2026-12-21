use anyhow::{anyhow, bail, Context, Result};
use regex::Regex;
use std::collections::BTreeMap;

#[derive(Debug)]
pub struct FilePattern {
    logical: String,
    re: Regex,
    axes: Vec<Group>,
    caps: Vec<Group>,
    spans_dirs: bool,
}

#[derive(Debug)]
struct Group {
    name: String,
    key: String,
}

fn captured(c: &regex::Captures<'_>, groups: &[Group]) -> BTreeMap<String, String> {
    groups
        .iter()
        .filter_map(|g| Some((g.key.clone(), c.name(&g.name)?.as_str().to_string())))
        .collect()
}

fn next_token(rest: &str) -> Result<Option<(&str, &str, &str)>, Unclosed> {
    let Some(open) = rest.find('{') else {
        return Ok(None);
    };
    let close = rest[open..].find('}').ok_or(Unclosed)? + open;
    Ok(Some((
        &rest[..open],
        &rest[open + 1..close],
        &rest[close + 1..],
    )))
}

#[derive(Debug)]
struct Unclosed;

impl FilePattern {
    pub fn consumed_axes(&self) -> impl Iterator<Item = &str> + '_ {
        self.axes.iter().map(|g| g.key.as_str())
    }
}

#[derive(Debug, Clone, Default)]
pub struct FileMatch {
    pub captures: BTreeMap<String, String>,
    pub axes: BTreeMap<String, String>,
    pub logical_stem: String,
}

impl FileMatch {
    pub fn get(&self, name: &str) -> Option<&str> {
        self.captures.get(name).map(String::as_str)
    }

    pub fn date_part(&self, part: &str) -> Option<&str> {
        let keyed = format!("date.{part}");
        self.get(&keyed).or_else(|| {
            self.captures.iter().find_map(|(k, v)| {
                k.strip_suffix(part)
                    .filter(|rest| rest.ends_with('.'))
                    .map(|_| v.as_str())
            })
        })
    }
}

pub type AxisValues<'a> = BTreeMap<&'a str, &'a [String]>;

impl FilePattern {
    pub fn compile(fmt: &str, axes: &AxisValues<'_>) -> Result<Self> {
        let mut re = String::from("^");
        let mut logical = String::new();
        let mut rest = fmt;
        let mut axis_caps = Vec::new();
        let mut caps = Vec::new();
        while let Some((lit, token, after)) =
            next_token(rest).map_err(|Unclosed| anyhow!("unclosed '{{' in file pattern {fmt:?}"))?
        {
            re.push_str(&regex::escape(lit));
            logical.push_str(lit);
            if let Some(name) = token.strip_prefix("axis:") {
                let values = axes.get(name).with_context(|| {
                    format!(
                        "file pattern {fmt:?}: {{axis:{name}}} names no declared \
                         axis — declare [axes.{name}] or drop the token"
                    )
                })?;
                let alts: Vec<&str> = values.iter().skip(1).map(String::as_str).collect();
                if alts.is_empty() {
                    bail!(
                        "file pattern {fmt:?}: {{axis:{name}}} needs a non-canonical \
                         member on [axes.{name}] — a one-value axis has nothing to spend"
                    );
                }
                let cap = format!("_axis_{name}");
                re.push_str("(?P<");
                re.push_str(&cap);
                re.push('>');
                let alts: Vec<String> = alts.iter().map(|a| regex::escape(a)).collect();
                re.push_str(&alts.join("|"));
                re.push(')');
                axis_caps.push(Group {
                    name: cap,
                    key: name.to_string(),
                });
                let mut next = after;
                if logical.ends_with('.') || logical.ends_with('/') {
                    logical.pop();
                } else if next.starts_with('.') || next.starts_with('/') {
                    re.push_str(&regex::escape(&next[..1]));
                    next = &next[1..];
                }
                rest = next;
                continue;
            }
            let (key, class) = match token {
                "slug" => ("slug", "slug"),
                "stem" => ("stem", "stem"),
                "order" => ("order", "order"),
                "year" | "month" | "day" => bail!(
                    "file pattern {fmt:?}: {{{token}}} is not a token — write \
                     {{date.{token}}} (or {{field.{token}}} for another date field)"
                ),
                other => match other.split_once('.') {
                    Some((field, part)) if !field.is_empty() => match part {
                        "year" | "month" | "day" => (other, part),
                        _ => bail!(
                            "file pattern {fmt:?}: unknown date part {{{other}}} — \
                             use year, month, or day"
                        ),
                    },
                    _ => bail!("unknown token {{{other}}} in file pattern {fmt:?}"),
                },
            };
            let group = format!("_c{}", caps.len());
            logical.push('{');
            logical.push_str(key);
            logical.push('}');
            re.push_str("(?P<");
            re.push_str(&group);
            re.push('>');
            re.push_str(match class {
                "year" => r"\d{4}",
                "month" | "day" => r"\d{1,2}",
                "order" => r"\d+",
                "slug" => r"[^/]+",
                "stem" => r".+",
                _ => unreachable!(),
            });
            re.push(')');
            caps.push(Group {
                name: group,
                key: key.to_string(),
            });
            rest = after;
        }
        re.push_str(&regex::escape(rest));
        logical.push_str(rest);
        re.push('$');
        Ok(Self {
            logical,
            re: Regex::new(&re)?,
            spans_dirs: fmt.contains('/'),
            axes: axis_caps,
            caps,
        })
    }

    pub fn parse(&self, subject: &str) -> Option<FileMatch> {
        let c = self.re.captures(subject)?;
        let captures = captured(&c, &self.caps);
        let axes = captured(&c, &self.axes);
        let logical_stem = if let Some(s) = captures.get("stem") {
            s.clone()
        } else {
            fill_logical(&self.logical, &captures)
        };
        Some(FileMatch {
            captures,
            axes,
            logical_stem,
        })
    }
}

fn fill_logical(template: &str, captures: &BTreeMap<String, String>) -> String {
    let mut out = String::new();
    let mut rest = template;
    while let Some((lit, token, after)) =
        next_token(rest).expect("`compile` rejected an unclosed brace")
    {
        out.push_str(lit);
        if let Some(v) = captures.get(token) {
            out.push_str(v);
        }
        rest = after;
    }
    out.push_str(rest);
    out
}

type DateParts<'a> = (Option<&'a str>, Option<&'a str>, Option<&'a str>);

pub fn dates_from_captures(
    captures: &BTreeMap<String, String>,
) -> Result<BTreeMap<String, String>> {
    let mut parts: BTreeMap<String, DateParts<'_>> = BTreeMap::new();
    for (key, raw) in captures {
        let Some((field, part)) = key.split_once('.') else {
            continue;
        };
        let slot = parts.entry(field.to_string()).or_default();
        match part {
            "year" => slot.0 = Some(raw.as_str()),
            "month" => slot.1 = Some(raw.as_str()),
            "day" => slot.2 = Some(raw.as_str()),
            _ => {}
        }
    }
    let mut out = BTreeMap::new();
    for (field, (y, m, d)) in parts {
        let Some(y) = y else {
            bail!(
                "file pattern captured {{{field}.month}}/{{{field}.day}} without {{{field}.year}}"
            );
        };
        let y: i32 = y
            .parse()
            .with_context(|| format!("{{{field}.year}}: {y:?} is not a number"))?;
        let m = m.unwrap_or("1");
        let m: u32 = m
            .parse()
            .with_context(|| format!("{{{field}.month}}: {m:?} is not a number"))?;
        let d = d.unwrap_or("1");
        let d: u32 = d
            .parse()
            .with_context(|| format!("{{{field}.day}}: {d:?} is not a number"))?;
        let date = chrono::NaiveDate::from_ymd_opt(y, m, d).with_context(|| {
            format!("{{{field}.*}}: {y}-{m:02}-{d:02} is not a real calendar day")
        })?;
        out.insert(field, date.format("%Y-%m-%d").to_string());
    }
    Ok(out)
}

pub fn compile_dirs(patterns: &[String]) -> Result<Vec<FilePattern>> {
    patterns
        .iter()
        .map(|p| {
            let mut rest = p.as_str();
            while let Some((_, token, after)) = next_token(rest)
                .map_err(|Unclosed| anyhow!("unclosed '{{' in dirs pattern {p:?}"))?
            {
                if token != "order" && token != "stem" {
                    bail!(
                        "dirs pattern {p:?}: {{{token}}} has no meaning on a \
                         directory component — the tokens here are {{order}} \
                         and {{stem}}"
                    );
                }
                rest = after;
            }
            FilePattern::compile(p, &AxisValues::new())
        })
        .collect()
}

pub fn logical_dir(
    patterns: &[FilePattern],
    dir: &std::path::Path,
) -> (std::path::PathBuf, Option<String>) {
    let mut out = std::path::PathBuf::new();
    let mut last_order = None;
    for comp in dir.iter() {
        let s = comp.to_string_lossy();
        match patterns.iter().find_map(|f| f.parse(&s)) {
            Some(m) => {
                last_order = m.get("order").map(str::to_owned);
                out.push(m.logical_stem);
            }
            None => {
                last_order = None;
                out.push(comp);
            }
        }
    }
    (out, last_order)
}

pub fn extract(patterns: &[FilePattern], path_key: &str) -> Option<FileMatch> {
    let name = path_key.rsplit('/').next().unwrap_or(path_key);
    patterns.iter().find_map(|f| match f.spans_dirs {
        true => f.parse(path_key),
        false => f.parse(name),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn locale_axis() -> BTreeMap<&'static str, &'static [String]> {
        let vals: &'static [String] = Box::leak(vec!["en".into(), "fr".into()].into_boxed_slice());
        BTreeMap::from([("locale", vals)])
    }

    #[test]
    fn parses_standard_post_filename() {
        let axes = BTreeMap::new();
        let f = FilePattern::compile("{date.year}-{date.month}-{date.day}-{slug}", &axes).unwrap();
        let k = f.parse("2014-12-06-the-next-decade-part-2").unwrap();
        assert_eq!(k.get("date.year"), Some("2014"));
        assert_eq!(k.get("date.month"), Some("12"));
        assert_eq!(k.get("date.day"), Some("06"));
        assert_eq!(k.get("slug"), Some("the-next-decade-part-2"));
        assert_eq!(k.logical_stem, "2014-12-06-the-next-decade-part-2");
        assert_eq!(
            dates_from_captures(&k.captures)
                .unwrap()
                .get("date")
                .map(String::as_str),
            Some("2014-12-06")
        );
    }

    #[test]
    fn an_axis_member_is_literal() {
        for m in ["c++", "a(b", "a.c", "x|y"] {
            let vals: &'static [String] =
                Box::leak(vec!["en".to_string(), m.to_string()].into_boxed_slice());
            let axes = BTreeMap::from([("k", vals)]);
            let p = FilePattern::compile("{stem}.{axis:k}", &axes)
                .unwrap_or_else(|e| panic!("{m:?}: {e}"));
            assert!(p.parse(&format!("doc.{m}")).is_some(), "{m:?}");
            assert!(p.parse("a.c").is_none(), "{m:?} matched a.c");
        }
    }

    #[test]
    fn bare_year_token_is_rejected() {
        let axes = BTreeMap::new();
        let e = FilePattern::compile("{year}-{month}-{day}-{slug}", &axes)
            .unwrap_err()
            .to_string();
        assert!(e.contains("{date.year}"), "{e}");
    }

    #[test]
    fn legacy_format_does_not_match_standard_names() {
        let axes = BTreeMap::new();
        let legacy =
            FilePattern::compile("{date.month}-{date.day}-{date.year}-{slug}", &axes).unwrap();
        assert!(legacy.parse("2014-12-06-the-next-decade").is_none());
    }

    #[test]
    fn a_format_yields_only_the_tokens_it_names() {
        let axes = BTreeMap::new();
        let slug_only = FilePattern::compile("{slug}", &axes).unwrap();
        let k = slug_only.parse("caret").unwrap();
        assert_eq!(k.get("slug"), Some("caret"));
        assert!(k.get("date.year").is_none());

        let with_lit = FilePattern::compile("notes-{slug}", &axes).unwrap();
        let k = with_lit.parse("notes-caret").unwrap();
        assert_eq!(k.get("slug"), Some("caret"));
        assert_eq!(k.logical_stem, "notes-caret");
    }

    #[test]
    fn axis_suffix_strips_to_logical_stem() {
        let axes = locale_axis();
        let patterns = [
            FilePattern::compile("{stem}.{axis:locale}", &axes).unwrap(),
            FilePattern::compile("{stem}", &axes).unwrap(),
        ];
        let fr = extract(&patterns, "dal.fr").unwrap();
        assert_eq!(fr.logical_stem, "dal");
        assert_eq!(fr.axes.get("locale").map(String::as_str), Some("fr"));

        let en = extract(&patterns, "dal").unwrap();
        assert_eq!(en.logical_stem, "dal");
        assert!(en.axes.is_empty());
    }

    #[test]
    fn a_dirless_pattern_takes_the_basename() {
        let axes = BTreeMap::new();
        let patterns = [
            FilePattern::compile("{order}-{stem}", &axes).unwrap(),
            FilePattern::compile("{stem}", &axes).unwrap(),
        ];
        let m = extract(&patterns, "20-more/5-deep").expect("a match");
        assert_eq!(m.get("order"), Some("5"));
        assert_eq!(m.get("stem"), Some("deep"));
    }

    #[test]
    fn a_pattern_naming_a_slash_spans() {
        let axes = locale_axis();
        let patterns = [
            FilePattern::compile("{axis:locale}/{stem}", &axes).unwrap(),
            FilePattern::compile("{stem}", &axes).unwrap(),
        ];
        let m = extract(&patterns, "fr/notes").expect("a match");
        assert_eq!(m.logical_stem, "notes");
    }

    #[test]
    fn dated_axis_suffix() {
        let axes = locale_axis();
        let patterns = [
            FilePattern::compile(
                "{date.year}-{date.month}-{date.day}-{slug}.{axis:locale}",
                &axes,
            )
            .unwrap(),
            FilePattern::compile("{date.year}-{date.month}-{date.day}-{slug}", &axes).unwrap(),
        ];
        let fr = extract(&patterns, "2026-01-01-hello.fr").unwrap();
        assert_eq!(fr.logical_stem, "2026-01-01-hello");
        assert_eq!(fr.get("slug"), Some("hello"));
        assert_eq!(fr.axes.get("locale").map(String::as_str), Some("fr"));
    }

    #[test]
    fn order_prefix_extracts_and_strips_from_identity() {
        let axes = BTreeMap::new();
        let patterns = [
            FilePattern::compile("{order}-{stem}", &axes).unwrap(),
            FilePattern::compile("{stem}", &axes).unwrap(),
        ];
        let k = extract(&patterns, "10-install").unwrap();
        assert_eq!(k.get("order"), Some("10"));
        assert_eq!(k.get("stem"), Some("install"));
        assert_eq!(k.logical_stem, "install");
        let k = extract(&patterns, "intro-install").unwrap();
        assert!(k.get("order").is_none());
        assert_eq!(k.logical_stem, "intro-install");
    }

    #[test]
    fn order_composes_with_the_locale_suffix_in_one_pattern() {
        let axes = locale_axis();
        let patterns = [
            FilePattern::compile("{order}-{stem}.{axis:locale}", &axes).unwrap(),
            FilePattern::compile("{order}-{stem}", &axes).unwrap(),
        ];
        let k = extract(&patterns, "20-themes.fr").unwrap();
        assert_eq!(k.get("order"), Some("20"));
        assert_eq!(k.logical_stem, "themes");
        assert_eq!(k.axes.get("locale").map(String::as_str), Some("fr"));
    }

    #[test]
    fn dirs_patterns_map_components_and_carry_the_immediate_order() {
        let e = compile_dirs(&["{date.year}-{stem}".into()])
            .unwrap_err()
            .to_string();
        assert!(e.contains("no meaning on a directory"), "{e}");

        let pats = compile_dirs(&["{order}-{stem}".into()]).unwrap();
        let (mapped, ord) = logical_dir(&pats, std::path::Path::new("guide/20-more"));
        assert_eq!(mapped, std::path::Path::new("guide/more"));
        assert_eq!(ord.as_deref(), Some("20"));

        let (mapped, ord) = logical_dir(&pats, std::path::Path::new("10-a/plain"));
        assert_eq!(mapped, std::path::Path::new("a/plain"));
        assert!(ord.is_none());
    }

    #[test]
    fn published_field_components() {
        let axes = BTreeMap::new();
        let f = FilePattern::compile("{published.year}-{published.month}-{slug}", &axes).unwrap();
        let k = f.parse("2020-3-hello").unwrap();
        assert_eq!(
            dates_from_captures(&k.captures)
                .unwrap()
                .get("published")
                .map(String::as_str),
            Some("2020-03-01")
        );
    }
}
