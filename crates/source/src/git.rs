//! Last commit per file, read from `git log` and cached by HEAD.
//!
//! `git log` output is a function of HEAD, so an equal HEAD means an equal
//! map. Builds between commits read the cache and skip the history walk.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

/// The last non-merge commit that touched one file. The loader copies it
/// onto the row as `git.commit`, `git.lastmod`, `git.author` and
/// `git.comment` when the site config has `metadata = ["git"]`.
#[derive(Clone, Debug)]
pub struct GitMeta {
    /// Full commit hash.
    pub commit: String,
    /// Committer date as `YYYY-MM-DD`. An amend or rebase moves it.
    pub date: String,
    /// Author name.
    pub author: String,
    /// First line of the commit message.
    pub subject: String,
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

// Cache file: the HEAD hash on line 1, then one line per path with the five
// fields split on 0x1f, the same separator the `git log` format uses.
fn read_cache(dir: &Path) -> Option<(String, HashMap<PathBuf, GitMeta>)> {
    let text = std::fs::read_to_string(cache_file(dir)).ok()?;
    let mut lines = text.lines();
    let head = lines.next()?.to_string();
    let mut map = HashMap::new();
    for line in lines {
        let mut f = line.split('\u{1f}');
        let (Some(rel), Some(commit), Some(date), Some(author), Some(subject)) =
            (f.next(), f.next(), f.next(), f.next(), f.next())
        else {
            continue;
        };
        map.insert(
            PathBuf::from(rel),
            GitMeta {
                commit: commit.into(),
                date: date.into(),
                author: author.into(),
                subject: subject.into(),
            },
        );
    }
    Some((head, map))
}

fn write_cache(dir: &Path, head: &str, map: &HashMap<PathBuf, GitMeta>) {
    let mut out = format!("{head}\n");
    for (rel, m) in map {
        let _ = writeln!(
            out,
            "{}\u{1f}{}\u{1f}{}\u{1f}{}\u{1f}{}",
            rel.display(),
            m.commit,
            m.date,
            m.author,
            m.subject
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
        let mut head = lines.next().unwrap_or_default().split('\u{1f}');
        let (Some(commit), Some(date), Some(author), Some(subject)) =
            (head.next(), head.next(), head.next(), head.next())
        else {
            continue;
        };
        let meta = GitMeta {
            commit: commit.to_string(),
            date: date.to_string(),
            author: author.to_string(),
            subject: subject.to_string(),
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
        assert_eq!(m[&PathBuf::from("a.md")].date, "2026-07-20");
        assert_eq!(m[&PathBuf::from("a.md")].commit, "h1");
        assert_eq!(m[&PathBuf::from("a.md")].subject, "fix a");
        assert_eq!(m[&PathBuf::from("b.md")].date, "2026-07-20");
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
                date: "2026-07-20".into(),
                author: "Ada".into(),
                subject: "fix a".into(),
            },
        );
        write_cache(&dir, "HEADSHA", &map);
        let (head, back) = read_cache(&dir).expect("the cache reads back");
        assert_eq!(head, "HEADSHA");
        assert_eq!(back[&PathBuf::from("a.md")].date, "2026-07-20");
        assert_eq!(back[&PathBuf::from("a.md")].subject, "fix a");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
