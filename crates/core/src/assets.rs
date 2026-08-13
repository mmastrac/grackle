//! Engine asset URL addressing.
//!
//! Turns an asset's bytes plus the site's `[assets] addressing` choice into the
//! URL its referrer names. It applies to the one stylesheet every page links.
//! `stable` keeps the human path (`/css/main.css`). `hashed` uses a content
//! address under `/static` for immutable caching, at the cost of rewriting
//! every page's `<link>` when the bytes move.
//!
//! A hashed URL is a function of the compiled bytes, so the sheets compile
//! before the pages that link them. Their URLs land in [`CssUrls`], and every
//! `<head>` reads the resolved URL there.

use anyhow::{bail, Result};
use std::collections::HashMap;

/// The site's addressing choice, parsed from `[assets] addressing`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Addressing {
    /// `/css/main.css`: human path, revalidating cache, no churn.
    Stable,
    /// `/static/{hash}.css`: content address, immutable cache, churns every
    /// page that links it.
    Hashed,
}

/// Content-addressing variant tag for a compiled stylesheet: part of the hash
/// key, so a rendition of the same bytes cannot collide with it.
const CSS_VARIANT: &str = "css-v1";

impl Addressing {
    /// Parses the raw config string. An unknown mode is a build error naming
    /// the modes it accepts.
    pub fn parse(s: &str) -> Result<Self> {
        match s {
            "stable" => Ok(Addressing::Stable),
            "hashed" => Ok(Addressing::Hashed),
            other => bail!(
                "[assets] addressing = {other:?} is not a mode; expected \"stable\" or \"hashed\""
            ),
        }
    }

    /// Returns the URL a compiled stylesheet is emitted at and linked by, from
    /// the theme's stable convention URL and its compiled bytes. `stable` keeps
    /// the convention untouched. `hashed` replaces it with the content address,
    /// baseurl-prefixed like the convention.
    pub fn css_url(self, baseurl: &str, stable: &str, bytes: &[u8]) -> String {
        match self {
            Addressing::Stable => stable.to_string(),
            Addressing::Hashed => {
                format!(
                    "{baseurl}{}",
                    grackle_source::strong::address(bytes, CSS_VARIANT, "css")
                )
            }
        }
    }
}

/// The resolved stylesheet URL of each theme, built once after the sheets
/// compile and read at render time, so every `<head>` links the exact URL the
/// bytes were emitted at. Keyed by theme name, with the default theme
/// canonicalized to `None`.
#[derive(Debug, Default)]
pub struct CssUrls {
    map: HashMap<Option<String>, String>,
}

/// `Some("default")` and `None` are one theme. Collapse them so a lookup by
/// either finds the same URL.
fn key(theme: Option<&str>) -> Option<String> {
    match theme {
        None | Some("default") => None,
        Some(n) => Some(n.to_string()),
    }
}

impl CssUrls {
    pub fn insert(&mut self, theme: Option<&str>, url: String) {
        self.map.insert(key(theme), url);
    }

    /// Returns the URL for a theme's sheet. A theme that never compiled one
    /// falls back to the stable convention, so every lookup yields a URL.
    pub fn of(&self, baseurl: &str, theme: Option<&str>) -> String {
        self.map
            .get(&key(theme))
            .cloned()
            .unwrap_or_else(|| crate::theme::css_url(baseurl, theme))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stable_is_the_convention_untouched() {
        let a = Addressing::parse("stable").unwrap();
        assert_eq!(a.css_url("", "/css/main.css", b"body{}"), "/css/main.css");
        assert_eq!(a.css_url("", "/css/main.css", b"other"), "/css/main.css");
    }

    #[test]
    fn hashed_is_the_content_address_and_moves_with_the_bytes() {
        let a = Addressing::parse("hashed").unwrap();
        let one = a.css_url("", "/css/main.css", b"body{}");
        assert!(
            one.starts_with("/static/") && one.ends_with(".css"),
            "{one}"
        );
        assert_ne!(one, a.css_url("", "/css/main.css", b"body{ }"));
        // Same bytes, same URL, whatever convention URL they replace.
        assert_eq!(one, a.css_url("", "/css/other.css", b"body{}"));
    }

    #[test]
    fn baseurl_prefixes_the_hashed_address() {
        let a = Addressing::parse("hashed").unwrap();
        assert!(a.css_url("/blog", "/x", b"z").starts_with("/blog/static/"));
    }

    #[test]
    fn an_unknown_mode_is_a_build_error_naming_the_vocabulary() {
        let e = format!("{:#}", Addressing::parse("buster").unwrap_err());
        assert!(e.contains("stable") && e.contains("hashed"), "{e}");
    }

    #[test]
    fn the_default_theme_is_none_or_default() {
        let mut u = CssUrls::default();
        u.insert(None, "/static/abc.css".into());
        assert_eq!(u.of("", None), "/static/abc.css");
        assert_eq!(u.of("", Some("default")), "/static/abc.css");
    }
}
