use super::*;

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
