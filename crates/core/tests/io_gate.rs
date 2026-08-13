//! A row renders if `front_mattered || shell` is one of `html`, `light_html`.
//!
//! Both clauses matter on the corpus, so every test here holds both halves:
//!
//! - drop the `front_mattered` clause and `examples/field-notes`'
//!   `demos/pane.html` (front-mattered, `shell: raw`) byte-copies, shipping
//!   its `---` block to the browser;
//! - drop the `shell` clause and grack.com's `_drafts/caret/...`, the corpus's
//!   one blockless `.md`, stops being a page at a URL it has published for
//!   years.
//!
//! These build sites rather than loading them, because a test that asked the
//! loader for `rendered` would pass against an engine that emitted the wrong
//! bytes.

use std::path::{Path, PathBuf};

mod support;

const HEAD: &str = "extends = \"none\"\n\
     [site]\nurl = \"https://example.com\"\ntitle = \"T\"\nauthor = \"A\"\n\n\
     [schema]\nshell = { type = \"string\" }\n\n\
     [html.head.property]\n\"og:title\" = 'title'\n\n\
     [[collections]]\nname = \"entries\"\nsource = \".\"\n";

/// Write a site and hand back its directory. Per-test directories, because
/// tests that share one temp tree and each clear it race.
fn site(who: &str, config: &str, files: &[(&str, &str)]) -> PathBuf {
    let mut all: Vec<(&str, &str)> = vec![("grackle.toml", config)];
    all.extend_from_slice(files);
    support::site("io-gate", who, &all)
}

/// The published bytes and the warnings the load emitted.
fn build(dir: &Path) -> (std::collections::BTreeMap<String, String>, Vec<String>) {
    let cfg =
        grackle_core::config::Config::load(&dir.join("grackle.toml")).expect("the config loads");
    let mut db = grackle_source::load(&cfg).expect("the site loads");
    let warnings = db.warnings.clone();
    let (out, _) = grackle_core::build::render_site(&cfg, &mut db).expect("the site renders");
    let _ = std::fs::remove_dir_all(dir.join("_cache"));
    let files = out
        .into_iter()
        .map(|(u, b)| (u, String::from_utf8_lossy(&b).into_owned()))
        .collect();
    (files, warnings)
}

/// A blockless `.md` under a rule defaulting `shell = "html"` renders at the
/// URL its rule minted, with a title implied from its slug. The build warns
/// once on stderr and keeps going.
///
/// The `light_html` twin is here because the rule reads `shell::DOCUMENT`, so
/// a test naming one member would pass against an engine that had forgotten
/// the other.
///
/// Mutations, each red: delete the `shell` clause of `shell::renders` and both
/// files byte-copy their own markdown at `/notes/blockless-note.md`; delete
/// the `degenerate_warning` push and the two warnings go silent while the
/// pages still ship.
#[test]
fn a_blockless_file_under_a_document_shell_renders_and_warns() {
    let dir = site(
        "degenerate",
        &format!(
            "{HEAD}\n  [[collections.rules]]\n  match = \"notes/*.md\"\n  \
             route = \"/{{stem}}/\"\n  defaults = {{ shell = \"html\" }}\n\n  \
             [[collections.rules]]\n  match = \"light/*.md\"\n  \
             route = \"/{{stem}}/\"\n  defaults = {{ shell = \"light_html\" }}\n\n  \
             [[collections.rules]]\n  match = \"**/*\"\n  route = \"/{{path}}\"\n  \
             defaults = {{ shell = \"raw\" }}\n"
        ),
        &[
            ("notes/blockless-note.md", "Just a paragraph.\n"),
            ("light/thin-note.md", "Thin.\n"),
        ],
    );
    let (out, warnings) = build(&dir);

    let page = out.get("/blockless-note/").expect("the row rendered");
    assert!(page.starts_with("<!doctype html>"), "{page}");
    assert!(
        page.contains("<title>blockless note</title>"),
        "the slug title is missing: {page}"
    );
    let thin = out.get("/thin-note/").expect("the light row rendered");
    assert!(thin.starts_with("<!doctype html>"), "{thin}");
    assert!(thin.contains("<title>thin note</title>"), "{thin}");
    // One row, one route: the document rule beat the raw catch-all.
    assert!(
        !out.contains_key("/notes/blockless-note.md"),
        "byte-copied too"
    );

    assert_eq!(warnings.len(), 2, "{warnings:?}");
    let w = warnings.join("\n");
    assert!(w.contains("notes/blockless-note.md"), "{w}");
    assert!(w.contains("no front-matter block"), "{w}");
    assert!(w.contains("`html` shell"), "{w}");
    assert!(w.contains("\"blockless note\""), "{w}");
    assert!(w.contains("`light_html` shell"), "{w}");

    let _ = std::fs::remove_dir_all(&dir);
}

/// `examples/field-notes`' `demos/pane.html` is front-mattered and
/// `shell: raw`: an imported document that carries identity (a title, a
/// `hidden` flag) and wants its own bytes on the wire. A rule spelled "the
/// shell decides" byte-copies it, shipping the `---` block to the browser.
///
/// The blockless twin beside it is the ordinary byte row, identity-less and
/// `raw`, and it earns no warning.
///
/// Mutation: drop the `front_mattered` clause of `shell::renders` and
/// `/pane.html` comes out with `---\ntitle: Glass pane\n` as its first bytes.
#[test]
fn a_front_mattered_raw_row_is_still_a_document() {
    let dir = site(
        "raw-control",
        &format!(
            "{HEAD}\n  [[collections.rules]]\n  match = \"**/*\"\n  \
             route = \"/{{path}}\"\n  defaults = {{ shell = \"raw\" }}\n"
        ),
        &[
            (
                "pane.html",
                "---\ntitle: Glass pane\n---\n<p>An imported artifact.</p>\n",
            ),
            ("plain.html", "<p>No identity here.</p>\n"),
        ],
    );
    let (out, warnings) = build(&dir);

    let pane = out.get("/pane.html").expect("the row published");
    assert!(
        !pane.contains("---"),
        "the front-matter block shipped: {pane}"
    );
    assert!(!pane.contains("title: Glass pane"), "{pane}");
    assert!(pane.contains("An imported artifact."), "{pane}");
    // `raw` renders, then emits verbatim, with no engine skeleton around it.
    assert!(!pane.contains("<!doctype html>"), "{pane}");

    assert_eq!(
        out.get("/plain.html").map(String::as_str),
        Some("<p>No identity here.</p>\n")
    );
    assert_eq!(warnings, Vec::<String>::new(), "{warnings:?}");

    let _ = std::fs::remove_dir_all(&dir);
}

/// The implied title is `slug.replace('-', " ")`. grack.com publishes
/// `<title>why is a cursor called a caret</title>` from it, so title-casing it
/// or teaching it about acronyms moves bytes on a live page. The exact string
/// is asserted on both surfaces that read a title, and the underscore case
/// pins the rule to hyphens.
///
/// Mutation (run on the corpus too): title-case each word and grack.com's
/// `/drafts/why-is-a-cursor-called-a-caret/` moves its `<title>` and its
/// `og:title`, and the drafts profile's `/search.bin` moves with them.
#[test]
fn the_implied_title_is_the_slugs_hyphens_and_nothing_else() {
    let dir = site(
        "pin",
        &format!(
            "{HEAD}\n  [[collections.rules]]\n  match = \"**/*.md\"\n  \
             route = \"/{{stem}}/\"\n  defaults = {{ shell = \"html\" }}\n"
        ),
        &[
            ("why-is-a-cursor-called-a-caret.md", "Body.\n"),
            ("an_underscored_name.md", "Body.\n"),
            ("ALL-CAPS-HERE.md", "Body.\n"),
        ],
    );
    let (out, _) = build(&dir);

    let caret = out
        .get("/why-is-a-cursor-called-a-caret/")
        .expect("the row rendered");
    assert!(
        caret.contains("<title>why is a cursor called a caret</title>"),
        "{caret}"
    );
    assert!(
        caret.contains("<meta property=\"og:title\" content=\"why is a cursor called a caret\">"),
        "{caret}"
    );
    let under = out.get("/an_underscored_name/").expect("the row rendered");
    assert!(
        under.contains("<title>an_underscored_name</title>"),
        "{under}"
    );
    let caps = out.get("/ALL-CAPS-HERE/").expect("the row rendered");
    assert!(caps.contains("<title>ALL CAPS HERE</title>"), "{caps}");

    let _ = std::fs::remove_dir_all(&dir);
}

/// A row gets the implied title only when nothing else offered one. Front
/// matter, and anything else arriving earlier, wins.
///
/// Mutation: swap the `match` arms in either loader's title so the implied
/// title wins, and the titled page loses its own name.
#[test]
fn front_matter_beats_the_implied_title() {
    let dir = site(
        "rung",
        &format!(
            "{HEAD}\n  [[collections.rules]]\n  match = \"**/*.md\"\n  \
             route = \"/{{stem}}/\"\n  defaults = {{ shell = \"html\" }}\n"
        ),
        &[
            ("named-page.md", "---\ntitle: A Proper Name\n---\nBody.\n"),
            ("unnamed-page.md", "Body.\n"),
        ],
    );
    let (out, warnings) = build(&dir);

    let named = out.get("/named-page/").expect("the row rendered");
    assert!(named.contains("<title>A Proper Name</title>"), "{named}");
    let unnamed = out.get("/unnamed-page/").expect("the row rendered");
    assert!(unnamed.contains("<title>unnamed page</title>"), "{unnamed}");
    assert_eq!(warnings.len(), 1, "{warnings:?}");
    assert!(warnings[0].contains("unnamed-page.md"), "{warnings:?}");

    let _ = std::fs::remove_dir_all(&dir);
}
