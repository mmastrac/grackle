use super::*;
use grackle_model::Route;

#[allow(clippy::too_many_arguments)]
pub(super) fn resolve(
    cfg: &Config,
    space: &LinkSpace,
    linking_dir: &Path,
    url_dir: &str,
    locale: &str,
    source: &str,
    href: &str,
) -> Result<Option<String>> {
    super::resolve(
        cfg,
        space,
        linking_dir,
        url_dir,
        locale,
        source,
        Cite::Link,
        href,
    )
}

#[test]
fn a_directory_link_resolves_to_its_index() {
    let cfg: Config = Config::from_toml(
        "root = \".\"\nextends = \"none\"\n[site]\nurl = \"u\"\ntitle = \"t\"\nauthor = \"a\"\n",
    )
    .unwrap();
    let mut db = SiteDb::seed(Vec::new());
    db.rows.push(grackle_model::Row {
        key: grackle_db::Key::new("writing/saturn/index.md"),
        path: PathBuf::from("writing/saturn/index.md"),
        rel: PathBuf::from("writing/saturn/index.md"),
        version: 0,
        url: "/writing/saturn/".into(),
        rendered: true,
        size: 0,
        title: None,
        order: None,
        theme: None,
        shell: None,
        fields: std::collections::BTreeMap::from([(
            "locale".into(),
            grackle_db::Value::Str("en".into()),
        )]),
        images: Default::default(),
        logical: "writing/saturn/index.md".into(),
        claimed: false,
        ..Default::default()
    });
    let space = LinkSpace::new(&cfg, &db, Path::new("."));

    let got = resolve(
        &cfg,
        &space,
        Path::new(""),
        "/",
        "en",
        "index.md",
        "writing/saturn/",
    )
    .unwrap();
    assert_eq!(got.as_deref(), Some("/writing/saturn/"));

    let got = resolve(
        &cfg,
        &space,
        Path::new(""),
        "/",
        "en",
        "index.md",
        "/writing/saturn#rings",
    )
    .unwrap();
    assert_eq!(got.as_deref(), Some("/writing/saturn/#rings"));

    let e = resolve(
        &cfg,
        &space,
        Path::new(""),
        "/",
        "en",
        "i.md",
        "writing/pluto/",
    )
    .unwrap_err()
    .to_string();
    assert!(e.contains("matches no source file or route"), "{e}");
}

#[test]
fn view_links_are_locale_aware() {
    let cfg: Config = Config::from_toml(
            "root = \".\"\nextends = \"none\"\n[site]\nurl = \"u\"\ntitle = \"t\"\nauthor = \"a\"\n\
             [[collections]]\nname = \"blog\"\nsource = \"_posts\"\n\
             [axes.locale]\nvalues = [\"en\", \"fr\"]\nfield = \"locale\"\n\
             [views.published]\nfrom = \"blog\"\n\
             [views.tag_index]\nfrom = \"published\"\ngroup_by = \"tags\"\n\
             paths = [\"/{axis:locale}/blog/tags/{key}/\", \"/blog/tags/{key}/\"]\nlayout = \"card\"\n",
        )
        .unwrap();
    let mut db = SiteDb::default();
    for url in [
        "/blog/tags/meta/",
        "/fr/blog/tags/meta/",
        "/blog/tags/rust/",
    ] {
        db.routes.push(Route::new(url.to_string()));
    }
    let space = LinkSpace::new(&cfg, &db, Path::new("."));
    let go = |locale: &str, href: &str| {
        resolve(&cfg, &space, Path::new(""), "/", locale, "test.md", href)
    };

    let url = go("fr", "view:tag_index/meta").unwrap().unwrap();
    assert_eq!(url, "/fr/blog/tags/meta/");
    let url = go("en", "view:tag_index/meta").unwrap().unwrap();
    assert_eq!(url, "/blog/tags/meta/");
    let url = go("fr", "view:tag_index/rust").unwrap().unwrap();
    assert_eq!(url, "/blog/tags/rust/");
    let err = format!("{:#}", go("en", "view:tag_index/nope").unwrap_err());
    assert!(err.contains("not materialized"), "{err}");
}

#[test]
fn a_view_link_into_a_date_grouped_view_resolves() {
    let cfg: Config = Config::from_toml(
        "root = \".\"\nextends = \"none\"\n[site]\nurl = \"u\"\ntitle = \"t\"\nauthor = \"a\"\n\
             [[collections]]\nname = \"blog\"\nsource = \"_posts\"\n\
             [views.published]\nfrom = \"blog\"\n\
             [views.yearly]\nfrom = \"published\"\ngroup_by = \"date.year\"\n\
             path = \"/blog/{year}/\"\nlayout = \"card\"\n",
    )
    .unwrap();
    let mut db = SiteDb::default();
    db.routes.push(Route::new("/blog/2022/".to_string()));
    let space = LinkSpace::new(&cfg, &db, Path::new("."));
    let got = resolve(
        &cfg,
        &space,
        Path::new(""),
        "/",
        "en",
        "test.md",
        "view:yearly/2022",
    );
    let url = got.unwrap().unwrap();
    assert_eq!(url, "/blog/2022/");
}

#[test]
fn the_suggested_citation_round_trips() {
    let cfg: Config = Config::from_toml(
        "root = \".\"\nextends = \"none\"\n[site]\nurl = \"u\"\ntitle = \"t\"\nauthor = \"a\"\n\
             [[collections]]\nname = \"blog\"\nsource = \"_posts\"\n\
             [views.published]\nfrom = \"blog\"\n\
             [views.feed]\nfrom = \"published\"\nlayout = \"card\"\n\
             [views.yearly]\nfrom = \"published\"\ngroup_by = \"date.year\"\n\
             path = \"/blog/{year}/\"\nlayout = \"card\"\n\
             [views.monthly]\nfrom = \"yearly\"\ngroup_by = \"date.month\"\n\
             path = \"/blog/{year}/{month}/\"\nlayout = \"card\"\n",
    )
    .unwrap();
    let mut db = SiteDb::default();

    let mut paged = Route::new("/feed/page/2/".to_string());
    paged.view = Some("feed".to_string());
    paged.key = Some("page 2".to_string());
    db.routes.push(paged);

    let mut deep = Route::new("/blog/2022/3/".to_string());
    deep.view = Some("monthly".to_string());
    deep.key = Some("2022-03".to_string());
    deep.params = vec![
        ("date.year".to_string(), "2022".to_string()),
        ("date.month".to_string(), "3".to_string()),
    ];
    db.routes.push(deep);

    let space = LinkSpace::new(&cfg, &db, Path::new("."));
    let raw = |href: &str| {
        format!(
            "{:#}",
            resolve(&cfg, &space, Path::new(""), "/", "en", "test.md", href).unwrap_err()
        )
    };

    let err = raw("/feed/page/2/");
    assert!(err.contains("\"view:feed\""), "{err}");

    let err = raw("/blog/2022/3/");
    assert!(err.contains("\"view:monthly/2022/3\""), "{err}");
}

#[test]
fn key_names_the_innermost_group_level() {
    let cfg: Config = Config::from_toml(
        "root = \".\"\nextends = \"none\"\n[site]\nurl = \"u\"\ntitle = \"t\"\nauthor = \"a\"\n\
             [[collections]]\nname = \"blog\"\nsource = \"_posts\"\n\
             [records.topic.rust]\nslug = \"rs\"\n\
             [records.ext.markdown]\nslug = \"md\"\n\
             [views.published]\nfrom = \"blog\"\n\
             [views.bytopic]\nfrom = \"published\"\ngroup_by = \"topic\"\n\
             path = \"/x/{topic}/\"\nlayout = \"card\"\n\
             [views.byext]\nfrom = \"bytopic\"\ngroup_by = \"ext\"\n\
             path = \"/x/{topic}/{key}/\"\nlayout = \"card\"\n",
    )
    .unwrap();
    let mut db = SiteDb::default();
    db.routes.push(Route::new("/x/rs/md/".to_string()));
    let space = LinkSpace::new(&cfg, &db, Path::new("."));
    let url = resolve(
        &cfg,
        &space,
        Path::new(""),
        "/",
        "en",
        "test.md",
        "view:byext/rust/markdown",
    )
    .unwrap()
    .unwrap();
    assert_eq!(url, "/x/rs/md/");
}
