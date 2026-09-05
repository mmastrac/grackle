use std::path::PathBuf;

mod support;
use support::sitemap_urls as urls;

/// The base `pages` collection claims an html or md file only when it has a
/// front-matter block, and no base rule matches `.txt`. The `entries` rule
/// gives `legacy.html` and `notes.txt` a route so they reach a sitemap.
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

/// The loader sets the value from the file's opening bytes or a sidecar,
/// before any rule or shell applies, so a post with an html shell and no block
/// stays false.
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
