use super::*;
use crate::filter::{Row, Value};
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
