use super::*;

fn text(s: &str) -> toml::Value {
    toml::Value::String(s.to_string())
}

fn yes() -> toml::Value {
    toml::Value::Boolean(true)
}

fn defaults<'a>(
    pairs: &'a [(&'static str, toml::Value)],
) -> BTreeMap<&'static str, &'a toml::Value> {
    pairs.iter().map(|(k, v)| (*k, v)).collect()
}

fn front(yaml: &str) -> store::FrontMatter {
    serde_yaml_ng::from_str(yaml).unwrap()
}

fn governed() -> BTreeMap<&'static str, schema::FieldType> {
    let mut m: BTreeMap<_, _> = schema::CASCADE
        .iter()
        .map(|(n, t)| (*n, t.clone()))
        .collect();
    m.insert("toc", schema::FieldType::Bool);
    m
}

pub(crate) fn cascaded(
    schema: &BTreeMap<&str, schema::FieldType>,
    yaml: &str,
    pairs: &[(&'static str, toml::Value)],
) -> Result<(Cascaded, schema::Fields)> {
    let fm = front(yaml);
    let mut fields = schema::validate(schema, &fm.extra, Path::new("p.md"))?;
    schema::cascade_front(schema, &fm, &mut fields, Path::new("p.md"))?;
    schema::apply_defaults(schema, &defaults(pairs), &mut fields, Path::new("p.md"))?;
    let c = cascade(&fields, Path::new("p.md"))?;
    Ok((c, fields))
}

#[test]
fn front_matter_beats_a_default() {
    let d = [("theme", text("inherited")), ("toc", yes())];
    let (c, fields) = cascaded(&governed(), "theme: own\ntoc: false\n", &d).unwrap();
    assert_eq!(c.theme.as_deref(), Some("own"));
    assert_eq!(
        fields.values.get("toc"),
        Some(&grackle_db::Value::Bool(false))
    );
}

#[test]
fn a_silent_row_inherits_every_cascading_field() {
    let d = [
        ("theme", text("t")),
        ("shell", text("light_html")),
        ("toc", yes()),
    ];
    let (c, fields) = cascaded(&governed(), "{}", &d).unwrap();
    assert_eq!(c.theme.as_deref(), Some("t"));
    assert_eq!(c.shell.as_deref(), Some("light_html"));
    assert_eq!(
        fields.values.get("toc"),
        Some(&grackle_db::Value::Bool(true))
    );
}

#[test]
fn an_unset_field_stays_unset() {
    let (c, fields) = cascaded(&governed(), "{}", &[]).unwrap();
    assert_eq!(c.theme, None);
    assert!(!fields.values.contains_key("toc"));
}

#[test]
fn a_shell_outside_the_vocabulary_is_a_load_error() {
    for bad in ["htlm", "none", "light"] {
        let e = cascaded(&governed(), &format!("shell: {bad}\n"), &[])
            .unwrap_err()
            .to_string();
        assert!(e.contains("is not a shell"), "{bad}: {e}");
        assert!(e.contains("p.md"), "{bad}: {e}");
    }
    for ok in crate::shell::MAP {
        assert!(cascaded(&governed(), &format!("shell: {ok}\n"), &[]).is_ok());
    }
}

#[test]
fn a_fold_shell_on_a_row_names_what_it_eats() {
    for fold in crate::shell::FOLD {
        let e = cascaded(&governed(), &format!("shell: {fold}\n"), &[])
            .unwrap_err()
            .to_string();
        assert!(e.contains("is a fold shell"), "{fold}: {e}");
        assert!(e.contains("belongs on a view"), "{fold}: {e}");
        assert!(e.contains("raw, html, light_html"), "{fold}: {e}");
    }
    let e = cascaded(&governed(), "shell: atom\n", &[])
        .unwrap_err()
        .to_string();
    assert!(e.contains("a feed's worth of entries"), "{e}");
}

#[test]
fn an_inherited_shell_is_checked() {
    let d = [("shell", text("lite"))];
    let e = cascaded(&governed(), "{}", &d).unwrap_err();
    assert!(e.to_string().contains("is not a shell"), "{e}");
}

#[test]
fn a_mistyped_default_is_a_load_error_naming_the_type() {
    let d = [("toc", text("true"))];
    let e = cascaded(&governed(), "{}", &d).unwrap_err().to_string();
    assert!(e.contains("p.md"), "it names the file: {e}");
    assert!(e.contains("declared bool"), "and the type: {e}");

    let d = [("theme", toml::Value::Integer(1))];
    let e = cascaded(&governed(), "{}", &d).unwrap_err().to_string();
    assert!(e.contains("p.md"), "it names the file: {e}");
    assert!(e.contains("declared string"), "and the type: {e}");
}

#[test]
fn an_undeclared_cascade_key_is_a_load_error() {
    let empty = BTreeMap::new();
    let e = cascaded(&empty, "slot: root\n", &[])
        .unwrap_err()
        .to_string();
    assert!(e.contains("not declared"), "{e}");
    assert!(e.contains("p.md"), "{e}");

    let d = [("theme", text("ledger"))];
    let e = cascaded(&empty, "{}", &d).unwrap_err().to_string();
    assert!(e.contains("no schema declares"), "{e}");
}

#[test]
fn a_marker_beats_a_rule() {
    let markers: Defaults = [("theme".to_string(), text("marker"))]
        .into_iter()
        .collect();
    let rule = text("rule");
    let rules: BTreeMap<&str, &toml::Value> =
        [("theme", &rule), ("toc", &rule)].into_iter().collect();
    let merged = merged_defaults(&markers, rules);
    assert_eq!(merged["theme"].as_str(), Some("marker"));
    assert_eq!(
        merged["toc"].as_str(),
        Some("rule"),
        "rules still fill gaps"
    );
}

#[test]
fn a_marker_sets_what_the_engine_reads() {
    let markers: Defaults = [
        ("theme".to_string(), text("marker")),
        ("toc".to_string(), yes()),
    ]
    .into_iter()
    .collect();
    let rule = text("rule");
    let rules: BTreeMap<&str, &toml::Value> = [("theme", &rule)].into_iter().collect();
    let merged = merged_defaults(&markers, rules);

    let schema = governed();
    let mut fields = schema::Fields::default();
    schema::cascade_front(&schema, &front("{}"), &mut fields, Path::new("p.md")).unwrap();
    schema::apply_defaults(&schema, &merged, &mut fields, Path::new("p.md")).unwrap();
    let c = cascade(&fields, Path::new("p.md")).unwrap();
    assert_eq!(c.theme.as_deref(), Some("marker"));
    assert_eq!(
        fields.values.get("toc"),
        Some(&grackle_db::Value::Bool(true)),
        "a marker's bool arrives as a bool"
    );

    let mut fields = schema::Fields::default();
    schema::cascade_front(
        &schema,
        &front("theme: own\n"),
        &mut fields,
        Path::new("p.md"),
    )
    .unwrap();
    schema::apply_defaults(&schema, &merged, &mut fields, Path::new("p.md")).unwrap();
    assert_eq!(
        cascade(&fields, Path::new("p.md"))
            .unwrap()
            .theme
            .as_deref(),
        Some("own")
    );
}

#[test]
fn a_cascade_key_may_not_be_redeclared_at_another_type() {
    let mut s = schema::Schemas::new();
    let e = s
        .set_site("theme = { type = \"int\" }".parse().unwrap(), "[schema]")
        .unwrap_err()
        .to_string();
    assert!(e.contains("cascade"), "{e}");
    assert!(e.contains("declared string"), "{e}");
    s.set_site("theme = { type = \"string\" }".parse().unwrap(), "[schema]")
        .unwrap();
}
