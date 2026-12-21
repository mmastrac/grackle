use super::*;

#[test]
fn search_js_fetches_the_routes_own_bin_url() {
    let cfg = Config::from_toml(
        "extends = \"none\"\n[site]\nurl = \"https://example.com\"\n\
             baseurl = \"/sub\"\ntitle = \"t\"\nauthor = \"a\"",
    )
    .expect("config parses");
    let js = String::from_utf8(search_js(&cfg, "/static/abc.wasm", "/find.bin")).unwrap();
    assert!(
        js.contains(&format!("fetch(\"/sub/find.bin?{SEARCH_VER}\")")),
        "{js}"
    );
    assert!(js.contains("fetch(\"/sub/static/abc.wasm\")"), "{js}");
    assert!(!js.contains("__SEARCH_"), "unfilled sentinel:\n{js}");
}

#[test]
fn the_search_doc_is_the_declared_expressions() {
    let cfg = Config::from_toml(
        "extends = \"none\"\n[site]\nurl = \"u\"\ntitle = \"t\"\nauthor = \"a\"\n\
             [schema]\ntags = { type = \"list\" }\ndate = { type = \"date\" }\n\
             [schema.search.index]\n\
             title = { text = 'title', boost = 5 }\n\
             tags = { text = 'join(tags)', boost = 5 }\n\
             body = 'plain(content)'\n\
             [schema.search.store]\n\
             title = 'title ? title : url'\n\
             date = 'date ? date + \"T00:00:00+00:00\" : \"\"'\n",
    )
    .expect("config parses");
    let exprs = cfg.search_exprs();

    let mut p = Row {
        title: Some("T".into()),
        url: "/a/".into(),
        ..Row::default()
    };
    p.fields.insert(
        "tags".into(),
        grackle_db::Value::str_list(vec!["x".into(), "y".into()]),
    );
    p.fields
        .insert("date".into(), grackle_db::Value::Str("2020-01-02".into()));
    let doc = search_doc(&exprs, &p, grackle_db::Content::markdown("*hi*"));
    let mut streams = doc.streams.clone();
    streams.sort();
    assert_eq!(
        streams,
        vec![
            (1, "hi".to_string()),
            (5, "T".to_string()),
            (5, "x, y".to_string()),
        ]
    );
    assert_eq!(doc.store["title"], "T");
    assert_eq!(doc.store["date"], "2020-01-02T00:00:00+00:00");

    let bare = Row {
        url: "/b/".into(),
        ..Row::default()
    };
    let doc = search_doc(&exprs, &bare, grackle_db::Content::markdown("hi"));
    assert_eq!(doc.store["title"], "/b/");
    assert!(!doc.store.contains_key("date"), "{:?}", doc.store);
    assert_eq!(doc.streams, vec![(1, "hi".to_string())]);
}
