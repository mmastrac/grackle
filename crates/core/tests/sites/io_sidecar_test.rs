use grackle_db::Value;
use std::path::PathBuf;

use crate::support;
use crate::support::{load, render, row, PNG};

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

    let plain = row(&db, "assets/plain.png");
    assert!(!plain.front_mattered && !plain.sidecar && !plain.rendered);
    assert_eq!(plain.title, None);
    let about = row(&db, "about.md");
    assert!(about.front_mattered && !about.sidecar && about.rendered);
    assert_eq!(about.title.as_deref(), Some("About"));

    let out = render(&dir);
    assert_eq!(
        out.get("/assets/kite.png").map(Vec::as_slice),
        Some(PNG),
        "a governed image still ships its bytes through the `raw` shell"
    );
    assert_eq!(out.get("/assets/plain.png").map(Vec::as_slice), Some(PNG));

    assert_eq!(
        grackle_inspect::debug::row_facts(kite),
        "collection  objects\nrule        **/*.{png,jpg,jpeg,gif,webp,svg}\n\
         shell       raw\nfront_mattered true (sidecar)\nrendered    false\n\
         output      /assets/kite.png\n",
    );
    assert_eq!(
        grackle_inspect::debug::row_facts(about),
        "collection  pages\nrule        **/*.{html,md}\nshell       html\n\
         front_mattered true (block)\nrendered    true\noutput      /about/\n",
    );

    let _ = std::fs::remove_dir_all(&dir);
}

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
