use anyhow::{Context, Result};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use crate::store::FrontMatter;

const SUFFIX: &str = ".toml";

fn companion(path: &Path) -> Option<PathBuf> {
    let name = path.file_name()?.to_str()?;
    let stem = name.strip_suffix(SUFFIX)?;
    (!stem.is_empty()).then(|| path.with_file_name(stem))
}

pub(crate) struct Sidecar {
    pub path: PathBuf,
    pub front: FrontMatter,
    pub version: u64,
}

#[derive(Default)]
pub(crate) struct Sidecars {
    by_file: HashMap<PathBuf, Sidecar>,
    files: HashSet<PathBuf>,
    pub found: usize,
}

impl Sidecars {
    pub fn offer(&mut self, path: &Path, rel: &Path) -> Result<bool> {
        let (Some(abs), Some(companion)) = (companion(path), companion(rel)) else {
            return Ok(false);
        };
        if !abs.is_file() {
            return Ok(false);
        }
        let text =
            std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        let front: FrontMatter =
            toml::from_str(&text).with_context(|| format!("sidecar {}", rel.display()))?;
        let meta =
            std::fs::metadata(path).with_context(|| format!("reading {}", path.display()))?;
        self.files.insert(rel.to_path_buf());
        self.by_file.insert(
            companion,
            Sidecar {
                path: path.to_path_buf(),
                front,
                version: crate::store::version_of(&meta),
            },
        );
        self.found += 1;
        Ok(true)
    }

    pub fn get(&self, rel: &Path) -> Option<&Sidecar> {
        self.by_file.get(rel)
    }

    pub fn is_sidecar(&self, rel: &Path) -> bool {
        self.files.contains(rel)
    }
}

#[cfg(test)]
mod sidecar_test;
