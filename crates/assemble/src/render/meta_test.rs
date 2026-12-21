use super::*;
use grackle_source::config::Config;

fn cfg(meta: &str) -> Config {
    Config::from_toml(&format!(
        "extends = \"none\"\n[site]\nurl = \"u\"\ntitle = \"t\"\nauthor = \"a\"\n\
             [html.head.meta]\n{meta}"
    ))
    .expect("config parses")
}

fn declared() -> grackle_db::filter::Schema {
    let mut s = grackle_db::filter::Schema::new();
    s.insert("noindex", grackle_db::filter::Type::Bool);
    s.insert("shell", grackle_db::filter::Type::Str);
    s
}

fn row(noindex: bool) -> grackle_model::Row {
    let mut r = grackle_model::Row::default();
    if noindex {
        r.fields
            .insert("noindex".into(), grackle_db::filter::Value::Bool(true));
    }
    r
}

fn site() -> Site<'static> {
    Site {
        url: "https://e.com",
        baseurl: "",
        title: "T",
        author: "Ada",
        email: None,
        icon: "",
    }
}

fn eval(m: &Metas, r: &grackle_model::Row) -> Vec<MetaItem> {
    eval_metas(m, r, &site(), "Hello", "/u/")
}

fn pairs(items: &[MetaItem]) -> Vec<(Tag, String, String)> {
    items
        .iter()
        .map(|m| (m.tag, m.key.clone(), m.value.clone()))
        .collect()
}

#[test]
fn absolute_joins_once_and_passes_absolutes_through() {
    let s = Site {
        url: "https://e.com/",
        baseurl: "/sub",
        ..site()
    };
    assert_eq!(s.absolute("/a/"), "https://e.com/sub/a/");
    assert_eq!(s.absolute("/"), "https://e.com/sub/");
    assert_eq!(s.absolute(&s.absolute("/a/")), "https://e.com/sub/a/");
    assert_eq!(site().absolute("/a/"), "https://e.com/a/");
    assert_eq!(site().base(), "https://e.com");
}

#[test]
fn a_declared_meta_is_emitted_only_when_its_expression_says_so() {
    let c = cfg("robots = 'noindex ? \"noindex,follow\" : \"\"'\n");
    let m = compile_metas(&c, &declared()).unwrap();

    assert_eq!(
        pairs(&eval(&m, &row(true))),
        vec![(
            Tag::Meta,
            "robots".to_string(),
            "noindex,follow".to_string()
        )]
    );
    assert!(eval(&m, &row(false)).is_empty());
}

#[test]
fn the_environment_carries_the_head_and_the_site() {
    let c = Config::from_toml(
        "extends = \"none\"\n[site]\nurl = \"u\"\ntitle = \"t\"\nauthor = \"a\"\n\
             [html.head.property]\n\"og:title\" = 'title'\n\"og:url\" = 'url'\n\
             [html.head.meta]\nauthor = 'site.author'\npath = 'relative(url)'\n",
    )
    .unwrap();
    let m = compile_metas(&c, &declared()).unwrap();
    let got: Vec<(String, String)> = eval(&m, &row(false))
        .into_iter()
        .map(|m| (m.key, m.value))
        .collect();
    assert!(
        got.contains(&("og:title".into(), "Hello".into())),
        "{got:?}"
    );
    assert!(
        got.contains(&("og:url".into(), "https://e.com/u/".into())),
        "`url` binds absolute: {got:?}"
    );
    assert!(
        got.contains(&("path".into(), "/u/".into())),
        "`relative(url)` recovers the path: {got:?}"
    );
    assert!(got.contains(&("author".into(), "Ada".into())), "{got:?}");
}

#[test]
fn baseurl_rides_absolute_urls_exactly_once() {
    let c = Config::from_toml(
        "extends = \"none\"\n[site]\nurl = \"u\"\ntitle = \"t\"\nauthor = \"a\"\n\
             [html.head.link]\ncanonical = 'url'\n\
             [html.head.property]\n\"og:site\" = 'site.url + \"/\"'\n",
    )
    .unwrap();
    let m = compile_metas(&c, &declared()).unwrap();
    let site = Site {
        baseurl: "/sub",
        ..site()
    };
    let got: Vec<(String, String)> = eval_metas(&m, &row(false), &site, "Hello", "/u/")
        .into_iter()
        .map(|m| (m.key, m.value))
        .collect();
    assert!(
        got.contains(&("canonical".into(), "https://e.com/sub/u/".into())),
        "{got:?}"
    );
    assert!(
        got.contains(&("og:site".into(), "https://e.com/sub/".into())),
        "{got:?}"
    );
}

#[test]
fn an_undeclared_name_is_a_load_error_naming_its_table() {
    let c = cfg("x = 'nope'\n");
    let e = format!("{:#}", compile_metas(&c, &declared()).unwrap_err());
    assert!(e.contains("[html.head.meta] x"), "{e}");
    assert!(e.contains("unknown field `nope`"), "{e}");
}

#[test]
fn an_expand_emits_one_alternate_per_pool_member() {
    let c = Config::from_toml(
            "extends = \"none\"\n[site]\nurl = \"u\"\ntitle = \"t\"\nauthor = \"a\"\n\
             [schema]\nlocale = { type = \"string\" }\n\
             [axes.locale]\nvalues = [\"en\", \"fr\"]\nfield = \"locale\"\n\
             [html.head.link]\nalternate = { from = \"axis.locale\", hreflang = 'locale', href = 'url' }\n",
        )
        .unwrap();
    let mut decl = declared();
    decl.insert("locale", grackle_db::filter::Type::Str);
    let m = compile_metas(&c, &decl).unwrap();
    let mut en = grackle_model::Row::default();
    en.fields
        .insert("locale".into(), grackle_db::filter::Value::Str("en".into()));
    en.url = "/a/".into();
    let mut fr = grackle_model::Row::default();
    fr.fields
        .insert("locale".into(), grackle_db::filter::Value::Str("fr".into()));
    fr.url = "/fr/a/".into();
    let alts = eval_expands(&m, &site(), "T", &c, |_| {
        vec![
            ExpandMember {
                row: &en,
                url: "/a/",
                member: "en".into(),
            },
            ExpandMember {
                row: &fr,
                url: "/fr/a/",
                member: "fr".into(),
            },
        ]
    });
    let got: Vec<_> = alts
        .iter()
        .map(|a| (a.hreflang.clone(), a.href.clone()))
        .collect();
    assert_eq!(
        got,
        vec![
            (Some("en".into()), "https://e.com/a/".into()),
            (Some("fr".into()), "https://e.com/fr/a/".into()),
        ]
    );
    assert!(eval_expands(&m, &site(), "T", &c, |_| {
        vec![ExpandMember {
            row: &en,
            url: "/a/",
            member: "en".into(),
        }]
    })
    .is_empty());
}

#[test]
fn a_fold_expand_emits_per_route_and_rel_frees_the_key() {
    let c = Config::from_toml(
            "extends = \"none\"\n[site]\nurl = \"u\"\ntitle = \"t\"\nauthor = \"a\"\n\
             [html.head.link]\n\
             feed = { where = \"shell == 'atom'\", rel = '\"alternate\"', type = '\"application/atom+xml\"', title = 'site.title', href = 'url' }\n",
        )
        .unwrap();
    let m = compile_metas(&c, &declared()).unwrap();
    let r = grackle_model::Row::default();
    let items = eval_fold_expands(&m, &site(), "Hello", |_filter| {
        vec![(&r as &dyn grackle_db::filter::Row, "/atom.xml")]
    });
    assert_eq!(items.len(), 1, "{items:?}");
    assert_eq!(items[0].tag, Tag::Link);
    assert_eq!(items[0].key, "alternate", "rel beats the key");
    assert_eq!(items[0].value, "https://e.com/atom.xml");
    let attrs: std::collections::BTreeMap<_, _> = items[0].attrs.iter().cloned().collect();
    assert_eq!(attrs.get("title").map(String::as_str), Some("T"));
    assert_eq!(
        attrs.get("type").map(String::as_str),
        Some("application/atom+xml")
    );
    let both = eval_fold_expands(&m, &site(), "Hello", |_| {
        vec![
            (&r as &dyn grackle_db::filter::Row, "/atom.xml"),
            (&r as &dyn grackle_db::filter::Row, "/notes/atom.xml"),
        ]
    });
    assert_eq!(both.len(), 2, "{both:?}");
    assert!(eval_fold_expands(&m, &site(), "Hello", |_| vec![]).is_empty());
}

#[test]
fn an_expand_pool_is_axis_or_where() {
    for (entry, expect) in [
        ("from = \"shell.atom\", ", "`where = \"<predicate>\"`"),
        (
            "from = \"posts\", ",
            "a named pool is spelled `axis.<name>`",
        ),
        ("from = \"axis.locale\", where = \"!noindex\", ", "not both"),
    ] {
        let c = Config::from_toml(&format!(
            "extends = \"none\"\n[site]\nurl = \"u\"\ntitle = \"t\"\nauthor = \"a\"\n\
                 [axes.locale]\nvalues = [\"en\"]\nfield = \"locale\"\n\
                 [html.head.link]\nfeed = {{ {entry}href = 'url' }}\n"
        ))
        .unwrap();
        let e = format!("{:#}", compile_metas(&c, &declared()).unwrap_err());
        assert!(e.contains("[html.head.link] feed"), "{e}");
        assert!(e.contains(expect), "{entry} -> {e}");
    }
}

#[test]
fn require_on_an_undeclared_axis_refuses_at_load() {
    let head = "[html.head.link]\n\
             alternate = { from = \"axis.locale\", require = true, href = 'url' }\n";
    let c = Config::from_toml(&format!(
        "extends = \"none\"\n[site]\nurl = \"u\"\ntitle = \"t\"\nauthor = \"a\"\n{head}"
    ))
    .unwrap();
    let e = format!("{:#}", compile_metas(&c, &declared()).unwrap_err());
    assert!(e.contains("require = true"), "{e}");
    assert!(e.contains("[axes.locale]"), "{e}");

    let head = "[html.head.link]\n\
             alternate = { from = \"axis.locale\", href = 'url' }\n";
    let c = Config::from_toml(&format!(
        "extends = \"none\"\n[site]\nurl = \"u\"\ntitle = \"t\"\nauthor = \"a\"\n{head}"
    ))
    .unwrap();
    assert!(compile_metas(&c, &declared()).is_ok());
}

#[test]
fn the_tags_escape_and_render_in_declaration_order() {
    let items = vec![
        MetaItem::simple(Tag::Meta, "a".into(), "one".into()),
        MetaItem::simple(Tag::Property, "b".into(), "a \"quoted\" & escaped".into()),
        MetaItem::simple(Tag::Link, "canonical".into(), "https://e.com/".into()),
    ];
    let out = meta_tags(&items);
    assert!(out.contains("<meta name=\"a\" content=\"one\">"), "{out}");
    assert!(out.contains("<meta property=\"b\""), "{out}");
    assert!(out.contains("<link rel=\"canonical\" href="), "{out}");
    assert!(out.find("name=\"a\"") < out.find("property=\"b\""));
    assert!(out.contains("&quot;quoted&quot;"), "{out}");
    assert!(out.contains("&amp;"), "{out}");
}

#[test]
fn a_link_table_carries_sizes_and_type() {
    let c = Config::from_toml(
            "extends = \"none\"\n[site]\nurl = \"u\"\ntitle = \"t\"\nauthor = \"a\"\n\
             [html.head.link]\n\
             \"apple-touch-icon\" = { href = 'site.icon', sizes = '\"180x180\"', type = '\"image/png\"' }\n",
        )
        .unwrap();
    let m = compile_metas(&c, &declared()).unwrap();
    let site = Site {
        url: "https://e.com",
        baseurl: "",
        title: "T",
        author: "Ada",
        email: None,
        icon: "/icon.png",
    };
    let items = eval_metas(&m, &row(false), &site, "Hello", "/u/");
    assert_eq!(items.len(), 1, "{items:?}");
    let item = &items[0];
    assert_eq!(item.tag, Tag::Link);
    assert_eq!(item.key, "apple-touch-icon");
    assert_eq!(item.value, "/icon.png");
    let attrs: std::collections::BTreeMap<_, _> = item.attrs.iter().cloned().collect();
    assert_eq!(attrs.get("sizes").map(String::as_str), Some("180x180"));
    assert_eq!(attrs.get("type").map(String::as_str), Some("image/png"));
    let out = meta_tags(&items);
    assert!(
        out.contains("rel=\"apple-touch-icon\"")
            && out.contains("href=\"/icon.png\"")
            && out.contains("sizes=\"180x180\"")
            && out.contains("type=\"image/png\""),
        "{out}"
    );
}

#[test]
fn head_include_is_emitted_verbatim_and_empty_adds_nothing() {
    let head = Head {
        title: "T".into(),
        ..Default::default()
    };
    let frag = "<script async src=\"https://x/g.js?id=G-1\"></script>";
    let with = head_html(&head, "/c.css", std::slice::from_ref(&frag.to_string()));
    assert!(with.contains(frag), "{with}");
    assert!(!with.contains("&lt;script"), "{with}");
    let without = head_html(&head, "/c.css", &[]);
    assert_eq!(without, with.replace(&format!("\n\t{frag}"), ""));
}

#[test]
fn jsonld_emits_only_when_type_is_non_empty() {
    let c = Config::from_toml(
        r#"extends = "none"
               [site]
               url = "https://e.com"
               title = "t"
               author = "a"
               [schema]
               date = { type = "date" }
               [html.head.jsonld]
               "@context" = '"https://schema.org"'
               "@type" = 'date ? "BlogPosting" : ""'
               headline = 'title'
               [html.head.jsonld.author]
               "@type" = '"Person"'
               name = 'site.author'
            "#,
    )
    .unwrap();
    let mut decl = grackle_db::filter::Schema::new();
    decl.insert("date", grackle_db::filter::Type::Str);
    let m = compile_metas(&c, &decl).unwrap();
    let mut dated = grackle_model::Row::default();
    dated.fields.insert(
        "date".into(),
        grackle_db::filter::Value::Str("2026-01-02".into()),
    );
    let j = eval_jsonld(&m, &dated, &site(), "Hello", "/p/").unwrap();
    let v: serde_json::Value = serde_json::from_str(&j).unwrap();
    assert_eq!(v["@type"], "BlogPosting");
    assert_eq!(v["headline"], "Hello");
    assert_eq!(v["author"]["name"], "Ada");
    assert!(eval_jsonld(&m, &row(false), &site(), "Hello", "/p/").is_none());
}
