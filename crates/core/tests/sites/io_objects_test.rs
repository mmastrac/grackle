use std::path::{Path, PathBuf};

use crate::support;
use crate::support::{load, picture_count, render, row, text, PNG};

fn site(who: &str, files: &[(&str, &[u8])]) -> PathBuf {
    support::site("io-objects", who, files)
}

fn published(dir: &Path) -> Vec<String> {
    let mut urls: Vec<String> = render(dir).keys().cloned().collect();
    urls.sort();
    urls
}

fn members(dir: &Path, route: &str) -> Vec<String> {
    text(&render(dir), route)
        .split("href=\"")
        .skip(1)
        .filter_map(|s| s.split('"').next())
        .filter(|h| h.starts_with("/gallery/"))
        .map(|h| h.to_string())
        .collect()
}

fn config(glob: &str, on_demand: bool, views: &str) -> String {
    let on_demand = if on_demand { "on_demand = true\n" } else { "" };
    format!(
        "extends = \"none\"\n\
         [site]\nurl = \"https://example.com\"\ntitle = \"T\"\nauthor = \"A\"\n\n\
         [[collections]]\nname = \"objects\"\n\n\
         [[collections.rules]]\nmatch = \"{glob}\"\nroute = \"/{{path}}\"\n{on_demand}\n\
         [[collections]]\nname = \"entries\"\nsource = \".\"\n\n\
         [[collections.rules]]\nmatch = \"**/*\"\nroute = \"/{{path}}\"\n{views}"
    )
}

#[test]
fn an_upper_cased_extension_is_claimed_by_the_same_glob() {
    let dir = site(
        "case",
        &[
            (
                "grackle.toml",
                config("**/*.{png,jpg}", true, "").as_bytes(),
            ),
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
    assert_eq!(picture_count(&db), 2, "both images got a header read");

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
            (
                "grackle.toml",
                config("**/*.{png,jpg}", true, "").as_bytes(),
            ),
            ("assets/UPPER.PNG", PNG),
            ("notes.TXT", b"Bytes.\n"),
        ],
    );
    let db = load(&dir);
    assert_eq!(row(&db, "assets/UPPER.PNG").collection, "objects");
    assert_eq!(row(&db, "notes.TXT").collection, "entries");
    assert!(published(&dir).contains(&"/notes.TXT".to_string()));
}

#[test]
fn one_extension_leaving_the_glob_empties_the_gallery() {
    let cfg = |exts: &str| {
        config(
            &format!("gallery/**/*.{exts}"),
            false,
            "\n[views.gallery]\npath = \"/photos/\"\nfrom = \"objects\"\n\
             order_by = \"name\"\nlayout = \"card\"\ntitle = \"Photos\"\n",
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
    assert_eq!(picture_count(&load(&dir)), 2, "both jpgs are pictures");
    assert_eq!(
        members(&dir, "/photos/"),
        vec!["/gallery/one.jpg", "/gallery/two.jpg"],
        "the gallery lists what the objects scope claimed"
    );

    std::fs::write(dir.join("grackle.toml"), cfg("{png}")).unwrap();
    assert_eq!(
        picture_count(&load(&dir)),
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
