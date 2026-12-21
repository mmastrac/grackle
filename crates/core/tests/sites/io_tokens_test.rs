use std::path::{Path, PathBuf};

use crate::support;
use crate::support::{load, load_err};

fn site(who: &str, files: &[(&str, &str)]) -> PathBuf {
    support::site("io-tokens", who, files)
}

fn routes(dir: &Path) -> Vec<(String, String)> {
    let db = load(dir);
    let mut out: Vec<(String, String)> = db
        .rows
        .iter()
        .map(|r| (r.rel.to_string_lossy().to_string(), r.url.clone()))
        .collect();
    out.sort();
    out
}

fn url_of(routes: &[(String, String)], rel: &str) -> String {
    routes
        .iter()
        .find(|(r, _)| r == rel)
        .unwrap_or_else(|| panic!("no row at {rel} (rows: {routes:?})"))
        .1
        .clone()
}

#[test]
fn a_posts_scope_routes_by_path_tokens() {
    let dir = site(
        "path-tokens",
        &[
            (
                "grackle.toml",
                "[site]\nurl = \"https://example.com\"\ntitle = \"T\"\nauthor = \"A\"\n\n\
                 [[collections]]\nname = \"posts\"\nsource = \"_posts\"\n\n\
                 [[collections.rules]]\nmatch = \"rust/**\"\nroute = \"/{dir}/{stem}/\"\n",
            ),
            ("_posts/rust/hello.md", "---\ntitle: Hello\n---\n\nProse.\n"),
            (
                "_posts/2020-01-01-dated.md",
                "---\ntitle: Dated\n---\n\nProse.\n",
            ),
        ],
    );
    let r = routes(&dir);
    assert_eq!(url_of(&r, "_posts/rust/hello.md"), "/rust/hello/");
    assert_eq!(
        url_of(&r, "_posts/2020-01-01-dated.md"),
        "/blog/2020/01/01/dated/"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn one_template_spends_both_suppliers_and_the_rule_owns_the_extractor() {
    let dir = site(
        "both-suppliers",
        &[
            (
                "grackle.toml",
                "[site]\nurl = \"https://example.com\"\ntitle = \"T\"\nauthor = \"A\"\n\n\
                 [[collections]]\nname = \"posts\"\nsource = \"_posts\"\n\
                 file = [\"{date.year}-{date.month}-{date.day}-{slug}\"]\n\n\
                 [[collections.rules]]\nmatch = \"legacy/**\"\n\
                 file = [\"{date.month}-{date.day}-{date.year}-{slug}\"]\n\
                 route = \"/{dir}/{year}/{slug}/\"\n\n\
                 [[collections.rules]]\nmatch = \"rust/**\"\n\
                 route = \"/{dir}/{year}/{slug}/\"\n",
            ),
            (
                "_posts/rust/2020-03-04-hello.md",
                "---\ntitle: Hello\n---\n\nProse.\n",
            ),
            (
                "_posts/legacy/12-06-2014-old.md",
                "---\ntitle: Old\n---\n\nProse.\n",
            ),
            (
                "_posts/2020-01-01-dated.md",
                "---\ntitle: Dated\n---\n\nProse.\n",
            ),
        ],
    );
    let r = routes(&dir);
    assert_eq!(
        url_of(&r, "_posts/rust/2020-03-04-hello.md"),
        "/rust/2020/hello/"
    );
    assert_eq!(
        url_of(&r, "_posts/legacy/12-06-2014-old.md"),
        "/legacy/2014/old/"
    );
    assert_eq!(
        url_of(&r, "_posts/2020-01-01-dated.md"),
        "/blog/2020/01/01/dated/"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_extractor_reaches_a_tree_rule() {
    let dir = site(
        "tree-extractor",
        &[
            (
                "grackle.toml",
                "[site]\nurl = \"https://example.com\"\ntitle = \"T\"\nauthor = \"A\"\n\n\
                 [[collections]]\nname = \"entries\"\nsource = \".\"\n\n\
                 [[collections.rules]]\nmatch = { pattern = \"notes/**\", front_matter = true }\n\
                 file = [\"{date.year}-{date.month}-{date.day}-{slug}\"]\n\
                 route = \"/{year}/{slug}/\"\n",
            ),
            (
                "notes/2020-01-02-hello.md",
                "---\ntitle: Hello\n---\n\nProse.\n",
            ),
            ("about.md", "---\ntitle: About\n---\n\nProse.\n"),
        ],
    );
    let r = routes(&dir);
    assert_eq!(url_of(&r, "notes/2020-01-02-hello.md"), "/2020/hello/");
    let db = load(&dir);
    let row = support::row(&db, "notes/2020-01-02-hello.md");
    assert_eq!(row.slug, "hello");
    assert_eq!(
        row.as_date("date").map(|d| d.to_string()).as_deref(),
        Some("2020-01-02")
    );
    assert_eq!(url_of(&r, "about.md"), "/about/");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_undated_row_under_a_dated_template_names_the_file_and_the_rule() {
    let dir = site(
        "undated",
        &[
            (
                "grackle.toml",
                "[site]\nurl = \"https://example.com\"\ntitle = \"T\"\nauthor = \"A\"\n\n\
                 [[collections]]\nname = \"posts\"\nsource = \"_posts\"\n\
                 file = [\"{date.year}-{date.month}-{date.day}-{slug}\"]\n\n\
                 [[collections.rules]]\nmatch = \"notes/**\"\n\
                 route = \"/blog/{year}/{slug}/\"\n",
            ),
            ("_posts/notes/undated.md", "---\ntitle: U\n---\n\nProse.\n"),
        ],
    );
    let e = load_err(&dir);
    assert!(e.contains("undated.md"), "names the file: {e}");
    assert!(e.contains("match = \"notes/**\""), "names the rule: {e}");
    assert!(e.contains("has no date"), "says why: {e}");
    assert!(e.contains("{year}"), "names the token: {e}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_token_nothing_supplies_lists_what_a_route_may_spend() {
    let dir = site(
        "unknown-token",
        &[
            (
                "grackle.toml",
                "[site]\nurl = \"https://example.com\"\ntitle = \"T\"\nauthor = \"A\"\n\n\
                 [[collections]]\nname = \"entries\"\nsource = \".\"\n\n\
                 [[collections.rules]]\nmatch = { pattern = \"*.md\", front_matter = true }\n\
                 route = \"/{author}/{stem}/\"\n",
            ),
            ("about.md", "---\ntitle: About\n---\n\nProse.\n"),
        ],
    );
    let e = load_err(&dir);
    assert!(e.contains("about.md"), "names the file: {e}");
    assert!(e.contains("match = \"*.md\""), "names the rule: {e}");
    assert!(e.contains("{author}"), "names the token: {e}");
    assert!(
        e.contains("path, dir, stem, name, ext"),
        "lists the path tokens: {e}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_posts_scope_needs_no_extractor_when_no_route_spends_a_date() {
    let dir = site(
        "no-formats",
        &[
            (
                "grackle.toml",
                "extends = \"none\"\n\n\
                 [site]\nurl = \"https://example.com\"\ntitle = \"T\"\nauthor = \"A\"\n\n\
                 [[collections]]\nname = \"posts\"\nsource = \"_posts\"\n\n\
                 [[collections.rules]]\nmatch = \"**\"\nroute = \"/notes/{stem}/\"\n\n\
                 [[collections]]\nname = \"entries\"\nsource = \".\"\n\n\
                 [[collections.rules]]\nmatch = \"**/*\"\nroute = \"/{path}\"\n",
            ),
            ("_posts/hello.md", "---\ntitle: Hello\n---\n\nProse.\n"),
        ],
    );
    let r = routes(&dir);
    assert_eq!(url_of(&r, "_posts/hello.md"), "/notes/hello/");
    let _ = std::fs::remove_dir_all(&dir);
}
