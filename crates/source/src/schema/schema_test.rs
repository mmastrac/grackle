use super::*;

fn schemas() -> Schemas {
    let mut s = Schemas::new();
    s.add(
            Path::new("books"),
            "author = { type = \"string\" }\nshelf = { type = \"string\" }\ncover = { type = \"image\" }\n",
            Path::new("books/.schema.toml"),
        )
        .unwrap();
    s.add(
        Path::new("books/special"),
        "author = { type = \"int\" }\n",
        Path::new("books/special/.schema.toml"),
    )
    .unwrap();
    s
}

#[test]
fn resolution_accumulates_nearest_wins() {
    let s = schemas();
    let base = s.resolve("entries", Path::new("books"));
    assert_eq!(base["author"], FieldType::Str);
    let deep = s.resolve("entries", Path::new("books/special"));
    assert_eq!(deep["author"], FieldType::Int, "nearest wins");
    assert_eq!(deep["shelf"], FieldType::Str, "ancestors accumulate");
    assert!(
        s.resolve("entries", Path::new("recipes")).is_empty(),
        "a directory nothing declares for gets an empty schema, which \
             declares no fields"
    );
}

#[test]
fn collection_and_site_schemas_join_the_positional_ones() {
    let mut s = schemas();
    s.add_collection(
        "notes",
        "series = { type = \"string\" }\nauthor = { type = \"int\" }\n"
            .parse()
            .unwrap(),
        "[collections.notes.schema]",
    )
    .unwrap();
    s.set_site(
        "archived = { type = \"bool\" }\n".parse().unwrap(),
        "[schema]",
    )
    .unwrap();

    let free = s.resolve("notes", Path::new("recipes"));
    assert_eq!(free["series"], FieldType::Str);
    assert_eq!(free["archived"], FieldType::Bool);

    let books = s.resolve("notes", Path::new("books"));
    assert_eq!(
        books["author"],
        FieldType::Str,
        "positional beats collection"
    );

    let other = s.resolve("pages", Path::new("recipes"));
    assert!(!other.contains_key("series"), "{other:?}");
    assert_eq!(other["archived"], FieldType::Bool, "site-wide reaches all");
}

#[test]
fn markers_and_rules_fill_declared_fields() {
    let mut s = schemas();
    s.set_site(
        "archived = { type = \"bool\" }\nseries = { type = \"string\" }\n"
            .parse()
            .unwrap(),
        "[schema]",
    )
    .unwrap();
    let schema = s.resolve("notes", Path::new("books"));

    let yes = toml::Value::Boolean(true);
    let name = toml::Value::String("Old".into());
    let defaults = BTreeMap::from([("archived", &yes), ("series", &name)]);

    let mut fields = Fields::default();
    fields
        .values
        .insert("series".into(), Value::Str("Mine".into()));
    apply_defaults(&schema, &defaults, &mut fields, Path::new("x.md")).unwrap();
    assert_eq!(fields.values["archived"], Value::Bool(true));
    assert_eq!(
        fields.values["series"],
        Value::Str("Mine".into()),
        "front matter is nearer than a marker"
    );
}

#[test]
fn a_default_naming_nothing_is_a_load_error() {
    let s = schemas();
    let schema = s.resolve("entries", Path::new("books"));
    let yes = toml::Value::Boolean(true);
    let defaults = BTreeMap::from([("archvied", &yes)]);
    let e = apply_defaults(
        &schema,
        &defaults,
        &mut Fields::default(),
        Path::new("x.md"),
    )
    .unwrap_err()
    .to_string();
    assert!(e.contains("no schema declares"), "{e}");
    assert!(e.contains("author"), "it names the knowns: {e}");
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

#[test]
fn a_mistyped_default_names_its_declaration() {
    let mut s = Schemas::new();
    let e = s
        .add(
            Path::new("books"),
            "show_toc = { type = \"bool\", default = \"yes\" }\n",
            Path::new("books/.schema.toml"),
        )
        .unwrap_err()
        .to_string();
    assert!(e.contains("books/.schema.toml"), "{e}");
    assert!(e.contains("declared bool"), "{e}");
}

#[test]
fn a_nearer_redeclaration_shadows_a_farther_default() {
    let mut s = Schemas::new();
    s.add(
        Path::new("books"),
        "toc = { type = \"bool\", default = true }\n",
        Path::new("books/.schema.toml"),
    )
    .unwrap();
    s.add(
        Path::new("books/special"),
        "toc = { type = \"bool\" }\n",
        Path::new("books/special/.schema.toml"),
    )
    .unwrap();
    assert!(
        s.schema_defaults("notes", Path::new("books/special"))
            .is_empty(),
        "the nearer silent declaration wins the whole entry"
    );
    assert_eq!(
        s.schema_defaults("notes", Path::new("books")).len(),
        1,
        "farther down, the default still stands"
    );
}

#[test]
fn a_records_field_declines_a_default() {
    let mut s = Schemas::new();
    let e = s
        .add(
            Path::new("books"),
            "links = { type = \"records\", fields = { url = \"string\" }, \
                 default = [] }\n",
            Path::new("books/.schema.toml"),
        )
        .unwrap_err()
        .to_string();
    assert!(e.contains("unknown key(s) default"), "{e}");
}

#[test]
fn undeclared_and_mistyped_fields_are_load_errors() {
    let s = schemas();
    let schema = s.resolve("entries", Path::new("books"));
    let mut extra = BTreeMap::new();
    extra.insert(
        "autor".to_string(),
        serde_yaml_ng::Value::String("x".into()),
    );
    let e = validate(&schema, &extra, Path::new("books/j.md"))
        .unwrap_err()
        .to_string();
    assert!(e.contains("not declared"), "{e}");
    assert!(e.contains("author, cover, shelf"), "{e}");

    let mut extra = BTreeMap::new();
    extra.insert("author".to_string(), serde_yaml_ng::Value::Number(3.into()));
    let e = validate(&schema, &extra, Path::new("books/j.md"))
        .unwrap_err()
        .to_string();
    assert!(e.contains("declared string"), "{e}");
}

#[test]
fn a_date_field_accepts_iso_and_rejects_noise() {
    let mut schema = BTreeMap::new();
    schema.insert("published", FieldType::Date);
    let mut extra = BTreeMap::new();
    extra.insert(
        "published".to_string(),
        serde_yaml_ng::Value::String("2020-01".into()),
    );
    let fields = validate(&schema, &extra, Path::new("x.md")).unwrap();
    assert_eq!(fields.values["published"], Value::Str("2020-01-01".into()));

    extra.insert(
        "published".to_string(),
        serde_yaml_ng::Value::String("soon".into()),
    );
    let e = validate(&schema, &extra, Path::new("x.md"))
        .unwrap_err()
        .to_string();
    assert!(e.contains("YYYY-MM-DD"), "{e}");
}

#[test]
fn a_list_field_coerces_a_whitespace_separated_string() {
    let mut s = schemas();
    s.set_site(
        "keywords = { type = \"list\" }\n".parse().unwrap(),
        "[schema]",
    )
    .unwrap();
    let schema = s.resolve("entries", Path::new("books"));

    let mut extra = BTreeMap::new();
    extra.insert(
        "keywords".to_string(),
        serde_yaml_ng::Value::String("rust c  meta".into()),
    );
    let fields = validate(&schema, &extra, Path::new("books/j.md")).unwrap();
    assert_eq!(
        fields.values["keywords"],
        Value::str_list(["rust".into(), "c".into(), "meta".into()])
    );

    let mut extra = BTreeMap::new();
    extra.insert(
        "keywords".to_string(),
        serde_yaml_ng::Value::Sequence(vec![
            serde_yaml_ng::Value::String("rust".into()),
            serde_yaml_ng::Value::String("c".into()),
        ]),
    );
    let fields = validate(&schema, &extra, Path::new("books/j.md")).unwrap();
    assert_eq!(
        fields.values["keywords"],
        Value::str_list(["rust".into(), "c".into()])
    );

    let words = toml::Value::String("alpha beta".into());
    assert_eq!(
        typed(&FieldType::List, "keywords", &words, "the profile").unwrap(),
        Value::str_list(["alpha".into(), "beta".into()])
    );
    let empty = toml::Value::String("".into());
    assert_eq!(
        typed(&FieldType::List, "keywords", &empty, "the profile").unwrap(),
        Value::str_list(Vec::<String>::new())
    );
}

#[test]
fn a_records_field_parses_item_maps() {
    let mut s = Schemas::new();
    s.add(
            Path::new("recipes"),
            "ingredients = { type = \"records\", fields = { amount = \"string\", name = \"string\" } }\n",
            Path::new("recipes/.schema.toml"),
        )
        .unwrap();
    let schema = s.resolve("pages", Path::new("recipes"));
    let FieldType::Records { fields } = &schema["ingredients"] else {
        panic!("expected records");
    };
    assert_eq!(fields["amount"], FieldType::Str);
    assert_eq!(fields["name"], FieldType::Str);

    let yaml: serde_yaml_ng::Value =
        serde_yaml_ng::from_str("- amount: 200 g\n  name: spaghetti\n- name: pepper\n").unwrap();
    let mut extra = BTreeMap::new();
    extra.insert("ingredients".into(), yaml);
    let fields = validate(&schema, &extra, Path::new("recipes/x.md")).unwrap();
    let Value::List(items) = &fields.values["ingredients"] else {
        panic!("expected list");
    };
    assert_eq!(items.len(), 2);
    let Value::Map(first) = &items[0] else {
        panic!("expected map");
    };
    assert!(first.iter().any(|(k, v)| {
        matches!((k, v), (Value::Str(a), Value::Str(b)) if a == "amount" && b == "200 g")
    }));
}

#[test]
fn records_reject_unknown_item_keys_and_nested_lists() {
    let e = Schemas::new()
        .add(
            Path::new("r"),
            "ingredients = { type = \"records\", fields = { name = \"list\" } }\n",
            Path::new("r/.schema.toml"),
        )
        .unwrap_err()
        .to_string();
    assert!(e.contains("must be \"string\""), "{e}");

    let mut s = Schemas::new();
    s.add(
        Path::new("r"),
        "ingredients = { type = \"records\", fields = { name = \"string\" } }\n",
        Path::new("r/.schema.toml"),
    )
    .unwrap();
    let schema = s.resolve("pages", Path::new("r"));
    let yaml: serde_yaml_ng::Value = serde_yaml_ng::from_str("- name: x\n  qty: 1\n").unwrap();
    let mut extra = BTreeMap::new();
    extra.insert("ingredients".into(), yaml);
    let e = validate(&schema, &extra, Path::new("r/x.md"))
        .unwrap_err()
        .to_string();
    assert!(e.contains("unknown key \"qty\""), "{e}");
}

#[test]
fn declaring_a_built_in_field_is_a_load_error() {
    let mut s = Schemas::new();
    let e = s
        .add(
            Path::new("books"),
            "slug = { type = \"string\" }\n",
            Path::new("books/.schema.toml"),
        )
        .unwrap_err()
        .to_string();
    assert!(e.contains("built-in row field"), "{e}");
    assert!(e.contains("books/.schema.toml"), "{e}");

    assert!(s
        .add(
            Path::new("books"),
            "rendered = { type = \"bool\" }\n",
            Path::new("books/.schema.toml"),
        )
        .is_err());

    s.set_site("tags = { type = \"list\" }\n".parse().unwrap(), "[schema]")
        .unwrap();
}

#[test]
fn an_unknown_key_in_a_declaration_is_a_load_error() {
    let mut s = Schemas::new();
    let e = s
        .add(
            Path::new("books"),
            "blurb = { type = \"string\", optional = true, required = true }\n",
            Path::new("books/.schema.toml"),
        )
        .unwrap_err()
        .to_string();
    assert!(e.contains("books/.schema.toml"), "{e}");
    assert!(e.contains("unknown key(s) optional, required"), "{e}");
    assert!(e.contains("takes: type, default"), "{e}");
}

#[test]
fn a_same_rung_type_disagreement_is_a_load_error() {
    let mut s = Schemas::new();
    s.add(
        Path::new("recipes"),
        "series = { type = \"string\" }\n",
        Path::new("recipes/.schema.toml"),
    )
    .unwrap();
    let e = s
        .add(
            Path::new("books"),
            "series = { type = \"int\" }\n",
            Path::new("books/.schema.toml"),
        )
        .unwrap_err()
        .to_string();
    assert!(e.contains("books/.schema.toml says int"), "{e}");
    assert!(e.contains("recipes/.schema.toml says string"), "{e}");
    assert!(e.contains("\"series\""), "it names the field: {e}");

    let mut s = Schemas::new();
    s.add(
        Path::new("books"),
        "series = { type = \"int\" }\n",
        Path::new("books/.schema.toml"),
    )
    .unwrap();
    let flipped = s
        .add(
            Path::new("recipes"),
            "series = { type = \"string\" }\n",
            Path::new("recipes/.schema.toml"),
        )
        .unwrap_err()
        .to_string();
    assert_eq!(e, flipped);
}

#[test]
fn agreeing_and_nested_redeclarations_stay_legal() {
    let mut s = Schemas::new();
    for dir in ["books", "recipes"] {
        s.add(
            Path::new(dir),
            "series = { type = \"string\" }\n",
            &Path::new(dir).join(".schema.toml"),
        )
        .unwrap();
    }
    assert_eq!(s.declared()["series"], FieldType::Str);

    let nested = schemas();
    assert_eq!(
        nested.resolve("entries", Path::new("books/special"))["author"],
        FieldType::Int
    );
    assert_eq!(
        nested.declared()["author"],
        FieldType::Str,
        "the broader claim takes the global name"
    );
}

#[test]
fn two_collections_may_not_disagree_about_a_field() {
    let mut s = Schemas::new();
    s.add_collection(
        "notes",
        "series = { type = \"string\" }\n".parse().unwrap(),
        "grackle.toml [collections.notes.schema]",
    )
    .unwrap();
    s.add_collection(
        "essays",
        "series = { type = \"string\" }\n".parse().unwrap(),
        "grackle.toml [collections.essays.schema]",
    )
    .unwrap();
    let e = s
        .add_collection(
            "drafts",
            "series = { type = \"int\" }\n".parse().unwrap(),
            "grackle.toml [collections.drafts.schema]",
        )
        .unwrap_err()
        .to_string();
    assert!(e.contains("[collections.drafts.schema] says int"), "{e}");
    assert!(e.contains("says string"), "{e}");
    assert!(e.contains("two collections declare"), "{e}");
}

#[test]
fn cross_rung_redeclaration_is_nearest_wins_not_a_collision() {
    let mut s = Schemas::new();
    s.set_site("series = { type = \"int\" }\n".parse().unwrap(), "[schema]")
        .unwrap();
    s.add_collection(
        "notes",
        "series = { type = \"bool\" }\n".parse().unwrap(),
        "grackle.toml [collections.notes.schema]",
    )
    .unwrap();
    s.add(
        Path::new("books"),
        "series = { type = \"string\" }\n",
        Path::new("books/.schema.toml"),
    )
    .unwrap();
    assert_eq!(
        s.resolve("notes", Path::new("books"))["series"],
        FieldType::Str,
        "positional beats collection beats site"
    );
    assert_eq!(
        s.resolve("notes", Path::new("x"))["series"],
        FieldType::Bool
    );
    assert_eq!(s.resolve("other", Path::new("x"))["series"], FieldType::Int);
}

#[test]
fn image_fields_split_out_for_the_thumb_pass() {
    let s = schemas();
    let schema = s.resolve("entries", Path::new("books"));
    let mut extra = BTreeMap::new();
    extra.insert(
        "cover".to_string(),
        serde_yaml_ng::Value::String("books/covers/j.png".into()),
    );
    let f = validate(&schema, &extra, Path::new("books/j.md")).unwrap();
    assert_eq!(f.images["cover"], "books/covers/j.png");
    assert_eq!(f.values["cover"], Value::Str("books/covers/j.png".into()));
}
