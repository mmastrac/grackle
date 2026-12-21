use std::path::{Path, PathBuf};

use crate::support;

const HEAD: &str = "[site]\nurl = \"https://example.com\"\ntitle = \"T\"\nauthor = \"A\"\n\n\
                    [profiles.drafts.force]\nnoindex = true\n";

fn site(who: &str) -> PathBuf {
    let files = [
        ("grackle.toml", HEAD),
        (
            "_posts/2020-01-01-hello.md",
            "---\ntitle: Hello\nnoindex: false\n---\n\nProse.\n",
        ),
    ];
    support::site("force", who, &files)
}

fn two(dir: &Path, profile: Option<&str>, a: &str, b: &str) -> (String, String) {
    let (out, _) = support::render_profile(dir, profile);
    (support::text(&out, a), support::text(&out, b))
}

fn build(dir: &Path, profile: Option<&str>) -> (String, String) {
    two(dir, profile, "/blog/2020/01/01/hello/", "/blog/")
}

const ROBOTS: &str = r#"<meta name="robots" content="noindex,follow">"#;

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

#[test]
fn without_the_profile_the_row_keeps_its_own_answer() {
    let dir = site("control");
    let (post, listing) = build(&dir, None);
    assert!(!post.contains("robots"), "{post}");
    assert!(!listing.contains("robots"), "{listing}");
}

fn pools_site(who: &str) -> PathBuf {
    let config = format!(
        "{HEAD}\n\
         [views.row_probe]\npath = \"/row-probe/\"\nfrom = \"posts\"\n\
         where = \"!noindex\"\nlayout = \"card\"\ntitle = \"Row probe\"\n\n\
         [views.pool_probe]\npath = \"/pool-probe.xml\"\n\
         shell = \"sitemap\"\nwhere = '!noindex && (dir || ext == \"html\")'\n"
    );
    let files = [
        ("grackle.toml", config.as_str()),
        (
            "_posts/2020-01-01-hello.md",
            "---\ntitle: Hello\n---\n\nProse.\n",
        ),
    ];
    support::site("force-pools", who, &files)
}

fn build_pools(dir: &Path, profile: Option<&str>) -> (String, String) {
    two(dir, profile, "/row-probe/", "/pool-probe.xml")
}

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
