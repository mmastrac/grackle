//! `[profiles.<name>.force]` is applied at two seams in `load`. `schema::force`
//! in `load/walk.rs` writes each value onto a row over its front matter, and
//! `force_route_fields` in `load/mod.rs` writes it onto every route. Each test
//! pair here probes both seams, once through the head and once through a view
//! filter.
//!
//! These build under `Config::load_profile`. `fixtures.rs` builds every
//! fixture with `Config::load` and can select no profile.

use std::path::{Path, PathBuf};

mod support;

fn site(who: &str) -> PathBuf {
    let files = [
        (
            "grackle.toml",
            "[site]\nurl = \"https://example.com\"\ntitle = \"T\"\nauthor = \"A\"\n\n\
             [profiles.drafts.force]\nnoindex = true\n",
        ),
        (
            "_posts/2020-01-01-hello.md",
            "---\ntitle: Hello\nnoindex: false\n---\n\nProse.\n",
        ),
    ];
    support::site("force", who, &files)
}

fn build(dir: &Path, profile: Option<&str>) -> (String, String) {
    let (out, _) = support::render_profile(dir, profile);
    let get = |url: &str| {
        String::from_utf8(
            out.get(url)
                .unwrap_or_else(|| panic!("no route at {url} (routes: {:?})", out.keys()))
                .clone(),
        )
        .expect("html is utf-8")
    };
    (get("/blog/2020/01/01/hello/"), get("/blog/"))
}

// What the base config's `[html.head.meta] robots` expression emits for a row
// or route with `noindex = true`.
const ROBOTS: &str = r#"<meta name="robots" content="noindex,follow">"#;

/// A document's head evaluates the robots expression against its row and a
/// listing's head against its route. The first assertion needs the
/// `schema::force` call in `load/walk.rs`. The second needs the
/// `force_route_fields` call in `load/mod.rs`.
#[test]
fn a_forced_field_reaches_documents_and_listings() {
    let dir = site("both");
    let (post, listing) = build(&dir, Some("drafts"));
    assert!(
        post.contains(ROBOTS),
        "rung 0 beats the row's own `noindex: false`:\n{post}"
    );
    assert!(
        listing.contains(ROBOTS),
        "a listing has no row, so the force must reach its route:\n{listing}"
    );
}

/// The listing route has no `noindex`, so the robots expression comes out
/// empty and `eval_metas` drops the tag.
#[test]
fn without_the_profile_the_row_keeps_its_own_answer() {
    let dir = site("control");
    let (post, listing) = build(&dir, None);
    assert!(!post.contains("robots"), "{post}");
    assert!(!listing.contains("robots"), "{listing}");
}

/// `row_probe` has a `from`, so its `where` selects rows. `pool_probe` has
/// none, so `resolve_pool_folds` selects its members from `db.routes`.
fn pools_site(who: &str) -> PathBuf {
    let files = [
        (
            "grackle.toml",
            "[site]\nurl = \"https://example.com\"\ntitle = \"T\"\nauthor = \"A\"\n\n\
             [profiles.drafts.force]\nnoindex = true\n\n\
             [views.row_probe]\npath = \"/row-probe/\"\nfrom = \"posts\"\n\
             where = \"!noindex\"\nlayout = \"card\"\ntitle = \"Row probe\"\n\n\
             [views.pool_probe]\npath = \"/pool-probe.xml\"\n\
             shell = \"sitemap\"\nwhere = '!noindex && (dir || ext == \"html\")'\n",
        ),
        (
            "_posts/2020-01-01-hello.md",
            "---\ntitle: Hello\n---\n\nProse.\n",
        ),
    ];
    support::site("force-pools", who, &files)
}

fn build_pools(dir: &Path, profile: Option<&str>) -> (String, String) {
    let (out, _) = support::render_profile(dir, profile);
    let get = |url: &str| {
        String::from_utf8(
            out.get(url)
                .unwrap_or_else(|| panic!("no route at {url} (routes: {:?})", out.keys()))
                .clone(),
        )
        .expect("html is utf-8")
    };
    (get("/row-probe/"), get("/pool-probe.xml"))
}

/// The route assertion depends on load order: `force_route_fields` runs after
/// the view and fold routes exist and before `resolve_pool_folds`, the only
/// `db.routes.select` caller. The row assertion needs the `schema::force` call
/// in `load/walk.rs`.
#[test]
fn a_forced_field_is_read_by_both_pools_filters() {
    let dir = pools_site("under");
    let (rows, routes) = build_pools(&dir, Some("drafts"));
    assert!(
        !rows.contains("Hello"),
        "the row pool must filter on the forced value:\n{rows}"
    );
    assert!(
        !routes.contains("<loc>"),
        "the route pool must filter on the forced value:\n{routes}"
    );
}

/// The test above asserts only absence, so this one proves the filters admit
/// members when nothing is forced.
#[test]
fn without_the_profile_both_pools_admit_everything() {
    let dir = pools_site("control");
    let (rows, routes) = build_pools(&dir, None);
    assert!(rows.contains("Hello"), "{rows}");
    assert!(
        routes.matches("<loc>").count() == 4,
        "the home page, /blog/, /row-probe/ and the post. /pool-probe.xml \
         fails the sitemap's own `dir || ext == \"html\"` clause:\n{routes}"
    );
}
