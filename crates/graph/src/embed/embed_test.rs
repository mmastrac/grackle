use super::*;
use grackle_model::Row;

fn post(title: &str, year: i32, v: Option<Vec<f32>>) -> (Row, Option<Vector>) {
    let mut p = Row {
        title: Some(title.into()),
        rel: std::path::PathBuf::from(format!("{title}.md")),
        ..Row::default()
    };
    p.fields.insert(
        "date".into(),
        grackle_db::Value::Str(format!("{year}-01-01")),
    );
    (p, v)
}

fn mkdb(posts: Vec<Row>) -> SiteDb {
    SiteDb::seed(posts)
}

fn keys(db: &SiteDb) -> Vec<grackle_model::Key> {
    db.rows.iter().map(|r| r.key.clone()).collect()
}

fn key(title: &str) -> grackle_model::Key {
    grackle_model::Key::new(format!("{title}.md"))
}

fn embed_cfg() -> grackle_source::config::Config {
    grackle_source::config::Config::from_toml(
            "extends = \"none\"\n[site]\nurl=\"u\"\ntitle=\"t\"\nauthor=\"a\"\n\
             [[collections]]\nname=\"posts\"\nsource=\"_posts\"\n\
             [[collections.rules]]\nmatch=\"**\"\nroute=\"/{slug}/\"\n\
             [schema]\ntags = { type = \"list\" }\n\
             [schema.fields]\n\
             embedding = 'embed(\"title: \" + title + \" tags: \" + join(tags) + \" body: \" + plain(content))'\n",
        )
        .unwrap()
}

#[test]
fn embed_text_carries_title_and_tags() {
    let p = Row {
        title: Some("T".into()),
        fields: [(
            "tags".into(),
            grackle_db::Value::str_list(vec!["a".into(), "b".into()]),
        )]
        .into(),
        ..Row::default()
    };
    assert_eq!(
        text_of(&embed_cfg(), &p, "hello").unwrap(),
        "title: T tags: a, b body: hello"
    );
}

#[test]
fn year_penalty_reorders_and_min_score_drops() {
    let a = vec![1.0, 0.0];
    let near = vec![0.999, 0.045];
    let close = vec![0.97, 0.24];
    let (p0, v0) = post("anchor", 2020, Some(a));
    let (p1, v1) = post("old", 2004, Some(near));
    let (p2, v2) = post("recent", 2019, Some(close));
    let db = mkdb(vec![p0, p1, p2]);
    let vecs = vec![v0, v1, v2];

    let raw = rank(
        &db,
        &keys(&db),
        &vecs,
        &RankPolicy {
            limit: 2,
            ..Default::default()
        },
    );
    assert_eq!(
        raw.by_post[&key("anchor")][0].0,
        key("old"),
        "raw cosine prefers the old post"
    );

    let pen = RankPolicy {
        limit: 2,
        year_penalty: Some(0.01),
        ..Default::default()
    };
    let penalized = rank(&db, &keys(&db), &vecs, &pen);
    assert_eq!(
        penalized.by_post[&key("anchor")][0].0,
        key("recent"),
        "penalty prefers the recent post"
    );

    let strict = RankPolicy {
        limit: 2,
        year_penalty: Some(0.01),
        min_score: Some(0.9),
        ..Default::default()
    };
    let dropped = rank(&db, &keys(&db), &vecs, &strict);
    assert_eq!(
        dropped.by_post[&key("anchor")].len(),
        1,
        "the penalized old post falls below min"
    );
}

#[test]
fn axis_twins_do_not_rank_each_other() {
    let v = vec![1.0, 0.0];
    let (mut en, v0) = post("a", 2020, Some(v.clone()));
    en.logical = "a.md".into();
    let (mut fr, v1) = post("a.fr", 2020, Some(v.clone()));
    fr.logical = "a.md".into();
    let (other, v2) = post("b", 2020, Some(v));
    let db = mkdb(vec![en, fr, other]);
    let r = rank(&db, &keys(&db), &[v0, v1, v2], &RankPolicy::default());
    let en_hits = &r.by_post[&key("a")];
    assert!(
        en_hits.iter().all(|(k, _)| k != &key("a.fr")),
        "a translation must not rank: {en_hits:?}"
    );
    assert_eq!(en_hits[0].0, key("b"));
}

#[test]
fn max_years_is_a_hard_cap() {
    let (p0, v0) = post("a", 2020, Some(vec![1.0, 0.0]));
    let (p1, v1) = post("b", 2004, Some(vec![1.0, 0.0]));
    let db = mkdb(vec![p0, p1]);
    let cfg = RankPolicy {
        limit: 4,
        max_years: Some(10),
        ..Default::default()
    };
    let r = rank(&db, &keys(&db), &[v0, v1], &cfg);
    assert!(r.by_post[&key("a")].is_empty());
}

#[test]
fn stale_vectors_serve_until_reprocessed() {
    let dir = std::env::temp_dir().join(format!("grackle-embed-stale-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    let src = dir.join("a.md");
    std::fs::write(&src, "---\ntitle: x\n---\nbody").unwrap();
    let mut p = Row {
        path: src.clone(),
        rel: std::path::PathBuf::from("_posts/2020/a.md"),
        collection: "posts".into(),
        rendered: true,
        title: Some("old title".into()),
        ..Row::default()
    };
    let old_hash = blake3::hash(text_of(&embed_cfg(), &p, "body").unwrap().as_bytes())
        .to_hex()
        .to_string();
    let v: Vec<f32> = (0..DIM).map(|i| i as f32).collect();
    write_vec(&vec_path(&dir, &old_hash), &v).unwrap();
    write_index(&dir, &HashMap::from([(cache_key(&p), old_hash)])).unwrap();

    p.title = Some("new title".into());
    let db = mkdb(vec![p]);
    let loaded = load(&db, &embed_cfg(), &dir).unwrap();
    assert_eq!(
        loaded.vectors[0].as_ref().unwrap(),
        &v,
        "stale vector served"
    );
    assert_eq!(loaded.pending.len(), 1, "re-embed queued");
    assert!(loaded.pending[0].text.contains("new title"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn wrong_length_cache_entries_are_rejected() {
    let dir = std::env::temp_dir().join("grackle-embed-test");
    let _ = std::fs::create_dir_all(&dir);
    let p = dir.join("bad.vec");
    std::fs::write(&p, [0u8; 12]).unwrap();
    assert!(read_vec(&p).is_none());
    let _ = std::fs::remove_file(&p);
}
