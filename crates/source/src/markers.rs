//! Defaults set by marker files. A file named under `[markers]` applies
//! its table to every row in its directory and below. Only the file's
//! name and location matter. The file's contents are never read.

use anyhow::{bail, Result};
use serde::Deserialize;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

/// Field name to default value.
pub type Defaults = BTreeMap<String, toml::Value>;

/// The defaults one marker name applies, as written under `[markers]`.
/// In the config cascade a site entry replaces the base entry of the same
/// name as a whole.
#[derive(Debug, Deserialize)]
#[serde(transparent)]
pub struct MarkerDef(pub Defaults);

/// Field key to the marker file that last set it, per directory.
type Writers = HashMap<PathBuf, BTreeMap<String, String>>;

/// Sorted by name, so the message reads the same whichever file the walk
/// reached first.
fn conflict(a: &str, av: &toml::Value, b: &str, bv: &toml::Value) -> String {
    let mut both = [(a, av), (b, bv)];
    both.sort_by(|x, y| x.0.cmp(y.0));
    format!(
        "{} says {}, {} says {}",
        both[0].0, both[0].1, both[1].0, both[1].1
    )
}

/// Defaults from marker files, keyed by directory.
#[derive(Debug, Default)]
pub struct Markers {
    by_dir: HashMap<PathBuf, Defaults>,
    names: Vec<String>,
    /// Number of marker files the scan matched.
    pub found: usize,
}

impl Markers {
    /// Walks `root` once and records every marker file named in `cfg`.
    /// Uses `walker_declarations` because `walk_tree` prunes dot names
    /// outside collection sources, and marker files are dot names.
    /// Returns an error when two marker files in one directory set one
    /// key to different values.
    pub fn scan(
        root: &Path,
        cfg: &BTreeMap<String, MarkerDef>,
        gitignore: bool,
        not: &crate::store::NotContent,
    ) -> Result<Self> {
        let mut m = Markers {
            names: cfg.keys().cloned().collect(),
            ..Default::default()
        };
        if cfg.is_empty() {
            return Ok(m);
        }
        let b = crate::store::walker_declarations(root, not, gitignore);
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

    /// Returns true when the file name of `path` is a configured marker
    /// name, in any directory.
    pub fn is_marker(&self, path: &Path) -> bool {
        path.file_name()
            .map(|n| self.names.iter().any(|m| m == &n.to_string_lossy()))
            .unwrap_or(false)
    }

    /// Returns the defaults for the file at `rel`, a path relative to the
    /// site root. Per key, the nearest directory wins. The lookup starts
    /// at the file's directory, so a directory path skips its own marker.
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
            if d.as_os_str().is_empty() {
                break;
            }
            dir = d.parent();
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn markers(dirs: &[(&str, &str, bool)]) -> Markers {
        let mut m = Markers {
            names: vec![".hidden".into(), ".noindex".into()],
            ..Default::default()
        };
        for (dir, key, val) in dirs {
            m.by_dir
                .entry(PathBuf::from(dir))
                .or_default()
                .insert(key.to_string(), toml::Value::Boolean(*val));
        }
        m
    }

    #[test]
    fn applies_to_the_directory_and_below() {
        let m = markers(&[("_posts/hidden", "hidden", true)]);
        let d = m.defaults_for(Path::new("_posts/hidden/2003-07-31-x.md"));
        assert_eq!(d.get("hidden").and_then(|v| v.as_bool()), Some(true));
        let d = m.defaults_for(Path::new("_posts/hidden/deep/er/x.md"));
        assert_eq!(d.get("hidden").and_then(|v| v.as_bool()), Some(true));
    }

    #[test]
    fn does_not_leak_to_siblings_or_parents() {
        let m = markers(&[("_posts/hidden", "hidden", true)]);
        assert!(m
            .defaults_for(Path::new("_posts/2003-07-31-x.md"))
            .is_empty());
        assert!(m.defaults_for(Path::new("_posts/other/x.md")).is_empty());
        assert!(m.defaults_for(Path::new("index.html")).is_empty());
    }

    #[test]
    fn nearest_marker_shadows_a_shallower_one() {
        let m = markers(&[("", "noindex", true), ("code/legacy", "noindex", false)]);
        let deep = m.defaults_for(Path::new("code/legacy/romtool/index.html"));
        assert_eq!(deep.get("noindex").and_then(|v| v.as_bool()), Some(false));
        let shallow = m.defaults_for(Path::new("code/other/index.html"));
        assert_eq!(shallow.get("noindex").and_then(|v| v.as_bool()), Some(true));
    }

    #[test]
    fn a_root_marker_reaches_everything() {
        let m = markers(&[("", "noindex", true)]);
        for p in ["index.html", "a/b/c/d.html", "_posts/2003/x.md"] {
            assert_eq!(
                m.defaults_for(Path::new(p))
                    .get("noindex")
                    .and_then(|v| v.as_bool()),
                Some(true),
                "{p}"
            );
        }
    }

    #[test]
    fn distinct_keys_from_different_depths_accumulate() {
        let m = markers(&[("a", "noindex", true), ("a/b", "hidden", true)]);
        let d = m.defaults_for(Path::new("a/b/x.md"));
        assert_eq!(d.get("noindex").and_then(|v| v.as_bool()), Some(true));
        assert_eq!(d.get("hidden").and_then(|v| v.as_bool()), Some(true));
    }

    fn payload(pairs: &[(&str, toml::Value)]) -> Defaults {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.clone()))
            .collect()
    }

    fn s(v: &str) -> toml::Value {
        toml::Value::String(v.into())
    }

    fn fold_all(dir: &str, files: &[(&str, Defaults)]) -> Result<Markers> {
        let mut m = Markers::default();
        let mut writers = Writers::new();
        for (name, defaults) in files {
            m.fold(Path::new(dir), name, defaults, &mut writers)?;
        }
        Ok(m)
    }

    #[test]
    fn two_markers_in_one_directory_with_disjoint_keys_compose() {
        let m = fold_all(
            "_posts/2003",
            &[
                (".hidden", payload(&[("hidden", true.into())])),
                (".noindex", payload(&[("noindex", true.into())])),
            ],
        )
        .expect("disjoint keys compose");
        let d = m.defaults_for(Path::new("_posts/2003/x.md"));
        assert_eq!(d.get("hidden").and_then(|v| v.as_bool()), Some(true));
        assert_eq!(d.get("noindex").and_then(|v| v.as_bool()), Some(true));
    }

    #[test]
    fn two_markers_in_one_directory_may_not_disagree_on_a_key() {
        let e = fold_all(
            "blog",
            &[
                (
                    ".draft",
                    payload(&[("draft", true.into()), ("theme", s("a"))]),
                ),
                (".featured", payload(&[("theme", s("b"))])),
            ],
        )
        .expect_err("same key, two files, one directory: nothing ranks them")
        .to_string();
        assert!(e.contains(".draft"), "{e}");
        assert!(e.contains(".featured"), "{e}");
        assert!(e.contains("\"theme\""), "{e}");
        assert!(e.contains("blog/"), "{e}");

        let flipped = fold_all(
            "blog",
            &[
                (".featured", payload(&[("theme", s("b"))])),
                (
                    ".draft",
                    payload(&[("draft", true.into()), ("theme", s("a"))]),
                ),
            ],
        )
        .expect_err("still a conflict the other way round")
        .to_string();
        assert!(
            flipped.starts_with(".draft says \"a\", .featured says \"b\""),
            "{flipped}"
        );
        assert!(
            e.starts_with(".draft says \"a\", .featured says \"b\""),
            "{e}"
        );
    }

    #[test]
    fn two_markers_agreeing_on_a_key_is_legal() {
        let m = fold_all(
            "archive",
            &[
                (".retired", payload(&[("noindex", true.into())])),
                (".noindex", payload(&[("noindex", true.into())])),
            ],
        )
        .expect("same key, same value, same directory either way round");
        let d = m.defaults_for(Path::new("archive/x.md"));
        assert_eq!(d.get("noindex").and_then(|v| v.as_bool()), Some(true));
    }

    #[test]
    fn the_same_key_at_two_levels_is_still_nearest_wins() {
        let mut m = Markers::default();
        let mut writers = Writers::new();
        m.fold(
            Path::new(""),
            ".noindex",
            &payload(&[("noindex", true.into())]),
            &mut writers,
        )
        .unwrap();
        m.fold(
            Path::new("code/legacy"),
            ".indexed",
            &payload(&[("noindex", false.into())]),
            &mut writers,
        )
        .expect("different directories are ranked by nearness");
        let d = m.defaults_for(Path::new("code/legacy/x.html"));
        assert_eq!(d.get("noindex").and_then(|v| v.as_bool()), Some(false));
    }

    #[test]
    fn recognises_marker_filenames() {
        let m = markers(&[]);
        assert!(m.is_marker(Path::new("a/b/.hidden")));
        assert!(m.is_marker(Path::new(".noindex")));
        assert!(!m.is_marker(Path::new("a/b/.hiddenish")));
        assert!(!m.is_marker(Path::new("index.html")));
    }

    #[test]
    fn no_markers_configured_is_a_cheap_noop() {
        let m = Markers::default();
        assert!(m.defaults_for(Path::new("a/b/c.md")).is_empty());
    }
}
