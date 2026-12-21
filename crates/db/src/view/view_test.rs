use super::*;
use crate::filter::{Row, Schema, Type, Value};
use crate::key::{Key, Keyed};
use crate::table::Table;

struct Fixture(&'static str, Option<i64>, Key);

impl Fixture {
    fn new(name: &'static str, rank: Option<i64>) -> Fixture {
        Fixture(name, rank, Key::new(name))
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
            "rank" => self.1.map_or(Value::Null, Value::Int),
            _ => Value::Null,
        }
    }
}

fn table() -> Table<Fixture> {
    Table::new(vec![
        Fixture::new("c", Some(2)),
        Fixture::new("a", None),
        Fixture::new("b", Some(1)),
        Fixture::new("d", Some(2)),
    ])
}

fn names(t: &Table<Fixture>, v: &View) -> Vec<&'static str> {
    t.view(v).iter().map(|k| t.get(k).unwrap().0).collect()
}

#[test]
fn a_null_column_sorts_last_ascending() {
    let v = View::all().order(vec![Order::asc("rank")]);
    assert_eq!(names(&table(), &v), vec!["b", "c", "d", "a"]);
}

#[test]
fn later_keys_break_ties() {
    let v = View::all().order(vec![Order::desc("rank"), Order::asc("name")]);
    assert_eq!(names(&table(), &v), vec!["c", "d", "b", "a"]);
    let v = View::all().order(vec![Order::desc("rank"), Order::desc("name")]);
    assert_eq!(names(&table(), &v), vec!["d", "c", "b", "a"]);
}

#[test]
fn limit_applies_after_the_sort_not_before() {
    let v = View::all().order(vec![Order::asc("name")]).limit(Some(2));
    assert_eq!(names(&table(), &v), vec!["a", "b"]);
}

#[test]
fn filter_narrows_before_the_sort() {
    let mut schema = Schema::new();
    schema.insert("rank", Type::Int);
    schema.insert("name", Type::Str);
    let v = View::all()
        .filter(crate::Filter::parse("rank >= 2", &schema).unwrap())
        .order(vec![Order::asc("name")]);
    assert_eq!(names(&table(), &v), vec!["c", "d"]);
}

#[test]
fn view_within_keeps_the_callers_order_when_unsorted() {
    let t = table();
    let within = [Key::new("d"), Key::new("a"), Key::new("c")];
    assert_eq!(
        t.view_within(&within, &View::all())
            .iter()
            .map(|k| t.get(k).unwrap().0)
            .collect::<Vec<_>>(),
        vec!["d", "a", "c"]
    );
}
