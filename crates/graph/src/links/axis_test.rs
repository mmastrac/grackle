use super::links_test::resolve;
use super::*;
use grackle_model::AxisMember;
use grackle_model::Route;

fn cfg_with(spell: &str) -> Config {
    Config::from_toml(&format!(
        "root = \".\"\nextends = \"none\"\n\
             [site]\nurl = \"u\"\ntitle = \"t\"\nauthor = \"a\"\n\
             [axes.look]\nvalues = [\"plain\", \"fancy\"]\nfield = \"look\"\n\
             [[collections]]\nname = \"blog\"\nsource = \"_posts\"\n\
             [views.published]\nfrom = \"blog\"\n\
             [views.hub]\nfrom = \"published\"\nlayout = \"card\"\naxis = \"look\"\n\
             paths = [\"/{{{spell}}}/all/\", \"/all/\"]\n"
    ))
    .unwrap()
}

fn axis_db() -> SiteDb {
    let mut db = SiteDb::seed(Vec::new());
    let key = grackle_db::Key::new("note.md");
    db.rows.push(grackle_model::Row {
        key: key.clone(),
        path: PathBuf::from("note.md"),
        rel: PathBuf::from("note.md"),
        url: "/note/".into(),
        rendered: true,
        fields: std::collections::BTreeMap::from([(
            "locale".into(),
            grackle_db::Value::Str("en".into()),
        )]),
        logical: "note.md".into(),
        axis: vec![grackle_model::RowAxis {
            name: "look".into(),
        }],
        ..Default::default()
    });
    let member = |value: &str, canonical: bool, url: &str| Route {
        row: Some(key.clone()),
        source: Some(PathBuf::from("note.md")),
        axis: vec![AxisMember {
            axis: "look".into(),
            value: value.into(),
            field: "look".into(),
            canonical,
        }],
        ..Route::new(url.to_string())
    };
    db.routes.push(member("plain", true, "/note/"));
    db.routes.push(member("fancy", false, "/fancy/note/"));

    let flat = grackle_db::Key::new("flat.md");
    db.rows.push(grackle_model::Row {
        key: flat.clone(),
        path: PathBuf::from("flat.md"),
        rel: PathBuf::from("flat.md"),
        url: "/flat/".into(),
        rendered: true,
        fields: std::collections::BTreeMap::from([(
            "locale".into(),
            grackle_db::Value::Str("en".into()),
        )]),
        logical: "flat.md".into(),
        ..Default::default()
    });
    db.routes.push(Route {
        row: Some(flat),
        source: Some(PathBuf::from("flat.md")),
        ..Route::new("/flat/".to_string())
    });

    let later = grackle_db::Key::new("later.md");
    db.rows.push(grackle_model::Row {
        key: later,
        path: PathBuf::from("later.md"),
        rel: PathBuf::from("later.md"),
        url: "/later/".into(),
        rendered: true,
        on_demand: true,
        fields: std::collections::BTreeMap::from([(
            "locale".into(),
            grackle_db::Value::Str("en".into()),
        )]),
        logical: "later.md".into(),
        axis: vec![grackle_model::RowAxis {
            name: "look".into(),
        }],
        ..Default::default()
    });
    db
}

#[test]
fn a_misspelled_axis_ships_literally_and_warns() {
    let cfg = cfg_with("axis:look");
    let db = axis_db();
    let space = LinkSpace::new(&cfg, &db, Path::new("."));
    let go =
        |href: &str| resolve(&cfg, &space, Path::new(""), "/", "en", "index.md", href).unwrap();

    assert_eq!(go("note.md?lok=fancy").as_deref(), Some("/note/?lok=fancy"));
    assert_eq!(go("note.md?utm=x").as_deref(), Some("/note/?utm=x"));

    let w = space.take_warnings();
    assert_eq!(w.len(), 1, "{w:?}");
    assert!(
        w[0].starts_with("index.md: link \"note.md?lok=fancy\""),
        "{}",
        w[0]
    );
    assert!(w[0].contains("did you mean `?look=`"), "{}", w[0]);
    assert!(space.take_warnings().is_empty());
}
