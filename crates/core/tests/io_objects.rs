//! Extension selection is rules: an objects scope claims what its rules claim
//! (`match = "**/*.{png,jpg}"`), so the mechanism that says where a row lands
//! also says whether the row is an object. `is_obj` is a glob test.
//!
//! These build sites rather than loading them, because the subject is what
//! falls out of membership: an object gets a header read, an index entry and
//! its scope's routing, while the same file as a tree row gets a byte copy at
//! an eager URL. A test that asked the loader "is this an object" would pass
//! against an engine that then published the file anyway.

use grackle_core::model::{Row, SiteDb};
use std::path::{Path, PathBuf};

mod support;
use support::{load, render};

/// A 2x3 PNG. The bytes are real because an object gets a header read that
/// fills `width` and `height`.
const PNG: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x03, 0x08, 0x02, 0x00, 0x00, 0x00, 0x36, 0x88, 0x49,
    0xd6, 0x00, 0x00, 0x00, 0x16, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0x60, 0x10, 0x91, 0x03,
    0x21, 0x2e, 0x11, 0x39, 0x2e, 0x10, 0x4b, 0x44, 0x0e, 0x88, 0x00, 0x0d, 0x49, 0x01, 0x69, 0x37,
    0x8b, 0x8f, 0x82, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
];

/// Write a site and hand back its directory.
fn site(who: &str, files: &[(&str, &[u8])]) -> PathBuf {
    support::site("io-objects", who, files)
}

/// Every URL the build publishes, the set `grackle urls` prints.
fn published(dir: &Path) -> Vec<String> {
    let mut urls: Vec<String> = render(dir).keys().cloned().collect();
    urls.sort();
    urls
}

/// The `/gallery/` links the listing at `route` carries.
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

/// The row at `rel`, whatever scope claimed it.
fn row<'a>(db: &'a SiteDb, rel: &str) -> &'a Row {
    db.rows
        .iter()
        .find(|r| r.rel.to_string_lossy() == rel)
        .unwrap_or_else(|| panic!("no row at {rel}"))
}

/// grack.com's shape, minimised: an objects scope claiming images on demand,
/// and a tree catch-all publishing everything else verbatim at its literal
/// path. The two rules overlap on every image, so precedence decides, reading
/// the objects rule's glob.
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

/// `assets/2004/06/after-theme-hack.PNG` is the one corpus row that can tell a
/// case-sensitive glob from a case-insensitive one, and it sits on a published
/// page of a live site.
///
/// Membership once lowercased the extension before comparing, so case never
/// reached the decision. A glob hands the decision to globset, which is
/// case-sensitive by default, so rule globs compile `case_insensitive(true)`.
///
/// Both halves are asserted because losing either is a different bug: the
/// upper-cased file must be an object (header read, objects index, its scope's
/// on-demand routing), so its literal path must stay unpublished, since the
/// eager tree catch-all would otherwise claim it.
///
/// Mutation: drop `.case_insensitive(true)` in `compile_rules` and both halves
/// fail. The tree claims `UPPER.PNG`, it arrives with no dimensions, and
/// `/assets/UPPER.PNG` joins the published set. On a real build of grack.com
/// the same mutation drops that file out of the object set (838 to 837) and
/// mints `/assets/2004/06/after-theme-hack.PNG` as an eager URL no rule asked
/// for.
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

/// The control: an extension the glob does not name is still not an object,
/// whatever its case. A case-insensitive glob is indifferent to case and to
/// nothing else.
///
/// Mutation: widen the objects rule to `**/*` and `notes.TXT` joins the object
/// set and stops being published at its own path.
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

/// One extension leaving a glob empties a gallery. grack.com's
/// `demos/mindstorms/` is a hundred `.jpg` files claimed by an objects rule
/// and listed by a view over that scope, minimised here.
///
/// Deleting `jpg` from the rule's glob is quiet: the tree's catch-all still
/// publishes the files, at the same URLs, with the same bytes. Only membership
/// moves, so only a query over the scope sees it, which is why this asserts
/// the listing's members. The second half asserts the byte set stays put, so a
/// reader knows the byte set is no guard.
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
    // Both files still ship at the same URLs as byte copies, so nothing in the
    // output says the gallery lost its members.
    let urls = published(&dir);
    for u in ["/gallery/one.jpg", "/gallery/two.jpg"] {
        assert!(urls.contains(&u.to_string()), "{u} still ships: {urls:?}");
    }
}
