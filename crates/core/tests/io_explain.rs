//! `row_facts` and `row_fields`, the two blocks `grackle explain` prints for
//! one row. `grackle_source::load` stamps every value in them (`collection`,
//! `rule`, `shell`, `rendered`, `front_mattered`, the address slots, the
//! field columns), so each test loads a site and looks the row up by URL. A
//! hand-built `Row` would check only the format string.

use std::path::PathBuf;

mod support;

/// The site's `pages` entry pairs with the base `pages` collection by name,
/// and its `notes.txt` rule goes in front of the base rules. So `notes.txt`
/// takes the raw shell with no block, and `demos/pane.html` still routes by
/// the base rule `**/*.{html,md}`.
///
/// `minutes` is declared here because `row_fields` needs a site field that is
/// neither a cascade key nor one `base.toml` already declares.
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
        // No block, and the base posts rule defaults `shell = "html"`, so this
        // row loads as `front_mattered false` and `rendered true`.
        (
            "_posts/2020-02-02-why-is-a-cursor-called-a-caret.md",
            "No block at all — this file is all body.\n",
        ),
        (
            "demos/pane.html",
            "---\ntitle: Glass pane\nshell: raw\n---\n<div class=\"pane\"></div>\n",
        ),
        // The base images rule for `.png` has `embed = true` and no route, so
        // this row loads with a `strong_url` under `/static/` and no `output`.
        ("assets/kite.png", "not a real png, and nothing reads it\n"),
    ];
    support::site("io-explain", whose, &files)
}

/// Every row printed `kind post`, so a byte-copied `.txt` reported itself a post.
#[test]
fn explain_reads_the_row_rather_than_a_literal() {
    let dir = site("facts");
    let db = support::load(&dir);
    let facts = |url: &str| {
        let r = db
            .by_url
            .get(url)
            .and_then(|k| db.rows.get(k))
            .unwrap_or_else(|| panic!("no row at {url}"));
        grackle_core::debug::row_facts(r)
    };

    assert_eq!(
        facts("/blog/2020/01/01/hello/"),
        "collection  posts\nrule        **/*.{md,markdown}\nshell       html\n\
         front_mattered true (block)\nrendered    true\n\
         output      /blog/2020/01/01/hello/\n",
        "a post: the scope that claimed it, the rule of that scope that did the \
         claiming, the shell it leaves through, identity, and where it lands"
    );
    assert_eq!(
        facts("/notes.txt"),
        "collection  pages\nrule        notes.txt\nshell       raw\nfront_mattered false\n\
         rendered    false\noutput      /notes.txt\n",
        "a byte copy disagrees with the post in all four: a different scope, a \
         different rule of it, a different shell, no identity. It agrees in the \
         fifth: it lands, which is why `output` is its own line"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn explain_prints_the_second_address_slot_and_the_reason_for_the_dash() {
    let dir = site("strong");
    let db = support::load(&dir);
    let kite = db
        .rows
        .iter()
        .find(|r| r.rel.to_string_lossy() == "assets/kite.png")
        .expect("the image is a row, addressed or not");
    let block = grackle_core::debug::row_facts(kite);
    assert!(
        block.contains("output      - (embed-addressed — nothing has embedded it)\n"),
        "the fourth reason a dash can have: {block}"
    );
    assert!(
        block.contains("strong_url  /static/"),
        "and the slot that says what can reach it: {block}"
    );
    let post = db
        .by_url
        .get("/blog/2020/01/01/hello/")
        .and_then(|k| db.rows.get(k))
        .expect("the post is a row");
    assert!(
        !grackle_core::debug::row_facts(post).contains("strong_url"),
        "a routed row has one address, so no strong slot prints"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

/// `rendered` is `front_mattered || shell in {html, light_html}`
/// (`shell::renders`). The blockless post is true by the shell clause and the
/// raw pane by the block clause, so printing either input alone under the
/// `rendered` label fails one of them.
#[test]
fn explain_prints_the_rendering_law_beside_the_facts_it_reads() {
    let dir = site("rendered");
    let db = support::load(&dir);
    let facts = |url: &str| {
        let r = db
            .by_url
            .get(url)
            .and_then(|k| db.rows.get(k))
            .unwrap_or_else(|| panic!("no row at {url}"));
        grackle_core::debug::row_facts(r)
    };

    assert_eq!(
        facts("/blog/2020/02/02/why-is-a-cursor-called-a-caret/"),
        "collection  posts\nrule        **/*.{md,markdown}\nshell       html\n\
         front_mattered false\nrendered    true\n\
         output      /blog/2020/02/02/why-is-a-cursor-called-a-caret/\n",
        "the degenerate row: no identity, a document shell, and it renders, \
         the law's second clause, and the pair a reader learns it from. It \
         lands like any other row, because a rule mints the URL"
    );
    assert_eq!(
        facts("/demos/pane/"),
        "collection  pages\nrule        **/*.{html,md}\nshell       raw\n\
         front_mattered true (block)\nrendered    true\noutput      /demos/pane/\n",
        "the pane: identity renders and `raw` then emits the result verbatim, \
         the law's first clause, and the row a shell-only law would ship the \
         `---` block for"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

/// `theme` and `slot` print on named lines and also sit in `Row.fields`
/// (front matter lands there through `cascade_front`), so without the
/// `CASCADE` skip the dump prints each a second time. `shell` prints in
/// `row_facts`. The rest print in `BTreeMap` order. `locale` is on every row
/// because the base pairing axis stamps it.
#[test]
fn explain_prints_each_cascade_key_exactly_once() {
    let dir = site("cascade");
    let db = support::load(&dir);
    let fields = |url: &str| {
        let r = db
            .by_url
            .get(url)
            .and_then(|k| db.rows.get(k))
            .unwrap_or_else(|| panic!("no row at {url}"));
        grackle_core::debug::row_fields(r)
    };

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
