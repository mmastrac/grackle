use super::*;

fn base_schemas() -> Schemas {
    Schemas::engine_only()
}

#[test]
fn every_child_kind_resolves() {
    let schemas = base_schemas();
    for kind in schemas.kind_names() {
        for (part, ty) in schemas.get(kind).unwrap() {
            let child = match ty {
                PartType::Stream(k) | PartType::Map(k) => *k,
                _ => continue,
            };
            assert!(
                schemas.get(child).is_some(),
                "{kind}.{part} names kind {child:?}, which is not declared"
            );
        }
    }
}

#[test]
fn field_schema_overlays_row() {
    use grackle_source::schema::FieldType;
    let sources = crate::base::base_sources();
    let frags = crate::assemble::binder::Fragments::parse(sources).unwrap();
    let fields = vec![
        ("date".into(), FieldType::Date),
        ("description".into(), FieldType::Str),
        ("score".into(), FieldType::Int),
    ];
    let schemas = Schemas::derive(&frags, &fields);
    let row = schemas.get("row").unwrap();
    assert!(row
        .iter()
        .any(|(n, t)| *n == "date" && *t == PartType::Text));
    assert!(row.iter().any(|(n, _)| *n == "description"));
    assert!(row
        .iter()
        .any(|(n, t)| *n == "score" && *t == PartType::Text));
}

#[test]
fn relation_items_are_rows() {
    let schemas = base_schemas();
    let relation = schemas.get("relation").expect("relation kind");
    let items = relation
        .iter()
        .find(|(n, _)| *n == "items")
        .expect("relation.items");
    assert_eq!(items.1, PartType::Stream("row"));
    assert!(schemas.get("neighbor").is_none());
}

#[test]
fn fill_from_fields_reads_columns_and_date_pretty() {
    use grackle_db::Value as V;
    let cfg = crate::config::Config::load(
        &crate::root_test::workspace_root().join("examples/field-notes/grackle.toml"),
    )
    .expect("grackle.toml loads");
    let mut row = Row {
        title: Some("Hello".into()),
        url: "/hello/".into(),
        rel: "posts/hello.md".into(),
        ..Default::default()
    };
    row.fields
        .insert("date".into(), V::Str("2026-07-30".into()));
    row.fields
        .insert("description".into(), V::Str("a blurb".into()));

    let mut m = PartMap::new("row");
    fill_from_fields(
        &cfg,
        &mut m,
        &row,
        &Schemas::engine_only(),
        &|s| s.to_string(),
        FillOpts::default(),
    )
    .unwrap();
    assert_eq!(m.text("title"), Some("Hello"));
    assert_eq!(m.text("url"), Some("/hello/"));
    assert_eq!(m.text("date"), Some("2026-07-30"));
    assert_eq!(m.text("description"), Some("a blurb"));
    assert!(m.text("date_pretty").is_some_and(|s| !s.is_empty()));

    let m = from_row(
        &cfg,
        &Schemas::engine_only(),
        &|s| s.to_string(),
        &row,
        Presentation {
            title: Some("Override".into()),
            ..Default::default()
        },
        FillOpts::default(),
    )
    .unwrap();
    assert_eq!(m.text("title"), Some("Override"));
}
