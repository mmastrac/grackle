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
