//! The render gate: a file renders as a document when it has a front-matter
//! block or its shell is `html` or `light_html`. A file that fails both is
//! copied as bytes. A file that renders with no block is degenerate and the
//! loader warns once for it.
//!
//! These tests build and read the emitted bytes. The loader sets `rendered`
//! and the emit pass decides the bytes separately, so a load-only test could
//! pass while the wrong bytes shipped.

use std::path::{Path, PathBuf};

mod support;

// `extends = "none"` drops the base config and its collections. The base is
// also where the `shell` schema field and the `og:title` head property are
// declared, so the two of them are re-declared here.
const HEAD: &str = "extends = \"none\"\n\
     [site]\nurl = \"https://example.com\"\ntitle = \"T\"\nauthor = \"A\"\n\n\
     [schema]\nshell = { type = \"string\" }\n\n\
     [html.head.property]\n\"og:title\" = 'title'\n\n\
     [[collections]]\nname = \"entries\"\nsource = \".\"\n";

fn site(who: &str, config: &str, files: &[(&str, &str)]) -> PathBuf {
    let mut all: Vec<(&str, &str)> = vec![("grackle.toml", config)];
    all.extend_from_slice(files);
    support::site("io-gate", who, &all)
}

/// `support::render` drops `db.warnings`, and these tests assert on the
/// load-time warnings before the render adds its own.
fn build(dir: &Path) -> (std::collections::BTreeMap<String, String>, Vec<String>) {
    let cfg =
        grackle_core::config::Config::load(&dir.join("grackle.toml")).expect("the config loads");
    let mut db = grackle_source::load(&cfg).expect("the site loads");
    let warnings = db.warnings.clone();
    let (out, _) = grackle_core::build::render_site(&cfg, &mut db).expect("the site renders");
    let _ = std::fs::remove_dir_all(dir.join("_cache"));
    (support::utf8_lossy(out), warnings)
}

/// `light_html` is the second document shell, so it gets its own file.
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
    // The first rule with a route addresses a file. Later rules only fill
    // defaults it left unset.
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

/// Raw output is the rendered body alone, with the `---` block removed.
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
    assert!(!pane.contains("<!doctype html>"), "{pane}");

    assert_eq!(
        out.get("/plain.html").map(String::as_str),
        Some("<p>No identity here.</p>\n")
    );
    assert_eq!(warnings, Vec::<String>::new(), "{warnings:?}");

    let _ = std::fs::remove_dir_all(&dir);
}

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

/// An unclosed fence loaded as a bodyless default, with `---` left in the body.
#[test]
fn an_unclosed_fence_is_refused() {
    let dir = site(
        "unclosed",
        &format!(
            "{HEAD}\n  [[collections.rules]]\n  match = \"**/*.md\"\n  \
             route = \"/{{stem}}/\"\n"
        ),
        &[("note.md", "---\ntitle: X\n\nBody with no closing fence.\n")],
    );
    let e = support::load_err(&dir);
    assert!(e.contains("note.md"), "{e}");
    assert!(e.contains("no later line closes"), "{e}");
    let _ = std::fs::remove_dir_all(&dir);
}
