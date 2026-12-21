use super::*;

#[test]
fn a_sidecar_speaks_for_the_name_it_extends() {
    assert_eq!(
        companion(Path::new("a/photo.png.toml")),
        Some(PathBuf::from("a/photo.png"))
    );
    assert_eq!(
        companion(Path::new("notes.html.toml")),
        Some(PathBuf::from("notes.html"))
    );
    assert_eq!(
        companion(Path::new("grackle.toml")),
        Some(PathBuf::from("grackle"))
    );
    assert_eq!(
        companion(Path::new("a/.schema.toml")),
        Some(PathBuf::from("a/.schema"))
    );
    assert_eq!(companion(Path::new("photo.png")), None);
    assert_eq!(companion(Path::new("a/.toml")), None);
}

#[test]
fn a_sidecar_deserializes_the_front_matter_struct() {
    let front: FrontMatter = toml::from_str(
        "title = \"A photo\"\nshell = \"raw\"\ntags = [\"x\", \"y\"]\n\
             date = \"2020-01-02\"\nalt = \"a cat\"\nwidth_hint = 3\n",
    )
    .expect("a sidecar is TOML in the shape of front matter");
    assert_eq!(front.title.as_deref(), Some("A photo"));
    assert_eq!(front.shell.as_deref(), Some("raw"));
    assert_eq!(
        front.extra.get("date").and_then(|v| v.as_str()),
        Some("2020-01-02")
    );
    assert_eq!(front.extra.len(), 4);
    assert!(front.extra.contains_key("tags"));
    assert_eq!(
        front.extra.get("alt").and_then(|v| v.as_str()),
        Some("a cat")
    );
    assert_eq!(
        front.extra.get("width_hint").and_then(|v| v.as_i64()),
        Some(3)
    );
}
