use super::filter_test::Empty;
use super::*;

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
