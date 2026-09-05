//! The base theme, compiled into the binary.
//!
//! Every theme is parsed on top of these fragments, and a fragment a theme
//! leaves undeclared keeps the base's. `Theme::null` is this base alone. The
//! fragments exist because `parts::canonical` renders a url part as a link
//! whose text is the url, so a titled link needs markup of its own.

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
    // The other kinds have no file here. crumb, tag, page_link,
    // outline_entry, pagination, relation and the row--neighbor face are
    // inline fragments in row.html. axis and axis_member are inline in
    // root.html.
];

static DEV_SOURCE: OnceLock<Option<PathBuf>> = OnceLock::new();

/// Turns on reading the base from `assets/base/` on disk and returns whether
/// that directory exists. The path is fixed at compile time from
/// `CARGO_MANIFEST_DIR`, so the check passes on the machine the binary was
/// built on while that checkout exists. A second call has no effect.
pub fn enable_dev_source() -> bool {
    let dir = option_env!("CARGO_MANIFEST_DIR")
        .map(|d| Path::new(d).join("assets/base"))
        .filter(|d| d.is_dir());
    let on = dir.is_some();
    let _ = DEV_SOURCE.set(dir);
    on
}

/// Returns the directory `enable_dev_source` turned on, or `None`. It sits
/// outside the site root, so `serve` watches it on its own.
pub fn dev_source() -> Option<&'static Path> {
    DEV_SOURCE.get()?.as_deref()
}

// The text is leaked so the return type matches the embedded `&'static str`.
// Each call leaks again.
fn from_disk(file: &str) -> Option<&'static str> {
    let dir = dev_source()?;
    let text = std::fs::read_to_string(dir.join(file)).ok()?;
    Some(Box::leak(text.into_boxed_str()))
}

/// Returns the base fragments as `(name, source)`. With the dev source on,
/// each call re-reads every file, keeps the embedded text for a file that
/// fails to read, and leaks the result.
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

/// The `<base>/name.html` label is the file name parse errors report.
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
    // theme.scss imports every partial above. skin is opt-in: `css(true)`
    // splices it in, and a theme takes it with `@import "skin";`.
    ("skin", include_str!("../../assets/base/_skin.scss")),
];

const SHEET: &str = include_str!("../../assets/base/theme.scss");

/// Returns the base's `_{name}.scss`, or `None` when the base has no such
/// partial. A site theme's `@import "name";` resolves here when no
/// `_name.scss` sits beside the theme (see `shells::css::inline_imports`).
pub fn partial(name: &str) -> Option<&'static str> {
    if let Some(live) = from_disk(&format!("_{name}.scss")) {
        return Some(live);
    }
    PARTIALS
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, src)| *src)
}

/// Returns the compiled base stylesheet. `with_skin` adds `_skin.scss` after
/// `_type.scss`. The caller decides, since the skin is optional and the sheet
/// cannot import it itself.
///
/// The splice matches the exact text `@import "type";` in theme.scss. If that
/// line changes, the skin is left out with no error. The compile test checks
/// for a skin rule when `with_skin` is set.
///
/// If the sheet fails to compile, this prints the error and returns an empty
/// string. The embedded sheet is tested, so only an edit under the dev source
/// reaches that branch.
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
    // The dev source can change between calls, so skip the caches and leak.
    if dev_source().is_some() {
        return Box::leak(compile().into_boxed_str());
    }
    let slot = if with_skin { &WITH_SKIN } else { &NO_SKIN };
    slot.get_or_init(compile)
}

// Replaces each `@import "name";` line with the partial of that name. The
// partial is copied in as is, so base partials must import nothing.
// `shells::css::inline_imports` is the same walk for site themes, with disk
// files and nested imports.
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
