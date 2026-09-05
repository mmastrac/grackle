//! Last commit per file, read from `git log` and cached by HEAD.
//!
//! `git log` output is a function of HEAD, so an equal HEAD means an equal
//! map. Builds between commits read the cache and skip the history walk.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The last non-merge commit that touched one file. The loader copies each
/// field onto the row as `git.<field>` when the site config has
/// `metadata = ["git"]`.
#[derive(Clone, Debug)]
pub struct GitMeta {
    /// Full commit hash.
    pub commit: String,
    /// Committer date as `YYYY-MM-DD`. An amend or rebase moves it.
    pub lastmod: String,
    /// Author name.
    pub author: String,
    /// First line of the commit message.
    pub comment: String,
}

/// Field separator in the cache file and in the `git log` format (`%x1f`).
const SEP: char = '\u{1f}';

impl GitMeta {
    fn from_fields<'a>(mut f: impl Iterator<Item = &'a str>) -> Option<GitMeta> {
        Some(GitMeta {
            commit: f.next()?.into(),
            lastmod: f.next()?.into(),
            author: f.next()?.into(),
            comment: f.next()?.into(),
        })
    }

    fn fields(&self) -> [&str; 4] {
        [&self.commit, &self.lastmod, &self.author, &self.comment]
    }
}

/// Returns [`last_commits`] for `root`, reading `cache_dir/git.txt` when the
/// HEAD recorded there matches the current one. If `root` has no HEAD, this
/// runs `git log` and writes no cache.
pub fn last_commits_cached(root: &Path, cache_dir: &Path) -> HashMap<PathBuf, GitMeta> {
    let Some(head) = head(root) else {
        return last_commits(root);
    };
    if let Some((cached_head, map)) = read_cache(cache_dir) {
        if cached_head == head {
            return map;
        }
    }
    let map = last_commits(root);
    write_cache(cache_dir, &head, &map);
    map
}

fn head(root: &Path) -> Option<String> {
    run(root, &["rev-parse", "HEAD"])
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn cache_file(dir: &Path) -> PathBuf {
    dir.join("git.txt")
}

// Cache file: the HEAD hash on line 1, then one line per path: the path and
// the `GitMeta` fields, split on `SEP`.
fn read_cache(dir: &Path) -> Option<(String, HashMap<PathBuf, GitMeta>)> {
    let text = std::fs::read_to_string(cache_file(dir)).ok()?;
    let mut lines = text.lines();
    let head = lines.next()?.to_string();
    let mut map = HashMap::new();
    for line in lines {
        let mut f = line.split(SEP);
        let (Some(rel), Some(meta)) = (f.next(), GitMeta::from_fields(&mut f)) else {
            continue;
        };
        map.insert(PathBuf::from(rel), meta);
    }
    Some((head, map))
}

fn write_cache(dir: &Path, head: &str, map: &HashMap<PathBuf, GitMeta>) {
    let mut out = format!("{head}\n");
    for (rel, m) in map {
        let _ = writeln!(
            out,
            "{}{SEP}{}",
            rel.display(),
            m.fields().join(&SEP.to_string())
        );
    }
    let _ = std::fs::create_dir_all(dir);
    let _ = std::fs::write(cache_file(dir), out);
}

/// Runs `git log` under `root` and returns the last non-merge commit for each
/// path, keyed relative to `root`. If git is missing or `root` is outside a
/// repository, this returns an empty map.
///
/// A shallow clone also returns an empty map, with a warning on stderr. Its
/// boundary commit has no parent, so `git log` reports it as the commit that
/// added every file present there, and older files would get its date.
pub fn last_commits(root: &Path) -> HashMap<PathBuf, GitMeta> {
    if is_shallow(root) {
        eprintln!(
            "grackle: metadata = [\"git\"], but {} is a shallow clone; git \
             metadata omitted. Fetch full history to enable it.",
            root.display()
        );
        return HashMap::new();
    }
    // `--relative` drops commits outside `root` and prints paths relative to
    // it, which is how `row.rel` is keyed. `root` may sit below the repository
    // root.
    let args = [
        // `--name-only` octal-quotes a non-ASCII path without this.
        "-c",
        "core.quotePath=false",
        "log",
        "--no-merges",
        "--name-only",
        "--relative",
        "--format=%x1e%H%x1f%cs%x1f%an%x1f%s",
    ];
    run(root, &args).map(|out| parse(&out)).unwrap_or_default()
}

// `git log` lists newest first, so the first record naming a path is its
// last commit. `or_insert_with` keeps that one.
fn parse(out: &str) -> HashMap<PathBuf, GitMeta> {
    let mut map = HashMap::new();
    for rec in out.split('\u{1e}') {
        let mut lines = rec.split('\n');
        let Some(meta) = GitMeta::from_fields(lines.next().unwrap_or_default().split(SEP)) else {
            continue;
        };
        for f in lines {
            let f = f.trim();
            if !f.is_empty() {
                map.entry(PathBuf::from(f)).or_insert_with(|| meta.clone());
            }
        }
    }
    map
}

fn is_shallow(root: &Path) -> bool {
    run(root, &["rev-parse", "--is-shallow-repository"]).is_some_and(|s| s.trim() == "true")
}

fn run(root: &Path, args: &[&str]) -> Option<String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn newest_commit_per_path_wins() {
        let out = "\u{1e}h1\u{1f}2026-07-20\u{1f}Ada\u{1f}fix a\n\
                   a.md\nb.md\n\n\
                   \u{1e}h0\u{1f}2026-01-01\u{1f}Ada\u{1f}add a\n\
                   a.md\n";
        let m = parse(out);
        assert_eq!(m.len(), 2);
        assert_eq!(m[&PathBuf::from("a.md")].lastmod, "2026-07-20");
        assert_eq!(m[&PathBuf::from("a.md")].commit, "h1");
        assert_eq!(m[&PathBuf::from("a.md")].comment, "fix a");
        assert_eq!(m[&PathBuf::from("b.md")].lastmod, "2026-07-20");
    }

    /// A quoted path never matched `row.rel`, so those rows had no `git.*`.
    #[test]
    fn a_non_ascii_path_keys_the_map() {
        let dir = std::env::temp_dir().join("grackle-git-non-ascii");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let git = |args: &[&str]| {
            Command::new("git")
                .arg("-C")
                .arg(&dir)
                .args(args)
                .output()
                .map(|o| o.status.success())
                .unwrap_or(false)
        };
        if !git(&["init", "-q", "."]) {
            return;
        }
        assert!(git(&["config", "user.email", "t@t"]));
        assert!(git(&["config", "user.name", "t"]));
        std::fs::write(dir.join("café.md"), "x").unwrap();
        assert!(git(&["add", "-A"]));
        assert!(git(&["commit", "-qm", "one"]));
        let m = last_commits(&dir);
        assert!(m.contains_key(&PathBuf::from("café.md")), "{m:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn empty_output_is_empty_map() {
        assert!(parse("").is_empty());
    }

    #[test]
    fn cache_round_trips() {
        let dir = std::env::temp_dir().join("grackle-git-cache-round-trip");
        let _ = std::fs::remove_dir_all(&dir);
        let mut map = HashMap::new();
        map.insert(
            PathBuf::from("a.md"),
            GitMeta {
                commit: "h1".into(),
                lastmod: "2026-07-20".into(),
                author: "Ada".into(),
                comment: "fix a".into(),
            },
        );
        write_cache(&dir, "HEADSHA", &map);
        let (head, back) = read_cache(&dir).expect("the cache reads back");
        assert_eq!(head, "HEADSHA");
        assert_eq!(back[&PathBuf::from("a.md")].lastmod, "2026-07-20");
        assert_eq!(back[&PathBuf::from("a.md")].comment, "fix a");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
