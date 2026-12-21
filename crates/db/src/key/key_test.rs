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
