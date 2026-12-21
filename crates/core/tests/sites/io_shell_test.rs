use std::path::PathBuf;

use crate::support;
use crate::support::sitemap_urls as urls;

fn site(who: &str) -> PathBuf {
    let files = [
        (
            "grackle.toml",
            "[site]\nurl = \"https://example.com\"\ntitle = \"T\"\nauthor = \"A\"\n\n\
             [views.html_probe]\npath = \"/html.xml\"\n\
             shell = \"sitemap\"\nwhere = 'shell == \"html\"'\n\n\
             [views.raw_probe]\npath = \"/raw.xml\"\n\
             shell = \"sitemap\"\nwhere = 'shell == \"raw\"'\n\n\
             [views.atom_probe]\npath = \"/atom-probe.xml\"\n\
             shell = \"sitemap\"\nwhere = 'shell == \"atom\"'\n\n\
             [views.null_probe]\npath = \"/null.xml\"\n\
             shell = \"sitemap\"\nwhere = '!shell'\n\n\
             [[collections]]\nname = \"objects\"\n\
             [[collections.rules]]\n\
             match = \"**/*.{png,jpg,jpeg,gif,webp,svg}\"\nroute = \"/{path}\"\n\
             defaults = { shell = \"raw\" }\n\n\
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
        ("guide/index.md", "---\ntitle: Guide\n---\n\nProse.\n"),
        ("legacy.html", "<p>Bytes, verbatim.</p>\n"),
        ("frozen/index.html", "<p>An index nobody parses.</p>\n"),
        ("notes.txt", "Bytes, verbatim.\n"),
    ];
    support::site("io-shell", who, &files)
}

#[test]
fn the_html_shell_selects_documents_and_listings() {
    let dir = site("html");
    assert_eq!(
        urls(&dir, "/html.xml"),
        [
            "/",
            "/about/",
            "/blog/",
            "/blog/2020/01/01/hello/",
            "/blog/2020/01/02/bare/",
            "/guide/",
        ],
        "every document the engine themes, and every listing"
    );
}

#[test]
fn the_raw_shell_is_the_byte_copies_static_indexes_included() {
    let dir = site("raw");
    assert_eq!(
        urls(&dir, "/raw.xml"),
        ["/frozen/", "/legacy.html", "/notes.txt"],
        "bytes at their literal paths, and an index served as its directory"
    );
}

#[test]
fn a_feed_route_answers_atom() {
    let dir = site("atom");
    assert_eq!(urls(&dir, "/atom-probe.xml"), ["/atom.xml"]);
}

#[test]
fn a_former_object_row_answers_the_shell_its_rule_declares() {
    let dir = site("null");
    std::fs::write(dir.join("logo.png"), b"not really a png").unwrap();
    let raw = urls(&dir, "/raw.xml");
    assert!(
        raw.contains(&"/logo.png".to_string()),
        "an image takes its rule's `raw` like every other row: {raw:?}"
    );
    let null = urls(&dir, "/null.xml");
    assert_eq!(
        null,
        Vec::<String>::new(),
        "nothing on this site resolves no shell at all: {null:?}"
    );
    for probe in ["/html.xml", "/raw.xml", "/atom-probe.xml", "/null.xml"] {
        assert!(
            !raw.contains(&probe.to_string()),
            "a fold's route leaves through the sitemap shell: {raw:?}"
        );
    }
}

#[test]
fn an_axis_member_answers_its_own_shell() {
    let files = [
        (
            "grackle.toml",
            "[site]\nurl = \"https://example.com\"\ntitle = \"T\"\nauthor = \"A\"\n\n\
             [axes.serialization]\nvalues = [\"light_html\", \"html\"]\nfield = \"shell\"\n\n\
             [[collections]]\nname = \"entries\"\nsource = \".\"\n\n\
             [[collections.rules]]\nmatch = { pattern = \"tiers.md\", front_matter = true }\n\
             route = \"/tiers/{serialization}/\"\n\n\
             [views.html_probe]\npath = \"/html.xml\"\n\
             shell = \"sitemap\"\nwhere = 'shell == \"html\"'\n\n\
             [views.light_probe]\npath = \"/light.xml\"\n\
             shell = \"sitemap\"\nwhere = 'shell == \"light_html\"'\n",
        ),
        ("tiers.md", "---\ntitle: Tiers\n---\n\nProse.\n"),
    ];
    let dir = support::site("io-shell", "axis", &files);
    assert_eq!(urls(&dir, "/light.xml"), ["/tiers/light_html/"]);
    assert_eq!(
        urls(&dir, "/html.xml"),
        Vec::<String>::new(),
        "the row wears `html` and the member does not, so the member answers"
    );
}
