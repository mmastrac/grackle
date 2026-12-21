use super::*;

#[cfg(debug_assertions)]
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
