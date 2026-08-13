//! One shell axis, answering on a whole site.
//!
//! These assert which routes a fold selected when it filtered on `shell`, and
//! every mechanism between the declaration and the answer sits in a different
//! file: the base's rule defaults write the field, the cascade types it, the
//! row route copies it, the view route mints it, and the filter reads it. A
//! unit test on any one of those passes against an engine where the next one
//! never happened.
//!
//! On a site like this one, `shell == "html"` once selected no rows (absent is
//! Null and Null matches nothing) and `shell == "atom"` selected no routes (a
//! view's serialization was a declaration rather than a field).

use std::path::PathBuf;

mod support;
use support::sitemap_urls as urls;

/// One corpus with every shape the axis has an opinion about, under the base
/// config, which is as much the subject as the rows are: the defaults that
/// make `shell` answerable ship in `base.toml` rather than in Rust.
///
/// - a post, and a post with no block (the caret draft's shape); the posts
///   rule declares `html` for both;
/// - a front-mattered page, and a front-mattered `index.md`. The index rule
///   wins the second's route and declares no shell, so its `html` comes from
///   the front-matter rule matching alongside;
/// - a static `.html`, a static `index.html` and a `.txt`. The catch-all
///   declares `raw`, and the static index shows why the index rule stays
///   silent, since half the files it routes are byte copies;
/// - the base's own feed and blog listing, which answer `atom` and `html`
///   without either being written anywhere.
///
/// The site declares where its images land and nothing else about them, since
/// the base routes none. The address comes from the site's rule and the shell
/// from the base's, because rule defaults accumulate from every matching rule
/// while the first rule to answer decides the address.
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

/// `shell == "html"` selects the documents and the listings, and nothing else.
///
/// `/`, `/blog/` and the probe routes are view routes with no source file, and
/// they once answered Null to every shell question. A view that declares no
/// fold is the HTML shell and says so.
///
/// Mutations, each restored:
///
/// - delete `defaults = { shell = "html" }` from the base's front-matter rule
///   and `/about/` and `/guide/` leave the set while still rendering as HTML
///   documents (the `_` arm in `build.rs` catches them), so the fact goes
///   quiet while the bytes stay put. They land in `!shell` instead, which the
///   fourth probe pins;
/// - delete it from the posts rule and both posts leave;
/// - delete the `shell` line from `view_fields` and `/` and `/blog/` leave.
///
/// Each probe is a `shell = "sitemap"` fold, so it leaves through the sitemap
/// shell and is absent from its own answer.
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

/// `raw` is the transparent shell, and the byte copies are what wear it, the
/// static `index.html` included, which is why the base's index rule declares
/// no shell of its own. It routes rendered pages and byte copies alike, and
/// the front-matter gate on the two rules beside it is what tells them apart.
///
/// Mutation: delete `defaults = { shell = "raw" }` from the base's catch-all
/// and this set empties.
#[test]
fn the_raw_shell_is_the_byte_copies_static_indexes_included() {
    let dir = site("raw");
    assert_eq!(
        urls(&dir, "/raw.xml"),
        ["/frozen/", "/legacy.html", "/notes.txt"],
        "bytes at their literal paths, and an index served as its directory"
    );
}

/// A view route answers the serialization it leaves through, so the feed is
/// findable by what it is rather than by the name someone gave the route.
///
/// Mutation: drop the `unwrap_or(VIEW_DEFAULT)` and mint Null for an
/// undeclared view instead. This test still passes and
/// `the_html_shell_selects_documents_and_listings` fails, so both halves of
/// the column matter.
#[test]
fn a_feed_route_answers_atom() {
    let dir = site("atom");
    assert_eq!(urls(&dir, "/atom-probe.xml"), ["/atom.xml"]);
}

/// An objects-collection row took no rule default at all: the loader built it
/// from `Default::default()`, so no cascade ran over it and nobody read a
/// `defaults = { shell = ... }` on the base's objects rule. Every image on
/// every site answered Null, 838 of them on grack.com.
///
/// With one row constructor the base's objects rule declares `raw` and the
/// image takes it as a `.txt` takes the catch-all's. The Null set is empty on
/// this site, and on grack.com those 838 Null rows are now `raw`.
///
/// Mutation: restore the object branch in `walk_site` and the image drops out
/// of the raw set and back into the null one, failing both assertions.
/// Deleting the base rule's `defaults` line does the same from the config
/// side.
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
    // An all-outputs fold answers the column too. Without its `view_fields`
    // call its route carries no fields, and the four probes sit in the null
    // set above.
    for probe in ["/html.xml", "/raw.xml", "/atom-probe.xml", "/null.xml"] {
        assert!(
            !raw.contains(&probe.to_string()),
            "a fold's route leaves through the sitemap shell: {raw:?}"
        );
    }
}

/// A per-member route is one output, and the member decides which shell it
/// left through. The column has to agree with the bytes, or a fold over the
/// route pool would describe the canonical form twice.
///
/// `light_html` is declared first so it is the canonical member, since an
/// all-outputs fold sees canonical members alone. The row itself takes `html`
/// from the base's front-matter rule, so the two disagree and the probe can
/// tell which one answered.
///
/// Mutation: delete the `m.field == "shell"` correction in `load.rs`'s route
/// constructor and the member answers the row's `html`, joining the html set
/// while rendering the light tier.
#[test]
fn an_axis_member_answers_its_own_shell() {
    let dir = std::env::temp_dir().join("grackle-io-shell-axis");
    let _ = std::fs::remove_dir_all(&dir);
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
    for (rel, body) in files {
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(rel), body).unwrap();
    }
    assert_eq!(urls(&dir, "/light.xml"), ["/tiers/light_html/"]);
    assert_eq!(
        urls(&dir, "/html.xml"),
        Vec::<String>::new(),
        "the row wears `html` and the member does not, so the member answers"
    );
}
