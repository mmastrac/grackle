use anyhow::{Context, Result};
use serde::Deserialize;
use std::path::{Path, PathBuf};

#[derive(Debug, Default, Deserialize, Clone)]
pub(crate) struct FrontMatter {
    pub title: Option<String>,
    pub slot: Option<String>,
    pub permalink: Option<String>,
    pub order: Option<i64>,
    pub theme: Option<String>,
    pub shell: Option<String>,
    #[serde(flatten)]
    pub extra: std::collections::BTreeMap<String, serde_yaml_ng::Value>,
}

pub fn read_body(path: &Path) -> Result<String> {
    let text =
        std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    Ok(split_front_matter(&text).2.to_string())
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FmFmt {
    Yaml,
    Toml,
}

pub fn split_front_matter(text: &str) -> (Option<FmFmt>, &str, &str) {
    if !opens_front_matter(text) {
        return (None, "", text);
    }
    let (fence, fmt) = match text.as_bytes()[0] {
        b'-' => ("---", FmFmt::Yaml),
        _ => ("+++", FmFmt::Toml),
    };
    let rest = &text[fence.len()..];
    let rest = rest.strip_prefix('\n').unwrap_or(rest);
    let mut offset = 0usize;
    for line in rest.split_inclusive('\n') {
        let trimmed = line.trim_end_matches(['\n', '\r']);
        if trimmed == fence {
            let block = &rest[..offset];
            let body = &rest[offset + line.len()..];
            return (Some(fmt), block, body);
        }
        offset += line.len();
    }
    (None, "", text)
}

pub(crate) fn version_of(meta: &std::fs::Metadata) -> u64 {
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    mtime ^ meta.len().rotate_left(32)
}

pub(crate) fn peek_front_matter(path: &Path) -> bool {
    use std::io::Read;
    let Ok(mut f) = std::fs::File::open(path) else {
        return false;
    };
    let mut buf = [0u8; 4];
    match f.read(&mut buf) {
        Ok(n) if n >= 4 => opens_front_matter(buf),
        _ => false,
    }
}

pub(crate) fn opens_front_matter(text: impl AsRef<[u8]>) -> bool {
    matches!(
        text.as_ref(),
        [b'-', b'-', b'-', b'\n' | b'\r', ..] | [b'+', b'+', b'+', b'\n' | b'\r', ..]
    )
}

#[derive(Debug)]
pub(crate) struct TreeFile {
    pub path: PathBuf,
    pub rel: PathBuf,
    pub version: u64,
    pub size: u64,
    pub has_front_matter: bool,
}

fn walker(root: &Path, gitignore: bool) -> ignore::WalkBuilder {
    let mut b = ignore::WalkBuilder::new(root);
    b.hidden(false)
        .git_ignore(gitignore)
        .git_exclude(gitignore)
        .git_global(false)
        .parents(false)
        .require_git(false)
        .follow_links(false);
    b
}

fn is_git_dir(e: &ignore::DirEntry) -> bool {
    e.file_type().is_some_and(|t| t.is_dir()) && e.file_name() == ".git"
}

pub const THEMES: &str = "themes";

#[derive(Clone)]
pub struct NotContent {
    exclude: globset::GlobSet,
    include: globset::GlobSet,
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

pub(crate) fn walker_declarations(
    root: &Path,
    not: &NotContent,
    gitignore: bool,
) -> ignore::WalkBuilder {
    let root_owned = root.to_path_buf();
    let not = not.clone();
    let mut b = walker(root, gitignore);
    b.filter_entry(move |e| {
        if is_git_dir(e) {
            return false;
        }
        if !e.file_type().is_some_and(|t| t.is_dir()) {
            return true;
        }
        match e.path().strip_prefix(&root_owned) {
            Ok(rel) if rel == Path::new(THEMES) && !not.included_dir(rel) => false,
            Ok(rel) => not.keeps_dir(rel),
            Err(_) => true,
        }
    });
    b
}

fn punches_through(rel: &Path, sources: &[PathBuf]) -> bool {
    sources
        .iter()
        .any(|s| rel.starts_with(s) || s.starts_with(rel))
}

pub(crate) fn walk_tree(
    root: &Path,
    not: &NotContent,
    gitignore: bool,
    sources: &[PathBuf],
) -> Result<Vec<TreeFile>> {
    let mut out = Vec::new();
    let root_owned = root.to_path_buf();
    let owned = not.clone();
    let sources = sources.to_vec();

    let mut b = walker(root, gitignore);
    b.filter_entry(move |e| {
        if is_git_dir(e) {
            return false;
        }
        let Ok(rel) = e.path().strip_prefix(&root_owned) else {
            return true;
        };
        if rel.as_os_str().is_empty() || owned.include.is_match(rel) {
            return true;
        }
        let name = e.file_name().to_string_lossy();
        if (name.starts_with('.') || name.starts_with('_')) && !punches_through(rel, &sources) {
            return false;
        }
        owned.keeps(rel)
    });

    for entry in b.build() {
        let entry = entry?;
        if !entry.file_type().is_some_and(|t| t.is_file()) {
            continue;
        }
        let rel = match entry.path().strip_prefix(root) {
            Ok(r) => r.to_path_buf(),
            Err(_) => continue,
        };
        let meta = entry.metadata()?;
        out.push(TreeFile {
            has_front_matter: false,
            path: entry.path().to_path_buf(),
            rel,
            version: version_of(&meta),
            size: meta.len(),
        });
    }
    out.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(out)
}

#[cfg(test)]
mod store_test;
