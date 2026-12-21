use crate::{date_fields, Key, LoadStats, Relation, Route, Row, ViewRows};
use anyhow::{bail, Result};
use chrono::NaiveDate;
use grackle_db::{filter, Table};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;

#[derive(Debug, Default, Serialize)]
pub struct SiteDb {
    pub rows: Table<Row>,
    #[serde(skip)]
    pub declared: filter::Schema,
    #[serde(skip)]
    pub by_key: HashMap<(Option<NaiveDate>, String), Key>,
    #[serde(skip)]
    pub by_slug: BTreeMap<String, Vec<Key>>,
    #[serde(skip)]
    pub by_multi_key: BTreeMap<String, BTreeMap<String, Vec<Key>>>,
    #[serde(skip)]
    pub by_date_keys: BTreeMap<String, BTreeMap<String, Vec<Key>>>,
    #[serde(skip)]
    pub by_url: HashMap<String, Key>,
    #[serde(skip)]
    pub by_strong: BTreeMap<String, Vec<Key>>,
    #[serde(skip)]
    pub by_logical: BTreeMap<String, Vec<Key>>,
    #[serde(skip)]
    pub by_name: BTreeMap<String, Vec<Key>>,
    pub routes: Table<Route>,
    pub views: BTreeMap<String, ViewRows>,
    pub sections: Vec<PathBuf>,
    pub style_dirs: Vec<PathBuf>,
    #[serde(skip)]
    pub adjacency: BTreeMap<String, Vec<Key>>,
    #[serde(skip)]
    pub relations: BTreeMap<String, Vec<Relation>>,
    #[serde(skip)]
    pub warnings: Vec<String>,
    #[serde(skip)]
    pub forced_fields: BTreeMap<String, filter::Value>,
    pub stats: LoadStats,
}

impl SiteDb {
    pub fn primary_date_field(&self) -> Option<&'static str> {
        date_fields(&self.declared).into_iter().next()
    }

    pub fn row_date(&self, p: &Row) -> Option<NaiveDate> {
        self.primary_date_field().and_then(|f| p.as_date(f))
    }

    pub fn row_by_url(&self, url: &str) -> Option<&Row> {
        self.by_url.get(url).and_then(|k| self.rows.get(k))
    }

    pub fn row(&self, key: &Key) -> Option<&Row> {
        self.rows.get(key)
    }

    pub fn seed(mut rows: Vec<Row>) -> SiteDb {
        key_by_rel(&mut rows);
        let mut db = SiteDb {
            rows: Table::new(rows),
            ..Default::default()
        };
        let urls: Vec<(String, Key)> = db
            .rows
            .iter()
            .filter(|r| !r.url.is_empty())
            .map(|r| (r.url.clone(), r.key.clone()))
            .collect();
        db.by_url.extend(urls);
        db
    }

    pub fn insert_rows(
        &mut self,
        mut rows: Vec<Row>,
        pairing_keep: Option<(&str, &str)>,
        dated: &HashSet<String>,
        pictures: &HashSet<Key>,
    ) -> Result<()> {
        key_by_rel(&mut rows);
        self.rows = Table::new(rows);
        self.by_name = self.rows.multi_index(|r| {
            pictures.contains(&r.key).then(|| {
                r.rel
                    .file_name()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_default()
            })
        });
        self.index_rows(pairing_keep, dated)
    }

    fn index_rows(
        &mut self,
        pairing_keep: Option<(&str, &str)>,
        dated: &HashSet<String>,
    ) -> Result<()> {
        let mut seen: HashMap<&Key, &Row> = HashMap::new();
        for p in self.rows.iter() {
            if let Some(prev) = seen.insert(&p.key, p) {
                bail!(
                    "duplicate row key {}:\n  {}\n  {}",
                    p.key,
                    prev.path.display(),
                    p.path.display()
                );
            }
        }

        let keep = |p: &Row| {
            dated.contains(&p.collection)
                && match pairing_keep {
                    Some((field, canon)) => p.string(field) == Some(canon),
                    None => true,
                }
        };

        let date_field = self.primary_date_field();

        let by_url = self
            .rows
            .unique_index(|p| (!p.url.is_empty()).then(|| p.url.clone()));
        let by_key = self.rows.unique_index(|p| {
            keep(p).then(|| {
                let d = date_field.and_then(|f| p.as_date(f));
                (d, p.slug.clone())
            })
        });
        let by_logical = self
            .rows
            .multi_index(|p| p.rendered.then(|| p.logical.clone()));
        let by_slug = self.rows.multi_index(|p| keep(p).then(|| p.slug.clone()));
        let mut by_multi_key = BTreeMap::new();
        for (field, ty) in &self.declared {
            if *ty != filter::Type::List {
                continue;
            }
            let field = *field;
            by_multi_key.insert(
                field.to_string(),
                self.rows
                    .multi_index(|p| if keep(p) { p.list(field) } else { Vec::new() }),
            );
        }
        let mut by_date_keys = BTreeMap::new();
        for field in date_fields(&self.declared) {
            by_date_keys.insert(
                field.to_string(),
                self.rows.multi_index(|p| {
                    if !keep(p) {
                        return None;
                    }
                    p.as_date(field).map(crate::iso_date)
                }),
            );
        }
        let by_strong = self.rows.multi_index(|p| p.strong_url.clone());

        self.by_strong = by_strong;
        self.by_logical = by_logical;
        self.by_slug = by_slug;
        self.by_multi_key = by_multi_key;
        self.by_date_keys = by_date_keys;
        self.by_url =
            by_url.map_err(|c| self.collision(&format!("route collision at {}:", c.key), c))?;
        self.by_key = by_key.map_err(|c| {
            let (day, slug) = &c.key;
            let day = day.map(|d| d.to_string()).unwrap_or("none".into());
            let field = date_field.unwrap_or("date");
            self.collision(
                &format!("duplicate ({field}, slug) key ({day}, {slug:?}):"),
                c,
            )
        })?;
        Ok(())
    }

    fn collision<K>(&self, what: &str, c: grackle_db::Collision<K>) -> anyhow::Error {
        let path = |k: &Key| {
            self.rows
                .get(k)
                .map(|r| r.path.display().to_string())
                .unwrap_or_else(|| k.to_string())
        };
        anyhow::anyhow!("{what}\n  {}\n  {}", path(&c.first), path(&c.second))
    }
}

fn key_by_rel(rows: &mut [Row]) {
    for r in rows {
        r.key = Key::new(r.rel.to_string_lossy());
    }
}
