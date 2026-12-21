use std::path::{Path, PathBuf};

use crate::support;

const HEAD: &str = "[site]\nurl = \"https://example.com\"\ntitle = \"T\"\nauthor = \"A\"\n\n\
                    [profiles.drafts.force]\nnoindex = true\n";

fn two(dir: &Path, profile: Option<&str>, a: &str, b: &str) -> (String, String) {
    let (out, _) = support::render_profile(dir, profile);
    (support::text(&out, a), support::text(&out, b))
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
