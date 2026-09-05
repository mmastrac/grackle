//! A row store looked up by `Key`.

use std::collections::{BTreeMap, HashMap};
use std::hash::Hash;
use std::ops::Deref;

use serde::Serialize;

use crate::filter::{Filter, Row};
use crate::index::{self, Collision};
use crate::key::{Key, Keyed};
use crate::view::View;

/// Rows in a stored order, plus a map from key to position.
///
/// The caller must keep keys unique within one table. If two rows share a
/// key, `get` returns the later row and both rows stay in iteration.
/// Every method that reorders or removes rows rebuilds the map. There is no
/// `DerefMut`, so rows cannot be reordered or removed without it.
#[derive(Debug, Serialize)]
#[serde(transparent)]
pub struct Table<R> {
    rows: Vec<R>,
    #[serde(skip)]
    at: HashMap<Key, usize>,
}

impl<R: Keyed> Table<R> {
    /// A table over `rows`, kept in the given order.
    pub fn new(rows: Vec<R>) -> Table<R> {
        let mut t = Table {
            rows,
            at: HashMap::new(),
        };
        t.reindex();
        t
    }

    /// Appends `row`.
    pub fn push(&mut self, row: R) {
        self.at.insert(row.key().clone(), self.rows.len());
        self.rows.push(row);
    }

    /// Appends every row in `rows`, in order.
    pub fn extend(&mut self, rows: impl IntoIterator<Item = R>) {
        for r in rows {
            self.push(r);
        }
    }

    /// Keeps the rows `f` accepts and drops the rest.
    pub fn retain(&mut self, f: impl FnMut(&R) -> bool) {
        self.rows.retain(f);
        self.reindex();
    }

    /// Reorders the rows by `cmp`. Held keys still resolve afterwards.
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

    /// The row `key` names.
    pub fn get(&self, key: &Key) -> Option<&R> {
        self.at.get(key).map(|&i| &self.rows[i])
    }

    /// The row `key` names, mutably. The caller must leave the row's key
    /// unchanged, since the position map is not rebuilt.
    pub fn get_mut(&mut self, key: &Key) -> Option<&mut R> {
        let i = *self.at.get(key)?;
        Some(&mut self.rows[i])
    }

    /// Every row, mutably. The caller must leave each row's key unchanged,
    /// since the position map is not rebuilt.
    pub fn iter_mut(&mut self) -> std::slice::IterMut<'_, R> {
        self.rows.iter_mut()
    }

    /// One row per index key. A row for which `key` returns `None` is left
    /// out. If two rows yield the same index key, this returns a `Collision`
    /// naming both.
    pub fn unique_index<K: Eq + Hash + Clone>(
        &self,
        key: impl Fn(&R) -> Option<K>,
    ) -> Result<HashMap<K, Key>, Collision<K>> {
        index::unique(&self.rows, key)
    }

    /// Every row under each index key it yields, in index key order.
    pub fn multi_index<K: Ord, I: IntoIterator<Item = K>>(
        &self,
        keys: impl Fn(&R) -> I,
    ) -> BTreeMap<K, Vec<Key>> {
        index::multi(&self.rows, keys)
    }
}

impl<R: Row + Keyed> Table<R> {
    /// The rows `f` accepts, in table order.
    pub fn matching<'a>(&'a self, f: &'a Filter) -> impl Iterator<Item = &'a R> {
        self.rows.iter().filter(move |r| f.eval(*r))
    }

    /// The keys of the rows `f` accepts, in table order. Keys stay valid
    /// across `sort_by` and `retain`, where borrowed rows do not.
    pub fn select(&self, f: &Filter) -> Vec<Key> {
        self.rows
            .iter()
            .filter(|r| f.eval(*r))
            .map(|r| r.key().clone())
            .collect()
    }

    /// The keys in `within` whose rows `f` accepts, in the order of `within`.
    /// A key naming no row is dropped.
    pub fn select_within(&self, within: &[Key], f: &Filter) -> Vec<Key> {
        within
            .iter()
            .filter(|k| self.get(k).is_some_and(|r| f.eval(r)))
            .cloned()
            .collect()
    }

    /// Resolves `v` over every row, starting from table order.
    pub fn view(&self, v: &View) -> Vec<Key> {
        let all: Vec<Key> = self.rows.iter().map(|r| r.key().clone()).collect();
        self.view_within(&all, v)
    }

    /// Resolves `v` over the rows `within` names, starting from that order.
    ///
    /// The sort is stable: an empty `order_by` keeps the order of `within`,
    /// and ties keep it. `limit` truncates after the sort.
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
mod tests {
    use super::*;
    use crate::filter::{Schema, Type, Value};

    struct Fixture(&'static str, i64, Key);

    impl Fixture {
        fn new(name: &'static str, n: i64) -> Fixture {
            Fixture(name, n, Key::new(name))
        }
    }

    impl Keyed for Fixture {
        fn key(&self) -> &Key {
            &self.2
        }
    }

    impl Row for Fixture {
        fn field(&self, name: &str) -> Value {
            match name {
                "name" => Value::Str(self.0.to_string()),
                "n" => Value::Int(self.1),
                _ => Value::Null,
            }
        }
    }

    fn table() -> Table<Fixture> {
        Table::new(vec![
            Fixture::new("a", 1),
            Fixture::new("b", 2),
            Fixture::new("c", 3),
        ])
    }

    fn schema() -> Schema {
        let mut s = Schema::new();
        s.insert("name", Type::Str);
        s.insert("n", Type::Int);
        s
    }

    fn names(ks: &[Key]) -> Vec<&str> {
        ks.iter().map(|k| k.as_str()).collect()
    }

    #[test]
    fn select_yields_keys_in_table_order() {
        let f = Filter::parse("n >= 2", &schema()).unwrap();
        assert_eq!(names(&table().select(&f)), ["b", "c"]);
    }

    #[test]
    fn keys_survive_a_reorder() {
        let mut t = table();
        let picked = t.select(&Filter::always());
        t.sort_by(|a, b| b.1.cmp(&a.1));
        assert_eq!(names(&picked), ["a", "b", "c"], "the set is unchanged");
        for k in &picked {
            assert_eq!(t.get(k).map(|r| r.0), Some(k.as_str()));
        }
    }

    #[test]
    fn matching_yields_rows_in_table_order() {
        let f = Filter::parse("n >= 2", &schema()).unwrap();
        let got: Vec<i64> = table().matching(&f).map(|r| r.1).collect();
        assert_eq!(got, vec![2, 3]);
    }

    #[test]
    fn select_within_follows_the_subset_order() {
        let f = Filter::parse("n >= 2", &schema()).unwrap();
        let within = [Key::new("c"), Key::new("b"), Key::new("a")];
        assert_eq!(names(&table().select_within(&within, &f)), ["c", "b"]);
    }

    #[test]
    fn select_within_ignores_keys_that_name_nothing() {
        let within = [Key::new("a"), Key::new("gone")];
        assert_eq!(
            names(&table().select_within(&within, &Filter::always())),
            ["a"]
        );
    }
}
