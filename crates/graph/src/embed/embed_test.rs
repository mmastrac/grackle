use super::*;
use grackle_model::Row;

fn mkdb(posts: Vec<Row>) -> SiteDb {
    SiteDb::seed(posts)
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
