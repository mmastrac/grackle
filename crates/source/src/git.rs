use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Clone, Debug)]
pub(crate) struct GitMeta {
    pub commit: String,
    pub lastmod: String,
    pub author: String,
    pub comment: String,
}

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

pub(crate) fn last_commits_cached(root: &Path, cache_dir: &Path) -> HashMap<PathBuf, GitMeta> {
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

pub(crate) fn last_commits(root: &Path) -> HashMap<PathBuf, GitMeta> {
    if is_shallow(root) {
        eprintln!(
            "grackle: metadata = [\"git\"], but {} is a shallow clone; git \
             metadata omitted. Fetch full history to enable it.",
            root.display()
        );
        return HashMap::new();
    }
    let args = [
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
mod git_test;
