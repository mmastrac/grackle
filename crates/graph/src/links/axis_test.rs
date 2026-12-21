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

#[test]
fn a_view_link_reads_both_axis_spellings_and_the_whole_path_list() {
    for spell in ["look", "axis:look"] {
        let cfg = cfg_with(spell);
        let mut db = SiteDb::default();
        for url in ["/all/", "/fancy/all/"] {
            db.routes.push(Route::new(url.to_string()));
        }
        let space = LinkSpace::new(&cfg, &db, Path::new("."));
        let go = |href: &str| {
            resolve(&cfg, &space, Path::new(""), "/", "en", "test.md", href)
                .unwrap()
                .unwrap()
        };
        assert_eq!(go("view:hub?look=plain"), "/all/", "spelled {{{spell}}}");
        assert_eq!(
            go("view:hub?look=fancy"),
            "/fancy/all/",
            "spelled {{{spell}}}"
        );
    }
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
fn the_two_axis_link_failures_say_different_things() {
    let cfg = cfg_with("axis:look");
    let db = axis_db();
    let space = LinkSpace::new(&cfg, &db, Path::new("."));
    let err = |href: &str| {
        format!(
            "{:#}",
            resolve(&cfg, &space, Path::new(""), "/", "en", "index.md", href).unwrap_err()
        )
    };

    let e = err("flat.md?look=fancy");
    assert!(e.contains("does not spend a {look} segment"), "{e}");
    let e = err("later.md?look=fancy");
    assert!(e.contains("is not materialized"), "{e}");
    assert!(!e.contains("does not spend"), "{e}");

    let got = resolve(
        &cfg,
        &space,
        Path::new(""),
        "/",
        "en",
        "index.md",
        "later.md?look=plain",
    )
    .unwrap();
    assert_eq!(got.as_deref(), Some("/later/"));
}

#[test]
fn a_row_link_takes_the_members_url_from_the_route_it_landed_at() {
    let cfg = cfg_with("axis:look");
    let db = axis_db();
    let space = LinkSpace::new(&cfg, &db, Path::new("."));
    let go = |href: &str| resolve(&cfg, &space, Path::new(""), "/", "en", "index.md", href);

    assert_eq!(go("note.md?look=plain").unwrap().as_deref(), Some("/note/"));
    assert_eq!(
        go("note.md?look=fancy").unwrap().as_deref(),
        Some("/fancy/note/")
    );
    let self_pivot = resolve(
        &cfg,
        &space,
        Path::new(""),
        "/note/",
        "en",
        "note.md",
        ".?look=fancy",
    )
    .unwrap();
    assert_eq!(self_pivot.as_deref(), Some("/fancy/note/"));
}

#[test]
fn a_one_axis_selector_leaves_the_other_axes_canonical() {
    let cfg = Config::from_toml(
        "root = \".\"\nextends = \"none\"\n\
             [site]\nurl = \"u\"\ntitle = \"t\"\nauthor = \"a\"\n\
             [axes.look]\nvalues = [\"plain\", \"fancy\"]\nfield = \"look\"\n\
             [axes.flavor]\nvalues = [\"sweet\", \"salty\"]\nfield = \"flavor\"\n",
    )
    .unwrap();
    let mut db = SiteDb::seed(Vec::new());
    let key = grackle_db::Key::new("page.md");
    db.rows.push(grackle_model::Row {
        key: key.clone(),
        path: PathBuf::from("page.md"),
        rel: PathBuf::from("page.md"),
        url: "/plain/sweet/page/".into(),
        rendered: true,
        fields: std::collections::BTreeMap::from([(
            "locale".into(),
            grackle_db::Value::Str("en".into()),
        )]),
        logical: "page.md".into(),
        axis: ["look", "flavor"]
            .into_iter()
            .map(|n| grackle_model::RowAxis { name: n.into() })
            .collect(),
        ..Default::default()
    });
    for look in ["plain", "fancy"] {
        for flavor in ["sweet", "salty"] {
            db.routes.push(Route {
                row: Some(key.clone()),
                source: Some(PathBuf::from("page.md")),
                axis: vec![
                    AxisMember {
                        axis: "look".into(),
                        value: look.into(),
                        field: "look".into(),
                        canonical: look == "plain",
                    },
                    AxisMember {
                        axis: "flavor".into(),
                        value: flavor.into(),
                        field: "flavor".into(),
                        canonical: flavor == "sweet",
                    },
                ],
                ..Route::new(format!("/{look}/{flavor}/page/"))
            });
        }
    }
    let space = LinkSpace::new(&cfg, &db, Path::new("."));
    let go = |href: &str| {
        resolve(&cfg, &space, Path::new(""), "/", "en", "index.md", href)
            .unwrap()
            .unwrap()
    };
    assert_eq!(go("page.md?look=fancy"), "/fancy/sweet/page/");
    assert_eq!(go("page.md?flavor=salty"), "/plain/salty/page/");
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

#[test]
fn only_a_legible_axis_typo_warns() {
    let cfg = Config::from_toml(
        "root = \".\"\nextends = \"none\"\n\
             [site]\nurl = \"u\"\ntitle = \"t\"\nauthor = \"a\"\n\
             [axes.palette]\nvalues = [\"plain\"]\nfield = \"theme\"\n\
             [axes.ab]\nvalues = [\"x\"]\nfield = \"ab\"\n",
    )
    .unwrap();
    let say = |k: &str| misspelled_axis(&cfg, "p.md", "x.md?k=v", k);

    assert!(say("Palette").unwrap().contains("case counts"));
    assert!(say("palete").unwrap().contains("did you mean `?palette=`"));
    assert!(say("theme").unwrap().contains("is the FIELD"));
    assert_eq!(say("palette"), None);
    assert_eq!(say("utm"), None);
    assert_eq!(say("page"), None);
    assert_eq!(say("id"), None);
    assert!(say("ib").unwrap().contains("did you mean `?ab=`"));
}
