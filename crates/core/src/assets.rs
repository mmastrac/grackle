use anyhow::{bail, Result};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Addressing {
    Stable,
    Hashed,
}

const CSS_VARIANT: &str = "css-v1";

impl Addressing {
    pub fn parse(s: &str) -> Result<Self> {
        match s {
            "stable" => Ok(Addressing::Stable),
            "hashed" => Ok(Addressing::Hashed),
            other => bail!(
                "[assets] addressing = {other:?} is not a mode; expected \"stable\" or \"hashed\""
            ),
        }
    }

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

#[derive(Debug, Default)]
pub struct CssUrls {
    map: HashMap<Option<String>, String>,
}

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
