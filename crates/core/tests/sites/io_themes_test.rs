use std::path::{Path, PathBuf};

use crate::support;
use crate::support::load;

const CONFIG: &str = "extends = \"none\"\n\
     [site]\nurl = \"https://example.com\"\ntitle = \"T\"\nauthor = \"A\"\n\n";

const TREE: &str = "[[collections]]\nname = \"entries\"\nsource = \".\"\n";

const CATCH_ALL: &str = "\n  [[collections.rules]]\n  match = \"**/*\"\n  route = \"/{path}\"\n";

fn declaration_files() -> Vec<(&'static str, &'static str)> {
    vec![
        (
            "themes/mine/root.html",
            "<main data-slot=\"content\"></main>\n",
        ),
        (
            "themes/mine/.schema.toml",
            "cover = { type = \"string\" }\n",
        ),
        ("themes/mine/.section", ""),
        ("themes/mine/.draft", ""),
        (
            "pages/mine/.schema.toml",
            "banner = { type = \"string\" }\n",
        ),
        ("pages/mine/.section", ""),
        ("pages/mine/.draft", ""),
        ("index.html", "hello\n"),
    ]
}

fn site_of(who: &str, config: &str, files: Vec<(&'static str, &'static str)>) -> PathBuf {
    let mut all: Vec<(&str, &str)> = vec![("grackle.toml", config)];
    all.extend(files);
    support::site("io-themes", who, &all)
}

struct Declarations {
    fields: Vec<String>,
    sections: Vec<String>,
    markers: usize,
}

fn declarations(dir: &Path) -> Declarations {
    let db = load(dir);
    Declarations {
        fields: db.declared.keys().map(|k| k.to_string()).collect(),
        sections: db
            .sections
            .iter()
            .map(|p| p.display().to_string())
            .collect(),
        markers: db.stats.markers,
    }
}

const MARKERS: &str =
    "\n[schema]\ndraft = { type = \"bool\" }\n\n[markers]\n\".draft\" = { draft = true }\n";

#[test]
fn a_themes_declarations_are_not_the_sites() {
    let dir = site_of(
        "declarations",
        &format!("{CONFIG}{TREE}{MARKERS}{CATCH_ALL}"),
        declaration_files(),
    );
    let Declarations {
        fields: declared,
        sections,
        markers,
    } = declarations(&dir);

    assert!(!declared.contains(&"cover".to_string()), "{declared:?}");
    assert!(
        !sections.iter().any(|s| s.starts_with("themes")),
        "{sections:?}"
    );

    assert!(declared.contains(&"banner".to_string()), "{declared:?}");
    assert!(sections.contains(&"pages/mine".to_string()), "{sections:?}");

    assert_eq!(markers, 1, "the marker census counted a theme's marker");

    let _ = std::fs::remove_dir_all(&dir);
}
