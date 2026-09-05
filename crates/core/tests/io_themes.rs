//! The loader skips the site-root `themes/` directory when it collects rows
//! (`under_themes` in `load/walk.rs`) and when it collects `.schema.toml`,
//! `.section` and marker files (`walker_declarations` in `store.rs`). The
//! check is on the first path component, so a `themes` directory deeper in
//! the tree is ordinary content. `[files] include` reverses the skip.
//!
//! `pages/mine` holds the same files as `themes/mine`, so the position is
//! the only difference between what loads and what is skipped.

use std::path::{Path, PathBuf};

mod support;
use support::{load, render};

fn files() -> Vec<(&'static str, &'static str)> {
    vec![
        (
            "themes/mine/root.html",
            "<main data-slot=\"content\"></main>\n",
        ),
        ("themes/mine/theme.scss", "body { color: red; }\n"),
        (
            "pages/mine/root.html",
            "<main data-slot=\"content\"></main>\n",
        ),
        ("pages/mine/theme.scss", "body { color: red; }\n"),
        ("index.html", "hello\n"),
    ]
}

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

/// `support::site` clears the directory before writing, so two tests that
/// share a `who` race.
fn site(who: &str, config: &str) -> PathBuf {
    site_of(who, config, files())
}

fn site_of(who: &str, config: &str, files: Vec<(&'static str, &'static str)>) -> PathBuf {
    let mut all: Vec<(&str, &str)> = vec![("grackle.toml", config)];
    all.extend(files);
    support::site("io-themes", who, &all)
}

fn published(dir: &Path) -> Vec<String> {
    let mut urls: Vec<String> = render(dir).keys().cloned().collect();
    urls.sort();
    urls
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

/// `/css/mine.css` is compiled from `themes/mine/theme.scss`, so the theme
/// loader still reads the directory the row load skipped.
#[test]
fn a_site_root_themes_directory_is_not_content() {
    let dir = site("not-content", &format!("{CONFIG}{TREE}{CATCH_ALL}"));
    let urls = published(&dir);

    assert!(
        !urls.iter().any(|u| u.starts_with("/themes/")),
        "theme sources published: {urls:?}"
    );
    assert!(
        urls.contains(&"/pages/mine/root.html".to_string()),
        "{urls:?}"
    );
    assert!(
        urls.contains(&"/pages/mine/theme.scss".to_string()),
        "{urls:?}"
    );
    assert!(urls.contains(&"/css/mine.css".to_string()), "{urls:?}");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn include_is_the_escape_hatch_over_the_position_rule() {
    let dir = site(
        "include",
        &format!("{CONFIG}[files]\ninclude = [\"themes/**\"]\n{TREE}{CATCH_ALL}"),
    );
    let urls = published(&dir);

    assert!(
        urls.contains(&"/themes/mine/root.html".to_string()),
        "{urls:?}"
    );
    assert!(
        urls.contains(&"/themes/mine/theme.scss".to_string()),
        "{urls:?}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_tree_collections_exclude_still_works() {
    let dir = site(
        "tree-exclude",
        &format!("{CONFIG}[files]\nexclude = [\"pages/**\"]\n{TREE}{CATCH_ALL}"),
    );
    let urls = published(&dir);

    assert!(
        !urls.iter().any(|u| u.starts_with("/pages/")),
        "the tree's own exclude stopped working: {urls:?}"
    );
    assert!(urls.contains(&"/index.html".to_string()), "{urls:?}");

    let _ = std::fs::remove_dir_all(&dir);
}

// A marker payload fills a declared field, so `draft` is declared beside it.
const MARKERS: &str =
    "\n[schema]\ndraft = { type = \"bool\" }\n\n[markers]\n\".draft\" = { draft = true }\n";

/// `db.declared` is site-wide, so a theme's `.schema.toml` field would be a
/// valid name in the site's `where` clauses.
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

    // No row under `themes/` loads, so the theme's marker is visible only
    // in the count.
    assert_eq!(markers, 1, "the marker census counted a theme's marker");

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn include_is_the_escape_hatch_for_declarations_too() {
    let dir = site_of(
        "declarations-include",
        &format!("{CONFIG}[files]\ninclude = [\"themes/**\"]\n{TREE}{MARKERS}{CATCH_ALL}"),
        declaration_files(),
    );
    let Declarations {
        fields: declared,
        sections,
        markers,
    } = declarations(&dir);

    assert!(declared.contains(&"cover".to_string()), "{declared:?}");
    assert!(
        sections.contains(&"themes/mine".to_string()),
        "{sections:?}"
    );
    assert_eq!(markers, 2, "the theme's marker stayed out of the census");

    let _ = std::fs::remove_dir_all(&dir);
}
