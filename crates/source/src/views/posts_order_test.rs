use super::*;
use grackle_model::Row;

fn post(url: &str, date: &str, order: Option<i64>) -> Row {
    let mut r = Row {
        collection: "notes".into(),
        url: url.into(),
        order,
        slug: url.trim_matches('/').into(),
        rel: std::path::PathBuf::from(format!("{}.md", url.trim_matches('/'))),
        rendered: true,
        ..Row::default()
    };
    r.fields
        .insert("locale".into(), grackle_db::Value::Str("en".into()));
    r.fields
        .insert("date".into(), grackle_db::Value::Str(date.into()));
    r
}

fn db() -> SiteDb {
    SiteDb::seed(vec![
        post("/a/", "2026-01-10", Some(1)),
        post("/b/", "2026-03-05", None),
        post("/c/", "2026-06-21", None),
        post("/d/", "2026-07-19", Some(9)),
    ])
}

fn cfg(clauses: &str) -> Config {
    let src = format!(
        "root = \".\"\nextends = \"none\"\n[site]\nurl = \"u\"\ntitle = \"t\"\nauthor = \"a\"\n\
             [[collections]]\nname = \"notes\"\nsource = \"_posts\"\n\
             file = [\"{{date.year}}-{{date.month}}-{{date.day}}-{{slug}}\"]\n\
             [views.g]\nfrom = \"notes\"\npath = \"/g/\"\nlayout = \"card\"\n{clauses}"
    );
    Config::from_toml(&src).expect("test config parses")
}

#[test]
fn a_where_may_name_a_declared_field() {
    use std::path::Path;
    let mut schemas = Schemas::new();
    schemas
        .add(
            Path::new(""),
            "archived = { type = \"bool\" }\n",
            Path::new(".schema.toml"),
        )
        .unwrap();

    let clauses = "[views.s]\nfrom = \"notes\"\nwhere = \"!archived\"\n";
    build_views(&cfg(clauses), &mut db(), &schemas)
        .expect("a declared field is nameable in `where`");

    let e = build_views(&cfg(clauses), &mut db(), &Schemas::new()).unwrap_err();
    assert!(format!("{e:#}").contains("unknown field"), "{e:#}");
}

#[test]
fn order_by_names_a_field_or_it_is_a_load_error() {
    let e = build_views(&cfg("order_by = \"ordre\"\n"), &mut db(), &Schemas::new())
        .unwrap_err()
        .to_string();
    assert!(e.contains("unknown field \"ordre\""), "{e}");
    assert!(e.contains("order"), "the diagnostic lists what exists: {e}");
}
