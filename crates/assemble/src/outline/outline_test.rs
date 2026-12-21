use super::*;

fn anchored(id: &str) -> Node {
    Node {
        label: "H".into(),
        url: Some(format!("/p/#{id}")),
        order: None,
        heading: true,
        children: Vec::new(),
    }
}

#[test]
fn a_spy_rule_survives_any_id() {
    let css = target_rules(&[anchored("2024-review"), anchored("a\"b")]);
    assert!(
        css.contains(r##"html:has([id="2024-review"]:target)"##),
        "{css}"
    );
    assert!(css.contains(r##"a[href$="#2024-review"]"##), "{css}");
    assert!(css.contains(r##"[id="a\"b"]"##), "{css}");
    assert!(!css.contains("has(#"), "no bare id selector: {css}");
}

#[test]
fn heading_tree_nests_by_level_and_tolerates_jumps() {
    let hs: Vec<Heading> = [
        (2, "a", "A"),
        (3, "a1", "A1"),
        (3, "a2", "A2"),
        (2, "b", "B"),
    ]
    .iter()
    .map(|(l, id, t)| Heading {
        level: *l,
        id: id.to_string(),
        text: t.to_string(),
    })
    .collect();
    let t = heading_tree(&hs, 2, 3);
    assert_eq!(t.len(), 2);
    assert_eq!(t[0].children.len(), 2);
    assert_eq!(t[0].children[1].url.as_deref(), Some("#a2"));
    assert!(t[1].children.is_empty());

    let jump: Vec<Heading> = [(2, "x", "X"), (4, "deep", "Deep"), (3, "y", "Y")]
        .iter()
        .map(|(l, id, t)| Heading {
            level: *l,
            id: id.to_string(),
            text: t.to_string(),
        })
        .collect();
    let t = heading_tree(&jump, 2, 4);
    assert_eq!(t[0].children.len(), 2, "Deep and Y both under X");
    let t = heading_tree(&jump, 2, 3);
    assert_eq!(t[0].children.len(), 1, "depth window drops h4");
}

#[test]
fn nearest_wins_on_nested_sections() {
    let sections = vec![PathBuf::from("manual"), PathBuf::from("manual/advanced")];
    assert_eq!(
        nearest(&sections, Path::new("manual/advanced/x.md")).unwrap(),
        Path::new("manual/advanced")
    );
    assert_eq!(
        nearest(&sections, Path::new("manual/install.md")).unwrap(),
        Path::new("manual")
    );
    assert!(nearest(&sections, Path::new("recipes/x.md")).is_none());
}
