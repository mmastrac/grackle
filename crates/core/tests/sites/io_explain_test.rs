use grackle_model::{Row, SiteDb};
use std::path::PathBuf;

use crate::support;

fn row_at<'a>(db: &'a SiteDb, url: &str) -> &'a Row {
    db.row_by_url(url)
        .unwrap_or_else(|| panic!("no row at {url}"))
}

fn site(whose: &str) -> PathBuf {
    let files = [
        (
            "grackle.toml",
            "[site]\nurl = \"https://example.com\"\ntitle = \"T\"\nauthor = \"A\"\n\
             \n[schema]\nminutes = { type = \"int\" }\n\n\
             [[collections]]\nname = \"pages\"\nsource = \".\"\n\n  \
             [[collections.rules]]\n  match = \"notes.txt\"\n  \
             route = \"/{path}\"\n  defaults = { shell = \"raw\" }\n",
        ),
        (
            "_posts/2020-01-01-hello.md",
            "---\ntitle: Hello\ntheme: ledger\ntoc: true\nminutes: 4\n---\n\nProse.\n",
        ),
        ("notes.txt", "Bytes, verbatim.\n"),
        (
            "_posts/2020-02-02-why-is-a-cursor-called-a-caret.md",
            "No block at all — this file is all body.\n",
        ),
        (
            "demos/pane.html",
            "---\ntitle: Glass pane\nshell: raw\n---\n<div class=\"pane\"></div>\n",
        ),
        ("assets/kite.png", "not a real png, and nothing reads it\n"),
    ];
    support::site("io-explain", whose, &files)
}

#[test]
fn explain_prints_each_cascade_key_exactly_once() {
    let dir = site("cascade");
    let db = support::load(&dir);
    let fields = |url: &str| grackle_inspect::debug::row_fields(row_at(&db, url));

    assert_eq!(
        fields("/blog/2020/01/01/hello/"),
        "slot        -\ntheme       ledger\ndate        2020-01-01\nlocale      en\nminutes     4\ntoc         true\n",
        "a row that resolved theme (slot absent): one named line each, and the \
         dump still carries ordinary fields including toc and file-pattern \
         date. The base's monolingual pairing axis stamps locale"
    );
    assert_eq!(
        fields("/notes.txt"),
        "slot        -\ntheme       -\nlocale      en\n",
        "a row that resolved no cascade keys: base still stamps the pairing \
         axis, so locale appears beside the named cascade dashes"
    );

    let _ = std::fs::remove_dir_all(&dir);
}
