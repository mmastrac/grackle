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

fn err(src: &str) -> String {
    Filter::parse(src, &schema()).expect_err(src).to_string()
}

#[test]
fn under_selects_a_subtree() {
    let r = TestRow::default();
    assert!(ok(r#"under(path, "recipes")"#).eval(&r));
    assert!(ok(r#"under(path, "recipes/pasta")"#).eval(&r));
    assert!(!ok(r#"under(path, "books")"#).eval(&r));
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
fn under_is_reflexive_and_rooted() {
    let r = TestRow {
        path: "recipes".into(),
        ..Default::default()
    };
    assert!(
        ok(r#"under(path, "recipes")"#).eval(&r),
        "a dir is under itself"
    );
    assert!(
        ok(r#"under(path, "")"#).eval(&r),
        "everything is under the root"
    );
    assert!(
        ok(r#"under(path, "/recipes/")"#).eval(&r),
        "surrounding slashes are noise"
    );
}

#[test]
fn glob_matches_patterns_the_config_already_writes() {
    let r = TestRow::default();
    assert!(ok(r#"glob(path, "recipes/**")"#).eval(&r));
    assert!(ok(r#"glob(path, "**/*.md")"#).eval(&r));
    assert!(ok(r#"glob(path, "**/*.{md,html}")"#).eval(&r));
    assert!(!ok(r#"glob(path, "photos/**")"#).eval(&r));
}

#[test]
fn a_glob_pattern_must_be_a_literal_and_must_compile() {
    let e = err(r#"glob(path, title)"#);
    assert!(e.contains("argument 2 must be a literal string"), "{e}");
    let e = err(r#"glob(path, "recipes/[")"#);
    assert!(e.contains("bad glob"), "{e}");
}

#[test]
fn glob_is_not_under() {
    let r = TestRow {
        path: "recipes".into(),
        ..Default::default()
    };
    assert!(ok(r#"under(path, "recipes")"#).eval(&r));
    assert!(
        !ok(r#"glob(path, "recipes/**")"#).eval(&r),
        "a directory does not match its own subtree glob"
    );
}

#[test]
fn glob_is_typed_like_any_other_function() {
    let e = err(r#"glob(year, "recipes/**")"#);
    assert!(
        e.contains("`glob` argument 1 is string, but `year` is int"),
        "{e}"
    );
    let e = err(r#"glob(paht, "recipes/**")"#);
    assert!(e.contains("unknown field `paht`"), "{e}");
    assert!(e.contains("did you mean `path`"), "{e}");
    assert!(
        e.contains("known fields: description, draft, hidden, path, tags, title, year"),
        "{e}"
    );
}

#[test]
fn calls_compose_with_the_rest_of_the_language() {
    let r = TestRow::default();
    assert!(ok(r#"under(path, "recipes") && !draft"#).eval(&r));
    assert!(ok(r#"!under(path, "books")"#).eval(&r));
    assert!(ok(r#"under(path, "books") || year >= 2020"#).eval(&r));
}

#[test]
fn a_call_takes_literals_and_fields_alike() {
    let r = TestRow::default();
    assert!(ok(r#"under("recipes/pasta", "recipes")"#).eval(&r));
    assert!(ok(r#"under(path, title) == false"#).eval(&r));
}

#[test]
fn an_unknown_function_is_a_load_error_that_suggests() {
    let e = err(r#"undor(path, "x")"#);
    assert!(e.contains("unknown function `undor`"), "{e}");
    assert!(e.contains("did you mean `under`"), "{e}");
    assert!(e.contains("known functions: under, glob"), "{e}");
}

#[test]
fn a_calls_arity_and_argument_types_are_checked() {
    let e = err(r#"under(path)"#);
    assert!(e.contains("takes 2 arguments, but 1 were given"), "{e}");
    let e = err(r#"under(path, year)"#);
    assert!(e.contains("argument 2 is string, but `year` is int"), "{e}");
    let e = err(r#"under(tags, "x")"#);
    assert!(
        e.contains("argument 1 is string, but `tags` is list"),
        "{e}"
    );
}

#[test]
fn a_bool_returning_call_type_checks_as_bool() {
    let e = err(r#"under(path, "x") == "yes""#);
    assert!(e.contains("is bool, but it is compared to a string"), "{e}");
}

#[test]
fn the_configs_own_filters() {
    let r = TestRow::default();
    assert!(ok("!draft").eval(&r));
    assert!(ok("!draft && !hidden").eval(&r));
    assert!(ok("*").eval(&r));
    assert!(!ok("hidden").eval(&r));
}

#[test]
fn boolean_algebra() {
    let r = TestRow {
        draft: true,
        ..Default::default()
    };
    assert!(!ok("!draft").eval(&r));
    assert!(ok("draft || hidden").eval(&r));
    assert!(!ok("draft && hidden").eval(&r));
    assert!(ok("!(draft && hidden)").eval(&r));
    assert!(!ok("!(draft || hidden)").eval(&r));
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
fn comparisons_and_membership() {
    let r = TestRow::default();
    assert!(ok("year >= 2020").eval(&r));
    assert!(ok("year == 2022").eval(&r));
    assert!(!ok("year < 2000").eval(&r));
    assert!(ok("title == \"Hello\"").eval(&r));
    assert!(ok("\"rust\" in tags").eval(&r));
    assert!(!ok("\"python\" in tags").eval(&r));
    assert!(ok("year >= 2020 && \"rust\" in tags").eval(&r));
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
fn unknown_field_is_an_error_with_a_hint() {
    let e = Filter::parse("!drafts", &schema()).unwrap_err().to_string();
    assert!(e.contains("unknown field `drafts`"), "{e}");
    assert!(e.contains("did you mean `draft`"), "{e}");
    assert!(e.contains("known fields:"), "{e}");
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
fn syntax_errors() {
    let e = |s: &str| Filter::parse(s, &schema()).unwrap_err().to_string();
    assert!(e("draft &").contains("expected `&&`"));
    assert!(e("(draft").contains("expected `)`"));
    assert!(e("draft = true").contains("expected `==`"));
    assert!(e("\"rust\"").contains("`in`"));
    assert!(e("draft draft").contains("trailing tokens"));
}

#[test]
fn a_conditional_picks_a_branch() {
    let t = Text::parse(r#"draft ? "noindex,follow" : """#, &schema()).unwrap();
    assert_eq!(t.eval(&TestRow::default()), "");
    let drafted = TestRow {
        draft: true,
        ..Default::default()
    };
    assert_eq!(t.eval(&drafted), "noindex,follow");
}

#[test]
fn a_text_expression_is_checked_at_load() {
    let e = |s: &str| Text::parse(s, &schema()).unwrap_err().to_string();
    assert!(e("year").contains("must be a string"), "{}", e("year"));
    assert!(e("draft ? 1 : 2").contains("must be a string"));
    assert!(e("draft ? \"a\" : 2").contains("branches must match"));
    assert!(e("draft ? \"a\"").contains("needs `:`"));
    assert!(e("nope").contains("unknown field"));
    assert!(e("").contains("cannot be empty"));
}

#[test]
fn a_text_conditional_nests_on_its_else_branch() {
    let t = Text::parse(r#"draft ? "d" : hidden ? "h" : title"#, &schema()).unwrap();
    assert_eq!(t.eval(&TestRow::default()), "Hello");
    let hidden = TestRow {
        hidden: true,
        ..Default::default()
    };
    assert_eq!(t.eval(&hidden), "h");
}

#[test]
fn plus_concatenates_strings() {
    let t = Text::parse(r#"title + "!" + path"#, &schema()).unwrap();
    assert_eq!(
        t.eval(&TestRow::default()),
        "Hello!recipes/pasta/carbonara.md"
    );
    let e = Text::parse(r#"title - "x""#, &schema())
        .unwrap_err()
        .to_string();
    assert!(e.contains("needs numbers"), "{e}");
}

#[test]
fn a_null_side_of_concat_says_nothing() {
    let t = Text::parse(r#""title: " + description"#, &schema()).unwrap();
    assert_eq!(t.eval(&TestRow::default()), "title: ");
    let t = Text::parse(r#"description + "!""#, &schema()).unwrap();
    assert_eq!(t.eval(&TestRow::default()), "!");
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
fn a_conditional_reads_both_sides() {
    let t = Text::parse(r#"draft ? title : path"#, &schema()).unwrap();
    let mut f = t.referenced_fields();
    f.sort();
    assert_eq!(f, ["draft", "path", "title"]);
}

#[test]
fn empty_filter_matches_everything() {
    let r = TestRow::default();
    assert!(Filter::parse("", &schema()).unwrap().eval(&r));
    assert!(Filter::always().eval(&r));
}

struct PairRow {
    self_year: i64,
    cand_year: i64,
    cand_url: String,
    earlier: Vec<String>,
}

impl Row for PairRow {
    fn field(&self, name: &str) -> Value {
        match name {
            "self.year" => Value::Int(self.self_year),
            "candidate.year" => Value::Int(self.cand_year),
            "self" | "self.url" => Value::Str("/self/".into()),
            "candidate" => Value::Str(self.cand_url.clone()),
            "earlier" => Value::str_list(self.earlier.clone()),
            _ => Value::Null,
        }
    }
}

fn pair_schema() -> Schema {
    let mut s = Schema::new();
    s.insert("self.year", Type::Int);
    s.insert("candidate.year", Type::Int);
    s.insert("self", Type::Str);
    s.insert("self.url", Type::Str);
    s.insert("candidate", Type::Str);
    s.insert("earlier", Type::List);
    s
}

struct FakeCtx;
impl Ctx for FakeCtx {
    fn similarity(&self, a: &str, b: &str) -> Option<f64> {
        (a != b).then_some(0.8)
    }
    fn year_gap(&self, _: &str, _: &str) -> Option<f64> {
        Some(3.0)
    }
}

#[test]
fn floats_lex_and_arithmetic_types() {
    let s = pair_schema();
    assert!(Rank::parse("self.year + 0.01", &s).is_ok());
    assert!(Rank::parse("candidate.year", &s).is_ok());
    let e = Rank::parse("candidate", &s).unwrap_err().to_string();
    assert!(e.contains("must be a number"), "{e}");
}

#[test]
fn rank_evaluates_with_a_ctx() {
    let r = PairRow {
        self_year: 2020,
        cand_year: 2017,
        cand_url: "/b/".into(),
        earlier: vec![],
    };
    let rk = Rank::parse(
        "embedding_similarity(candidate, candidate) - 0.01 * year_gap(self.dummy, candidate)",
        &{
            let mut s = pair_schema();
            s.insert("self.dummy", Type::Str);
            s
        },
    );
    assert_eq!(rk.unwrap().eval(&r, &FakeCtx), None);

    let mut s = pair_schema();
    s.insert("self.url", Type::Str);
    let rk = Rank::parse(
        "embedding_similarity(self.url, candidate) - 0.01 * year_gap(self.url, candidate)",
        &s,
    )
    .unwrap();
    let score = rk.eval(&r, &FakeCtx).unwrap().as_f64().unwrap();
    assert!((score - 0.77).abs() < 1e-9, "got {score}");
}

#[test]
fn a_distance_function_wears_a_minus_sign() {
    let mut s = Schema::new();
    s.insert("a", Type::Str);
    s.insert("b", Type::Str);
    let rk = Rank::parse("-levenshtein(a, b)", &s).unwrap();
    struct R;
    impl Row for R {
        fn field(&self, n: &str) -> Value {
            Value::Str(if n == "a" { "kitten" } else { "sitting" }.into())
        }
    }
    assert_eq!(rk.eval(&R, &NoCtx), Some(Score::Num(-3.0)));
}

#[test]
fn name_membership_is_str_in_list() {
    let f = Filter::parse("!(candidate in earlier)", &pair_schema()).unwrap();
    let shown = PairRow {
        self_year: 0,
        cand_year: 0,
        cand_url: "/a/".into(),
        earlier: vec!["/a/".into(), "/b/".into()],
    };
    assert!(!f.eval(&shown), "candidate already in earlier is excluded");
    let fresh = PairRow {
        cand_url: "/c/".into(),
        ..shown
    };
    assert!(f.eval(&fresh));
}

#[test]
fn comparison_between_two_fields() {
    let f = Filter::parse("candidate.year < self.year", &pair_schema()).unwrap();
    assert!(f.eval(&PairRow {
        self_year: 2020,
        cand_year: 2017,
        cand_url: "/x/".into(),
        earlier: vec![],
    }));
    assert!(!f.eval(&PairRow {
        self_year: 2020,
        cand_year: 2020,
        cand_url: "/x/".into(),
        earlier: vec![],
    }));
}

#[test]
fn int_and_double_compare_and_mix() {
    let mut s = Schema::new();
    s.insert("n", Type::Int);
    struct R(i64);
    impl Row for R {
        fn field(&self, _: &str) -> Value {
            Value::Int(self.0)
        }
    }
    assert!(Filter::parse("n > 0.5", &s).unwrap().eval(&R(1)));
    assert!(!Filter::parse("n > 0.5", &s).unwrap().eval(&R(0)));
}

#[test]
fn rank_orders_by_the_value_itself() {
    use std::cmp::Ordering;
    let mut s = Schema::new();
    s.insert("candidate.date", Type::Str);
    struct R(&'static str);
    impl Row for R {
        fn field(&self, _: &str) -> Value {
            Value::Str(self.0.into())
        }
    }
    let eval =
        |src: &str, d: &'static str| Rank::parse(src, &s).unwrap().eval(&R(d), &NoCtx).unwrap();
    let old = eval("rank(candidate.date)", "2020-01-01");
    let new = eval("rank(candidate.date)", "2021-05-02");
    assert_eq!(new.best_first(&old), Ordering::Less);
    assert_eq!(old.best_first(&new), Ordering::Greater);
    let old = eval("-rank(candidate.date)", "2020-01-01");
    let new = eval("-rank(candidate.date)", "2021-05-02");
    assert_eq!(old.best_first(&new), Ordering::Less);
    assert_eq!(old.best_first(&old.clone()), Ordering::Equal);
    struct N;
    impl Row for N {
        fn field(&self, _: &str) -> Value {
            Value::Null
        }
    }
    let rk = Rank::parse("rank(candidate.date)", &s).unwrap();
    assert!(rk.eval(&N, &NoCtx).is_none());
    assert!(!rk.numeric());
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

#[test]
fn rank_dimensions_are_literal_and_disjoint() {
    let mut s = Schema::new();
    s.insert("a", Type::Str);
    s.insert("b", Type::Str);
    s.insert("n", Type::Int);
    let e = Rank::parse("rank(a) + rank(b)", &s)
        .unwrap_err()
        .to_string();
    assert!(e.contains("dimension 0 is ranked twice"), "{e}");
    let e = Rank::parse("rank(a, 1) + -rank(b, 1)", &s)
        .unwrap_err()
        .to_string();
    assert!(e.contains("dimension 1 is ranked twice"), "{e}");
    let e = Rank::parse("rank(a) + rank(b, n)", &s)
        .unwrap_err()
        .to_string();
    assert!(e.contains("literal dimension"), "{e}");
    let e = Rank::parse("rank(a, \"x\")", &s).unwrap_err().to_string();
    assert!(e.contains("literal dimension"), "{e}");
    Rank::parse("n > 0 ? rank(a) : rank(b)", &s).unwrap();
    let e = Rank::parse("(n > 0 ? rank(a) : rank(b, 1)) + rank(a, 1)", &s)
        .unwrap_err()
        .to_string();
    assert!(e.contains("dimension 1 is ranked twice"), "{e}");
}

#[test]
fn an_ordering_key_is_only_a_rank() {
    let mut s = Schema::new();
    s.insert("title", Type::Str);
    let e = Rank::parse("rank(title) + 1", &s).unwrap_err().to_string();
    assert!(e.contains("needs numbers"), "{e}");
    let e = Filter::parse("rank(title) == rank(title)", &s)
        .unwrap_err()
        .to_string();
    assert!(e.contains("not comparable"), "{e}");
    let e = Rank::parse("title", &s).unwrap_err().to_string();
    assert!(e.contains("wrap it in rank(...)"), "{e}");
    Rank::parse("-(-rank(title))", &s).expect("minus round-trips");
    Rank::parse("rank(rank(title))", &s).expect("wrapping is idempotent");
}

#[test]
fn division_and_remainder() {
    let s = Schema::new();
    let t = |src: &str| Text::parse(src, &s).unwrap().eval(&Empty);
    assert_eq!(t("to_json(3 / 2)"), "1.5");
    assert_eq!(t("to_json(7 % 3)"), "1");
    assert_eq!(t("to_json(1 + 2)"), "3", "two Ints stay an Int");
    assert_eq!(t("to_json(3 / 0)"), "null");
    assert_eq!(t("to_json(7 % 0)"), "null");
}

#[test]
fn a_conditional_and_a_quotient_rank() {
    let mut s = Schema::new();
    s.insert("year", Type::Int);
    struct R(i64);
    impl Row for R {
        fn field(&self, _: &str) -> Value {
            Value::Int(self.0)
        }
    }
    let rk = Rank::parse("year > 2020 ? 1.0 : 0.5", &s).unwrap();
    assert_eq!(rk.eval(&R(2024), &NoCtx), Some(Score::Num(1.0)));
    assert_eq!(rk.eval(&R(2019), &NoCtx), Some(Score::Num(0.5)));
    Rank::parse("year > 2020 ? 1 : 0.5", &s).expect("numeric branches promote");
    let rk = Rank::parse("(year - 2000) / 10", &s).unwrap();
    assert_eq!(rk.eval(&R(2020), &NoCtx), Some(Score::Num(2.0)));
}

#[test]
fn parenthesised_left_of_a_comparison_parses() {
    let mut s = Schema::new();
    s.insert("a", Type::Int);
    s.insert("b", Type::Int);
    s.insert("d", Type::Bool);
    struct R;
    impl Row for R {
        fn field(&self, name: &str) -> Value {
            match name {
                "a" => Value::Int(2),
                "b" => Value::Int(3),
                _ => Value::Bool(true),
            }
        }
    }
    assert!(Filter::parse("(a + b) > 4", &s).unwrap().eval(&R));
    assert!(!Filter::parse("(a + b) > 5", &s).unwrap().eval(&R));
    assert!(Filter::parse("(a + b) * a > 9", &s).unwrap().eval(&R));
    let e = Filter::parse("(d) > 3", &s).unwrap_err().to_string();
    assert!(
        e.contains("ordering comparisons are not meaningful") || e.contains("compared"),
        "{e}"
    );
}

#[test]
fn arithmetic_precedence_mul_over_add() {
    let mut s = Schema::new();
    s.insert("x", Type::Int);
    struct R;
    impl Row for R {
        fn field(&self, _: &str) -> Value {
            Value::Int(2)
        }
    }
    assert_eq!(
        Rank::parse("x + x * x", &s).unwrap().eval(&R, &NoCtx),
        Some(Score::Num(6.0))
    );
    assert_eq!(
        Rank::parse("(x + x) * x", &s).unwrap().eval(&R, &NoCtx),
        Some(Score::Num(8.0))
    );
}

#[test]
fn truncate_wrappers_compose_on_content() {
    let blocks = vec![
        "<p>aaaa aaaa</p>".into(),
        "<p>bbbb bbbb</p>".into(),
        "<p>cccc</p>".into(),
    ];
    let c = Content::new(blocks);
    let by_blocks = c.truncate_blocks(2).unwrap();
    assert_eq!(by_blocks.blocks().unwrap().len(), 2);
    assert!(by_blocks.truncated);

    let by_chars = c.truncate_chars(12).unwrap();
    assert_eq!(by_chars.blocks().unwrap().len(), 1);
    assert!(by_chars.truncated);

    let composed = c.truncate_blocks(4).unwrap().truncate_chars(12).unwrap();
    assert_eq!(composed.blocks().unwrap().len(), 1);
    assert!(composed.truncated);

    let whole = c.truncate_blocks(10).unwrap();
    assert!(!whole.truncated);
    assert_eq!(whole.html_string(), c.html_string());
}

#[test]
fn field_expr_parses_truncate_chain() {
    let s = field_schema();
    let expr = FieldExpr::parse(
        "truncate_chars(truncate_blocks(content, 4), 700)",
        &s,
        Type::Content,
    )
    .unwrap();
    struct R(Content);
    impl Row for R {
        fn field(&self, name: &str) -> Value {
            match name {
                "content" => Value::Content(self.0.clone()),
                _ => Value::Null,
            }
        }
    }
    let row = R(Content::new(vec![
        "<p>one</p>".into(),
        "<p>two</p>".into(),
        "<p>three</p>".into(),
        "<p>four</p>".into(),
        "<p>five</p>".into(),
    ]));
    let Value::Content(out) = expr.eval(&row) else {
        panic!("expected content");
    };
    assert_eq!(out.blocks().unwrap().len(), 4);
    assert!(out.truncated);
}

#[test]
fn field_expr_rejects_non_content() {
    let s = field_schema();
    let e = FieldExpr::parse("4", &s, Type::Content)
        .unwrap_err()
        .to_string();
    assert!(e.contains("must be content"), "{e}");
}

#[test]
fn outline_builds_heading_tree() {
    let c = Content::new(vec![
        "<h2 id=\"a\">Alpha</h2>".into(),
        "<p>x</p>".into(),
        "<h3 id=\"b\">Beta</h3>".into(),
        "<h2 id=\"c\">Gamma</h2>".into(),
    ]);
    let s = field_schema();
    let expr = FieldExpr::parse("outline(content, 3)", &s, Type::Outline).unwrap();
    struct R(Content);
    impl Row for R {
        fn field(&self, name: &str) -> Value {
            match name {
                "content" => Value::Content(self.0.clone()),
                _ => Value::Null,
            }
        }
    }
    let Value::Outline(tree) = expr.eval(&R(c)) else {
        panic!("expected outline");
    };
    assert_eq!(tree.len(), 2);
    assert_eq!(tree[0].label, "Alpha");
    assert_eq!(tree[0].children.len(), 1);
    assert_eq!(tree[0].children[0].label, "Beta");
    assert_eq!(tree[1].label, "Gamma");
}

struct Empty;
impl Row for Empty {
    fn field(&self, _: &str) -> Value {
        Value::Null
    }
}

#[test]
fn map_literal_round_trips_through_to_json() {
    let s = Schema::new();
    let t = Text::parse(r#"to_json({"a": 1, "b": true, "c": "x"})"#, &s).unwrap();
    let json = t.eval(&Empty);
    let v: serde_json::Value = serde_json::from_str(&json).unwrap();
    assert_eq!(v["a"], 1);
    assert_eq!(v["b"], true);
    assert_eq!(v["c"], "x");
}

#[test]
fn empty_map_and_trailing_comma() {
    let s = Schema::new();
    assert_eq!(Text::parse("to_json({})", &s).unwrap().eval(&Empty), "{}");
    let t = Text::parse(r#"to_json({"a": 1,})"#, &s).unwrap();
    assert_eq!(t.eval(&Empty), r#"{"a":1}"#);
}

#[test]
fn map_keys_may_be_int_or_bool() {
    let s = Schema::new();
    let t = Text::parse(r#"to_json({1: "one", true: "yes"})"#, &s).unwrap();
    let v: serde_json::Value = serde_json::from_str(&t.eval(&Empty)).unwrap();
    assert_eq!(v["1"], "one");
    assert_eq!(v["true"], "yes");
}

#[test]
fn duplicate_map_key_is_a_load_error() {
    let s = Schema::new();
    let e = Text::parse(r#"to_json({"a": 1, "a": 2})"#, &s)
        .unwrap_err()
        .to_string();
    assert!(e.contains("duplicate map key"), "{e}");
}

#[test]
fn map_key_must_be_int_bool_or_string() {
    let mut schema = Schema::new();
    schema.insert("tags", Type::List);
    let e = Text::parse(r#"to_json({tags: 1})"#, &schema)
        .unwrap_err()
        .to_string();
    assert!(e.contains("map keys must be"), "{e}");
}

#[test]
fn content_kinds_and_coercion() {
    let s = Schema::new();
    assert_eq!(
        Text::parse(r#"kind(html("<p>x</p>"))"#, &s)
            .unwrap()
            .eval(&Empty),
        "html"
    );
    assert_eq!(
        Text::parse(r#"kind(as_text(html("<p>a b</p>")))"#, &s)
            .unwrap()
            .eval(&Empty),
        "text"
    );
    assert_eq!(
        Text::parse(r#"to_json(word_count(text("one two three")))"#, &s)
            .unwrap()
            .eval(&Empty),
        "3"
    );
    assert_eq!(
        Text::parse(r#"to_json(word_count(html("<p>one two</p>")))"#, &s)
            .unwrap()
            .eval(&Empty),
        "2"
    );
    assert_eq!(
        Text::parse(r#"to_json(word_count(markdown("one **two**")))"#, &s)
            .unwrap()
            .eval(&Empty),
        "2"
    );
    assert_eq!(
        Text::parse(r#"to_json(as_markdown(html("<p>x</p>")))"#, &s)
            .unwrap()
            .eval(&Empty),
        "null"
    );
    assert_eq!(
        Text::parse(r#"to_json(as_html(text("x")))"#, &s)
            .unwrap()
            .eval(&Empty),
        "null"
    );
    assert_eq!(
        Text::parse(r#"kind(as_html(markdown("hi")))"#, &s)
            .unwrap()
            .eval(&Empty),
        "html"
    );
}

#[test]
fn content_coercion_typechecks_at_load() {
    let s = field_schema();
    FieldExpr::parse("as_html(content)", &s, Type::Content).unwrap();
    FieldExpr::parse("word_count(content)", &s, Type::Int).unwrap();
    let e = FieldExpr::parse("as_html(4)", &s, Type::Content)
        .unwrap_err()
        .to_string();
    assert!(e.contains("content"), "{e}");
}

#[test]
fn links_and_images_extract_and_index() {
    let s = Schema::new();
    assert_eq!(
        Text::parse(
            r#"to_json(links(html('<p><a href="/a">x</a> and <a href="/b">y</a></p>')))"#,
            &s
        )
        .unwrap()
        .eval(&Empty),
        r#"["/a","/b"]"#
    );
    assert_eq!(
        Text::parse(
            r#"to_json(images(html('<img src="a.png" alt=""><img src="b.jpg">')))"#,
            &s
        )
        .unwrap()
        .eval(&Empty),
        r#"["a.png","b.jpg"]"#
    );
    assert_eq!(
        Text::parse(
            r#"links(html('<a href="/first">x</a><a href="/second">y</a>'))[0]"#,
            &s
        )
        .unwrap()
        .eval(&Empty),
        "/first"
    );
    assert_eq!(
        Text::parse(r#"to_json(images(html('<img src="only.png">'))[1])"#, &s)
            .unwrap()
            .eval(&Empty),
        "null"
    );
    assert_eq!(
        Text::parse(r#"to_json(links(text("no tags")))"#, &s)
            .unwrap()
            .eval(&Empty),
        "[]"
    );
    assert_eq!(
        Text::parse(r#"images(markdown("![hi](pic.png)"))[0]"#, &s)
            .unwrap()
            .eval(&Empty),
        "pic.png"
    );
    FieldExpr::parse("links(content)[0]", &field_schema(), Type::Str).unwrap();
}

#[test]
fn hero_field_prefers_cover_then_image_then_body() {
    let mut s = field_schema();
    s.insert("cover", Type::Str);
    s.insert("image", Type::Str);
    let expr = FieldExpr::parse(
        "cover ? cover : image ? image : images(content)[0]",
        &s,
        Type::Str,
    )
    .unwrap();
    struct R {
        cover: &'static str,
        image: &'static str,
        content: Content,
    }
    impl Row for R {
        fn field(&self, name: &str) -> Value {
            match name {
                "cover" => Value::Str(self.cover.into()),
                "image" => Value::Str(self.image.into()),
                "content" => Value::Content(self.content.clone()),
                _ => Value::Null,
            }
        }
    }
    let body = Content::new(vec![r#"<p><img src="from-body.png"></p>"#.into()]);
    assert_eq!(
        expr.eval(&R {
            cover: "cover.png",
            image: "",
            content: body.clone(),
        }),
        Value::Str("cover.png".into())
    );
    assert_eq!(
        expr.eval(&R {
            cover: "",
            image: "image.png",
            content: body.clone(),
        }),
        Value::Str("image.png".into())
    );
    assert_eq!(
        expr.eval(&R {
            cover: "",
            image: "",
            content: body,
        }),
        Value::Str("from-body.png".into())
    );
}

#[test]
fn an_embedding_field_wraps_its_declared_text() {
    let mut s = field_schema();
    s.insert("title", Type::Str);
    s.insert("tags", Type::List);
    let expr = FieldExpr::infer(
        r#"embed("title: " + title + " tags: " + join(tags) + " body: " + plain(content))"#,
        &s,
    )
    .unwrap();
    assert_eq!(expr.returns(), Type::Embedding);
    struct R {
        title: Value,
        tags: Value,
    }
    impl Row for R {
        fn field(&self, name: &str) -> Value {
            match name {
                "title" => self.title.clone(),
                "tags" => self.tags.clone(),
                "content" => Value::Content(Content::markdown("hello")),
                _ => Value::Null,
            }
        }
    }
    let full = R {
        title: Value::Str("T".into()),
        tags: Value::str_list(vec!["a".into(), "b".into()]),
    };
    assert_eq!(
        expr.eval(&full),
        Value::Embedding("title: T tags: a, b body: hello".into())
    );
    let bare = R {
        title: Value::Null,
        tags: Value::Null,
    };
    assert_eq!(
        expr.eval(&bare),
        Value::Embedding("title:  tags:  body: hello".into())
    );
}

#[test]
fn an_embedding_is_accepted_nowhere() {
    let mut s = field_schema();
    s.insert("title", Type::Str);
    let e = FieldExpr::infer(r#"embed(title) + "x""#, &s)
        .unwrap_err()
        .to_string();
    assert!(e.contains("is embedding"), "{e}");
    let e = Text::parse("embed(title)", &s).unwrap_err().to_string();
    assert!(e.contains("must be a string"), "{e}");
    let e = FieldExpr::infer("embed(embed(title))", &s)
        .unwrap_err()
        .to_string();
    assert!(e.contains("is string, but"), "{e}");
}

#[test]
fn plain_survives_multibyte_prose() {
    let t = Text::parse(r#"plain(markdown("a — b, *c*"))"#, &Schema::new())
        .unwrap()
        .eval(&Empty);
    assert_eq!(t, "a — b, c");
}

#[test]
fn html_drills_through_divs_and_text_chunks_paragraphs() {
    let c = Content::from_html_document(r#"<div><div><h1>T</h1><p>one</p></div><p>two</p></div>"#);
    let tags: Vec<_> = c.blocks().unwrap().iter().map(|b| b.tag.as_str()).collect();
    assert_eq!(tags, ["h1", "p", "p"]);

    let t = Content::text("alpha\n\nbeta gamma\n\n");
    let ps = t.filter_blocks(&["p"]);
    assert_eq!(ps.len(), 2);
    assert!(ps[0].html_string().contains("alpha"));
    assert!(ps[1].html_string().contains("beta gamma"));
}

#[test]
fn filter_blocks_index_yields_first_paragraph() {
    let expr = FieldExpr::parse(
        r#"filter_blocks(content, "p")[0]"#,
        &field_schema(),
        Type::Content,
    )
    .unwrap();
    struct R(Content);
    impl Row for R {
        fn field(&self, name: &str) -> Value {
            match name {
                "content" => Value::Content(self.0.clone()),
                _ => Value::Null,
            }
        }
    }
    let row = R(Content::new(vec![
        "<h1>Title</h1>".into(),
        "<p>lede text</p>".into(),
        "<p>more</p>".into(),
    ]));
    let Value::Content(out) = expr.eval(&row) else {
        panic!("expected content");
    };
    assert_eq!(out.blocks().unwrap().len(), 1);
    assert_eq!(out.blocks().unwrap()[0].tag, "p");
    assert!(out.html_string().contains("lede text"));
    assert!(!out.html_string().contains("more"));
}

#[test]
fn keep_blocks_and_filter_blocks_take_multiple_tags() {
    let c = Content::new(vec![
        "<h1>T</h1>".into(),
        "<p>one</p>".into(),
        "<ul><li>x</li></ul>".into(),
        "<h2>S</h2>".into(),
        "<p>two</p>".into(),
    ]);
    let kept = c.keep_blocks(&["p", "h1"]);
    let tags: Vec<_> = kept
        .blocks()
        .unwrap()
        .iter()
        .map(|b| b.tag.as_str())
        .collect();
    assert_eq!(tags, ["h1", "p", "p"]);
    assert!(kept.truncated);

    let expr = FieldExpr::parse(
        r#"keep_blocks(content, "p", "h1")"#,
        &field_schema(),
        Type::Content,
    )
    .unwrap();
    struct R(Content);
    impl Row for R {
        fn field(&self, name: &str) -> Value {
            match name {
                "content" => Value::Content(self.0.clone()),
                _ => Value::Null,
            }
        }
    }
    let Value::Content(out) = expr.eval(&R(c.clone())) else {
        panic!("expected content");
    };
    assert_eq!(out.blocks().unwrap().len(), 3);

    let list = FieldExpr::parse(
        r#"filter_blocks(content, "h1", "h2")"#,
        &field_schema(),
        Type::List,
    )
    .unwrap()
    .eval(&R(c));
    let Value::List(items) = list else {
        panic!("expected list");
    };
    assert_eq!(items.len(), 2);
}
