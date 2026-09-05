//! URL parity between a build and a directory holding a reference build.
//!
//! A reference URL the build lacks fails the `urls` command. A URL only the
//! build publishes is printed and passes.

use anyhow::{Context, Result};
use std::collections::BTreeSet;
use std::path::Path;

/// Inverse of `pipeline::out_path`, so reference URLs take the same form as
/// `SiteOutput` keys.
fn url_of(rel: &Path) -> Option<String> {
    let s = rel.to_str()?.replace('\\', "/");
    if s.starts_with('.') || s.contains("/.") {
        return None;
    }
    Some(match s.strip_suffix("index.html") {
        Some(dir) => format!("/{dir}"),
        None => format!("/{s}"),
    })
}

/// Returns true if `url` starts with any of `prefixes`.
pub fn exempt(url: &str, prefixes: &[String]) -> bool {
    prefixes.iter().any(|p| url.starts_with(p.as_str()))
}

/// Filters `urls` to the ones the comparison counts. Exempt prefixes and
/// dotfile basenames drop. Both sides pass through here, so a dotfile or an
/// exempt URL counts the same on each.
pub fn parity_set<I: IntoIterator<Item = String>>(
    urls: I,
    exempt_prefixes: &[String],
) -> BTreeSet<String> {
    urls.into_iter()
        .filter(|u| {
            !exempt(u, exempt_prefixes) && !u.rsplit('/').next().is_some_and(|f| f.starts_with('.'))
        })
        .collect()
}

/// Returns every URL a server would answer from the built output under `root`.
///
/// Unreadable entries and non-UTF-8 paths are skipped.
pub fn urls_in_dir(root: &Path) -> Result<BTreeSet<String>> {
    let mut out = BTreeSet::new();
    for e in walkdir::WalkDir::new(root)
        .into_iter()
        .filter_map(|e| e.ok())
    {
        if !e.file_type().is_file() {
            continue;
        }
        let rel = e
            .path()
            .strip_prefix(root)
            .with_context(|| format!("{} is not under {}", e.path().display(), root.display()))?;
        if let Some(u) = url_of(rel) {
            out.insert(u);
        }
    }
    Ok(out)
}

/// The result of comparing a build's URL set against a reference set.
pub struct Parity {
    /// URLs in the reference that the build lacks.
    pub missing: Vec<String>,
    /// URLs the build publishes that the reference lacks.
    pub extra: Vec<String>,
    /// Count of URLs in both.
    pub shared: usize,
}

impl Parity {
    /// Splits `ours` and `reference` into missing, extra and shared.
    pub fn compare(ours: &BTreeSet<String>, reference: &BTreeSet<String>) -> Parity {
        Parity {
            missing: reference.difference(ours).cloned().collect(),
            extra: ours.difference(reference).cloned().collect(),
            shared: ours.intersection(reference).count(),
        }
    }

    /// Returns true if `missing` is empty. `extra` has no effect on the result.
    pub fn ok(&self) -> bool {
        self.missing.is_empty()
    }

    /// Prints the counts and up to `limit` URLs from each list to stdout.
    pub fn report(&self, limit: usize) {
        println!("  shared    {}", self.shared);
        print_capped(
            "missing",
            "in the reference, not in ours",
            &self.missing,
            limit,
        );
        print_capped("extra", "ours, not in the reference", &self.extra, limit);
    }
}

fn print_capped(label: &str, note: &str, items: &[String], limit: usize) {
    println!("  {label:<9} {} ({note})", items.len());
    for u in items.iter().take(limit) {
        println!("              {u}");
    }
    if items.len() > limit {
        println!("              … and {} more", items.len() - limit);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(v: &[&str]) -> BTreeSet<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn an_index_is_its_directory() {
        assert_eq!(
            url_of(Path::new("blog/2022/index.html")).unwrap(),
            "/blog/2022/"
        );
        assert_eq!(url_of(Path::new("index.html")).unwrap(), "/");
        assert_eq!(url_of(Path::new("atom.xml")).unwrap(), "/atom.xml");
        assert_eq!(
            url_of(Path::new("code/legacy/nnet/nnet")).unwrap(),
            "/code/legacy/nnet/nnet"
        );
    }

    #[test]
    fn dotfiles_are_not_urls() {
        assert!(url_of(Path::new(".htaccess")).is_none());
        assert!(url_of(Path::new("_thumbs/.htaccess")).is_none());
    }

    #[test]
    fn derived_assets_are_exempt_on_both_sides() {
        let ex = vec!["/static/".to_string(), "/_thumbs/".to_string()];
        let ours = parity_set(["/a/".to_string(), "/static/abc.jpg".to_string()], &ex);
        let reference = parity_set(["/a/".to_string(), "/_thumbs/def-600-600".to_string()], &ex);
        let p = Parity::compare(&ours, &reference);
        assert!(
            p.missing.is_empty() && p.extra.is_empty(),
            "thumbs leaked into parity"
        );
        assert_eq!(p.shared, 1);
    }

    #[test]
    fn dotfiles_drop_from_both_sides() {
        let s = parity_set(["/.htaccess".to_string(), "/a/".to_string()], &[]);
        assert_eq!(s, set(&["/a/"]));
    }

    #[test]
    fn missing_fails_and_extra_does_not() {
        let reference = set(&["/a/", "/b/"]);

        let dropped = Parity::compare(&set(&["/a/"]), &reference);
        assert_eq!(dropped.missing, vec!["/b/"]);
        assert!(!dropped.ok(), "a dropped URL must fail the check");

        let added = Parity::compare(&set(&["/a/", "/b/", "/c/"]), &reference);
        assert_eq!(added.extra, vec!["/c/"]);
        assert!(added.ok(), "new content must pass the check");
        assert_eq!(added.shared, 2);
    }
}
