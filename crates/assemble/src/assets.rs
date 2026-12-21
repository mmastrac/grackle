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

pub fn is_absolute_url(s: &str) -> bool {
    s.contains("://") || s.starts_with("//")
}

pub fn asset_url(baseurl: &str, s: &str) -> String {
    if is_absolute_url(s) || s.starts_with('/') {
        s.to_string()
    } else {
        format!("{baseurl}/{s}")
    }
}

#[cfg(test)]
mod assets_test;
