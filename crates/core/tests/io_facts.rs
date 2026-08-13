//! `front_mattered`, and what agrees with it.
//!
//! This asserts a set membership, which URLs an all-outputs fold selected, so
//! it lives here rather than among the fixtures: a fixture would express that
//! as kilobytes of expected HTML in which the one interesting line is a
//! `<loc>`.
//!
//! The loader is the subject. Two places write `front_mattered` (the posts
//! loader from the raw file, the tree loader from the walk's peek) and a third
//! reads it (the route pool), so a unit test on `Route::field` would pass
//! against a loader that never set it.

use std::path::PathBuf;

mod support;
use support::sitemap_urls as urls;

/// One corpus, holding every shape the fact has an opinion about:
///
/// - a post with a front-matter block, the ordinary document;
/// - a post without one, parsed all the same, because the posts scope hands it
///   a date and a route;
/// - a page with a block, a tree row the front-matter rule routed;
/// - an `.html` with no block, and a `.txt`: bytes copied verbatim.
///
/// The probes are a fold shell with no `from`, so each reads every output.
fn site(who: &str) -> PathBuf {
    let files = [
        (
            "grackle.toml",
            "[site]\nurl = \"https://example.com\"\ntitle = \"T\"\nauthor = \"A\"\n\n\
             [views.identity]\npath = \"/identity.xml\"\n\
             shell = \"sitemap\"\nwhere = \"front_mattered\"\n\n\
             [views.bytes]\npath = \"/bytes.xml\"\n\
             shell = \"sitemap\"\nwhere = \"!front_mattered\"\n\n\
             [[collections]]\nname = \"entries\"\nsource = \".\"\n\n  \
             [[collections.rules]]\n  match = \"{legacy.html,notes.txt}\"\n  \
             route = \"/{path}\"\n  defaults = { shell = \"raw\" }\n",
        ),
        (
            "_posts/2020-01-01-hello.md",
            "---\ntitle: Hello\n---\n\nProse.\n",
        ),
        ("_posts/2020-01-02-bare.md", "Prose, and no block at all.\n"),
        ("about.md", "---\ntitle: About\n---\n\nProse.\n"),
        ("legacy.html", "<p>Bytes, verbatim.</p>\n"),
        ("notes.txt", "Bytes, verbatim.\n"),
    ];
    support::site("io-facts", who, &files)
}

/// Mutation: change the posts loader's `front_mattered: raw.front_mattered` to
/// `true` (the value `rendered` takes there) and `/blog/2020/01/02/bare/` joins
/// the identity set. Change the tree loader's to `false` and `/about/` leaves
/// it. Each restored.
#[test]
fn front_mattered_is_identity_not_parsing() {
    let dir = site("identity");
    let identity = urls(&dir, "/identity.xml");
    assert_eq!(
        identity,
        ["/about/", "/blog/2020/01/01/hello/"],
        "a block in the file, and nothing else"
    );

    let bytes = urls(&dir, "/bytes.xml");
    for u in ["/legacy.html", "/notes.txt"] {
        assert!(bytes.contains(&u.to_string()), "a byte copy: {bytes:?}");
    }
    assert!(
        bytes.contains(&"/blog/2020/01/02/bare/".to_string()),
        "a post the scope parsed but the author gave no identity: {bytes:?}"
    );
    assert!(
        bytes.contains(&"/blog/".to_string()),
        "a view route has no source file, so it carried nothing: {bytes:?}"
    );
}
