use super::*;

fn schemas() -> Schemas {
    let mut s = Schemas::new();
    declare(&mut s, "books", "author = { type = \"string\" }\nshelf = { type = \"string\" }\ncover = { type = \"image\" }\n")
        .unwrap();
    declare(&mut s, "books/special", "author = { type = \"int\" }\n").unwrap();
    s
}

fn declare(s: &mut Schemas, dir: &str, toml: &str) -> Result<()> {
    let file = Path::new(dir).join(".schema.toml");
    s.add(Path::new(dir), toml, &file)
}

#[test]
fn a_schema_default_is_the_floor_of_the_ladder() {
    let mut s = schemas();
    s.set_site(
        "show_toc = { type = \"bool\", default = false }\n\
             show_hero = { type = \"bool\", default = true }\n"
            .parse()
            .unwrap(),
        "[schema]",
    )
    .unwrap();
    let schema = s.resolve("notes", Path::new("books"));
    let defaults = s.schema_defaults("notes", Path::new("books"));
    assert_eq!(defaults.len(), 2, "both defaults resolve: {defaults:?}");

    let mut fields = Fields::default();
    fields.values.insert("show_hero".into(), Value::Bool(false));
    apply_schema_defaults(&schema, &defaults, &mut fields, Path::new("x.md")).unwrap();
    assert_eq!(
        fields.values["show_hero"],
        Value::Bool(false),
        "a nearer writer wins the key"
    );
    assert_eq!(
        fields.values["show_toc"],
        Value::Bool(false),
        "the unset key takes its declared default"
    );
}
