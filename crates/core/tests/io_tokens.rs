//! Route template tokens: `{dir}` and `{stem}` from the path, `{year}` and
//! `{slug}` from a `file` pattern, and the load error for a token nothing
//! supplies.

use std::path::{Path, PathBuf};

mod support;
use support::load;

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

fn load_error(dir: &Path) -> String {
    let cfg =
        grackle_core::config::Config::load(&dir.join("grackle.toml")).expect("the config loads");
    match grackle_source::load(&cfg) {
        Ok(_) => panic!("the site loaded, and it must not"),
        Err(e) => format!("{e:#}"),
    }
}

fn url_of(routes: &[(String, String)], rel: &str) -> String {
    routes
        .iter()
        .find(|(r, _)| r == rel)
        .unwrap_or_else(|| panic!("no row at {rel} (rows: {routes:?})"))
        .1
        .clone()
}

/// Defect guarded: dated rows had a token supplier of their own with no path
/// tokens, so `/{dir}/{stem}/` on a posts rule failed with "references
/// unknown token {dir}".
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
    // The dated row matches no site rule and falls to the base config's
    // posts rule.
    assert_eq!(
        url_of(&r, "_posts/2020-01-01-dated.md"),
        "/blog/2020/01/01/dated/"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// `{dir}` is a path token and `{year}` a `file` capture, and one template
/// reads both.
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
    // Neither site rule matches, so the base config's posts rule routes it
    // with the collection's `file`.
    assert_eq!(
        url_of(&r, "_posts/2020-01-01-dated.md"),
        "/blog/2020/01/01/dated/"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// The rule's `file` also stamps `slug` and `date` on the row.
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
    let cfg =
        grackle_core::config::Config::load(&dir.join("grackle.toml")).expect("the config loads");
    let db = grackle_source::load(&cfg).expect("the site loads");
    let row = db
        .rows
        .iter()
        .find(|r| r.rel.to_string_lossy() == "notes/2020-01-02-hello.md")
        .expect("the row loaded");
    assert_eq!(row.slug, "hello");
    assert_eq!(
        row.as_date("date").map(|d| d.to_string()).as_deref(),
        Some("2020-01-02")
    );
    // Outside `notes/**`, so the base config's pages scope routes it.
    assert_eq!(url_of(&r, "about.md"), "/about/");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The asserts pin the wording. Without `RouteTokens::check` the load still
/// fails, from `template::render`, with only "references unknown token
/// {year}".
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
    let e = load_error(&dir);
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
    let e = load_error(&dir);
    assert!(e.contains("about.md"), "names the file: {e}");
    assert!(e.contains("match = \"*.md\""), "names the rule: {e}");
    assert!(e.contains("{author}"), "names the token: {e}");
    assert!(
        e.contains("path, dir, stem, name, ext"),
        "lists the path tokens: {e}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Defect guarded: a posts collection with no `file` was refused at config
/// load ("kind=posts but no filename_formats") before any route asked for a
/// date. `extends = "none"` keeps the base config's `file` off this
/// collection.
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
