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
fn select_within_ignores_keys_that_name_nothing() {
    let within = [Key::new("a"), Key::new("gone")];
    assert_eq!(
        names(&table().select_within(&within, &Filter::always())),
        ["a"]
    );
}
