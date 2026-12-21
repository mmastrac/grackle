use super::{split_spec, NotContent, Theme, Themes};
use crate::parts::parts_test::first_dropped;
use std::path::{Path, PathBuf};

#[test]
fn theme_specs_split_on_colons() {
    assert_eq!(split_spec("recipes"), ("recipes", None));
    assert_eq!(
        split_spec("recipes:spicy"),
        ("recipes", Some("spicy".into()))
    );
    assert_eq!(
        split_spec("recipes:spicy:festive"),
        ("recipes", Some("spicy festive".into()))
    );
    assert_eq!(split_spec("recipes:"), ("recipes", None));
}

#[test]
fn site_theme_resolve() {
    let root = crate::root_test::workspace_root();
    let fields: &[(String, grackle_source::schema::FieldType)] = &[];

    let none = Themes::load_all(&gallery(), &root, fields, None, &no_tree_fills()).unwrap();
    assert_eq!(none.resolve(None), (None, None));
    assert_eq!(none.site_default(), (None, None));

    let site = Themes::load_all(
        &gallery(),
        &root,
        fields,
        Some("ledger:dark"),
        &no_tree_fills(),
    )
    .unwrap();
    assert_eq!(site.resolve(None), (Some("ledger"), Some("dark".into())));
    assert!(std::ptr::eq(
        site.get(site.resolve(None).0).unwrap(),
        site.get(Some("ledger")).unwrap()
    ));
    assert_eq!(site.resolve(Some("terminal")), (Some("terminal"), None));
    assert_eq!(
        site.resolve(Some("terminal:wide")),
        (Some("terminal"), Some("wide".into()))
    );

    let err = Themes::load_all(&gallery(), &root, fields, Some("legder"), &no_tree_fills())
        .map(|_| ())
        .expect_err("misspelled site theme")
        .to_string();
    assert!(err.contains("legder") && err.contains("ledger"), "{err}");

    let empty = root.join("themes-that-do-not-exist");
    let base = Themes::load_all(&empty, &root, fields, Some("default"), &no_tree_fills()).unwrap();
    assert_eq!(base.resolve(None), (Some("default"), None));
    base.get(Some("default")).expect("base answers");
    let err = Themes::load_all(&empty, &root, fields, Some("ledger"), &no_tree_fills())
        .map(|_| ())
        .expect_err("no directory")
        .to_string();
    assert!(err.contains("(none)"), "{err}");
}

fn gallery() -> PathBuf {
    crate::root_test::workspace_root().join("themes")
}

fn no_tree_fills() -> NotContent {
    NotContent::from_globs(&["**"], &[]).unwrap()
}

fn theme_files(dir: &Path, ext: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            out.extend(theme_files(&p, ext));
        } else if p.extension().is_some_and(|x| x == ext) {
            out.push(p);
        }
    }
    out.sort();
    out
}

#[test]
fn the_base_theme_drops_only_what_it_means_to() {
    const EXEMPT: &[(&str, &str, &str)] = &[
        (
            "row",
            "url",
            "self-link is chrome; themes that want a permalink place it",
        ),
        ("row", "date", "member faces place dates"),
        ("row", "date_pretty", "rides with date"),
        ("row", "description", "member faces place the blurb"),
        ("row", "truncated", "card CSS fact; default face has no cue"),
        (
            "chrome",
            "feed",
            "the base places feed in the footer; the cluster hole exists \
                 for a chrome.html that wants it in the widget row",
        ),
    ];

    let thm = Theme::null(&crate::root_test::workspace_root(), &[], &no_tree_fills())
        .expect("base loads");
    let schemas = thm.schemas();
    for kind in schemas.kind_names() {
        if kind == "root" {
            continue;
        }
        let depth = if kind == "relation" { 0 } else { 2 };
        let full = crate::parts::parts_test::populate(schemas, kind, depth);
        let out = thm.fragments.render(&full);
        if let Some(missing) = first_dropped(&full, &out, EXEMPT) {
            panic!(
                "the base drops `{missing}` and does not say why. Either \
                     place it, or add it to EXEMPT with a reason:\n{out}"
            );
        }
    }
}

#[test]
fn every_gallery_theme_keeps_a_rows_name() {
    let root = crate::root_test::workspace_root();
    let themes =
        Themes::load_all(&gallery(), &root, &[], None, &no_tree_fills()).expect("gallery loads");
    let schemas = themes.get(None).unwrap().schemas();
    let names: Vec<String> = themes.names().map(str::to_string).collect();
    assert!(names.len() >= 6, "expected the gallery, found {names:?}");

    for name in &names {
        let thm = themes.get(Some(name)).unwrap();
        for kind in schemas.kind_names() {
            if kind == "root" {
                continue;
            }
            let m = crate::parts::parts_test::populate(schemas, kind, 2);
            let out = thm.fragments.render(&m);
            assert!(
                out.contains(&format!("data-kind=\"{kind}\"")),
                "theme {name} rendered kind `{kind}` as `{out}`"
            );
            for part in ["title", "label", "name", "n"] {
                if m.get(part).is_some() {
                    let expect = format!("text-{kind}-{part}");
                    assert!(
                        out.contains(&expect),
                        "theme {name} rendered `{kind}` without its {part}:\n{out}"
                    );
                    break;
                }
            }
        }
    }
}

#[test]
fn the_identity_slots_are_the_html_ones_the_engine_does_not_fill() {
    let base = Theme::null(&crate::root_test::workspace_root(), &[], &no_tree_fills())
        .expect("base loads");
    let slots: Vec<&str> = base.identity_slots().collect();
    assert_eq!(
        slots,
        ["nav", "copyright"],
        "canonical order, from the schema"
    );
    let placed: Vec<String> = base
        .fragments
        .slot_tags("root")
        .into_iter()
        .map(|(s, _)| s)
        .collect();
    for engine in ["chrome", "content", "site_title"] {
        assert!(placed.contains(&engine.to_string()), "the root places it");
        assert!(!slots.contains(&engine), "but the tree does not fill it");
    }
}

#[test]
fn a_stem_one_loaded_theme_places_is_not_dead() {
    let dir = std::env::temp_dir().join("grackle-theme-union");
    let _ = std::fs::remove_dir_all(&dir);
    for (theme, places) in [("default", ""), ("other", "<nav data-slot=\"nav\"></nav>")] {
        let d = dir.join("themes").join(theme);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(
            d.join("root.html"),
            format!(
                "<header><a data-slot=\"site_title\"></a>{places}</header>\
                     <main data-slot=\"content\"></main>"
            ),
        )
        .unwrap();
    }
    std::fs::create_dir_all(dir.join(".slots")).unwrap();
    for stem in ["nav", "copyright", "copyrite"] {
        std::fs::write(dir.join(".slots").join(format!("{stem}.md")), "words").unwrap();
    }
    let themes = Themes::load_all(&dir.join("themes"), &dir, &[], None, &NotContent::none())
        .expect("two roots load");
    assert_eq!(
        themes.identity_slots(),
        ["nav"],
        "one theme's slot, and the base's are out of reach"
    );
    let w = crate::slots::unknown_stems(themes.fills(), &themes.identity_slots(), &["en"]);
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(w.len(), 2, "one theme placing `nav` is enough: {w:?}");
    assert!(w[0].contains("copyright.md"), "{}", w[0]);
    assert!(w[1].contains("copyrite.md"), "{}", w[1]);
}

#[test]
fn no_theme_root_drops_an_identity_slot() {
    let base: std::collections::HashSet<String> = slots_of(
        super::base::fragments()
            .iter()
            .find(|(n, _)| *n == "root")
            .map(|(_, s)| *s)
            .expect("the base ships a root"),
    );
    assert!(base.contains("copyright"), "sanity: the base places it");

    for dir in std::fs::read_dir(gallery()).unwrap().flatten() {
        let root = dir.path().join("root.html");
        if !root.exists() {
            continue;
        }
        let own = slots_of(&std::fs::read_to_string(&root).unwrap());
        let missing: Vec<&String> = base
            .difference(&own)
            .filter(|s| !["search", "scheme", "feed"].contains(&s.as_str()))
            .collect();
        assert!(
            missing.is_empty(),
            "{}: its root drops {missing:?}. Every identity slot the \
                 base's root places is a place the tree fills, so dropping \
                 one loses the site's own words with no error anywhere",
            root.display()
        );
    }
}

fn slots_of(src: &str) -> std::collections::HashSet<String> {
    let f = crate::assemble::Fragments::parse(vec![super::Source {
        name: "root".into(),
        text: src.to_string(),
        file: "root.html".into(),
    }])
    .expect("root parses");
    f.slot_tags("root").into_iter().map(|(s, _)| s).collect()
}

#[test]
fn a_manifest_refuses_what_it_cannot_honor() {
    let err = |src: &str| {
        format!(
            "{:#}",
            super::Manifest::parse(src, "themes/t", Some(Path::new("themes/t")))
                .expect_err("should refuse")
        )
    };
    assert!(err("extends = { git = \"https://x\" }").contains("unbuilt"));
    assert!(err("extends = 3").contains("directory name"));
    assert!(err("contract = 1").contains("unbuilt"));
    let m = super::Manifest::parse(
        "extends = \"ledger\"",
        "themes/t",
        Some(Path::new("themes/t")),
    )
    .expect("a string parent parses");
    assert_eq!(m.extends.as_deref(), Some("ledger"));
    assert!(err("name = \"other\"").contains("identity"));
    assert!(err("[subthemes]\nd = { scheme = \"drak\" }").contains("\"dark\" or \"light\""));
    assert!(err("wat = 1").contains("wat"));
    assert!(err("[fonts.body]\nsource = \"ftp:x\"").contains("[fonts.body]"));
    assert!(err(
        "[subthemes]\nlora = {}\n[fonts.lora]\nsource = \"google:Lora\"\nroles = [\"body\"]"
    )
    .contains("subtheme token"));
    let m = super::Manifest::parse(
        "[fonts.lora]\nsource = \"google:Lora\"\nroles = [\"body\"]",
        "themes/t",
        Some(Path::new("themes/t")),
    )
    .expect("a font with roles parses");
    assert!(m.subthemes.contains_key("lora"));

    let m = super::Manifest::parse(
        "name = \"t\"\n[subthemes]\ndark = { scheme = \"dark\" }\nwide = { }\n",
        "themes/t",
        Some(Path::new("themes/t")),
    )
    .expect("a good manifest parses");
    assert!(m.declared && !m.covers_both_schemes());
    assert_eq!(m.scheme_of("dark"), Some(super::Scheme::Dark));
    assert_eq!(m.scheme_of("wide"), None);
}

#[test]
fn subtheme_tokens_validate_against_the_manifest() {
    let dir = std::env::temp_dir().join("grackle-subtheme-validation");
    let _ = std::fs::remove_dir_all(&dir);
    for (theme, manifest) in [("declared", true), ("grandfathered", false)] {
        let d = dir.join("themes").join(theme);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(
            d.join("root.html"),
            "<a data-slot=\"site_title\"></a><main data-slot=\"content\"></main>",
        )
        .unwrap();
        if manifest {
            std::fs::write(
                d.join("theme.toml"),
                "[subthemes]\ndark = { scheme = \"dark\" }\n",
            )
            .unwrap();
        }
    }
    let themes =
        Themes::load_all(&dir.join("themes"), &dir, &[], None, &NotContent::none()).expect("load");
    themes.check_spec("declared:dark").expect("declared token");
    themes
        .check_spec("grandfathered:anything")
        .expect("no manifest, no validation");
    let err = themes
        .check_spec("declared:drak")
        .expect_err("undeclared token")
        .to_string();
    assert!(err.contains("drak") && err.contains("dark"), "{err}");

    let err = Themes::load_all(
        &dir.join("themes"),
        &dir,
        &[],
        Some("declared:drak"),
        &NotContent::none(),
    )
    .map(|_| ())
    .expect_err("site spec validates")
    .to_string();
    assert!(err.contains("drak"), "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn chrome_parts_fill_from_facts_and_stand_down() {
    let root = crate::root_test::workspace_root();
    let thm = Theme::null(&root, &[], &no_tree_fills()).expect("base loads");
    let page = |subtheme: Option<&str>, chrome: &super::ChromeInput| {
        render_chrome_page(&thm, &root, subtheme, chrome)
    };

    let full = full_chrome();
    let html = page(None, &full);
    assert!(html.contains("data-search-js=\"/search.js\""), "{html}");
    assert!(html.contains("href=\"/atom.xml\""), "{html}");
    assert!(html.contains("Feed"), "{html}");
    assert!(html.contains("data-l-dark=\"Colors: dark\""), "{html}");
    assert!(html.contains("grackle:scheme"), "{html}");

    let bare = page(None, &super::ChromeInput::default());
    assert!(!bare.contains("data-search-js"), "{bare}");
    assert!(!bare.contains("/atom.xml"), "{bare}");

    let forced = page(Some("dark"), &full);
    assert!(!forced.contains("grackle:scheme"), "{forced}");
    assert!(!forced.contains("data-l-dark"), "{forced}");
    let wide = page(Some("wide"), &full);
    assert!(wide.contains("grackle:scheme"), "{wide}");
}

#[test]
fn an_individually_placed_slot_beats_the_clusters_copy() {
    let dir = std::env::temp_dir().join("grackle-chrome-split");
    let _ = std::fs::remove_dir_all(&dir);
    let d = dir.join("themes").join("split");
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(
        d.join("root.html"),
        "<a data-slot=\"site_title\"></a>\
             <span data-slot=\"search\" data-fragment=\"search_button\"></span>\
             <div data-slot=\"chrome\" data-fragment=\"chrome\"></div>\
             <main data-slot=\"content\"></main>",
    )
    .unwrap();
    std::fs::write(
        d.join("theme.toml"),
        "[subthemes]\ndark = { scheme = \"dark\" }\nlight = { scheme = \"light\" }\n",
    )
    .unwrap();
    let themes =
        Themes::load_all(&dir.join("themes"), &dir, &[], None, &NotContent::none()).expect("loads");
    let thm = themes.get(Some("split")).unwrap();
    let html = render_chrome_page(thm, &dir, None, &full_chrome());
    let _ = std::fs::remove_dir_all(&dir);
    assert_eq!(
        html.matches("data-search-js").count(),
        1,
        "exactly one search button:\n{html}"
    );
    assert!(
        html.find("data-search-js").unwrap() < html.find("data-slot=\"chrome\"").unwrap(),
        "the direct placement renders where the root put it:\n{html}"
    );
    assert!(
        html.contains("data-l-dark"),
        "cluster keeps scheme:\n{html}"
    );
}

#[test]
fn a_site_chrome_html_reorders_and_mints() {
    let dir = std::env::temp_dir().join("grackle-chrome-site");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join(".slots")).unwrap();
    std::fs::write(
        dir.join(".slots/chrome.html"),
        "<span data-slot=\"scheme\" data-fragment=\"scheme_button\"></span>\
             <details data-chrome=\"dropdown\"><summary>Elsewhere</summary>\
             <a href=\"/x/\">x</a></details>\
             <span data-slot=\"search\" data-fragment=\"search_button\"></span>",
    )
    .unwrap();
    let thm = Theme::null(&dir, &[], &NotContent::none()).expect("base loads with the override");
    let html = render_chrome_page(&thm, &dir, None, &full_chrome());
    let _ = std::fs::remove_dir_all(&dir);
    assert!(html.contains("Elsewhere"), "author chrome renders:\n{html}");
    assert!(
        html.find("data-l-dark").unwrap() < html.find("Elsewhere").unwrap()
            && html.find("Elsewhere").unwrap() < html.find("data-search-js").unwrap(),
        "the override's order stands: scheme, author markup, search:\n{html}"
    );
}

#[test]
fn positional_chrome_resolves_nearest_per_page() {
    let dir = std::env::temp_dir().join("grackle-chrome-positional");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join(".slots")).unwrap();
    std::fs::create_dir_all(dir.join("docs/.slots")).unwrap();
    std::fs::write(
        dir.join(".slots/chrome.html"),
        "<i>ROOTMARK</i><span data-slot=\"search\" data-fragment=\"search_button\"></span>",
    )
    .unwrap();
    std::fs::write(
        dir.join("docs/.slots/chrome.html"),
        "<i>DOCSMARK</i><span data-slot=\"scheme\" data-fragment=\"scheme_button\"></span>",
    )
    .unwrap();
    let thm = Theme::null(&dir, &[], &NotContent::none()).expect("base loads");

    let at_root = render_chrome_page(&thm, &dir, None, &full_chrome());
    assert!(
        at_root.contains("ROOTMARK") && !at_root.contains("DOCSMARK"),
        "{at_root}"
    );
    assert!(at_root.contains("data-search-js"), "{at_root}");

    let deep = dir.join("docs/deep");
    let under_docs = render_chrome_page(&thm, &deep, None, &full_chrome());
    assert!(
        under_docs.contains("DOCSMARK") && !under_docs.contains("ROOTMARK"),
        "{under_docs}"
    );
    assert!(
        !under_docs.contains("data-search-js") && under_docs.contains("data-l-dark"),
        "the docs override dropped the search hole and kept scheme:\n{under_docs}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_author_only_override_renders_without_facts() {
    let dir = std::env::temp_dir().join("grackle-chrome-authoronly");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join(".slots")).unwrap();
    std::fs::write(dir.join(".slots/chrome.html"), "<b>ELSEMARK</b>").unwrap();
    let thm = Theme::null(&dir, &[], &NotContent::none()).expect("base loads");
    let html = render_chrome_page(&thm, &dir, Some("dark"), &super::ChromeInput::default());
    let _ = std::fs::remove_dir_all(&dir);
    assert!(html.contains("ELSEMARK"), "{html}");
}

fn full_chrome() -> super::ChromeInput {
    super::ChromeInput {
        search: Some(("Search".into(), "/search.js".into())),
        feed: Some(("Feed".into(), "/atom.xml".into())),
        scheme: super::SchemeLabels {
            auto: "Colors: auto".into(),
            light: "Colors: light".into(),
            dark: "Colors: dark".into(),
        },
        skip: "Skip to content".into(),
    }
}

fn render_chrome_page(
    thm: &Theme,
    source_dir: &Path,
    subtheme: Option<&str>,
    chrome: &super::ChromeInput,
) -> String {
    let no_link = |_: crate::links::Cite, _: &Path, _: &str| Ok(None);
    thm.page(
        String::new(),
        "T",
        "<p>hi</p>".into(),
        source_dir,
        "en",
        &[],
        &[],
        &no_link,
        subtheme,
        None,
        &[],
        Vec::new(),
        chrome,
    )
    .expect("page renders")
}

#[test]
fn no_theme_uses_a_token_nothing_defines() {
    let base = super::base::partial("tokens").expect("base tokens");
    let defined = |src: &str| -> std::collections::HashSet<String> {
        src.lines()
            .filter_map(|l| l.trim().strip_prefix("--"))
            .filter_map(|l| l.split_once(':'))
            .map(|(n, _)| format!("--{n}"))
            .collect()
    };
    let base_tokens = defined(base);

    for dir in std::fs::read_dir(gallery()).unwrap().flatten() {
        if !dir.path().is_dir() {
            continue;
        }
        let files = theme_files(&dir.path(), "scss");
        let src: String = files
            .iter()
            .filter_map(|p| std::fs::read_to_string(p).ok())
            .collect();
        let mut known = base_tokens.clone();
        known.extend(defined(&src));
        for (i, _) in src.match_indices("var(--") {
            let rest = &src[i + 4..];
            let end = rest.find([')', ',', ' ']).unwrap_or(rest.len());
            let token = &rest[..end];
            assert!(
                known.contains(token),
                "{}: uses `{token}`, which neither the theme nor the base defines",
                dir.path().display()
            );
        }
    }
}

#[test]
fn no_literals_outside_a_themes_token_file() {
    let colour = regex_lite_colour;
    for dir in std::fs::read_dir(gallery()).unwrap().flatten() {
        if !dir.path().is_dir() {
            continue;
        }
        for file in theme_files(&dir.path(), "scss") {
            if file.file_name().is_some_and(|f| f == "_tokens.scss") {
                continue;
            }
            let src = std::fs::read_to_string(&file).unwrap();
            for (n, line) in src.lines().enumerate() {
                let code = line.split("//").next().unwrap_or("");
                assert!(
                    !colour(code),
                    "{}:{}: names a colour below the token file: `{}`",
                    file.display(),
                    n + 1,
                    line.trim()
                );
            }
        }
    }
}

fn regex_lite_colour(code: &str) -> bool {
    if code.contains("rgb(") || code.contains("hsl(") {
        return true;
    }
    let b = code.as_bytes();
    b.iter().enumerate().any(|(i, c)| {
        *c == b'#'
            && b[i + 1..]
                .iter()
                .take_while(|x| x.is_ascii_hexdigit())
                .count()
                >= 3
    })
}

#[test]
fn a_chain_merges_fragments_and_a_child_root_shadows() {
    let dir = std::env::temp_dir().join("grackle-theme-chain");
    let _ = std::fs::remove_dir_all(&dir);
    let parent = dir.join("themes/parent");
    std::fs::create_dir_all(&parent).unwrap();
    std::fs::write(
        parent.join("root.html"),
        "<header><a data-slot=\"site_title\"></a></header>\
             <main data-slot=\"content\"></main>\
             <footer><p data-slot=\"copyright\"></p></footer>",
    )
    .unwrap();
    std::fs::write(
        parent.join("theme.toml"),
        "[subthemes]\ndark = { scheme = \"dark\" }\n\
             [fonts.body]\nsource = \"google:Lora\"\n\
             [fonts.mono]\nsource = \"google:Inconsolata\"\n",
    )
    .unwrap();
    let tokens_only = dir.join("themes/tokens-only");
    std::fs::create_dir_all(&tokens_only).unwrap();
    std::fs::write(
        tokens_only.join("theme.toml"),
        "extends = \"parent\"\n[subthemes]\nlight = { scheme = \"light\" }\n\
             [fonts.body]\nsource = \"google:PT Sans\"\n",
    )
    .unwrap();
    std::fs::write(tokens_only.join("_tokens.scss"), ":root { --accent: red; }").unwrap();
    let own_root = dir.join("themes/own-root");
    std::fs::create_dir_all(&own_root).unwrap();
    std::fs::write(own_root.join("theme.toml"), "extends = \"parent\"\n").unwrap();
    std::fs::write(
        own_root.join("root.html"),
        "<nav data-slot=\"nav\"></nav><main data-slot=\"content\"></main>",
    )
    .unwrap();
    let themes = Themes::load_all(&dir.join("themes"), &dir, &[], None, &NotContent::none())
        .expect("chains load");

    let t = themes.get(Some("tokens-only")).unwrap();
    let chain: Vec<&str> = t.css_members().iter().map(|m| m.name.as_str()).collect();
    assert_eq!(chain, ["parent", "tokens-only"]);
    let slots: Vec<&str> = t.identity_slots().collect();
    assert!(
        slots.contains(&"copyright"),
        "parent root inherited: {slots:?}"
    );
    assert!(
        t.scheme_choice_offered(None),
        "subthemes union: parent dark + child light"
    );
    assert!(
        !themes
            .get(Some("parent"))
            .unwrap()
            .scheme_choice_offered(None),
        "the parent alone declares one scheme"
    );

    let fonts: Vec<(&str, &Path)> = t
        .fonts()
        .map(|f| (f.family.as_str(), f.home.as_path()))
        .collect();
    assert_eq!(
        fonts,
        [
            ("PT Sans", tokens_only.as_path()),
            ("Inconsolata", parent.as_path())
        ],
        "a child's font replaces the parent's under the same key"
    );

    let t = themes.get(Some("own-root")).unwrap();
    let slots: Vec<&str> = t.identity_slots().collect();
    assert!(slots.contains(&"nav"), "{slots:?}");
    assert!(
        !slots.contains(&"copyright"),
        "child root shadows: {slots:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_bad_chain_is_an_error_naming_it() {
    let dir = std::env::temp_dir().join("grackle-theme-chain-bad");
    let _ = std::fs::remove_dir_all(&dir);
    for (name, parent) in [("a", "b"), ("b", "a")] {
        let d = dir.join("themes").join(name);
        std::fs::create_dir_all(&d).unwrap();
        std::fs::write(d.join("theme.toml"), format!("extends = \"{parent}\"\n")).unwrap();
    }
    let err = Themes::load_all(&dir.join("themes"), &dir, &[], None, &NotContent::none())
        .map(|_| ())
        .expect_err("cycles refuse");
    let msg = format!("{err:#}");
    assert!(
        msg.contains("cycles") && msg.contains("a -> b -> a"),
        "{msg}"
    );

    let _ = std::fs::remove_dir_all(&dir);
    let d = dir.join("themes/c");
    std::fs::create_dir_all(&d).unwrap();
    std::fs::write(d.join("theme.toml"), "extends = \"ghost\"\n").unwrap();
    let err = Themes::load_all(&dir.join("themes"), &dir, &[], None, &NotContent::none())
        .map(|_| ())
        .expect_err("unknown parents refuse");
    let msg = format!("{err:#}");
    assert!(msg.contains("ghost") && msg.contains("c -> ghost"), "{msg}");
    let _ = std::fs::remove_dir_all(&dir);
}
