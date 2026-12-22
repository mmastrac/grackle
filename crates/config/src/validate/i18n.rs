use anyhow::Result;

use super::knowns;
use crate::{Config, LocalizedStr, BASE};

type Labels<'a> = Vec<(String, &'a LocalizedStr)>;

/// The members a per-member map may name.
struct Members<'a> {
    axis_label: String,
    known: Vec<&'a str>,
    canonical: Option<&'a str>,
}

impl<'a> Members<'a> {
    fn new(cfg: &'a Config) -> Self {
        match cfg.pairing_axis() {
            Some((n, a)) => Members {
                axis_label: format!("[axes.{n}]"),
                known: a.values.iter().map(String::as_str).collect(),
                canonical: a.canonical(),
            },
            None => Members {
                axis_label: "[i18n]".into(),
                known: Vec::new(),
                canonical: None,
            },
        }
    }

    fn check(&self, what: &str, s: &LocalizedStr) -> Result<()> {
        let Members {
            axis_label, known, ..
        } = self;
        let LocalizedStr::PerMember(m) = s else {
            return Ok(());
        };
        let Some(canon) = self.canonical else {
            anyhow::bail!(
                "{what}: a per-member map needs a declared pairing axis \
                 ([i18n] axis → [axes.*]); use a bare string instead"
            );
        };
        for loc in m.keys() {
            if !known.contains(&loc.as_str()) {
                anyhow::bail!(
                    "{what}: declares member {loc:?}, which is not in \
                     {axis_label} values {known:?}"
                );
            }
        }
        if !m.contains_key(canon) {
            anyhow::bail!(
                "{what}: a per-member name must include the canonical \
                 member ({canon:?})"
            );
        }
        Ok(())
    }

    fn check_names(&self, cfg: &Config) -> Result<()> {
        let Members {
            axis_label, known, ..
        } = self;
        for loc in cfg.i18n.names.keys() {
            if !known.contains(&loc.as_str()) {
                anyhow::bail!(
                    "i18n.names: names member {loc:?}, which is not in \
                     {axis_label} values {known:?} — nothing would ever read it"
                );
            }
        }
        Ok(())
    }
}

impl Config {
    pub(super) fn check_i18n(&self) -> Result<()> {
        let members = Members::new(self);
        members.check_names(self)?;
        let mut labels = self.labels();
        for (what, s) in &labels {
            members.check(what, s)?;
        }
        self.check_strings(&members)?;
        labels.extend(self.relation_labels());
        let referenced = self.check_references(&labels)?;
        self.check_strings_used(&referenced)
    }

    fn labels(&self) -> Labels<'_> {
        let mut labelled = Labels::new();
        for (field, recs) in &self.records {
            for (id, t) in recs {
                if let Some(n) = &t.name {
                    labelled.push((format!("record {field}.{id}: name"), n));
                }
                if let Some(i) = &t.intro {
                    labelled.push((format!("record {field}.{id}: intro"), i));
                }
            }
        }
        for (name, v) in &self.views {
            if let Some(t) = &v.title {
                labelled.push((format!("view {name}: title"), t));
            }
            if let Some(c) = &v.crumb {
                labelled.push((format!("view {name}: crumb"), c));
            }
            if let Some(i) = &v.intro {
                labelled.push((format!("view {name}: intro"), i));
            }
        }
        labelled.push(("site.title".into(), &self.site.title));
        labelled
    }

    fn relation_labels(&self) -> Labels<'_> {
        let mut labels = Labels::new();
        for (cname, c) in &self.collections {
            for (rname, r) in &c.relations {
                if let Some(l) = &r.label {
                    labels.push((format!("collection {cname}: relation {rname} label"), l));
                }
            }
        }
        labels
    }

    fn check_strings(&self, members: &Members) -> Result<()> {
        for (key, s) in &self.i18n.strings {
            members.check(&format!("i18n.strings.{key}"), s)?;
            if s.reference().is_some() {
                anyhow::bail!(
                    "i18n.strings.{key}: a global string may not itself be a \
                     reference (no chains)"
                );
            }
        }
        for (tname, table) in &self.i18n.tables {
            for (index, s) in table.iter() {
                members.check(&format!("i18n.tables.{tname}.{index}"), s)?;
                if s.reference().is_some() {
                    anyhow::bail!(
                        "i18n.tables.{tname}.{index}: a table entry may not \
                         itself be a reference (no chains)"
                    );
                }
            }
        }
        Ok(())
    }

    /// Returns the string keys that the labels name.
    fn check_references<'a>(&self, labels: &Labels<'a>) -> Result<Vec<&'a str>> {
        let mut referenced = Vec::new();
        for (what, s) in labels {
            for name in s.table_names() {
                if !self.i18n.tables.contains_key(name) {
                    anyhow::bail!(
                        "{what}: table @{name}[…] names no table (knowns: {})",
                        knowns(self.i18n.tables.keys(), "(none)")
                    );
                }
            }
            let Some(key) = s.reference() else { continue };
            if !self.i18n.strings.contains_key(key) {
                anyhow::bail!(
                    "{what}: reference @{key} names no string (knowns: {})",
                    knowns(self.i18n.strings.keys(), "(none)")
                );
            }
            referenced.push(key);
        }
        Ok(referenced)
    }

    /// Views and unlabelled relations take their name as the key.
    fn check_strings_used(&self, referenced: &[&str]) -> Result<()> {
        let mut used: Vec<&str> = referenced.to_vec();
        used.extend(self.views.keys().map(String::as_str));
        for c in self.collections.values() {
            let unlabelled = c.relations.iter().filter(|(_, r)| r.label.is_none());
            used.extend(unlabelled.map(|(name, _)| name.as_str()));
        }
        let base_keys = base_string_keys();
        for key in self.i18n.strings.keys() {
            if !base_keys.contains(key) && !used.iter().any(|r| r == key) {
                anyhow::bail!(
                    "i18n.strings.{key}: unused string — nothing references \
                     @{key}, and it is not in the base vocabulary (a typo'd \
                     base key would look exactly like this)"
                );
            }
        }
        Ok(())
    }
}

fn base_string_keys() -> &'static std::collections::HashSet<String> {
    use std::collections::HashSet;
    use std::sync::OnceLock;
    static KEYS: OnceLock<HashSet<String>> = OnceLock::new();
    KEYS.get_or_init(|| {
        let base: toml::Table = toml::from_str(BASE).expect("base.toml parses");
        base.get("i18n")
            .and_then(|i| i.get("strings"))
            .and_then(|s| s.as_table())
            .map(|t| t.keys().cloned().collect())
            .unwrap_or_default()
    })
}
