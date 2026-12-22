use super::*;

#[test]
fn null_theme_complete() {
    let schemas = Schemas::engine_only();
    for kind in schemas.kind_names() {
        let m = populate(&schemas, kind, 2);
        let dropped = first_dropped(&m, &canonical(&m), &[]);
        assert_eq!(dropped, None, "{kind} dropped a part");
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
            Part::Text(v) => out.contains(grackle_markup::util::esc(v).as_str()),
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
