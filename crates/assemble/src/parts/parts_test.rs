use super::*;

#[test]
fn crumb_stream_marks_inert_tail_by_missing_url() {
    let s = crumb_stream(vec![("Home".into(), Some("/".into())), ("16".into(), None)]);
    let Part::Stream(v) = s else {
        panic!("not a stream")
    };
    assert_eq!(v[0].text("url"), Some("/"));
    assert_eq!(v[1].text("label"), Some("16"));
    assert_eq!(v[1].text("url"), None);
}

#[test]
fn pagination_is_data_not_markup() {
    assert!(pagination(1, &["/blog/".to_string()]).is_none());
    let urls: Vec<String> = ["/blog/", "/blog/page/2", "/blog/page/3"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    let m = pagination(2, &urls).unwrap();
    assert_eq!(m.text("prev"), Some("/blog/"));
    assert_eq!(m.text("next"), Some("/blog/page/3"));
    let pages = m.stream("pages");
    assert_eq!(pages[0].text("url"), Some("/blog/"));
    assert_eq!(pages[1].text("url"), None);
    assert_eq!(pages[2].text("url"), Some("/blog/page/3"));
}

#[cfg(debug_assertions)]
#[test]
#[should_panic(expected = "not in the `crumb` schema")]
fn unknown_part_name_asserts() {
    let mut c = PartMap::new("crumb");
    c.set("title", Part::Text("x".into()));
}

#[test]
fn canonical_renders_order_links_and_facts() {
    let mut m = PartMap::new("row");
    m.set("title", Part::Text("A & B".into()));
    m.set("url", Part::Text("/x/".into()));
    m.set("tree", Part::Flag(true));
    m.set("hero", Part::Text("/static/x y.jpg".into()));
    m.set("width", Part::Text("320".into()));
    m.set("height", Part::Text("200".into()));
    m.set("content", Part::Html("<p>hi</p>".into()));
    let out = canonical(&m);
    assert!(
        out.starts_with(r#"<section data-kind="row" data-tree>"#),
        "{out}"
    );
    assert!(
        out.contains(r#"<span data-slot="title">A &amp; B</span>"#),
        "{out}"
    );
    assert!(
        out.contains(r#"<a data-slot="url" href="/x/">/x/</a>"#),
        "{out}"
    );
    assert!(
        out.contains(r#"<a data-slot="hero" href="/static/x%20y.jpg">/static/x y.jpg</a>"#),
        "{out}"
    );
    assert!(
        out.contains(r#"<span data-slot="width">320</span>"#),
        "{out}"
    );
    let t = out.find("data-slot=\"title\"").unwrap();
    let c = out.find("data-slot=\"content\"").unwrap();
    assert!(t < c, "title precedes content, as the schema declares");
}

#[test]
fn canonical_follows_schema_order_not_call_order() {
    let mut m = PartMap::new("row");
    m.set("content", Part::Html("<p>body</p>".into()));
    m.set("title", Part::Text("T".into()));
    let names: Vec<&str> = m.iter().map(|(n, _)| n).collect();
    assert_eq!(names, ["title", "content"]);
    let out = canonical(&m);
    assert!(
        out.find("data-slot=\"title\"").unwrap() < out.find("data-slot=\"content\"").unwrap(),
        "{out}"
    );
}

#[test]
fn null_theme_is_complete_over_every_real_row() {
    let cfg = grackle_source::config::Config::load(
        &crate::root_test::workspace_root().join("examples/field-notes/grackle.toml"),
    )
    .expect("grackle.toml loads");
    let db = grackle_source::load(&cfg).expect("site db loads");
    assert!(
        db.rows.len() > 30,
        "the field-notes corpus: got {}",
        db.rows.len()
    );

    for p in db.rows.iter().filter(|p| cfg.body_held(p)) {
        let trail = vec![
            ("Home".to_string(), Some("/".to_string())),
            (p.title.clone().unwrap_or_default(), None),
        ];
        let body = grackle_source::store::read_body(&p.path).unwrap_or_default();
        let m = document(p, &body, trail, Vec::new());
        let out = canonical(&m);
        assert!(complete(&m, &out), "post {} dropped a part", p.url);
    }

    for r in &db.routes {
        if r.view.is_none() || r.members.is_empty() {
            continue;
        }
        let content = r
            .members
            .iter()
            .filter_map(|k| db.rows.get(k))
            .map(|p| {
                let m = from_row(
                    &cfg,
                    &Schemas::engine_only(),
                    &|s| s.to_string(),
                    p,
                    Presentation {
                        content: Some(
                            grackle_source::store::read_body(&p.path).unwrap_or_default(),
                        ),
                        ..Default::default()
                    },
                    FillOpts::default(),
                )
                .unwrap();
                canonical(&m)
            })
            .collect::<String>();
        let m = page_row(
            r.key.as_deref().unwrap_or("listing"),
            &r.url,
            vec![("Home".to_string(), Some("/".to_string()))],
            None,
            content,
            r.page.and_then(|n| {
                let urls: Vec<String> = (1..=66).map(|i| format!("/blog/page/{i}")).collect();
                pagination(n, &urls)
            }),
        );
        let out = canonical(&m);
        assert!(complete(&m, &out), "listing {} dropped a part", r.url);
    }

    for pg in db.rows.iter().filter(|p| {
        cfg.collections
            .get(&p.collection)
            .is_some_and(|c| c.is_tree())
            && p.rendered
    }) {
        let title = pg.title.clone().unwrap_or_default();
        let m = document_tree(
            &cfg,
            &cfg.pairing_member(pg),
            "/",
            &title,
            &pg.url,
            &[("/code/".to_string(), "Code".to_string())],
            Vec::new(),
            Vec::new(),
            "<p>body</p>",
        );
        let out = canonical(&m);
        assert!(complete(&m, &out), "page {} dropped a part", pg.url);
    }
}

pub(crate) fn first_dropped(
    m: &PartMap,
    out: &str,
    exempt: &[(&str, &str, &str)],
) -> Option<String> {
    for (name, part) in m.iter() {
        if exempt.iter().any(|(k, p, _)| *k == m.kind && *p == name) {
            continue;
        }
        let here = format!("{}.{name}", m.kind);
        let kept = match part {
            Part::Text(v) => out.contains(crate::render::esc(v).as_str()),
            Part::Html(v) => out.contains(v.as_str()),
            Part::Flag(true) => out.contains(&format!("data-{name}")),
            Part::Flag(false) => true,
            Part::Stream(items) => {
                if let Some(d) = items.iter().find_map(|c| first_dropped(c, out, exempt)) {
                    return Some(d);
                }
                true
            }
            Part::Map(sub) => {
                if let Some(d) = first_dropped(sub, out, exempt) {
                    return Some(d);
                }
                true
            }
        };
        if !kept {
            return Some(here);
        }
    }
    None
}

fn complete(m: &PartMap, out: &str) -> bool {
    first_dropped(m, out, &[]).is_none()
}

pub(crate) fn populate(schemas: &Schemas, kind: &str, depth: usize) -> PartMap {
    let name: &'static str = schemas
        .kind_names()
        .into_iter()
        .find(|k| *k == kind)
        .map(|k| Box::leak(k.to_string().into_boxed_str()) as &'static str)
        .expect("kind exists");
    let mut m = PartMap::new(name);
    let Some(parts) = schemas.get(kind) else {
        return m;
    };
    for (part, ty) in parts {
        match ty {
            PartType::Text => m.set(part, Part::Text(format!("text-{kind}-{part}"))),
            PartType::Url => m.set(part, Part::Text(format!("/url-{kind}-{part}/"))),
            PartType::Html => m.set(part, Part::Html(format!("<p>html-{kind}-{part}</p>"))),
            PartType::Flag => m.set(part, Part::Flag(true)),
            PartType::Stream(child) => {
                if depth > 0 {
                    m.set(
                        part,
                        Part::Stream(vec![populate(schemas, child, depth - 1)]),
                    );
                }
            }
            PartType::Map(child) => {
                if depth > 0 {
                    m.set(part, Part::Map(populate(schemas, child, depth - 1)));
                }
            }
        }
    }
    m
}
