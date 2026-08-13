use std::collections::{BTreeMap, HashMap};
use std::hash::Hash;

use crate::key::{Key, Keyed};

/// Two rows claiming one key. `first` is the row already indexed and `second`
/// is the row that arrived after it. Both are reported so a caller can name
/// both source files.
#[derive(Debug)]
pub struct Collision<K> {
    pub key: K,
    pub first: Key,
    pub second: Key,
}

pub fn unique<R: Keyed, K: Eq + Hash + Clone>(
    rows: &[R],
    key: impl Fn(&R) -> Option<K>,
) -> Result<HashMap<K, Key>, Collision<K>> {
    let mut out = HashMap::new();
    for r in rows {
        let Some(k) = key(r) else { continue };
        if let Some(first) = out.insert(k.clone(), r.key().clone()) {
            return Err(Collision {
                key: k,
                first,
                second: r.key().clone(),
            });
        }
    }
    Ok(out)
}

/// Rows joined to every key they yield. A `BTreeMap` because a caller
/// enumerates a whole index (every value of `tags`, the stats dump), and that
/// enumeration must come out in key order.
///
/// One function covers both arities because `Option<K>` and `Vec<K>` are both
/// `IntoIterator`: a single-keyed index returns `Some(k)`, a list-valued one
/// (tags) returns the list, and a row that belongs nowhere returns `None`.
pub fn multi<R: Keyed, K: Ord, I: IntoIterator<Item = K>>(
    rows: &[R],
    keys: impl Fn(&R) -> I,
) -> BTreeMap<K, Vec<Key>> {
    let mut out: BTreeMap<K, Vec<Key>> = BTreeMap::new();
    for r in rows {
        for k in keys(r) {
            out.entry(k).or_default().push(r.key().clone());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixture(&'static str, Option<&'static str>, Key);

    impl Fixture {
        fn new(name: &'static str, group: Option<&'static str>) -> Fixture {
            Fixture(name, group, Key::new(name))
        }
    }

    impl Keyed for Fixture {
        fn key(&self) -> &Key {
            &self.2
        }
    }

    fn rows() -> Vec<Fixture> {
        vec![
            Fixture::new("a", Some("x")),
            Fixture::new("b", None),
            Fixture::new("c", Some("x")),
        ]
    }

    #[test]
    fn unique_reports_both_claimants_by_key() {
        let dupes = vec![Fixture::new("a", Some("g")), Fixture::new("b", Some("g"))];
        let e = unique(&dupes, |r| r.1).unwrap_err();
        assert_eq!(e.key, "g");
        assert_eq!(e.first, Key::new("a"));
        assert_eq!(e.second, Key::new("b"));
    }

    #[test]
    fn a_keyless_row_joins_no_index() {
        let rows = rows();
        let u = unique(&rows, |r| r.1.filter(|_| r.0 == "a")).unwrap();
        assert_eq!(u.get("x"), Some(&Key::new("a")));

        let m = multi(&rows, |r| r.1);
        assert_eq!(m.len(), 1, "the keyless row makes no group of its own");
        assert_eq!(
            m[&"x"],
            vec![Key::new("a"), Key::new("c")],
            "the groupless row is absent"
        );
    }
}
