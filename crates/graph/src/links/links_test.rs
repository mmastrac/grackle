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
