use super::*;

#[test]
fn stemming_is_light_and_guarded() {
    assert_eq!(stem("Parsing").as_deref(), Some("pars"));
    assert_eq!(stem("parsed").as_deref(), Some("pars"));
    assert_eq!(stem("parses").as_deref(), Some("pars"));
    assert_eq!(stem("libraries").as_deref(), Some("library"));
    assert_eq!(stem("rust's").as_deref(), Some("rust"));
    assert_eq!(stem("using").as_deref(), Some("using"));
    assert_eq!(stem("the"), None);
    assert_eq!(stem("2010").as_deref(), Some("2010"));
}

fn corpus() -> Vec<SearchDoc> {
    vec![
        SearchDoc {
            url: "/a/".into(),
            store: BTreeMap::from([
                ("title".into(), "Hacking Bluetooth to Brew Coffee".into()),
                ("date".into(), "1 January 2012".into()),
            ]),
            streams: vec![
                (5, "Hacking Bluetooth to Brew Coffee".into()),
                (5, "hardware".into()),
                (1, "an espresso machine speaks bluetooth now".into()),
            ],
        },
        SearchDoc {
            url: "/b/".into(),
            store: BTreeMap::from([
                ("title".into(), "Rust linkers".into()),
                ("date".into(), "2 June 2026".into()),
            ]),
            streams: vec![
                (5, "Rust linkers".into()),
                (5, "rust".into()),
                (1, "bluetooth mentioned once, in passing".into()),
            ],
        },
        SearchDoc {
            url: "/c/".into(),
            store: BTreeMap::from([
                ("title".into(), "Unrelated".into()),
                ("date".into(), "3 March 2020".into()),
            ]),
            streams: vec![(5, "Unrelated".into()), (1, "nothing relevant here".into())],
        },
    ]
}

#[test]
fn title_hits_outrank_body_mentions() {
    let (idx, _) = build_index(&corpus());
    let hits = idx.search("bluetooth", 10);
    assert_eq!(hits[0].0, "/a/");
    assert_eq!(hits.len(), 2);
}

#[test]
fn last_token_is_a_live_prefix() {
    let (idx, _) = build_index(&corpus());
    let hits = idx.search("blu", 10);
    assert_eq!(hits[0].0, "/a/");
    let hits = idx.search("espresso blu", 10);
    assert_eq!(hits.len(), 2, "espresso-only doc still ranks first");
    assert_eq!(hits[0].0, "/a/");
}

#[test]
fn round_trips_through_postcard() {
    let (idx, _) = build_index(&corpus());
    let bytes = idx.to_bytes();
    let back = Index::from_bytes(&bytes).unwrap();
    assert_eq!(back.docs.len(), 3);
    assert_eq!(back.search("bluetooth", 10)[0].0, "/a/");
}

#[test]
fn postings_are_capped() {
    let docs: Vec<SearchDoc> = (0..60)
        .map(|i| SearchDoc {
            url: format!("/{i}/"),
            store: BTreeMap::from([("title".into(), "x".into())]),
            streams: vec![(1, "common word here".into())],
        })
        .collect();
    let (idx, stats) = build_index(&docs);
    assert!(idx.terms["common"].len() <= MAX_POSTINGS);
    assert_eq!(stats.docs, 60);
}

#[test]
fn empty_and_stopword_queries_return_nothing_sane() {
    let (idx, _) = build_index(&corpus());
    assert!(idx.search("", 10).is_empty());
    assert!(idx.search("   ", 10).is_empty());
}

#[test]
fn raw_text_elements_are_not_indexable_prose() {
    let html = "<p>real prose</p><style>.a { color: rgba(0,0,0,.5); }</style>\
                    <p>more</p><script>var margin = 4;</script><p>end</p>";
    let text = strip_tags(html);
    for code in ["rgba", "color", "margin", "var"] {
        assert!(!text.contains(code), "{code:?} leaked into {text:?}");
    }
    for prose in ["real prose", "more", "end"] {
        assert!(text.contains(prose), "{prose:?} lost from {text:?}");
    }
    assert_eq!(strip_tags("a < \u{2019}b\u{2019} c").trim(), "a");
    assert!(strip_tags("<p>\u{2019}quoted\u{2019}</p>").contains('\u{2019}'));
    let t2 = strip_tags("<p>a</p><STYLE type=\"text/css\">.x{color:red}</STYLE><p>b</p>");
    assert!(!t2.contains("color"), "{t2:?}");
    assert!(t2.contains('a') && t2.contains('b'), "{t2:?}");
}
