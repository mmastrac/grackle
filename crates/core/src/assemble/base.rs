use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use super::binder::Source;

const FRAGMENTS: &[(&str, &str)] = &[
    ("root", include_str!("../../assets/base/root.html")),
    ("row", include_str!("../../assets/base/row.html")),
    (
        "row--card",
        include_str!("../../assets/base/row--card.html"),
    ),
    (
        "row--figure",
        include_str!("../../assets/base/row--figure.html"),
    ),
    (
        "row--link",
        include_str!("../../assets/base/row--link.html"),
    ),
];

static DEV_SOURCE: OnceLock<Option<PathBuf>> = OnceLock::new();

pub fn enable_dev_source() -> bool {
    let dir = option_env!("CARGO_MANIFEST_DIR")
        .map(|d| Path::new(d).join("assets/base"))
        .filter(|d| d.is_dir());
    let on = dir.is_some();
    let _ = DEV_SOURCE.set(dir);
    on
}

pub fn dev_source() -> Option<&'static Path> {
    DEV_SOURCE.get()?.as_deref()
}

fn from_disk(file: &str) -> Option<&'static str> {
    let dir = dev_source()?;
    let text = std::fs::read_to_string(dir.join(file)).ok()?;
    Some(Box::leak(text.into_boxed_str()))
}

pub fn fragments() -> &'static [(&'static str, &'static str)] {
    if dev_source().is_some() {
        let live: Vec<(&'static str, &'static str)> = FRAGMENTS
            .iter()
            .map(|(n, embedded)| (*n, from_disk(&format!("{n}.html")).unwrap_or(embedded)))
            .collect();
        return Box::leak(live.into_boxed_slice());
    }
    FRAGMENTS
}

pub(crate) fn base_sources() -> Vec<Source> {
    fragments()
        .iter()
        .map(|(n, s)| Source {
            name: n.to_string(),
            text: s.to_string(),
            file: format!("<base>/{n}.html"),
        })
        .collect()
}

const MANIFEST: &str = include_str!("../../assets/base/theme.toml");

pub(crate) fn manifest() -> &'static str {
    from_disk("theme.toml").unwrap_or(MANIFEST)
}

const PARTIALS: &[(&str, &str)] = &[
    ("tokens", include_str!("../../assets/base/_tokens.scss")),
    ("base", include_str!("../../assets/base/_base.scss")),
    ("chrome", include_str!("../../assets/base/_chrome.scss")),
    ("search", include_str!("../../assets/base/_search.scss")),
    ("type", include_str!("../../assets/base/_type.scss")),
    ("skin", include_str!("../../assets/base/_skin.scss")),
];

const SHEET: &str = include_str!("../../assets/base/theme.scss");

pub fn partial(name: &str) -> Option<&'static str> {
    if let Some(live) = from_disk(&format!("_{name}.scss")) {
        return Some(live);
    }
    PARTIALS
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, src)| *src)
}

pub fn css(with_skin: bool) -> &'static str {
    static NO_SKIN: OnceLock<String> = OnceLock::new();
    static WITH_SKIN: OnceLock<String> = OnceLock::new();
    let compile = || {
        let sheet = from_disk("theme.scss").unwrap_or(SHEET);
        let src = if with_skin {
            sheet.replace("@import \"type\";", "@import \"type\";\n@import \"skin\";")
        } else {
            sheet.to_string()
        };
        match grass::from_string(inline(&src), &grass::Options::default()) {
            Ok(css) => css,
            Err(e) => {
                eprintln!("grackle: the base stylesheet failed to compile: {e}");
                String::new()
            }
        }
    };
    if dev_source().is_some() {
        return Box::leak(compile().into_boxed_str());
    }
    let slot = if with_skin { &WITH_SKIN } else { &NO_SKIN };
    slot.get_or_init(compile)
}

fn inline(src: &str) -> String {
    let mut out = String::with_capacity(src.len() * 2);
    for line in src.lines() {
        let name = line
            .trim()
            .strip_prefix("@import")
            .map(|r| r.trim().trim_end_matches(';').trim())
            .filter(|r| r.starts_with('"') && r.ends_with('"'))
            .map(|r| r.trim_matches('"'))
            .and_then(partial);
        match name {
            Some(text) => {
                out.push_str(text);
                out.push('\n');
            }
            None => {
                out.push_str(line);
                out.push('\n');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_base_stylesheet_compiles() {
        for with_skin in [false, true] {
            let css = css(with_skin);
            assert!(!css.is_empty(), "base stylesheet compiled to nothing");
            assert!(
                css.contains("--measure"),
                "base stylesheet should bind the token vocabulary: {}",
                &css[..css.len().min(200)]
            );
            assert!(
                css.contains("text-wrap: balance"),
                "the heading ladder always ships"
            );
            assert_eq!(
                css.contains("border-left: calc(var(--border) * 3)"),
                with_skin,
                "the skins ship only when asked for (with_skin={with_skin})"
            );
        }
    }

    #[test]
    fn the_base_fragments_load() {
        let schemas = crate::parts::Schemas::engine_only();
        let sources = base_sources();
        crate::assemble::Fragments::load(sources, &schemas).expect("base fragments load");
    }
}
