//! The loaded site: rows, the indexes built over them, routes, views and
//! load stats. `grackle export` serializes it. Every `#[serde(skip)]` field
//! is rebuilt from rows plus config, or is a load diagnostic.

use crate::{date_fields, Key, LoadStats, Relation, Route, Row, ViewRows};
use anyhow::{bail, Result};
use chrono::NaiveDate;
use grackle_db::{filter, Table};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;

#[derive(Debug, Default, Serialize)]
pub struct SiteDb {
    /// Every content row.
    pub rows: Table<Row>,
    /// Fields the site's schemas declare. The built-in row fields are in
    /// [`crate::row_schema`].
    #[serde(skip)]
    pub declared: filter::Schema,
    /// Unique `(date, slug)` -> row over the rows [`Self::insert_rows`]
    /// keeps, with date read from [`Self::primary_date_field`]. Its only
    /// reader is `grackle query stats`, so the collision error at load is
    /// what it is for.
    #[serde(skip)]
    pub by_key: HashMap<(Option<NaiveDate>, String), Key>,
    /// Slug -> rows, over the rows [`Self::insert_rows`] keeps.
    #[serde(skip)]
    pub by_slug: BTreeMap<String, Vec<Key>>,
    /// Declared list field -> one list item -> rows, over the rows
    /// [`Self::insert_rows`] keeps.
    #[serde(skip)]
    pub by_multi_key: BTreeMap<String, BTreeMap<String, Vec<Key>>>,
    /// Declared date field -> `YYYY-MM-DD` -> rows, over the rows
    /// [`Self::insert_rows`] keeps.
    #[serde(skip)]
    pub by_date_keys: BTreeMap<String, BTreeMap<String, Vec<Key>>>,
    /// Non-empty `Row::url` -> row. Two rows at one URL is the route
    /// collision error.
    #[serde(skip)]
    pub by_url: HashMap<String, Key>,
    /// `Row::strong_url` -> rows. The address hashes bytes alone, so two
    /// files with identical bytes share one.
    #[serde(skip)]
    pub by_strong: BTreeMap<String, Vec<Key>>,
    /// `Row::logical` -> its rendered rows, the pairing twins of a view's
    /// `content` path. A byte-copied file cannot be spliced, so it stays out.
    #[serde(skip)]
    pub by_logical: BTreeMap<String, Vec<Key>>,
    /// File name -> picture rows. Two pictures in different directories
    /// share a name.
    #[serde(skip)]
    pub by_name: BTreeMap<String, Vec<Key>>,
    /// Every published route.
    pub routes: Table<Route>,
    /// Views with no route of their own, by view name.
    pub views: BTreeMap<String, ViewRows>,
    /// Sorted directories holding a `.section` marker.
    pub sections: Vec<PathBuf>,
    /// Directories holding a `.style.scss`, outermost first then lexical.
    /// The site overlay compiles them in this order. The root entry ("")
    /// compiles unscoped, every other one under a `[data-scope]` selector.
    pub style_dirs: Vec<PathBuf>,
    /// Collection name -> its canonical rows, newest first. Its only reader
    /// is `grackle explain`.
    #[serde(skip)]
    pub adjacency: BTreeMap<String, Vec<Key>>,
    /// Collection name -> its compiled `[collections.*.relations]`.
    #[serde(skip)]
    pub relations: BTreeMap<String, Vec<Relation>>,
    /// Load warnings. Load prints each to stderr and keeps it here.
    #[serde(skip)]
    pub warnings: Vec<String>,
    /// The profile's forced fields, typed against the schema. Load applies
    /// them to the routes it has. Outputs generated later apply them from
    /// here.
    #[serde(skip)]
    pub forced_fields: BTreeMap<String, filter::Value>,
    /// Load timings and counts.
    pub stats: LoadStats,
}

impl SiteDb {
    /// Returns the alphabetically first declared date field.
    pub fn primary_date_field(&self) -> Option<&'static str> {
        date_fields(&self.declared).into_iter().next()
    }

    /// Returns the parsed [`Self::primary_date_field`] value of `p`.
    pub fn row_date(&self, p: &Row) -> Option<NaiveDate> {
        self.primary_date_field().and_then(|f| p.as_date(f))
    }

    /// Returns the row published at `url`.
    pub fn row_by_url(&self, url: &str) -> Option<&Row> {
        self.by_url.get(url).and_then(|k| self.rows.get(k))
    }

    /// Returns the row with key `key`.
    pub fn row(&self, key: &Key) -> Option<&Row> {
        self.rows.get(key)
    }

    /// Builds a db for tests: `by_url` only, with no collision checks.
    /// Every caller is a test in another crate, which is why this is pub.
    /// Production load goes through [`Self::insert_rows`].
    pub fn seed(rows: Vec<Row>) -> SiteDb {
        let mut rows = rows;
        for r in rows.iter_mut() {
            r.key = Key::new(r.rel.to_string_lossy());
        }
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

    /// Replaces the rows and rebuilds every index. Each row's key becomes
    /// its `rel` path, so a key the caller set is discarded.
    ///
    /// `by_key`, `by_slug`, `by_multi_key` and `by_date_keys` keep a row
    /// only when its collection is in `dated` and, with `pairing_keep`
    /// set to the pairing axis `(field, canonical value)`, only when the row
    /// holds the canonical value. Axis twins share a slug and would collide
    /// otherwise.
    ///
    /// `dated` names the collections with an owned source directory.
    /// `pictures` holds the keys of rows a sourceless collection's rule
    /// matched.
    ///
    /// Errors on a duplicate row key, on two rows at the same URL, or on two
    /// kept rows with the same `(date, slug)`. Each error names both paths.
    pub fn insert_rows(
        &mut self,
        mut rows: Vec<Row>,
        pairing_keep: Option<(&str, &str)>,
        dated: &HashSet<String>,
        pictures: &HashSet<Key>,
    ) -> Result<()> {
        for r in rows.iter_mut() {
            r.key = Key::new(r.rel.to_string_lossy());
        }
        self.by_name =
            rows.iter()
                .filter(|r| pictures.contains(&r.key))
                .fold(BTreeMap::new(), |mut m, r| {
                    let name = r
                        .rel
                        .file_name()
                        .map(|s| s.to_string_lossy().to_string())
                        .unwrap_or_default();
                    m.entry(name).or_insert_with(Vec::new).push(r.key.clone());
                    m
                });
        self.rows = Table::new(rows);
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

        let date_field = date_fields(&self.declared).into_iter().next();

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
                self.rows.multi_index(|p| {
                    if !keep(p) {
                        return Vec::new();
                    }
                    match filter::Row::field(p, field) {
                        filter::Value::List(_) => filter::Row::field(p, field).as_str_list(),
                        _ => Vec::new(),
                    }
                }),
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
