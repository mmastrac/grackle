use super::*;

fn markers(dirs: &[(&str, &str, bool)]) -> Markers {
    let mut m = Markers {
        names: vec![".hidden".into(), ".noindex".into()],
        ..Default::default()
    };
    for (dir, key, val) in dirs {
        m.by_dir
            .entry(PathBuf::from(dir))
            .or_default()
            .insert(key.to_string(), toml::Value::Boolean(*val));
    }
    m
}

#[test]
fn applies_to_the_directory_and_below() {
    let m = markers(&[("_posts/hidden", "hidden", true)]);
    let d = m.defaults_for(Path::new("_posts/hidden/2003-07-31-x.md"));
    assert_eq!(d.get("hidden").and_then(|v| v.as_bool()), Some(true));
    let d = m.defaults_for(Path::new("_posts/hidden/deep/er/x.md"));
    assert_eq!(d.get("hidden").and_then(|v| v.as_bool()), Some(true));
}

#[test]
fn does_not_leak_to_siblings_or_parents() {
    let m = markers(&[("_posts/hidden", "hidden", true)]);
    assert!(m
        .defaults_for(Path::new("_posts/2003-07-31-x.md"))
        .is_empty());
    assert!(m.defaults_for(Path::new("_posts/other/x.md")).is_empty());
    assert!(m.defaults_for(Path::new("index.html")).is_empty());
}

#[test]
fn nearest_marker_shadows_a_shallower_one() {
    let m = markers(&[("", "noindex", true), ("code/legacy", "noindex", false)]);
    let deep = m.defaults_for(Path::new("code/legacy/romtool/index.html"));
    assert_eq!(deep.get("noindex").and_then(|v| v.as_bool()), Some(false));
    let shallow = m.defaults_for(Path::new("code/other/index.html"));
    assert_eq!(shallow.get("noindex").and_then(|v| v.as_bool()), Some(true));
}

#[test]
fn a_root_marker_reaches_everything() {
    let m = markers(&[("", "noindex", true)]);
    for p in ["index.html", "a/b/c/d.html", "_posts/2003/x.md"] {
        assert_eq!(
            m.defaults_for(Path::new(p))
                .get("noindex")
                .and_then(|v| v.as_bool()),
            Some(true),
            "{p}"
        );
    }
}

#[test]
fn distinct_keys_from_different_depths_accumulate() {
    let m = markers(&[("a", "noindex", true), ("a/b", "hidden", true)]);
    let d = m.defaults_for(Path::new("a/b/x.md"));
    assert_eq!(d.get("noindex").and_then(|v| v.as_bool()), Some(true));
    assert_eq!(d.get("hidden").and_then(|v| v.as_bool()), Some(true));
}

fn payload(pairs: &[(&str, toml::Value)]) -> Defaults {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.clone()))
        .collect()
}

fn s(v: &str) -> toml::Value {
    toml::Value::String(v.into())
}

fn fold_all(dir: &str, files: &[(&str, Defaults)]) -> Result<Markers> {
    let mut m = Markers::default();
    let mut writers = Writers::new();
    for (name, defaults) in files {
        m.fold(Path::new(dir), name, defaults, &mut writers)?;
    }
    Ok(m)
}

#[test]
fn two_markers_in_one_directory_with_disjoint_keys_compose() {
    let m = fold_all(
        "_posts/2003",
        &[
            (".hidden", payload(&[("hidden", true.into())])),
            (".noindex", payload(&[("noindex", true.into())])),
        ],
    )
    .expect("disjoint keys compose");
    let d = m.defaults_for(Path::new("_posts/2003/x.md"));
    assert_eq!(d.get("hidden").and_then(|v| v.as_bool()), Some(true));
    assert_eq!(d.get("noindex").and_then(|v| v.as_bool()), Some(true));
}

#[test]
fn two_markers_in_one_directory_may_not_disagree_on_a_key() {
    let e = fold_all(
        "blog",
        &[
            (
                ".draft",
                payload(&[("draft", true.into()), ("theme", s("a"))]),
            ),
            (".featured", payload(&[("theme", s("b"))])),
        ],
    )
    .expect_err("same key, two files, one directory: nothing ranks them")
    .to_string();
    assert!(e.contains(".draft"), "{e}");
    assert!(e.contains(".featured"), "{e}");
    assert!(e.contains("\"theme\""), "{e}");
    assert!(e.contains("blog/"), "{e}");

    let flipped = fold_all(
        "blog",
        &[
            (".featured", payload(&[("theme", s("b"))])),
            (
                ".draft",
                payload(&[("draft", true.into()), ("theme", s("a"))]),
            ),
        ],
    )
    .expect_err("still a conflict the other way round")
    .to_string();
    assert!(
        flipped.starts_with(".draft says \"a\", .featured says \"b\""),
        "{flipped}"
    );
    assert!(
        e.starts_with(".draft says \"a\", .featured says \"b\""),
        "{e}"
    );
}

#[test]
fn two_markers_agreeing_on_a_key_is_legal() {
    let m = fold_all(
        "archive",
        &[
            (".retired", payload(&[("noindex", true.into())])),
            (".noindex", payload(&[("noindex", true.into())])),
        ],
    )
    .expect("same key, same value, same directory either way round");
    let d = m.defaults_for(Path::new("archive/x.md"));
    assert_eq!(d.get("noindex").and_then(|v| v.as_bool()), Some(true));
}

#[test]
fn the_same_key_at_two_levels_is_still_nearest_wins() {
    let mut m = Markers::default();
    let mut writers = Writers::new();
    m.fold(
        Path::new(""),
        ".noindex",
        &payload(&[("noindex", true.into())]),
        &mut writers,
    )
    .unwrap();
    m.fold(
        Path::new("code/legacy"),
        ".indexed",
        &payload(&[("noindex", false.into())]),
        &mut writers,
    )
    .expect("different directories are ranked by nearness");
    let d = m.defaults_for(Path::new("code/legacy/x.html"));
    assert_eq!(d.get("noindex").and_then(|v| v.as_bool()), Some(false));
}

#[test]
fn recognises_marker_filenames() {
    let m = markers(&[]);
    assert!(m.is_marker(Path::new("a/b/.hidden")));
    assert!(m.is_marker(Path::new(".noindex")));
    assert!(!m.is_marker(Path::new("a/b/.hiddenish")));
    assert!(!m.is_marker(Path::new("index.html")));
}
