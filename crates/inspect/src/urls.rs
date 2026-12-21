use anyhow::{Context, Result};
use std::collections::BTreeSet;
use std::path::Path;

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

pub fn exempt(url: &str, prefixes: &[String]) -> bool {
    prefixes.iter().any(|p| url.starts_with(p.as_str()))
}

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

pub struct Parity {
    pub missing: Vec<String>,
    pub extra: Vec<String>,
    pub shared: usize,
}

impl Parity {
    pub fn compare(ours: &BTreeSet<String>, reference: &BTreeSet<String>) -> Parity {
        Parity {
            missing: reference.difference(ours).cloned().collect(),
            extra: ours.difference(reference).cloned().collect(),
            shared: ours.intersection(reference).count(),
        }
    }

    pub fn ok(&self) -> bool {
        self.missing.is_empty()
    }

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
mod urls_test;
