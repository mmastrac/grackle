use super::{NotContent, Themes};
use std::path::PathBuf;

fn gallery() -> PathBuf {
    crate::root_test::workspace_root().join("themes")
}

fn no_tree_fills() -> NotContent {
    NotContent::from_globs(&["**"], &[]).unwrap()
}

#[test]
fn every_gallery_theme_keeps_a_rows_name() {
    let root = crate::root_test::workspace_root();
    let themes =
        Themes::load_all(&gallery(), &root, &[], None, &no_tree_fills()).expect("gallery loads");
    let schemas = themes.get(None).unwrap().schemas();
    let names: Vec<String> = themes.names().map(str::to_string).collect();
    assert!(names.len() >= 6, "expected the gallery, found {names:?}");

    for name in &names {
        let thm = themes.get(Some(name)).unwrap();
        for kind in schemas.kind_names() {
            if kind == "root" {
                continue;
            }
            let m = crate::parts::parts_test::populate(schemas, kind, 2);
            let out = thm.fragments.render(&m);
            assert!(
                out.contains(&format!("data-kind=\"{kind}\"")),
                "theme {name} rendered kind `{kind}` as `{out}`"
            );
            for part in ["title", "label", "name", "n"] {
                if m.get(part).is_some() {
                    let expect = format!("text-{kind}-{part}");
                    assert!(
                        out.contains(&expect),
                        "theme {name} rendered `{kind}` without its {part}:\n{out}"
                    );
                    break;
                }
            }
        }
    }
}
