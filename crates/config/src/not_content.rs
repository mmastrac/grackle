use anyhow::{Context, Result};
use globset::{Glob, GlobSet, GlobSetBuilder};
use std::path::Path;

use crate::Config;

pub const THEMES: &str = "themes";

#[derive(Clone)]
pub struct NotContent {
    exclude: globset::GlobSet,
    pub include: globset::GlobSet,
}

impl NotContent {
    pub fn new(exclude: globset::GlobSet, include: globset::GlobSet) -> NotContent {
        NotContent { exclude, include }
    }

    pub fn none() -> NotContent {
        NotContent {
            exclude: globset::GlobSet::empty(),
            include: globset::GlobSet::empty(),
        }
    }

    pub fn from_globs(exclude: &[&str], include: &[&str]) -> Result<NotContent> {
        fn set(pats: &[&str]) -> Result<globset::GlobSet> {
            let mut b = globset::GlobSetBuilder::new();
            for p in pats {
                b.add(globset::Glob::new(p).with_context(|| format!("bad glob {p:?}"))?);
            }
            Ok(b.build()?)
        }
        Ok(NotContent {
            exclude: set(exclude)?,
            include: set(include)?,
        })
    }

    pub fn included(&self, rel: &Path) -> bool {
        self.include.is_match(rel)
    }

    pub fn included_dir(&self, rel: &Path) -> bool {
        self.include.is_match(rel) || self.include.is_match(rel.join(""))
    }

    pub fn keeps(&self, rel: &Path) -> bool {
        rel.as_os_str().is_empty() || self.include.is_match(rel) || !self.exclude.is_match(rel)
    }

    pub fn keeps_dir(&self, rel: &Path) -> bool {
        let below = rel.join("");
        rel.as_os_str().is_empty()
            || self.include.is_match(rel)
            || self.include.is_match(&below)
            || !(self.exclude.is_match(rel) || self.exclude.is_match(&below))
    }
}

fn build_globset<S: AsRef<str>>(pats: &[S]) -> Result<GlobSet> {
    let mut b = GlobSetBuilder::new();
    for p in pats {
        let p = p.as_ref();
        b.add(Glob::new(p).with_context(|| format!("bad glob {p:?}"))?);
    }
    Ok(b.build()?)
}

impl Config {
    pub fn not_content(&self) -> Result<NotContent> {
        self.files.check()?;
        Ok(NotContent::new(
            build_globset(&self.files.exclude_globs())?,
            build_globset(&self.files.include)?,
        ))
    }
}
