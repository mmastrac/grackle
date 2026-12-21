use std::fmt;
use std::sync::Arc;

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Key(Arc<str>);

impl Key {
    pub fn new(s: impl AsRef<str>) -> Key {
        Key(Arc::from(s.as_ref()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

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

impl serde::Serialize for Key {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.0)
    }
}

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
    fn ordering_is_the_strings() {
        let mut ks = [Key::new("b"), Key::new("a"), Key::new("c")];
        ks.sort();
        assert_eq!(ks.map(|k| k.as_str().to_string()), ["a", "b", "c"]);
    }
}
