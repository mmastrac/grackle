//! Identity for rows and routes. A position in a `Table` changes on sort or
//! retain, so lookups go through keys.

use std::fmt;
use std::sync::Arc;

/// The value a `Table` indexes a row by: a row's source path, or a route's url.
///
/// Equality and hash are by value, so a key built in one load matches the
/// same key built in the next. The embed cache matches rows across builds by
/// this string. Clone shares the allocation, since every index that mentions
/// a row holds a copy of its key.
// `Row` derives `Default` and holds a `Key`. The default key is the empty
// string.
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Key(Arc<str>);

impl Key {
    /// Copies `s` into a new allocation.
    pub fn new(s: impl AsRef<str>) -> Key {
        Key(Arc::from(s.as_ref()))
    }

    /// The key's text.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// True when the text is empty.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

// Prints the quoted string alone. The derive would print `Key("...")` in
// every row dump.
impl fmt::Debug for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:?}", &*self.0)
    }
}

impl fmt::Display for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl From<&str> for Key {
    fn from(s: &str) -> Key {
        Key::new(s)
    }
}

impl From<String> for Key {
    fn from(s: String) -> Key {
        Key::new(s)
    }
}

/// Serializes as the bare string, so a row's `key` is a JSON string in
/// template data.
impl serde::Serialize for Key {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.0)
    }
}

/// A row type a `Table` can index.
///
/// Keys must be unique within one `Table`. A duplicate hides the earlier row
/// from `get`.
pub trait Keyed {
    fn key(&self) -> &Key;
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn equal_by_value_across_separate_constructions() {
        let first = Key::new("_posts/2026-07-17-espresso.md");
        let rebuilt = Key::new("_posts/2026-07-17-espresso.md");
        assert_eq!(first, rebuilt);

        let mut ix = HashMap::new();
        ix.insert(first, 12usize);
        assert_eq!(ix.get(&rebuilt), Some(&12), "a rebuilt key finds its row");
    }

    #[test]
    fn cloning_shares_rather_than_copies() {
        let k = Key::new("recipes/carbonara.md");
        let c = k.clone();
        assert_eq!(k, c);
        assert!(Arc::ptr_eq(&k.0, &c.0), "a clone should be a refcount bump");
    }

    #[test]
    fn distinct_paths_are_distinct_keys() {
        assert_ne!(Key::new("a/index.md"), Key::new("b/index.md"));
        assert_ne!(Key::new("index.md"), Key::new("index.fr.md"));
    }

    #[test]
    fn ordering_is_the_strings() {
        let mut ks = [Key::new("b"), Key::new("a"), Key::new("c")];
        ks.sort();
        assert_eq!(ks.map(|k| k.as_str().to_string()), ["a", "b", "c"]);
    }
}
