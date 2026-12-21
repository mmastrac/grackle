use anyhow::Result;

use crate::Config;

pub fn spends(tmpl: &str, axis: &str) -> bool {
    tmpl.contains(&format!("{{{axis}}}")) || tmpl.contains(&format!("{{axis:{axis}}}"))
}

pub(crate) fn fill_axis(tmpl: &str, axis: &str, value: &str) -> String {
    tmpl.replace(&format!("{{{axis}}}"), value)
        .replace(&format!("{{axis:{axis}}}"), value)
}

pub struct Coord<'a> {
    pub axis: &'a str,
    pub value: &'a str,
    pub canonical: bool,
}

pub fn select_path(templates: &[String], coords: &[Coord]) -> Result<String> {
    let required: Vec<&str> = coords
        .iter()
        .filter(|c| !c.canonical)
        .map(|c| c.axis)
        .collect();
    let tmpl = templates
        .iter()
        .filter(|t| required.iter().all(|r| spends(t, r)))
        .min_by_key(|t| coords.iter().filter(|c| spends(t, c.axis)).count())
        .ok_or_else(|| {
            anyhow::anyhow!(
                "no route template spends {required:?} together; add one that does\n  \
                 templates: {templates:?}"
            )
        })?;
    let mut url = tmpl.clone();
    for c in coords.iter().filter(|c| spends(tmpl, c.axis)) {
        url = fill_axis(&url, c.axis, c.value);
    }
    Ok(tidy(url))
}

pub fn pairing_coord<'a>(
    cfg: &'a Config,
    templates: &[impl AsRef<str>],
    value: &'a str,
) -> Option<Coord<'a>> {
    let (axis, a) = cfg.pairing_axis()?;
    if !templates.iter().any(|t| spends(t.as_ref(), axis)) {
        return None;
    }
    Some(Coord {
        axis,
        value,
        canonical: value == a.canonical().unwrap_or(""),
    })
}

pub fn tidy(url: String) -> String {
    let mut out = String::with_capacity(url.len());
    let mut prev_slash = false;
    for ch in url.chars() {
        if ch == '/' {
            if prev_slash {
                continue;
            }
            prev_slash = true;
        } else {
            prev_slash = false;
        }
        out.push(ch);
    }
    if !out.starts_with('/') {
        out.insert(0, '/');
    }
    out
}
