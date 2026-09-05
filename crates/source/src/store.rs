//! File walks, front matter splitting, and the file version stamp.

use anyhow::{Context, Result};
use serde::Deserialize;
use std::path::{Path, PathBuf};

/// Front matter as one struct for every source form: a `---` YAML block, a
/// `+++` TOML block, and a TOML sidecar file.
#[derive(Debug, Default, Deserialize, Clone)]
pub struct FrontMatter {
    pub title: Option<String>,
    /// Slot the body is spliced into.
    pub slot: Option<String>,
    /// Route template for this row. When set, it replaces the rule's route.
    pub permalink: Option<String>,
    /// Position among siblings in a section tree. Unset sorts last.
    pub order: Option<i64>,
    /// Theme that renders this row.
    pub theme: Option<String>,
    /// Shell that wraps this row. `raw` emits the body with no shell.
    pub shell: Option<String>,
    /// Every key outside the named fields. Schema validation reads this map.
    /// A TOML source lands here too, since serde's `Value` types deserialize
    /// from any format.
    #[serde(flatten)]
    pub extra: std::collections::BTreeMap<String, serde_yaml_ng::Value>,
}

/// Reads a file and returns the text after its front matter block. If the
/// file has no block, this returns the whole file.
pub fn read_body(path: &Path) -> Result<String> {
    let text =
        std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    Ok(split_front_matter(&text).2.to_string())
}

/// Format a front matter fence selects: `---` for YAML, `+++` for TOML.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FmFmt {
    Yaml,
    Toml,
}

/// Splits `text` into the fence format, the front matter block, and the body.
///
/// The opening fence is [`opens_front_matter`]'s: a whole line at byte 0. The
/// closing fence must be a whole line equal to it, with an optional trailing
/// `\r`. If no closing fence is found, this returns `(None, "", text)`, which
/// [`opens_front_matter`] tells apart from a file that opened none.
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

// Equal versions mean an unchanged file. Nothing orders them. The rotate
// keeps the length clear of the nanosecond bits. A platform with no mtime
// makes `modified()` fail, and the version is then the length alone.
pub(crate) fn version_of(meta: &std::fs::Metadata) -> u64 {
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    mtime ^ meta.len().rotate_left(32)
}

/// Reports whether the file opens with a `---` or `+++` fence followed by a
/// newline. A file that cannot be opened, or is shorter than four bytes,
/// reports false.
pub fn peek_front_matter(path: &Path) -> bool {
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

/// Reports whether `text` opens with a fence line: `---` or `+++` then a
/// line break.
pub fn opens_front_matter(text: impl AsRef<[u8]>) -> bool {
    matches!(
        text.as_ref(),
        [b'-', b'-', b'-', b'\n' | b'\r', ..] | [b'+', b'+', b'+', b'\n' | b'\r', ..]
    )
}

/// One file found by `walk_tree`.
#[derive(Debug)]
pub struct TreeFile {
    pub path: PathBuf,
    pub rel: PathBuf,
    pub version: u64,
    pub size: u64,
    /// `walk_tree` leaves this false. The caller sets it with
    /// `peek_front_matter`.
    pub has_front_matter: bool,
}

/// Base walk for `walk_tree` and `walker_declarations`.
///
/// Ignore rules come from the site tree alone. The builder's global gitignore
/// and ignore files above `root` are not read. A `.gitignore` is honored in a
/// tree with no `.git` directory. Hidden names are yielded, since the skip of
/// `.` and `_` names belongs to the callers' filters.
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

/// Name of the theme directory at the site root. Files under it enter a walk
/// only when `[files] include` names them.
pub const THEMES: &str = "themes";

/// The `[files] exclude` and `include` globs every walk filters through. The
/// root is always kept, and `include` wins over `exclude`.
#[derive(Clone)]
pub struct NotContent {
    exclude: globset::GlobSet,
    include: globset::GlobSet,
}

impl NotContent {
    /// Builds the filter from compiled glob sets.
    pub fn new(exclude: globset::GlobSet, include: globset::GlobSet) -> NotContent {
        NotContent { exclude, include }
    }

    /// Keeps every path.
    pub fn none() -> NotContent {
        NotContent {
            exclude: globset::GlobSet::empty(),
            include: globset::GlobSet::empty(),
        }
    }

    /// Compiles glob strings into the filter. A bad glob is an error.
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

    /// Reports whether `include` names `rel`.
    pub fn included(&self, rel: &Path) -> bool {
        self.include.is_match(rel)
    }

    /// Reports whether `include` names the directory `rel` or its contents.
    /// A `dir/**` glob matches `dir/` and leaves `dir` unmatched, so `rel` is
    /// tried a second time with a trailing separator.
    pub fn included_dir(&self, rel: &Path) -> bool {
        self.include.is_match(rel) || self.include.is_match(rel.join(""))
    }

    /// Reports whether a file at `rel` enters the walk.
    pub fn keeps(&self, rel: &Path) -> bool {
        rel.as_os_str().is_empty() || self.include.is_match(rel) || !self.exclude.is_match(rel)
    }

    /// Reports whether a directory at `rel` is descended. Both sets are tried
    /// with a trailing separator as in `included_dir`, so `exclude = ["dir/**"]`
    /// prunes `dir` itself.
    pub fn keeps_dir(&self, rel: &Path) -> bool {
        let below = rel.join("");
        rel.as_os_str().is_empty()
            || self.include.is_match(rel)
            || self.include.is_match(&below)
            || !(self.exclude.is_match(rel) || self.exclude.is_match(&below))
    }
}

/// Walk that finds markers, `.schema.toml` files and sidecars. Every file is
/// yielded, dotfiles included, since the declarations are dotfiles. `exclude`
/// prunes directories only. The root `themes` directory is entered only when
/// `include` names it.
pub fn walker_declarations(root: &Path, not: &NotContent, gitignore: bool) -> ignore::WalkBuilder {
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

// A declared collection `source` may sit under a `.` or `_` name. Both
// directions matter: the walk must enter `_a` to reach a source at
// `_a/_b`, and everything under a source is content.
fn punches_through(rel: &Path, sources: &[PathBuf]) -> bool {
    sources
        .iter()
        .any(|s| rel.starts_with(s) || s.starts_with(rel))
}

/// Walks the content tree and returns every file, sorted by path.
///
/// A name starting with `.` or `_` is skipped unless `include` names it or a
/// path in `sources` is at or under it. Directories pass through `keeps`, so
/// the walk still enters an excluded subtree and an `include` naming one file
/// under it finds that file. A walk error is returned.
pub fn walk_tree(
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
mod tests {
    use super::*;

    fn not_content(exclude: &[&str], include: &[&str]) -> NotContent {
        NotContent::from_globs(exclude, include).unwrap()
    }

    #[test]
    fn an_excluded_subtree_is_pruned_at_its_own_root() {
        let not = not_content(&["embedded/**"], &[]);
        assert!(not.keeps(Path::new("embedded")));
        assert!(!not.keeps_dir(Path::new("embedded")));
        assert!(!not.keeps_dir(Path::new("embedded/books")));
        assert!(not.keeps_dir(Path::new("books")));
        assert!(not.keeps_dir(Path::new("")));
    }

    #[test]
    fn a_file_shaped_pattern_still_does_not_prune_a_directory() {
        let not = not_content(&["*.toml", "Gemfile*", "*.sh"], &[]);
        assert!(not.keeps_dir(Path::new("posts")));
        assert!(not.keeps_dir(Path::new("posts/2026")));
        assert!(!not.keeps(Path::new("posts/thing.toml")));
    }

    #[test]
    fn include_re_adds_at_the_same_granularity() {
        let not = not_content(&["vendor/**"], &["vendor/**"]);
        assert!(not.keeps_dir(Path::new("vendor")));
        assert!(not.keeps_dir(Path::new("vendor/keep")));
    }

    #[test]
    fn the_positional_hatch_is_asked_of_the_directory() {
        let not = not_content(&[], &["themes/**"]);
        assert!(!not.included(Path::new("themes")));
        assert!(not.included_dir(Path::new("themes")));
        let not = not_content(&[], &["*.toml"]);
        assert!(!not.included_dir(Path::new("themes")));
    }

    #[test]
    fn the_punch_through_names_whole_components_in_both_directions() {
        let sources = vec![PathBuf::from("_drafts"), PathBuf::from("_a/_b")];
        assert!(punches_through(Path::new("_drafts"), &sources));
        assert!(punches_through(Path::new("_drafts/caret/x.md"), &sources));
        assert!(!punches_through(Path::new("_drafts_temp"), &sources));
        assert!(!punches_through(Path::new("_drafts_temp/x.md"), &sources));
        assert!(punches_through(Path::new("_a"), &sources));
        assert!(punches_through(Path::new("_a/_b/x.md"), &sources));
        assert!(!punches_through(Path::new("_a2"), &sources));
        assert!(!punches_through(Path::new("_posts"), &[]));
    }

    #[test]
    fn splits_front_matter() {
        let (fmt, yaml, body) = split_front_matter("---\ntitle: x\n---\nhello\n");
        assert_eq!(fmt, Some(FmFmt::Yaml));
        assert_eq!(yaml, "title: x\n");
        assert_eq!(body, "hello\n");
    }

    #[test]
    fn splits_toml_front_matter() {
        let (fmt, toml, body) = split_front_matter("+++\ntitle = \"x\"\n+++\nhello\n");
        assert_eq!(fmt, Some(FmFmt::Toml));
        assert_eq!(toml, "title = \"x\"\n");
        assert_eq!(body, "hello\n");
    }

    /// `----` opened a block, so a later `---` line ate the text between.
    #[test]
    fn four_dashes_open_no_block() {
        let text = "----\nnot front matter\n---\nhello\n";
        let (fmt, block, body) = split_front_matter(text);
        assert_eq!(fmt, None);
        assert_eq!(block, "");
        assert_eq!(body, text);
        assert!(!opens_front_matter(text));
    }

    #[test]
    fn a_toml_block_needs_a_toml_close() {
        let (fmt, block, body) = split_front_matter("+++\ntitle = \"x\"\n---\nhello\n");
        assert_eq!(fmt, None);
        assert_eq!(block, "");
        assert_eq!(body, "+++\ntitle = \"x\"\n---\nhello\n");
    }

    #[test]
    fn handles_no_front_matter() {
        let (fmt, block, body) = split_front_matter("just text");
        assert_eq!(fmt, None);
        assert_eq!(block, "");
        assert_eq!(body, "just text");
    }

    #[test]
    fn body_containing_hr_is_not_a_terminator() {
        let (fmt, yaml, body) = split_front_matter("---\na: 1\n---\nx\n\n---\n\ny\n");
        assert_eq!(fmt, Some(FmFmt::Yaml));
        assert_eq!(yaml, "a: 1\n");
        assert_eq!(body, "x\n\n---\n\ny\n");
    }
}
