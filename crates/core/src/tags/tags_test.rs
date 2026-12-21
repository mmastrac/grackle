use super::*;
use std::collections::HashMap;

fn ctx(db: &SiteDb) -> Ctx<'_> {
    Ctx::new(db, "", "test.md")
}

#[test]
fn passes_through_plain_text() {
    let db = SiteDb::default();
    assert_eq!(expand("hello world", &ctx(&db)).unwrap(), "hello world");
}

#[test]
fn expands_baseurl() {
    let db = SiteDb::default();
    let c = Ctx::new(&db, "/pre", "t");
    assert_eq!(
        expand("a {{ site.baseurl }}/x b", &c).unwrap(),
        "a /pre/x b"
    );
}

#[test]
fn image_modes_map_to_classes() {
    let db = SiteDb::default();
    let c = ctx(&db);
    assert!(expand("{% image right a/b.png %}", &c)
        .unwrap()
        .contains("class='image floatright'"));
    assert!(expand("{% image left a/b.png %}", &c)
        .unwrap()
        .contains("class='image floatleft'"));
    assert!(expand("{% image a/b.png %}", &c)
        .unwrap()
        .contains("class='image standard'"));
    assert!(expand("{% image a/b.png %}", &c)
        .unwrap()
        .contains("src='/a/b.png'"));
}

#[test]
fn image_uses_thumbnail_url_when_present() {
    let db = SiteDb::default();
    let mut map = HashMap::new();
    map.insert(
        Ask::thumb("a/b.png"),
        thumb("/static/deadbeef.jpg", Some((640, 480))),
    );
    let c = Ctx {
        thumbs: Some(&map),
        ..Ctx::new(&db, "", "t")
    };
    let out = expand("{% image right a/b.png %}", &c).unwrap();
    assert!(out.contains("<img src='/static/deadbeef.jpg'"), "{out}");
    assert!(out.contains("href='/a/b.png'"), "{out}");
    assert!(out.contains("width='640' height='480'"), "{out}");
}

fn thumb(url: &str, dims: Option<(u32, u32)>) -> grackle_media::thumbs::Thumb {
    grackle_media::thumbs::Thumb {
        cache_path: std::path::PathBuf::new(),
        address: url.to_string(),
        url: url.to_string(),
        dims,
        rendition: Rendition::THUMB,
    }
}

#[test]
fn image_omits_dimensions_when_the_thumb_pass_could_not_measure() {
    let db = SiteDb::default();
    let mut map = HashMap::new();
    map.insert(Ask::thumb("a/b.png"), thumb("/static/deadbeef.jpg", None));
    let c = Ctx {
        thumbs: Some(&map),
        ..Ctx::new(&db, "", "t")
    };
    let out = expand("{% image a/b.png %}", &c).unwrap();
    assert!(!out.contains("width="), "{out}");
    assert!(!out.contains("height="), "{out}");
}

#[test]
fn image_asks_finds_every_tag_and_strips_mode() {
    let body = "x {% image a.png %} y {% image left dir/b.jpg %} z {% image inline c.gif %}";
    assert_eq!(
        image_asks(body),
        vec![
            Ask::thumb("a.png"),
            Ask::thumb("dir/b.jpg"),
            Ask::thumb("c.gif"),
        ]
    );
}

#[test]
fn an_image_tag_carries_its_ask() {
    assert_eq!(
        image_asks("{% image right cover.png width=256 %}"),
        vec![Ask::new("cover.png", Rendition::width(256))]
    );
    assert_eq!(
        image_asks("{% image a.png width=256 %} {% image a.png width=512 %}").len(),
        2
    );

    let db = SiteDb::default();
    let mut map = HashMap::new();
    map.insert(
        Ask::new("a.png", Rendition::width(256)),
        thumb("/static/small.jpg", None),
    );
    map.insert(Ask::thumb("a.png"), thumb("/static/big.jpg", None));
    let c = Ctx {
        thumbs: Some(&map),
        ..Ctx::new(&db, "", "t")
    };
    assert!(expand("{% image a.png width=256 %}", &c)
        .unwrap()
        .contains("src='/static/small.jpg'"));
    assert!(expand("{% image a.png %}", &c)
        .unwrap()
        .contains("src='/static/big.jpg'"));
}

#[test]
fn an_unparseable_ask_is_an_error_naming_the_file() {
    let db = SiteDb::default();
    let c = ctx(&db);
    for (tag, want) in [
        ("{% image a.png 256 %}", "not a parameter"),
        ("{% image a.png height=90 %}", "unknown parameter"),
        ("{% image a.png width=wide %}", "not a pixel count"),
        ("{% image a.png width=0 %}", "asks for nothing"),
    ] {
        let e = expand(tag, &c).unwrap_err().to_string();
        assert!(e.contains(want), "{tag}: {e}");
        assert!(e.contains("test.md"), "{tag}: {e}");
    }
}

#[test]
fn unknown_tags_survive_rather_than_vanish() {
    let db = SiteDb::default();
    let s = expand("x {% highlight ruby %} y", &ctx(&db)).unwrap();
    assert!(s.contains("{% highlight ruby %}"), "{s}");
}

#[test]
fn prepend_baseurl_form_expands() {
    let db = SiteDb::default();
    let c = Ctx::new(&db, "/pre", "t");
    assert_eq!(
        expand(
            "<a href=\"{{ '/blog' | prepend: site.baseurl }}\">x</a>",
            &c
        )
        .unwrap(),
        "<a href=\"/pre/blog\">x</a>"
    );
}

#[test]
fn other_filter_pipelines_are_left_alone() {
    let db = SiteDb::default();
    let s = expand("{{ page.title | escape }}", &ctx(&db)).unwrap();
    assert!(s.contains("{{ page.title | escape }}"), "{s}");
}

#[test]
fn view_must_name_a_routeless_view() {
    let db = SiteDb::default();
    let e = expand("{% view nope %}", &ctx(&db))
        .unwrap_err()
        .to_string();
    assert!(e.contains("matches no routeless view"), "{e}");
    assert!(e.contains("test.md"), "{e}");
}

#[test]
fn parameterised_include_is_a_hard_error() {
    let db = SiteDb::default();
    let c = ctx(&db);
    let e = expand("{% include article.html margin_html=x %}", &c)
        .unwrap_err()
        .to_string();
    assert!(e.contains("deliberately"), "{e}");
}

#[test]
fn include_without_a_configured_dir_is_an_error() {
    let db = SiteDb::default();
    let e = expand("{% include social.html %}", &ctx(&db))
        .unwrap_err()
        .to_string();
    assert!(e.contains("no includes directory"), "{e}");
}

fn includes(who: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("grackle-includes-{who}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for (name, body) in files {
        std::fs::write(dir.join(name), body).unwrap();
    }
    dir
}

#[test]
fn a_self_include_is_refused() {
    let dir = includes("self", &[("a.html", "{% include a.html %}")]);
    let db = SiteDb::default();
    let c = Ctx {
        includes: Some(dir),
        ..Ctx::new(&db, "", "t")
    };
    let e = expand("{% include a.html %}", &c).unwrap_err().to_string();
    assert!(e.contains("is a cycle"), "{e}");
    assert!(e.contains("a.html -> "), "{e}");
}

#[test]
fn a_mutual_include_is_refused() {
    let dir = includes(
        "mutual",
        &[
            ("a.html", "{% include b.html %}"),
            ("b.html", "{% include a.html %}"),
        ],
    );
    let db = SiteDb::default();
    let c = Ctx {
        includes: Some(dir),
        ..Ctx::new(&db, "", "t")
    };
    let e = expand("{% include a.html %}", &c).unwrap_err().to_string();
    assert!(e.contains("is a cycle"), "{e}");
    assert!(e.contains("a.html -> ") && e.contains("b.html -> "), "{e}");
}

#[test]
fn an_includes_widgets_count_as_used() {
    let dir = includes("widget", &[("w.html", "{% note %}hi{% endnote %}")]);
    let db = SiteDb::default();
    let mut w = std::collections::BTreeMap::new();
    w.insert(
        "note".to_string(),
        grackle_source::config::WidgetDef {
            template: "<n>{body}</n>".to_string(),
            head: Some("<link rel=\"note\">".to_string()),
        },
    );
    let c = Ctx {
        includes: Some(dir),
        widgets: Some(&w),
        ..Ctx::new(&db, "", "t")
    };
    let mut used = std::collections::BTreeSet::new();
    let out = expand_used("{% include w.html %}", &c, &mut used).unwrap();
    assert!(out.contains("<n>hi</n>"), "{out}");
    assert!(used.contains("note"), "{used:?}");
}
