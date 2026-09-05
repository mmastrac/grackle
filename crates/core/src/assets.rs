//! Stylesheet URLs under `[assets] addressing`.
//!
//! `stable` links `/css/main.css` or `/css/{theme}.css`. `hashed` links
//! `/static/{digest}.css` so a server can cache the file as immutable. A
//! hashed URL changes with the bytes, and every page that links it changes
//! with it.

use anyhow::{bail, Result};
use std::collections::HashMap;

/// The `[assets] addressing` mode. The config default is `stable`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Addressing {
    /// Links the `/css/{name}.css` path.
    Stable,
    /// Links the content address of the compiled bytes.
    Hashed,
}

// Hashed with the bytes, so a raw file with the same bytes gets a different
// address. Changing this string moves every hashed stylesheet URL the site
// has published.
const CSS_VARIANT: &str = "css-v1";

impl Addressing {
    /// Parses the `[assets] addressing` string. Any value other than
    /// `"stable"` or `"hashed"` is an error.
    pub fn parse(s: &str) -> Result<Self> {
        match s {
            "stable" => Ok(Addressing::Stable),
            "hashed" => Ok(Addressing::Hashed),
            other => bail!(
                "[assets] addressing = {other:?} is not a mode; expected \"stable\" or \"hashed\""
            ),
        }
    }

    /// Returns the URL a compiled stylesheet is written to and linked at.
    /// `stable` must already carry `baseurl`. Only the hashed address gets
    /// it prefixed here.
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

/// Stylesheet URL per theme. `pipeline::postpass::stylesheets` fills it
/// before any page renders, because a hashed URL is only known once the
/// sheet has compiled. The render passes read it for every `<head>`.
#[derive(Debug, Default)]
pub struct CssUrls {
    map: HashMap<Option<String>, String>,
}

// `Themes::get` treats `None` and `"default"` as the same theme. The map
// does too.
fn key(theme: Option<&str>) -> Option<String> {
    match theme {
        None | Some("default") => None,
        Some(n) => Some(n.to_string()),
    }
}

impl CssUrls {
    /// Records the URL for a theme. `None` and `"default"` share one entry.
    pub fn insert(&mut self, theme: Option<&str>, url: String) {
        self.map.insert(key(theme), url);
    }

    /// Returns the URL for a theme. A theme with no entry gets its stable
    /// `/css/` URL.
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
