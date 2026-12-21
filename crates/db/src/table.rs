use std::collections::{BTreeMap, HashMap};
use std::hash::Hash;
use std::ops::Deref;

use serde::Serialize;

use crate::filter::{Filter, Row};
use crate::index::{self, Collision};
use crate::key::{Key, Keyed};
use crate::view::View;

#[derive(Debug, Serialize)]
#[serde(transparent)]
pub struct Table<R> {
    rows: Vec<R>,
    #[serde(skip)]
    at: HashMap<Key, usize>,
}

impl<R: Keyed> Table<R> {
    pub fn new(rows: Vec<R>) -> Table<R> {
        let mut t = Table {
            rows,
            at: HashMap::new(),
        };
        t.reindex();
        t
    }

    pub fn push(&mut self, row: R) {
        self.at.insert(row.key().clone(), self.rows.len());
        self.rows.push(row);
    }

    pub fn extend(&mut self, rows: impl IntoIterator<Item = R>) {
        for r in rows {
            self.push(r);
        }
    }

    pub fn retain(&mut self, f: impl FnMut(&R) -> bool) {
        self.rows.retain(f);
        self.reindex();
    }

    pub fn sort_by(&mut self, cmp: impl FnMut(&R, &R) -> std::cmp::Ordering) {
        self.rows.sort_by(cmp);
        self.reindex();
    }

    fn reindex(&mut self) {
        self.at.clear();
        self.at.reserve(self.rows.len());
        for (i, r) in self.rows.iter().enumerate() {
            self.at.insert(r.key().clone(), i);
        }
    }

    pub fn get(&self, key: &Key) -> Option<&R> {
        self.at.get(key).map(|&i| &self.rows[i])
    }

    pub fn get_mut(&mut self, key: &Key) -> Option<&mut R> {
        let i = *self.at.get(key)?;
        Some(&mut self.rows[i])
    }

    pub fn iter_mut(&mut self) -> std::slice::IterMut<'_, R> {
        self.rows.iter_mut()
    }

    pub fn unique_index<K: Eq + Hash + Clone>(
        &self,
        key: impl Fn(&R) -> Option<K>,
    ) -> Result<HashMap<K, Key>, Collision<K>> {
        index::unique(&self.rows, key)
    }

    pub fn multi_index<K: Ord, I: IntoIterator<Item = K>>(
        &self,
        keys: impl Fn(&R) -> I,
    ) -> BTreeMap<K, Vec<Key>> {
        index::multi(&self.rows, keys)
    }
}

impl<R: Row + Keyed> Table<R> {
    pub fn matching<'a>(&'a self, f: &'a Filter) -> impl Iterator<Item = &'a R> {
        self.rows.iter().filter(move |r| f.eval(*r))
    }

    pub fn select(&self, f: &Filter) -> Vec<Key> {
        self.rows
            .iter()
            .filter(|r| f.eval(*r))
            .map(|r| r.key().clone())
            .collect()
    }

    pub fn select_within(&self, within: &[Key], f: &Filter) -> Vec<Key> {
        within
            .iter()
            .filter(|k| self.get(k).is_some_and(|r| f.eval(r)))
            .cloned()
            .collect()
    }

    pub fn view(&self, v: &View) -> Vec<Key> {
        let all: Vec<Key> = self.rows.iter().map(|r| r.key().clone()).collect();
        self.view_within(&all, v)
    }

    pub fn view_within(&self, within: &[Key], v: &View) -> Vec<Key> {
        let mut out = self.select_within(within, &v.filter);
        if !v.order_by.is_empty() {
            let row = |k: &Key| {
                self.get(k)
                    .expect("select_within keeps only keys that name rows")
            };
            out.sort_by(|a, b| {
                let (x, y) = (row(a), row(b));
                v.order_by
                    .iter()
                    .map(|o| x.field(&o.column).order(&y.field(&o.column), o.desc))
                    .find(|ord| ord.is_ne())
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
        }
        if let Some(n) = v.limit {
            out.truncate(n);
        }
        out
    }
}

impl<R> Deref for Table<R> {
    type Target = [R];
    fn deref(&self) -> &[R] {
        &self.rows
    }
}

impl<'a, R> IntoIterator for &'a Table<R> {
    type Item = &'a R;
    type IntoIter = std::slice::Iter<'a, R>;
    fn into_iter(self) -> Self::IntoIter {
        self.rows.iter()
    }
}

impl<R> Default for Table<R> {
    fn default() -> Table<R> {
        Table {
            rows: Vec::new(),
            at: HashMap::new(),
        }
    }
}

impl<R: Keyed> FromIterator<R> for Table<R> {
    fn from_iter<I: IntoIterator<Item = R>>(it: I) -> Table<R> {
        Table::new(it.into_iter().collect())
    }
}

#[cfg(test)]
mod table_test;
