//! Theme sources are not content, and they declare nothing about the site that
//! hosts them.
//!
//! A site-root `themes/` is engine vocabulary by position, the class `.slots/`,
//! `.section`, `.schema.toml` and the config file already occupy. The build
//! reads themes from one place (`root.join("themes")` in `build.rs`, in
//! `Themes::load_all` and the per-theme CSS pass), so what sits there is input
//! to the build, and a walk that also publishes it ships a theme's `root.html`
//! and `theme.scss` as pages of the site.
//!
//! The content half builds sites, because a test that asked the loader whether
//! a row exists would pass against an engine that emitted the file anyway. The
//! declaration half loads them, because a declaration publishes nothing and
//! shows up only as a name in the loaded site's vocabulary.

use std::path::{Path, PathBuf};

mod support;
use support::{load, render};

/// The gallery shape, minimised: a real theme under `themes/`, and its exact
/// twin one directory over. The twin is the control: the same bytes at
/// `pages/mine/` are ordinary content, so anything the theme copy loses, it
/// loses for its position rather than its name, extension or shape.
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

/// The same shape for the declaration walks: a theme carrying every positional
/// declaration the engine reads, and its exact twin one directory over as the
/// control. `pages/mine/` declares the same way in the same words, which makes
/// the assertion about position.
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

/// Write a site and hand back its directory. Per-test directories, because
/// tests that share one temp tree and each clear it race.
fn site(who: &str, config: &str) -> PathBuf {
    site_of(who, config, files())
}

fn site_of(who: &str, config: &str, files: Vec<(&'static str, &'static str)>) -> PathBuf {
    let mut all: Vec<(&str, &str)> = vec![("grackle.toml", config)];
    all.extend(files);
    support::site("io-themes", who, &all)
}

/// Every URL the build publishes, the set `grackle urls` prints.
fn published(dir: &Path) -> Vec<String> {
    let mut urls: Vec<String> = render(dir).keys().cloned().collect();
    urls.sort();
    urls
}

/// What the declaration walks found: the site's flattened field vocabulary
/// (`declared()`), its section list and the marker census.
fn declarations(dir: &Path) -> (Vec<String>, Vec<String>, usize) {
    let db = load(dir);
    (
        db.declared.keys().map(|k| k.to_string()).collect(),
        db.sections
            .iter()
            .map(|p| p.display().to_string())
            .collect(),
        db.stats.markers,
    )
}

/// A minimal site with no `exclude` does not publish its theme sources, and
/// the twin one directory over shows the walk would otherwise, byte for byte.
///
/// Mutation: delete the `under_themes` filter in `walk_site` and
/// `/themes/mine/root.html` and `/themes/mine/theme.scss` join the published
/// set, serving the theme's chrome fragment as a page and its stylesheet
/// source beside the compiled sheet at `/css/mine.css`.
#[test]
fn a_site_root_themes_directory_is_not_content() {
    let dir = site("not-content", &format!("{CONFIG}{TREE}{CATCH_ALL}"));
    let urls = published(&dir);

    assert!(
        !urls.iter().any(|u| u.starts_with("/themes/")),
        "theme sources published: {urls:?}"
    );
    // The control: the identical files one directory over are content, so the
    // rule keys on position rather than on these bytes.
    assert!(
        urls.contains(&"/pages/mine/root.html".to_string()),
        "{urls:?}"
    );
    assert!(
        urls.contains(&"/pages/mine/theme.scss".to_string()),
        "{urls:?}"
    );
    // The theme still loaded, since the rule is about the walk:
    // `/css/mine.css` is the theme's compiled sheet.
    assert!(urls.contains(&"/css/mine.css".to_string()), "{urls:?}");

    let _ = std::fs::remove_dir_all(&dir);
}

/// `include` has first say over `exclude` (`NotContent::keeps`), so it has
/// first say over the positional rule too. A site that means to publish what
/// sits under `themes/` says so in the key that already means that.
///
/// Mutation: drop the `not_content.included(&f.rel) ||` clause and the hatch
/// is bolted shut, leaving a site no spelling for it.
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

/// The tree collection's `exclude` decides what is content: `exclude =
/// ["pages/**"]` on the tree scope drops those pages from the published set.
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

// ---------------------------------------------------------------------------
// The declaration walks.
//
// The positional rule was content-only, so the marker walk and the
// `.schema.toml`/`.section` vocabulary walk kept descending `themes/`. A
// declaration is the one thing a directory can put into a site without owning
// a row of it: `Schemas::declared` flattens every rung into one site-wide
// field list, so a theme shipping a `.schema.toml` type-checks names into its
// host's `where` clauses.
//
// The `theme-schema` fixture covers this end to end, with a host `where`
// naming the theme's field and a broken declaration at the `themes/` boundary
// that must stay unread. These are the load-level halves, where the
// vocabulary, the section list and the marker count are visible.

/// The markers the base config would ship, for a site that declines the base,
/// with `draft` declared at the site rung beside them. A default naming a
/// field no schema declares is a load error, and with the hatch open the
/// theme's `root.html` becomes a row the theme's own marker governs.
const MARKERS: &str =
    "\n[schema]\ndraft = { type = \"bool\" }\n\n[markers]\n\".draft\" = { draft = true }\n";

/// A theme's declarations are not the site's, while the identical files at
/// `pages/mine/` are, so the theme's copies lose them for their position.
///
/// Mutation: delete the `THEMES` arm in `store::walker_declarations` and
/// `cover` joins the vocabulary, `themes/mine` joins the section list and the
/// marker census goes from one to two.
#[test]
fn a_themes_declarations_are_not_the_sites() {
    let dir = site_of(
        "declarations",
        &format!("{CONFIG}{TREE}{MARKERS}{CATCH_ALL}"),
        declaration_files(),
    );
    let (declared, sections, markers) = declarations(&dir);

    assert!(!declared.contains(&"cover".to_string()), "{declared:?}");
    assert!(
        !sections.iter().any(|s| s.starts_with("themes")),
        "{sections:?}"
    );

    // The control: the same three declarations one directory over are the
    // site's.
    assert!(declared.contains(&"banner".to_string()), "{declared:?}");
    assert!(sections.contains(&"pages/mine".to_string()), "{sections:?}");

    // The marker half moves no bytes: a marker governs the directory it sits
    // in, and no row under `themes/` is content, so no page can move. The
    // census counts what the walk found, and it has to count the control
    // alone.
    assert_eq!(markers, 1, "the marker census counted a theme's marker");

    let _ = std::fs::remove_dir_all(&dir);
}

/// `include` has first say over the positional rule for declarations as well
/// as for content, so a site that `include`s something under `themes/` gets
/// its declarations back. A key that opened the walk for bytes and not for
/// vocabulary would be two rules wearing one name.
///
/// Mutation: drop `included_dir` from the arm and the hatch is bolted shut for
/// declarations. Weaken it to `included`, the file question, and it fails too,
/// because `themes/**` matches `themes/x` and never `themes`, so the one
/// spelling every site writes would open nothing.
#[test]
fn include_is_the_escape_hatch_for_declarations_too() {
    let dir = site_of(
        "declarations-include",
        &format!("{CONFIG}[files]\ninclude = [\"themes/**\"]\n{TREE}{MARKERS}{CATCH_ALL}"),
        declaration_files(),
    );
    let (declared, sections, markers) = declarations(&dir);

    assert!(declared.contains(&"cover".to_string()), "{declared:?}");
    assert!(
        sections.contains(&"themes/mine".to_string()),
        "{sections:?}"
    );
    assert_eq!(markers, 2, "the theme's marker stayed out of the census");

    let _ = std::fs::remove_dir_all(&dir);
}
