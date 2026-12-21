use super::*;

struct TestRow {
    draft: bool,
    hidden: bool,
    year: i64,
    title: String,
    description: Option<String>,
    tags: Vec<String>,
    path: String,
}

impl Default for TestRow {
    fn default() -> Self {
        TestRow {
            draft: false,
            hidden: false,
            year: 2022,
            title: "Hello".into(),
            description: None,
            tags: vec!["rust".into(), "c".into()],
            path: "recipes/pasta/carbonara.md".into(),
        }
    }
}

impl Row for TestRow {
    fn field(&self, name: &str) -> Value {
        match name {
            "draft" => Value::Bool(self.draft),
            "hidden" => Value::Bool(self.hidden),
            "year" => Value::Int(self.year),
            "title" => Value::Str(self.title.clone()),
            "description" => match &self.description {
                Some(d) => Value::Str(d.clone()),
                None => Value::Null,
            },
            "tags" => Value::str_list(self.tags.clone()),
            "path" => Value::Str(self.path.clone()),
            _ => Value::Null,
        }
    }
}

fn schema() -> Schema {
    let mut s = Schema::new();
    s.insert("draft", Type::Bool);
    s.insert("hidden", Type::Bool);
    s.insert("year", Type::Int);
    s.insert("title", Type::Str);
    s.insert("description", Type::Str);
    s.insert("tags", Type::List);
    s.insert("path", Type::Str);
    s
}

fn ok(src: &str) -> Filter {
    Filter::parse(src, &schema()).expect(src)
}

#[test]
fn under_compares_whole_segments() {
    let r = TestRow {
        path: "recipes-old/x.md".into(),
        ..Default::default()
    };
    assert!(!ok(r#"under(path, "recipes")"#).eval(&r));
}

#[test]
fn precedence_and_binds_tighter_than_or() {
    let r = TestRow {
        draft: true,
        hidden: false,
        ..Default::default()
    };
    assert!(!ok("hidden || draft && hidden").eval(&r));
    assert!(ok("(hidden || draft) && !hidden").eval(&r));
}

#[test]
fn truthiness_of_nullable_and_lists() {
    let r = TestRow::default();
    assert!(!ok("description").eval(&r), "null description is falsy");
    assert!(ok("!description").eval(&r));
    assert!(ok("tags").eval(&r), "non-empty list is truthy");
    let r2 = TestRow {
        tags: vec![],
        description: Some("x".into()),
        ..Default::default()
    };
    assert!(!ok("tags").eval(&r2));
    assert!(ok("description").eval(&r2));
}

#[test]
fn type_errors_are_caught_at_parse_time() {
    let e = |s: &str| Filter::parse(s, &schema()).unwrap_err().to_string();
    assert!(e("year == \"2022\"").contains("compared to a string literal"));
    assert!(e("title > 5").contains("compared to a int literal"));
    assert!(e("tags == \"rust\"").contains("use `\"rust\" in tags`"));
    assert!(e("\"x\" in title").contains("`in` needs a list"));
    assert!(e("draft > 1").contains("bool"));
}

#[test]
fn relative_recovers_the_path() {
    let t = |src: &str| {
        Text::parse(src, &schema())
            .unwrap()
            .eval(&TestRow::default())
    };
    assert_eq!(t(r#"relative("https://e.com/sub/a/")"#), "/sub/a/");
    assert_eq!(t(r#"relative("https://e.com")"#), "/");
    assert_eq!(t(r#"relative("/a/")"#), "/a/");
    assert_eq!(
        t(r#"relative(relative("https://e.com/sub/a/"))"#),
        "/sub/a/"
    );
}

#[test]
fn rank_addition_composes_tiebreaks_by_dimension() {
    use std::cmp::Ordering;
    let mut s = Schema::new();
    s.insert("candidate.date", Type::Str);
    s.insert("candidate.title", Type::Str);
    struct R(&'static str, &'static str);
    impl Row for R {
        fn field(&self, n: &str) -> Value {
            match n {
                "candidate.date" => Value::Str(self.0.into()),
                "candidate.title" if !self.1.is_empty() => Value::Str(self.1.into()),
                _ => Value::Null,
            }
        }
    }
    for src in [
        "rank(candidate.date) + -rank(candidate.title, 1)",
        "-rank(candidate.title, 1) + rank(candidate.date)",
    ] {
        let rk = Rank::parse(src, &s).unwrap();
        let eval = |d, t| rk.eval(&R(d, t), &NoCtx).unwrap();
        let newer = eval("2021-01-01", "Zebra");
        let older = eval("2020-01-01", "Apple");
        assert_eq!(newer.best_first(&older), Ordering::Less, "{src}");
        let apple = eval("2020-01-01", "Apple");
        let zebra = eval("2020-01-01", "Zebra");
        assert_eq!(apple.best_first(&zebra), Ordering::Less, "{src}");
        assert!(rk.eval(&R("2020-01-01", ""), &NoCtx).is_none(), "{src}");
    }
}

pub(crate) struct Empty;
impl Row for Empty {
    fn field(&self, _: &str) -> Value {
        Value::Null
    }
}
