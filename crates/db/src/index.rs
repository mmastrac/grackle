use std::collections::{BTreeMap, HashMap};
use std::hash::Hash;

use crate::key::{Key, Keyed};

#[derive(Debug)]
pub struct Collision<K> {
    pub key: K,
    pub first: Key,
    pub second: Key,
}

pub(crate) fn unique<R: Keyed, K: Eq + Hash + Clone>(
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
mod index_test;
