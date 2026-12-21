use super::*;

#[test]
fn single_paragraph_unwraps() {
    let (n, inline) = block_shape("<p>© 1998 <a href=\"/c/\">contact</a></p>\n");
    assert_eq!(n, 1);
    assert_eq!(
        inline.as_deref(),
        Some("© 1998 <a href=\"/c/\">contact</a>")
    );
}

#[test]
fn multiple_blocks_do_not_unwrap() {
    let (n, inline) = block_shape("<p>a</p>\n<p>b</p>");
    assert_eq!(n, 2);
    assert!(inline.is_none());
}

#[test]
fn list_is_one_block() {
    let (n, inline) = block_shape("<ul>\n<li>x</li>\n<li>y</li>\n</ul>");
    assert_eq!(n, 1);
    assert_eq!(inline.as_deref(), Some("\n<li>x</li>\n<li>y</li>\n"));
}

#[test]
fn multibyte_whitespace_separates_blocks() {
    let (n, _) = block_shape("<p>a</p>\u{a0}<p>b</p>");
    assert_eq!(n, 2);
}

fn tree(who: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("grackle-slots-{who}"));
    let _ = std::fs::remove_dir_all(&dir);
    for (rel, body) in files {
        let p = dir.join(rel);
        std::fs::create_dir_all(p.parent().expect("a fill has a directory")).unwrap();
        std::fs::write(&p, body).unwrap();
    }
    dir
}

#[test]
fn two_fills_of_one_stem_in_one_directory_is_an_error() {
    let dir = tree(
        "same-stem",
        &[
            (".slots/nav.md", "[home](/)"),
            (".slots/nav.html", "<p><a href=\"/\">home</a></p>"),
        ],
    );
    let e = SlotFills::load(&dir, &NotContent::none())
        .expect_err("one stem, two pipelines, one directory: nothing ranks them")
        .to_string();
    let _ = std::fs::remove_dir_all(&dir);
    assert!(e.contains("nav.html"), "{e}");
    assert!(e.contains("nav.md"), "{e}");
    assert!(e.contains("fill slot \"nav\""), "{e}");
    assert!(e.find("nav.html") < e.find("nav.md"), "{e}");
    assert_eq!(
        conflict(Path::new(".slots/nav.md"), Path::new(".slots/nav.html")),
        conflict(Path::new(".slots/nav.html"), Path::new(".slots/nav.md"))
    );
}

#[test]
fn a_locale_suffix_is_a_different_slot_not_a_collision() {
    let dir = tree(
        "locale",
        &[
            (".slots/nav.md", "default"),
            (".slots/nav.fr.md", "français"),
        ],
    );
    let fills = SlotFills::load(&dir, &NotContent::none())
        .expect("nav.md beside nav.fr.md is the designed shape");
    assert_eq!(
        fills.resolve(&dir, &dir, "nav", "fr").map(|f| &f.raw[..]),
        Some("français")
    );
    assert_eq!(
        fills.resolve(&dir, &dir, "nav", "en").map(|f| &f.raw[..]),
        Some("default")
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_fill_naming_no_slot_is_reported_with_the_knowns() {
    let dir = tree(
        "unknown-stem",
        &[
            (".slots/copyright.md", "© 1998"),
            (".slots/copyrite.md", "© 1998, misspelt"),
        ],
    );
    let fills =
        SlotFills::load(&dir, &NotContent::none()).expect("both stems load; only one is read");
    let w = unknown_stems(&fills, &["copyright", "nav"], &["en"]);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(w.len(), 1, "only the misspelt one is dead: {w:?}");
    assert!(w[0].contains("copyrite.md"), "{}", w[0]);
    assert!(w[0].contains("\"copyrite\""), "{}", w[0]);
    assert!(w[0].contains("copyright, nav"), "{}", w[0]);
}

#[test]
fn a_case_variant_of_a_known_slot_says_so() {
    let dir = tree("case-variant", &[(".slots/Nav.md", "[home](/)")]);
    let fills = SlotFills::load(&dir, &NotContent::none()).expect("a stem is a stem");
    let w = unknown_stems(&fills, &["copyright", "nav"], &["en"]);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(w.len(), 1, "{w:?}");
    assert!(w[0].contains("did you mean `nav`?"), "{}", w[0]);
    assert!(w[0].contains("case counts"), "{}", w[0]);
}

#[test]
fn a_localized_fill_is_known_when_its_locale_is() {
    let dir = tree(
        "localized-stem",
        &[
            (".slots/nav.md", "nav"),
            (".slots/nav.fr.md", "navigation"),
            (".slots/nav.frr.md", "typo"),
        ],
    );
    let fills = SlotFills::load(&dir, &NotContent::none()).expect("locale suffixes are stems");
    let w = unknown_stems(&fills, &["nav"], &["en", "fr"]);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(w.len(), 1, "only the undeclared locale is dead: {w:?}");
    assert!(w[0].contains("nav.frr.md"), "{}", w[0]);
}

#[test]
fn the_same_stem_at_two_levels_is_still_nearest_wins() {
    let dir = tree(
        "two-levels",
        &[
            (".slots/nav.md", "site nav"),
            ("blog/.slots/nav.md", "blog nav"),
        ],
    );
    let fills = SlotFills::load(&dir, &NotContent::none())
        .expect("different levels are ranked by nearness");
    assert_eq!(
        fills
            .resolve(&dir, &dir.join("blog"), "nav", "en")
            .map(|f| &f.raw[..]),
        Some("blog nav")
    );
    assert_eq!(
        fills.resolve(&dir, &dir, "nav", "en").map(|f| &f.raw[..]),
        Some("site nav")
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_excluded_directory_is_not_scanned_for_fills() {
    let dir = tree(
        "excluded-fill",
        &[
            (".slots/nav.md", "site nav"),
            ("vendor/.slots/nav.md", "vendored nav"),
        ],
    );
    let not = NotContent::from_globs(&["**/vendor"], &[]).unwrap();
    let fills = SlotFills::load(&dir, &not).expect("the site tree loads");
    assert_eq!(
        fills
            .resolve(&dir, &dir.join("vendor"), "nav", "en")
            .map(|f| &f.raw[..]),
        Some("site nav"),
        "an excluded directory's fill must not shadow the root's"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_cluster_override_has_one_legal_spelling() {
    for (rel, legal) in [
        (".slots/chrome.html", true),
        ("deep/.slots/chrome.html", true),
        (".slots/chrome.md", false),
        (".slots/chrome.fr.html", false),
    ] {
        let dir = std::env::temp_dir().join("grackle-chrome-spelling");
        let _ = std::fs::remove_dir_all(&dir);
        let file = dir.join(rel);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(
            &file,
            "<span data-slot=\"search\" data-fragment=\"search_button\"></span>",
        )
        .unwrap();
        let fills = SlotFills::load(&dir, &NotContent::none()).expect("fills load");
        let got = super::check_chrome_fills(&fills, &dir);
        let _ = std::fs::remove_dir_all(&dir);
        match legal {
            true => got.expect("a legal spelling loads"),
            false => {
                let err = got.expect_err(rel).to_string();
                assert!(err.contains("chrome.html"), "{rel}: {err}");
            }
        }
    }
}
