//! Sidecars: identity for a file that cannot carry a block.
//!
//! Identity comes from a literal block or a sidecar file, and the second
//! spelling splits identity from parsing. A `.png` with a sidecar is a
//! governed row with declared fields, schema validation, a title and a place
//! in the link graph, whose bytes are never parsed. These tests pin the two
//! answers apart.
//!
//! They build a site where the claim is about what the site publishes (the
//! sidecar is not a row, the image still ships its bytes), and load one where
//! the claim is about a fact no output can show (the version fold, the warning
//! that must not fire).
//!
//! No corpus site uses a sidecar, so every guard here is the capability's only
//! evidence.

use grackle_core::model::SiteDb;
use grackle_db::Value;
use std::path::PathBuf;

mod support;
use support::{load, load_err, render};

/// A 2x3 PNG. The bytes are real because the header read runs on a sidecar'd
/// image, and a test feeding the loader text named `.png` could not tell if
/// that read stopped.
const PNG: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x03, 0x08, 0x02, 0x00, 0x00, 0x00, 0x36, 0x88, 0x49,
    0xd6, 0x00, 0x00, 0x00, 0x16, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0x60, 0x10, 0x91, 0x03,
    0x21, 0x2e, 0x11, 0x39, 0x2e, 0x10, 0x4b, 0x44, 0x0e, 0x88, 0x00, 0x0d, 0x49, 0x01, 0x69, 0x37,
    0x8b, 0x8f, 0x82, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
];

/// A site inheriting the base, so the objects rule, the tree rules and the
/// front-matter gate are the real ones rather than a fixture's idea of them.
/// The site routes its own images, because every claim below is about a
/// governed image's own address (`/assets/kite.png`, the bytes it ships there,
/// the picture refusal that advises a route), and an embed-addressed row has
/// no address of its own.
const CONFIG: &str = "[site]\nurl = \"https://example.com\"\ntitle = \"T\"\nauthor = \"A\"\n\
                      \n[schema]\nalt = { type = \"string\" }\ncover = { type = \"image\" }\n\
                      \n[[collections]]\nname = \"objects\"\n\
                      [[collections.rules]]\n\
                      match = \"**/*.{png,jpg,jpeg,gif,webp,svg}\"\nroute = \"/{path}\"\n\
                      defaults = { shell = \"raw\" }\n\n\
                      [[collections]]\nname = \"pages\"\nsource = \".\"\n\n  \
                      [[collections.rules]]\n  match = \"{netlify.toml,unnamed.html}\"\n  \
                      route = \"/{path}\"\n  defaults = { shell = \"raw\" }\n";

fn site(whose: &str, files: &[(&str, &[u8])]) -> PathBuf {
    support::site("io-sidecar", whose, files)
}

fn row<'a>(db: &'a SiteDb, rel: &str) -> &'a grackle_core::model::Row {
    db.rows
        .get(&grackle_db::Key::new(rel))
        .unwrap_or_else(|| panic!("no row for {rel}"))
}

/// A `.png` with a sidecar is a governed row whose bytes are never parsed.
///
/// Each clause is a separate assertion, because they come apart in different
/// directions:
///
/// - identity: `front_mattered` is true, from a file the image cannot hold;
/// - unparsed: `rendered` is false, `body_bytes` is 0, and the published bytes
///   are the PNG byte for byte;
/// - governed: a declared field validates and lands on the row, and the title
///   the sidecar wrote is the row's title;
/// - still a picture: the extension fact is untouched, so the header read
///   fills 2x3 and the objects index holds it.
///
/// Two controls sit in the same site: an image with no sidecar (identity
/// false, same bytes at the same URL) and an ordinary block-identity page.
/// Each catches a different wrong implementation, one giving every image
/// identity and one breaking blocks while adding sidecars.
///
/// Mutations, each red and each restored: drop the `sidecar.is_some()` term in
/// `has_identity` and the row loses identity, its title and its `alt`; pass
/// `has_identity` to `shell::renders` instead of the block and the split
/// collapses, so the load dies one line later on the picture refusal
/// downstream of `rendered`, with a message advising a route the row already
/// wears.
#[test]
fn a_sidecar_gives_an_image_identity_without_parsing_it() {
    let dir = site(
        "identity",
        &[
            ("grackle.toml", CONFIG.as_bytes()),
            ("assets/kite.png", PNG),
            (
                "assets/kite.png.toml",
                b"title = \"A red kite\"\nalt = \"a red kite over a field\"\n",
            ),
            ("assets/plain.png", PNG),
            (
                "about.md",
                b"---\ntitle: About\n---\n\nA page with a block.\n",
            ),
        ],
    );
    let db = load(&dir);

    let kite = row(&db, "assets/kite.png");
    assert!(kite.front_mattered, "a sidecar is identity");
    assert!(
        kite.sidecar,
        "and `explain` can say which of the two it was"
    );
    assert!(
        !kite.rendered,
        "identity from a sidecar says nothing about the file's bytes"
    );
    assert_eq!(kite.body_bytes, 0, "nothing read the image as a body");
    assert_eq!(kite.title.as_deref(), Some("A red kite"));
    assert_eq!(
        kite.fields.get("alt"),
        Some(&Value::Str("a red kite over a field".into())),
        "a declared field validates and lands, as it would from a block"
    );
    assert_eq!(
        (kite.width, kite.height),
        (Some(2), Some(3)),
        "the extension fact is untouched, so the header read still runs"
    );
    assert!(
        db.by_name.values().any(|v| v.contains(&kite.key)),
        "and still a picture"
    );

    // The control: the image beside it, with no sidecar.
    let plain = row(&db, "assets/plain.png");
    assert!(!plain.front_mattered && !plain.sidecar && !plain.rendered);
    assert_eq!(plain.title, None);
    // The control on the other side: a block.
    let about = row(&db, "about.md");
    assert!(about.front_mattered && !about.sidecar && about.rendered);
    assert_eq!(about.title.as_deref(), Some("About"));

    // The site publishes the PNG's own bytes at its own URL, unchanged by
    // having gained a name.
    let out = render(&dir);
    assert_eq!(
        out.get("/assets/kite.png").map(Vec::as_slice),
        Some(PNG),
        "a governed image still ships its bytes through the `raw` shell"
    );
    assert_eq!(out.get("/assets/plain.png").map(Vec::as_slice), Some(PNG));

    // `explain` carries the fact's provenance, because `true` beside
    // `rendered false` is unreadable without it. A sidecar'd row's output is
    // its bytes, so identity without content lands where the file always did.
    assert_eq!(
        grackle_core::debug::row_facts(kite),
        "collection  objects\nrule        **/*.{png,jpg,jpeg,gif,webp,svg}\n\
         shell       raw\nfront_mattered true (sidecar)\nrendered    false\n\
         output      /assets/kite.png\n",
    );
    assert_eq!(
        grackle_core::debug::row_facts(about),
        "collection  pages\nrule        **/*.{html,md}\nshell       html\n\
         front_mattered true (block)\nrendered    true\noutput      /about/\n",
    );

    let _ = std::fs::remove_dir_all(&dir);
}

/// A sidecar is governed like any block: an undeclared key is a load error
/// naming the knowns and naming the sidecar, the file the author has to edit.
///
/// Mutation: name `f.path` instead of `identity_path` in the `validate` call
/// and the message sends its reader to the `.png`, a file with nothing in it
/// to fix.
#[test]
fn an_undeclared_key_in_a_sidecar_is_a_load_error_naming_the_knowns() {
    let dir = site(
        "governed",
        &[
            ("grackle.toml", CONFIG.as_bytes()),
            ("assets/kite.png", PNG),
            ("assets/kite.png.toml", b"caption = \"oops\"\n"),
        ],
    );
    let e = load_err(&dir);
    assert!(e.contains("\"caption\""), "{e}");
    assert!(e.contains("not declared"), "{e}");
    assert!(
        e.contains("kite.png.toml"),
        "the file to edit is the sidecar: {e}"
    );
    assert!(e.contains("alt, cover"), "the knowns are listed: {e}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A file carrying a block and wearing a sidecar is a load error, because
/// there is no honest precedence rule to write: a sidecar exists for files
/// that cannot carry a block, so a file doing both has said the same thing
/// twice in two places that will drift.
///
/// Mutation: delete the `bail!` and the site loads with the block silently
/// winning, so the sidecar's title never appears under a precedence rule
/// nobody declared.
#[test]
fn a_block_and_a_sidecar_on_one_file_is_a_load_error() {
    let dir = site(
        "twice",
        &[
            ("grackle.toml", CONFIG.as_bytes()),
            ("about.md", b"---\ntitle: From the block\n---\n\nProse.\n"),
            ("about.md.toml", b"title = \"From the sidecar\"\n"),
        ],
    );
    let e = load_err(&dir);
    assert!(e.contains("identity twice"), "{e}");
    assert!(e.contains("about.md"), "{e}");
    assert!(e.contains("about.md.toml"), "{e}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A sidecar is a declaration: no route, no bytes, absent from the URL set.
///
/// The control shows why the mechanism keys on the pair rather than the name:
/// `netlify.toml` at the site root names no file beside it, so it is an
/// ordinary byte row and still ships. A rule spelled "a `.toml` is a
/// declaration" would have swallowed it silently.
///
/// Mutation: drop the `is_sidecar` filter in `walk_site` and
/// `/assets/kite.png.toml` joins the published set, serving the row's own
/// metadata as a file.
#[test]
fn a_sidecar_is_not_a_row_and_a_lone_toml_still_is() {
    let dir = site(
        "notarow",
        &[
            ("grackle.toml", CONFIG.as_bytes()),
            ("assets/kite.png", PNG),
            ("assets/kite.png.toml", b"title = \"A red kite\"\n"),
            ("netlify.toml", b"[build]\ncommand = \"true\"\n"),
        ],
    );
    let db = load(&dir);
    assert!(
        db.rows
            .get(&grackle_db::Key::new("assets/kite.png.toml"))
            .is_none(),
        "a sidecar declares a row rather than being one"
    );
    assert!(
        !db.by_url.contains_key("/assets/kite.png.toml"),
        "and it has no URL to be fetched at"
    );
    // The control: a `.toml` speaking for no file is content, and the site
    // publishes it.
    let out = render(&dir);
    assert!(out.contains_key("/netlify.toml"), "{:?}", out.keys());
    assert!(
        !out.contains_key("/assets/kite.png.toml"),
        "{:?}",
        out.keys()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A sidecar'd row has identity, so it is not degenerate: `renders` reads the
/// block and the warning reads identity. A sidecar'd `.html` under
/// `shell = "html"` renders without a warning, and a blockless sibling warns.
#[test]
fn a_sidecard_row_earns_no_degeneracy_warning() {
    let dir = site(
        "degenerate",
        &[
            ("grackle.toml", CONFIG.as_bytes()),
            ("named.html", b"<p>An imported page.</p>\n"),
            (
                "named.html.toml",
                b"title = \"An imported page\"\nshell = \"html\"\n",
            ),
            ("unnamed.html", b"<p>Another one.</p>\n"),
        ],
    );
    let db = load(&dir);
    let named = row(&db, "named.html");
    assert!(named.front_mattered && named.rendered);
    assert_eq!(named.title.as_deref(), Some("An imported page"));
    assert!(
        named.body_bytes > 0,
        "a sidecar'd text file that renders is still all body, because the \
         sidecar says what it is rather than what is in it"
    );
    // The control, in the same load: the file with no identity.
    let unnamed = row(&db, "unnamed.html");
    assert!(!unnamed.front_mattered && !unnamed.rendered);

    assert_eq!(
        db.warnings.len(),
        0,
        "nothing here is degenerate: the sidecar'd row has a name and the \
         other renders `raw`: {:?}",
        db.warnings
    );

    // The degenerate shape, so the silence above means something rather than
    // naming a warning path nothing reaches.
    let dir2 = site(
        "degenerate-control",
        &[
            (
                "grackle.toml",
                format!("{CONFIG}\n[[collections]]\nname = \"pages\"\nsource = \".\"\n\n  \
                         [[collections.rules]]\n  match = \"**/*.html\"\n  route = \"/{{stem}}/\"\n  \
                         defaults = {{ shell = \"html\" }}\n")
                .as_bytes(),
            ),
            ("unnamed.html", b"<p>Another one.</p>\n"),
        ],
    );
    let db2 = load(&dir2);
    assert_eq!(db2.warnings.len(), 1, "{:?}", db2.warnings);
    assert!(
        db2.warnings[0].contains("unnamed.html"),
        "{:?}",
        db2.warnings
    );

    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&dir2);
}

/// An image field is a foreign key to a row, and a sidecar'd image is that
/// row, carrying the alt text the field's consumer wants.
///
/// The edge is checked: point the field at a path no row loads and the load
/// fails naming the field.
#[test]
fn an_image_field_resolves_to_a_sidecard_row() {
    let dir = site(
        "graph",
        &[
            ("grackle.toml", CONFIG.as_bytes()),
            ("assets/kite.png", PNG),
            (
                "assets/kite.png.toml",
                b"title = \"A red kite\"\nalt = \"a red kite over a field\"\n",
            ),
            (
                "_posts/2020-01-01-birds.md",
                b"---\ntitle: Birds\ncover: assets/kite.png\n---\n\nProse.\n",
            ),
        ],
    );
    let db = load(&dir);
    let post = row(&db, "_posts/2020-01-01-birds.md");
    let target = post
        .fields
        .get("cover")
        .and_then(|v| match v {
            Value::Str(s) => Some(s.as_str()),
            _ => None,
        })
        .expect("the post declares a cover");
    let image = row(&db, target);
    assert_eq!(
        image.fields.get("alt"),
        Some(&Value::Str("a red kite over a field".into())),
        "following the edge reaches the sidecar's fields"
    );

    // The edge is checked, and the sidecar does not exempt it.
    let broken = site(
        "graph-broken",
        &[
            ("grackle.toml", CONFIG.as_bytes()),
            ("assets/kite.png", PNG),
            ("assets/kite.png.toml", b"title = \"A red kite\"\n"),
            (
                "_posts/2020-01-01-birds.md",
                b"---\ntitle: Birds\ncover: assets/kit.png\n---\n\nProse.\n",
            ),
        ],
    );
    let e = load_err(&broken);
    assert!(e.contains("cover"), "{e}");
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&broken);
}

/// A row whose identity lives in a second file has to notice that file
/// changing. The incremental machinery compares `version`, so without the fold
/// editing a sidecar changes a row's title and nothing knows.
///
/// Mutation: drop the `^ sc.version` fold and the two versions are equal while
/// the titles differ, so a rebuild skips the row.
#[test]
fn editing_a_sidecar_moves_the_rows_version() {
    let dir = site(
        "version",
        &[
            ("grackle.toml", CONFIG.as_bytes()),
            ("assets/kite.png", PNG),
            ("assets/kite.png.toml", b"title = \"A red kite\"\n"),
        ],
    );
    let before = {
        let db = load(&dir);
        let r = row(&db, "assets/kite.png");
        (r.version, r.title.clone())
    };
    std::fs::write(
        dir.join("assets/kite.png.toml"),
        b"title = \"A red kite over a field\"\n",
    )
    .unwrap();
    let after = {
        let db = load(&dir);
        let r = row(&db, "assets/kite.png");
        (r.version, r.title.clone())
    };
    assert_ne!(before.1, after.1, "the title moved");
    assert_ne!(
        before.0, after.0,
        "so the version moved too, though the image's own bytes did not"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A picture wearing a document shell is refused where the author wrote it,
/// for both spellings of identity. The model allows an image an html output,
/// the object's description page, but that needs an output whose content is
/// something other than the row's bytes, which the engine does not have.
///
/// Renditions did not build it either: strong addressing gives an input a
/// second address and the transform derives bytes, while a description page is
/// an output rendered from a row's fields.
///
/// Mutation: delete the check and the load dies on `stream did not contain
/// valid UTF-8`, with the render path reading the PNG as a document body and
/// naming a file with no reason.
#[test]
fn a_picture_may_not_wear_a_document_shell() {
    let config = format!(
        "{CONFIG}\n[[collections]]\nname = \"objects\"\n\n  \
         [[collections.rules]]\n  match = \"**/*.png\"\n  route = \"/{{path}}\"\n  \
         defaults = {{ shell = \"html\" }}\n"
    );
    let dir = site(
        "described",
        &[
            ("grackle.toml", config.as_bytes()),
            ("assets/kite.png", PNG),
            ("assets/kite.png.toml", b"title = \"A red kite\"\n"),
        ],
    );
    let e = load_err(&dir);
    assert!(e.contains("assets/kite.png"), "{e}");
    assert!(e.contains("not built yet"), "{e}");
    assert!(e.contains("raw"), "the fix is named: {e}");

    // The same refusal without a sidecar: the rule reads the file's bytes, so
    // a degenerate image is refused too.
    let bare = site(
        "described-bare",
        &[
            ("grackle.toml", config.as_bytes()),
            ("assets/kite.png", PNG),
        ],
    );
    let e = load_err(&bare);
    assert!(e.contains("not built yet"), "{e}");

    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&bare);
}

/// A sidecar is read on the declaration walk, so a file-shaped `exclude`
/// pattern, a statement about content, cannot unspeak an identity
/// declaration. grack.com's `exclude` lists `*.toml`.
///
/// Mutation: read sidecars on the content walk instead and this site silently
/// loses every sidecar it has while the images still ship, which a build's
/// file list cannot show.
#[test]
fn a_content_exclude_does_not_unspeak_a_sidecar() {
    let dir = site(
        "excluded",
        &[
            (
                "grackle.toml",
                format!(
                    "{CONFIG}\n[files]\nexclude = [\"*.toml\"]\n\n\
                     [[collections]]\nname = \"pages\"\nsource = \".\"\n"
                )
                .as_bytes(),
            ),
            ("assets/kite.png", PNG),
            ("assets/kite.png.toml", b"title = \"A red kite\"\n"),
        ],
    );
    let db = load(&dir);
    let kite = row(&db, "assets/kite.png");
    assert!(kite.front_mattered && kite.sidecar);
    assert_eq!(kite.title.as_deref(), Some("A red kite"));
    let _ = std::fs::remove_dir_all(&dir);
}
