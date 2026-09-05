use crate::filter::Filter;

/// One sort key: a field name and a direction.
///
/// `Value::order` compares the values. Two values of different types compare
/// equal.
#[derive(Debug, Clone)]
pub struct Order {
    /// The field name handed to `Row::field`.
    pub column: String,
    /// Reverses the comparison. A `Null` sorts last in both directions.
    pub desc: bool,
}

impl Order {
    /// Returns an ascending sort on `column`.
    pub fn asc(column: impl Into<String>) -> Order {
        Order {
            column: column.into(),
            desc: false,
        }
    }

    /// Returns a descending sort on `column`.
    pub fn desc(column: impl Into<String>) -> Order {
        Order {
            column: column.into(),
            desc: true,
        }
    }
}

/// A query over a table: filter, then sort, then truncate.
///
/// `Table::view` runs it. The sort is stable. Rows that tie on every `Order`,
/// and every row when `order_by` is empty, keep the order they came in.
#[derive(Debug, Clone)]
pub struct View {
    pub filter: Filter,
    /// Sort keys in priority order. A later key breaks ties left by an
    /// earlier one.
    pub order_by: Vec<Order>,
    /// Keeps only the first `n` keys after the sort.
    pub limit: Option<usize>,
}

impl View {
    /// Returns a view with no filter, no sort and no limit.
    pub fn all() -> View {
        View {
            filter: Filter::always(),
            order_by: Vec::new(),
            limit: None,
        }
    }

    /// Sets the filter.
    pub fn filter(mut self, f: Filter) -> View {
        self.filter = f;
        self
    }

    /// Sets the sort keys.
    pub fn order(mut self, order: Vec<Order>) -> View {
        self.order_by = order;
        self
    }

    /// Sets the limit. `None` removes it.
    pub fn limit(mut self, n: Option<usize>) -> View {
        self.limit = n;
        self
    }
}

#[cfg(test)]
mod tests {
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
    fn no_order_keeps_table_order() {
        assert_eq!(names(&table(), &View::all()), vec!["c", "a", "b", "d"]);
    }

    #[test]
    fn a_null_column_sorts_last_ascending() {
        let v = View::all().order(vec![Order::asc("rank")]);
        assert_eq!(names(&table(), &v), vec!["b", "c", "d", "a"]);
    }

    #[test]
    fn a_null_column_sorts_last_descending_too() {
        let v = View::all().order(vec![Order::desc("rank")]);
        assert_eq!(names(&table(), &v), vec!["c", "d", "b", "a"]);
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
}
