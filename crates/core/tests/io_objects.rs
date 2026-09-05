//! Objects collections. A collection with no `source` contributes its rule
//! globs to the loader's image test: a file one of them matches gets a header
//! read into `width` and `height` and an entry in `db.by_name`. Sourceless
//! scopes are offered a file before the `source = "."` tree scope, whatever
//! order the config declares them in, so an objects rule beats a `**/*`
//! catch-all on every file it matches.
//!
//! Each test also reads the published URL set, since an engine could call a
//! row an image at load and still route it as a tree row.

use grackle_core::model::{Row, SiteDb};
use std::path::{Path, PathBuf};

mod support;
use support::{load, render};

/// A 2 by 3 pixel PNG. The header read fills `width` and `height` from it.
const PNG: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x03, 0x08, 0x02, 0x00, 0x00, 0x00, 0x36, 0x88, 0x49,
    0xd6, 0x00, 0x00, 0x00, 0x16, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0x60, 0x10, 0x91, 0x03,
    0x21, 0x2e, 0x11, 0x39, 0x2e, 0x10, 0x4b, 0x44, 0x0e, 0x88, 0x00, 0x0d, 0x49, 0x01, 0x69, 0x37,
    0x8b, 0x8f, 0x82, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
];

fn site(who: &str, files: &[(&str, &[u8])]) -> PathBuf {
    support::site("io-objects", who, files)
}

fn published(dir: &Path) -> Vec<String> {
    let mut urls: Vec<String> = render(dir).keys().cloned().collect();
    urls.sort();
    urls
}

fn members(dir: &Path, route: &str) -> Vec<String> {
    let out = render(dir);
    let page = String::from_utf8(
        out.get(route)
            .unwrap_or_else(|| panic!("no listing at {route} (routes: {:?})", out.keys()))
            .clone(),
    )
    .expect("the listing is utf-8");
    page.split("href=\"")
        .skip(1)
        .filter_map(|s| s.split('"').next())
        .filter(|h| h.starts_with("/gallery/"))
        .map(|h| h.to_string())
        .collect()
}

fn row<'a>(db: &'a SiteDb, rel: &str) -> &'a Row {
    db.rows
        .iter()
        .find(|r| r.rel.to_string_lossy() == rel)
        .unwrap_or_else(|| panic!("no row at {rel}"))
}

/// The objects rule is `on_demand`, so an image it claims is published only
/// when another output references it. Nothing here references one, so the
/// tree catch-all claimed any image in `published`. `db.by_name` and
/// `width`/`height` are set only for rows an objects glob matched, so they
/// prove the same ownership from the load side.
fn case_config(glob: &str) -> String {
    format!(
        "extends = \"none\"\n\
         [site]\nurl = \"https://example.com\"\ntitle = \"T\"\nauthor = \"A\"\n\n\
         [[collections]]\nname = \"objects\"\n\n\
         [[collections.rules]]\nmatch = \"{glob}\"\nroute = \"/{{path}}\"\non_demand = true\n\n\
         [[collections]]\nname = \"entries\"\nsource = \".\"\n\n\
         [[collections.rules]]\nmatch = \"**/*\"\nroute = \"/{{path}}\"\n"
    )
}

/// Guards the globset default. Rule globs compile with
/// `case_insensitive(true)`. Without it the tree catch-all claimed
/// `UPPER.PNG` and published it at its path with no header read.
#[test]
fn an_upper_cased_extension_is_claimed_by_the_same_glob() {
    let dir = site(
        "case",
        &[
            ("grackle.toml", case_config("**/*.{png,jpg}").as_bytes()),
            ("assets/lower.png", PNG),
            ("assets/UPPER.PNG", PNG),
            ("notes.txt", b"Bytes.\n"),
        ],
    );
    let db = load(&dir);
    for rel in ["assets/lower.png", "assets/UPPER.PNG"] {
        let r = row(&db, rel);
        assert_eq!(r.collection, "objects", "{rel} left the objects scope");
        assert_eq!(
            (r.width, r.height),
            (Some(2), Some(3)),
            "{rel} lost its header read"
        );
    }
    assert_eq!(
        db.by_name.values().map(|v| v.len()).sum::<usize>(),
        2,
        "both images got a header read"
    );

    let urls = published(&dir);
    assert!(
        urls.contains(&"/notes.txt".to_string()),
        "the tree catch-all still publishes non-images: {urls:?}"
    );
    for u in ["/assets/lower.png", "/assets/UPPER.PNG"] {
        assert!(
            !urls.contains(&u.to_string()),
            "{u} was published, so the objects scope did not claim it: {urls:?}"
        );
    }
}

#[test]
fn case_insensitivity_widens_nothing_but_the_case() {
    let dir = site(
        "control",
        &[
            ("grackle.toml", case_config("**/*.{png,jpg}").as_bytes()),
            ("assets/UPPER.PNG", PNG),
            ("notes.TXT", b"Bytes.\n"),
        ],
    );
    let db = load(&dir);
    assert_eq!(row(&db, "assets/UPPER.PNG").collection, "objects");
    assert_eq!(row(&db, "notes.TXT").collection, "entries");
    assert!(published(&dir).contains(&"/notes.TXT".to_string()));
}

/// The jpgs still publish at the same URLs from the tree catch-all, so only
/// the listing shows the loss.
#[test]
fn one_extension_leaving_the_glob_empties_the_gallery() {
    let cfg = |exts: &str| {
        format!(
            "extends = \"none\"\n\
             [site]\nurl = \"https://example.com\"\ntitle = \"T\"\nauthor = \"A\"\n\n\
             [[collections]]\nname = \"objects\"\n\n\
             [[collections.rules]]\nmatch = \"gallery/**/*.{exts}\"\nroute = \"/{{path}}\"\n\n\
             [[collections]]\nname = \"entries\"\nsource = \".\"\n\n\
             [[collections.rules]]\nmatch = \"**/*\"\nroute = \"/{{path}}\"\n\n\
             [views.gallery]\npath = \"/photos/\"\nfrom = \"objects\"\n\
             order_by = \"name\"\nlayout = \"card\"\ntitle = \"Photos\"\n"
        )
    };
    let dir = site(
        "gallery",
        &[
            ("grackle.toml", cfg("{png,jpg}").as_bytes()),
            ("gallery/one.jpg", PNG),
            ("gallery/two.jpg", PNG),
        ],
    );
    assert_eq!(
        load(&dir).by_name.values().map(|v| v.len()).sum::<usize>(),
        2,
        "both jpgs are pictures"
    );
    assert_eq!(
        members(&dir, "/photos/"),
        vec!["/gallery/one.jpg", "/gallery/two.jpg"],
        "the gallery lists what the objects scope claimed"
    );

    std::fs::write(dir.join("grackle.toml"), cfg("{png}")).unwrap();
    assert_eq!(
        load(&dir).by_name.values().map(|v| v.len()).sum::<usize>(),
        0,
        "with `jpg` gone from the glob nothing claims the gallery"
    );
    assert_eq!(
        members(&dir, "/photos/"),
        Vec::<String>::new(),
        "the gallery is empty"
    );
    let urls = published(&dir);
    for u in ["/gallery/one.jpg", "/gallery/two.jpg"] {
        assert!(urls.contains(&u.to_string()), "{u} still ships: {urls:?}");
    }
}
