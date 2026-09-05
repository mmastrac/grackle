//! A picture in an objects collection (one with no `source`) is a plain row.
//! Its path matching an objects rule still feeds two readers: `by_name`, and
//! the header read that fills `width` and `height`. These tests check the
//! places a picture could still differ: the name index, marker defaults,
//! the locale axis and the objects-rule gate.
//!
//! The base `images` rules route only a favicon, so each site here routes
//! its own pictures. A test that touches the gallery renders the site,
//! because the listing pass asks `by_name` whether a member previews as a
//! picture.

use std::path::{Path, PathBuf};

mod support;

/// A 2 by 3 pixel PNG. The header read is under test, so the bytes are real.
const PNG: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x03, 0x08, 0x02, 0x00, 0x00, 0x00, 0x36, 0x88, 0x49,
    0xd6, 0x00, 0x00, 0x00, 0x16, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0x60, 0x10, 0x91, 0x03,
    0x21, 0x2e, 0x11, 0x39, 0x2e, 0x10, 0x4b, 0x44, 0x0e, 0x88, 0x00, 0x0d, 0x49, 0x01, 0x69, 0x37,
    0x8b, 0x8f, 0x82, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
];

fn site(who: &str, files: &[(&str, &[u8])]) -> PathBuf {
    support::site("io-dissolve", who, files)
}

use support::{load, render};

fn page(dir: &Path, url: &str) -> String {
    let out = render(dir);
    String::from_utf8(
        out.get(url)
            .unwrap_or_else(|| panic!("no page at {url}, routes: {:?}", out.keys()))
            .clone(),
    )
    .expect("a page is utf-8")
}

fn selected(dir: &Path, route: &str) -> Vec<String> {
    support::sitemap_locs(&page(dir, route))
}

/// `by_name` holds the rows whose path matches an objects rule. The counts
/// asserted are what `grackle query stats` prints, and the two `shot.png`s in
/// different directories give the ambiguous one.
#[test]
fn the_objects_index_keys_off_the_extension_fact() {
    let dir = site(
        "index",
        &[
            (
                "grackle.toml",
                b"extends = \"none\"\n\
                  [site]\nurl = \"https://example.com\"\ntitle = \"T\"\nauthor = \"A\"\n\n\
                  [[collections]]\nname = \"objects\"\n\n\
                  [[collections.rules]]\nmatch = \"gallery/**/*.png\"\nroute = \"/{path}\"\n\n\
                  [[collections]]\nname = \"entries\"\nsource = \".\"\n\n\
                  [[collections.rules]]\nmatch = \"**/*\"\nroute = \"/{path}\"\n\n\
                  [views.gallery]\npath = \"/photos/\"\nfrom = \"objects\"\n\
                  order_by = \"path\"\nlayout = \"card\"\ntitle = \"Photos\"\n",
            ),
            ("gallery/a/shot.png", PNG),
            ("gallery/b/shot.png", PNG),
            ("gallery/solo.png", PNG),
            ("notes.txt", b"Bytes.\n"),
        ],
    );

    // The binder drops an element whose slot is empty, and a picture has no
    // `title`. A picture the index lost would render with no `<a>`.
    let gallery = page(&dir, "/photos/");
    assert_eq!(
        gallery.matches("href=\"/gallery/").count(),
        3,
        "each member previews as a picture:\n{gallery}"
    );
    assert!(
        gallery.contains(">solo</a>"),
        "the stem is the label:\n{gallery}"
    );

    let db = load(&dir);
    assert_eq!(
        db.by_name.values().map(|v| v.len()).sum::<usize>(),
        3,
        "three pictures"
    );
    assert_eq!(
        db.by_name.len(),
        2,
        "distinct names: `shot.png` collides with itself, `solo.png` does not"
    );
    assert_eq!(
        db.by_name.values().filter(|v| v.len() > 1).count(),
        1,
        "ambiguous names, the count `query stats` prints"
    );
    for o in db.by_name.values().flatten().filter_map(|k| db.rows.get(k)) {
        assert_eq!(
            (o.width, o.height),
            (Some(2), Some(3)),
            "{} lost its header read",
            o.rel.display()
        );
    }
    assert!(
        db.by_name.values().flatten().count() == 3 && !db.by_name.contains_key("notes.txt"),
        "the name index holds the pictures only"
    );
}

/// The site declares no `[markers]` and no rule for `.md`. The base supplies
/// both: `.noindex` sets `noindex = true` on its directory and below, and the
/// base `pages` rule routes `gallery/notes.md`.
#[test]
fn a_marker_reaches_a_former_object_row() {
    let dir = site(
        "marker",
        &[
            (
                "grackle.toml",
                b"[site]\nurl = \"https://example.com\"\ntitle = \"T\"\nauthor = \"A\"\n\n\
                  [[collections]]\nname = \"objects\"\n\
                  [[collections.rules]]\n\
                  match = \"**/*.{png,jpg,jpeg,gif,webp,svg}\"\nroute = \"/{path}\"\n\n\
                  [views.hidden_probe]\npath = \"/hidden.xml\"\n\
                  shell = \"sitemap\"\nwhere = 'noindex'\n",
            ),
            ("gallery/.noindex", b""),
            ("gallery/private.png", PNG),
            ("gallery/notes.md", b"---\ntitle: Notes\n---\n\nProse.\n"),
            ("public.png", PNG),
        ],
    );
    let hidden = selected(&dir, "/hidden.xml");
    assert!(
        hidden.contains(&"/gallery/private.png".to_string()),
        "the marker's defaults reach the image beneath it: {hidden:?}"
    );
    assert!(
        hidden.contains(&"/gallery/notes/".to_string()),
        "and the page beside it, as they always did: {hidden:?}"
    );
    assert!(
        !hidden.contains(&"/public.png".to_string()),
        "a marker applies to its own directory only: {hidden:?}"
    );
    let db = load(&dir);
    let img = db
        .rows
        .iter()
        .find(|o| o.rel.to_string_lossy() == "gallery/private.png")
        .expect("the image is a row");
    assert_eq!(
        img.fields.get("noindex"),
        Some(&grackle_core::filter::Value::Bool(true)),
        "the row carries the declared field the marker set"
    );
}

/// Only a `file` pattern reads `.fr` out of a name, and the `objects`
/// collection declares none. The picture keeps its name and carries the
/// axis's first value.
#[test]
fn an_image_is_not_a_translation_of_itself() {
    let dir = site(
        "locale",
        &[
            (
                "grackle.toml",
                b"[site]\nurl = \"https://example.com\"\ntitle = \"T\"\nauthor = \"A\"\n\n\
                  [[collections]]\nname = \"objects\"\n\
                  [[collections.rules]]\n\
                  match = \"**/*.{png,jpg,jpeg,gif,webp,svg}\"\nroute = \"/{path}\"\n\n\
                  [[collections]]\nname = \"entries\"\nsource = \".\"\n\
                  file = [\"{stem}.{axis:locale}\", \"{stem}\"]\n\n\
                  [[collections.rules]]\n\
                  match = { pattern = \"**/*.{html,md}\", front_matter = true }\n\
                  route = [\"/{axis:locale}/{dir}/{stem}/\", \"/{dir}/{stem}/\"]\n\n\
                  [axes.locale]\nvalues = [\"en\", \"fr\"]\nfield = \"locale\"\n\n\
                  [views.all]\npath = \"/all.xml\"\nshell = \"sitemap\"\n\n\
                  [[collections]]\nname = \"entries\"\nsource = \".\"\n\n  \
                  [[collections.rules]]\n  match = \"notes.md\"\n  route = \"/{path}\"\n  \
                  defaults = { shell = \"raw\" }\n",
            ),
            ("gallery/photo.fr.png", PNG),
            ("gallery/notes.md", b"---\ntitle: Notes\n---\n\nEnglish.\n"),
            (
                "gallery/notes.fr.md",
                "---\ntitle: Notes\n---\n\nFrançais.\n".as_bytes(),
            ),
        ],
    );
    let urls = selected(&dir, "/all.xml");
    assert!(
        urls.contains(&"/gallery/photo.fr.png".to_string()),
        "the image keeps the name it was given: {urls:?}"
    );
    assert!(
        !urls.iter().any(|u| u.contains("/fr/gallery/photo")),
        "and mints no locale address for a file nobody translated: {urls:?}"
    );
    assert!(
        urls.contains(&"/fr/gallery/notes/".to_string()),
        "while the page beside it is a translation, at the prefixed URL: {urls:?}"
    );

    let db = load(&dir);
    let img = db
        .rows
        .iter()
        .find(|o| o.rel.to_string_lossy() == "gallery/photo.fr.png")
        .expect("the image is a row");
    assert_eq!(
        img.string("locale").unwrap_or(""),
        "en",
        "an image carries the default locale"
    );
}

fn config_err(dir: &Path) -> String {
    format!(
        "{:#}",
        grackle_core::config::Config::load(&dir.join("grackle.toml"))
            .expect_err("the config must not load")
    )
}

#[test]
fn an_objects_rule_may_not_declare_front_matter() {
    for want in ["true", "false"] {
        let dir = site(
            &format!("gate-{want}"),
            &[
                (
                    "grackle.toml",
                    format!(
                        "extends = \"none\"\n\n\
                         [site]\nurl = \"https://example.com\"\ntitle = \"T\"\nauthor = \"A\"\n\n\
                         [schema]\nshell = {{ type = \"string\" }}\n\n\
                         [[collections]]\nname = \"objects\"\n\n  \
                         [[collections.rules]]\n  \
                         match = {{ pattern = \"**/*.png\", front_matter = {want} }}\n  \
                         route = \"/pics/{{stem}}/\"\n  \
                         defaults = {{ shell = \"raw\" }}\n\n\
                         [[collections]]\nname = \"entries\"\n\
                         source = \".\"\n\n  \
                         [[collections.rules]]\n  match = \"**/*\"\n  route = \"/{{path}}\"\n  \
                         defaults = {{ shell = \"raw\" }}\n"
                    )
                    .as_bytes(),
                ),
                ("photo.png", PNG),
                ("photo.png.toml", b"title = \"A described picture\"\n"),
                ("plain.png", PNG),
            ],
        );
        let e = config_err(&dir);
        assert!(e.contains("\"objects\""), "names the collection: {e}");
        assert!(e.contains("\"**/*.png\""), "names the rule: {e}");
        assert!(
            e.contains(&format!("front_matter = {want}")),
            "quotes what was written: {e}"
        );
        assert!(
            e.contains("selects by SHAPE") && e.contains("scopes that PARSE"),
            "gives the reason: {e}"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// Both routes rest on inherited config. The site `posts` merges into the
/// base `posts` (both `source = "_posts"`), whose `file` pattern strips the
/// date and gives `{slug}` as `hello`. The site `entries` merges into the
/// base `pages` (both `source = "."`), whose gated rule routes `about.md`.
#[test]
fn the_front_matter_gate_still_works_where_a_scope_parses() {
    let dir = site(
        "gate-control",
        &[
            (
                "grackle.toml",
                b"[site]\nurl = \"https://example.com\"\ntitle = \"T\"\nauthor = \"A\"\n\n\
                  [[collections]]\nname = \"posts\"\nsource = \"_posts\"\n\n  \
                  [[collections.rules]]\n  match = { pattern = \"**/*.md\", front_matter = true }\n  \
                  route = \"/blog/{slug}/\"\n  defaults = { shell = \"html\" }\n\n  \
                  [[collections.rules]]\n  match = \"**/*.md\"\n  route = \"/raw/{stem}\"\n  \
                  defaults = { shell = \"raw\" }\n\n\
                  [views.all]\npath = \"/all.xml\"\nshell = \"sitemap\"\n\n\
                  [[collections]]\nname = \"entries\"\nsource = \".\"\n\n  \
                  [[collections.rules]]\n  match = \"notes.md\"\n  route = \"/{path}\"\n  \
                  defaults = { shell = \"raw\" }\n",
            ),
            ("about.md", b"---\ntitle: About\n---\n\nProse.\n"),
            ("notes.md", b"Just bytes.\n"),
            (
                "_posts/2020-01-01-hello.md",
                b"---\ntitle: Hello\n---\n\nProse.\n",
            ),
            ("_posts/2020-01-02-bare.md", b"Just bytes.\n"),
        ],
    );
    let urls = selected(&dir, "/all.xml");

    assert!(urls.contains(&"/about/".to_string()), "{urls:?}");
    assert!(urls.contains(&"/notes.md".to_string()), "{urls:?}");
    assert!(urls.contains(&"/blog/hello/".to_string()), "{urls:?}");
    assert!(
        urls.contains(&"/raw/2020-01-02-bare".to_string()),
        "{urls:?}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}
