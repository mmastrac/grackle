use anyhow::{bail, Result};
use serde::Deserialize;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

pub type Defaults = BTreeMap<String, toml::Value>;

#[derive(Debug, Deserialize)]
#[serde(transparent)]
pub struct MarkerDef(pub Defaults);

type Writers = HashMap<PathBuf, BTreeMap<String, String>>;

fn conflict(a: &str, av: &toml::Value, b: &str, bv: &toml::Value) -> String {
    let mut both = [(a, av), (b, bv)];
    both.sort_by(|x, y| x.0.cmp(y.0));
    format!(
        "{} says {}, {} says {}",
        both[0].0, both[0].1, both[1].0, both[1].1
    )
}

#[derive(Debug, Default)]
pub(crate) struct Markers {
    by_dir: HashMap<PathBuf, Defaults>,
    names: Vec<String>,
    pub found: usize,
}

impl Markers {
    pub fn scan(
        root: &Path,
        cfg: &BTreeMap<String, MarkerDef>,
        gitignore: bool,
        not_content: &crate::store::NotContent,
    ) -> Result<Self> {
        let mut m = Markers {
            names: cfg.keys().cloned().collect(),
            ..Default::default()
        };
        if cfg.is_empty() {
            return Ok(m);
        }
        let b = crate::store::walker_declarations(root, not_content, gitignore);
        let mut writers = Writers::new();
        for entry in b.build().filter_map(|e| e.ok()) {
            if !entry.file_type().is_some_and(|t| t.is_file()) {
                continue;
            }
            let name = entry.file_name().to_string_lossy().to_string();
            let Some(MarkerDef(defaults)) = cfg.get(&name) else {
                continue;
            };
            let Ok(rel) = entry.path().strip_prefix(root) else {
                continue;
            };
            let dir = rel.parent().unwrap_or(Path::new(""));
            m.fold(dir, &name, defaults, &mut writers)?;
            m.found += 1;
        }
        Ok(m)
    }

    fn fold(
        &mut self,
        dir: &Path,
        name: &str,
        defaults: &Defaults,
        writers: &mut Writers,
    ) -> Result<()> {
        let slot = self.by_dir.entry(dir.to_path_buf()).or_default();
        let wrote = writers.entry(dir.to_path_buf()).or_default();
        for (k, v) in defaults {
            if let (Some(prev), Some(prev_v)) = (wrote.get(k), slot.get(k)) {
                if prev_v != v {
                    let place = if dir.as_os_str().is_empty() {
                        "the site root".to_string()
                    } else {
                        format!("{}/", dir.display())
                    };
                    bail!(
                        "{} — two marker files in {place} set {k:?} and \
                         disagree. Nearest-wins ranks directory levels; two \
                         markers at one level have no order between them, so \
                         the winner would be whichever the tree walk reached \
                         last. Give them different keys, give them the same \
                         value, or move one.",
                        conflict(name, v, prev, prev_v)
                    );
                }
            }
            slot.insert(k.clone(), v.clone());
            wrote.insert(k.clone(), name.to_string());
        }
        Ok(())
    }

    pub fn is_marker(&self, path: &Path) -> bool {
        path.file_name()
            .map(|n| self.names.iter().any(|m| m == &n.to_string_lossy()))
            .unwrap_or(false)
    }

    pub fn defaults_for(&self, rel: &Path) -> Defaults {
        let mut out = Defaults::new();
        if self.by_dir.is_empty() {
            return out;
        }
        let mut dir = rel.parent();
        while let Some(d) = dir {
            if let Some(defs) = self.by_dir.get(d) {
                for (k, v) in defs {
                    out.entry(k.clone()).or_insert_with(|| v.clone());
                }
            }
            dir = d.parent();
        }
        out
    }
}

#[cfg(test)]
mod markers_test;
