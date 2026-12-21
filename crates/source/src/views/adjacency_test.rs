use super::*;
use grackle_model::Row;

fn post(collection: &str, url: &str, date: Option<&str>, draft: bool) -> Row {
    let mut r = Row {
        rel: std::path::PathBuf::from(format!(
            "{collection}/{}.md",
            url.trim_matches('/').replace('/', "-")
        )),
        collection: collection.into(),
        url: url.into(),
        slug: url.trim_matches('/').replace('/', "-"),
        fields: BTreeMap::from([("draft".to_string(), grackle_db::Value::Bool(draft))]),
        ..Row::default()
    };
    if let Some(d) = date {
        r.fields
            .insert("date".into(), grackle_db::Value::Str(d.into()));
    }
    r.fields
        .insert("locale".into(), grackle_db::Value::Str("en".into()));
    r
}

fn cfg(extra: &str) -> Config {
    Config::from_toml(&format!(
        "root = \".\"\nextends = \"none\"\n[site]\nurl = \"u\"\ntitle = \"t\"\nauthor = \"a\"\n\
             [schema]\ndate = {{ type = \"date\" }}\ndraft = {{ type = \"bool\" }}\n\
             [[collections]]\nname = \"posts\"\nsource = \"_posts\"\n\
             file = [\"{{date.year}}-{{date.month}}-{{date.day}}-{{slug}}\"]\n{extra}"
    ))
    .expect("test config parses")
}

fn schemas(c: &Config) -> Schemas {
    let mut s = Schemas::new();
    s.set_site(c.schema.decls.clone(), "[schema]")
        .expect("test schema");
    s
}

fn seq(db: &SiteDb, collection: &str) -> Vec<String> {
    db.adjacency[collection]
        .iter()
        .filter_map(|k| db.rows.get(k))
        .map(|r| r.url.clone())
        .collect()
}

#[test]
fn each_collection_gets_its_own_sequence() {
    let c = cfg("[[collections]]\nname = \"notes\"\n\
                     source = \"_notes\"\nfile = [\"{{date.year}}-{{date.month}}-{{date.day}}-{{slug}}\"]\n");
    let mut db = SiteDb::seed(vec![
        post("posts", "/blog/jan/", Some("2026-01-01"), false),
        post("notes", "/notes/feb/", Some("2026-02-01"), false),
        post("posts", "/blog/mar/", Some("2026-03-01"), false),
        post("notes", "/notes/apr/", Some("2026-04-01"), false),
    ]);
    build_adjacency(&c, &mut db, &schemas(&c)).unwrap();
    assert_eq!(seq(&db, "posts"), ["/blog/mar/", "/blog/jan/"]);
    assert_eq!(seq(&db, "notes"), ["/notes/apr/", "/notes/feb/"]);
}

#[test]
fn the_diagnostic_walk_is_chronological_and_unfiltered() {
    let c = cfg("");
    let mut db = SiteDb::seed(vec![
        post("posts", "/blog/jan/", Some("2026-01-01"), false),
        post("posts", "/blog/feb/", Some("2026-02-01"), true),
        post("posts", "/blog/mar/", Some("2026-03-01"), false),
    ]);
    build_adjacency(&c, &mut db, &schemas(&c)).unwrap();
    assert_eq!(
        seq(&db, "posts"),
        ["/blog/mar/", "/blog/feb/", "/blog/jan/"],
        "the raw table walk includes a dated draft. The relation engine \
             excludes it from a page"
    );
}
