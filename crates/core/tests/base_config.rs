//! The base config compiled into the engine, and the `--effective` printer
//! that labels each line of a merged config with its writer.
//!
//! `examples/minimal` is an empty config. `examples/raw` is the base written
//! out by hand under `extends = "none"` over the same content tree.

use std::path::{Path, PathBuf};

fn examples() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples")
}

fn tmp_site(name: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::create_dir_all(&dir).unwrap();
    for (rel, body) in files {
        std::fs::write(dir.join(rel), body).unwrap();
    }
    dir
}

fn urls(config: &Path) -> Vec<String> {
    let cfg = grackle_source::config::Config::load(config)
        .unwrap_or_else(|e| panic!("loading {}: {e:#}", config.display()));
    let db = grackle_source::load(&cfg)
        .unwrap_or_else(|e| panic!("loading the db for {}: {e:#}", config.display()));
    let mut u: Vec<String> = db.routes.iter().map(|r| r.url.clone()).collect();
    u.sort();
    u
}

#[test]
fn an_empty_config_and_the_printed_base_agree() {
    let inherited = urls(&examples().join("minimal/grackle.toml"));
    let spelled_out = urls(&examples().join("raw/grackle.toml"));
    assert_eq!(
        inherited, spelled_out,
        "examples/raw has drifted from the compiled base config"
    );
}

#[test]
fn zero_lines_of_config_is_a_whole_site() {
    let u = urls(&examples().join("minimal/grackle.toml"));
    for want in [
        "/",
        "/about/",
        "/blog/",
        "/blog/2026/01/01/hello/",
        "/atom.xml",
        "/sitemap.xml",
    ] {
        assert!(u.iter().any(|x| x == want), "{want} missing from {u:?}");
    }
}

#[test]
fn an_inherited_route_with_nothing_to_show_does_not_materialize() {
    let dir = tmp_site(
        "no-posts",
        &[
            ("grackle.toml", ""),
            ("about.md", "---\ntitle: About\n---\n\nHello.\n"),
        ],
    );
    let u = urls(&dir.join("grackle.toml"));
    assert!(u.iter().any(|x| x == "/about/"), "{u:?}");
    assert!(u.iter().any(|x| x == "/sitemap.xml"), "{u:?}");
    for unwanted in ["/", "/blog/", "/atom.xml"] {
        assert!(
            !u.iter().any(|x| x == unwanted),
            "{unwanted} materialized with nothing in it: {u:?}"
        );
    }
}

/// A site `[schema.fields]` replaced the base table, so `queryable = '!hidden'`
/// went with it and every hidden row published.
#[test]
fn a_site_field_joins_the_base_fields() {
    let dir = tmp_site(
        "schema-fields",
        &[
            ("grackle.toml", "[schema.fields]\nlede = 'title'\n"),
            ("about.md", "---\ntitle: About\n---\n\nHi.\n"),
            (
                "secret.md",
                "---\ntitle: Secret\nhidden: true\n---\n\nShh.\n",
            ),
        ],
    );
    let cfg = grackle_source::config::Config::load(&dir.join("grackle.toml")).unwrap();
    let names: Vec<&str> = cfg.schema.fields.keys().map(String::as_str).collect();
    assert_eq!(
        names,
        ["embedding", "hero", "lede", "outline", "queryable"],
        "the site's field joins the base's"
    );
    let out = grackle_core::build::render_site(&cfg, &mut grackle_source::load(&cfg).unwrap())
        .unwrap()
        .0;
    let map = String::from_utf8_lossy(out.get("/sitemap.xml").expect("a sitemap")).to_string();
    assert!(!map.contains("/secret/"), "a hidden row published: {map}");
    let _ = std::fs::remove_dir_all(dir.join("_cache"));
}

/// The base's `[schema]` declares `draft`. A `where` filter is checked against
/// the schema when the db loads, so `Config::load` accepts the bare site and
/// `grackle_source::load` refuses it. The bare site has no rows and the check
/// still runs.
#[test]
fn the_flag_family_is_the_sites_vocabulary_not_the_engines() {
    let with_base = "[views.s]\nfrom = \"pages\"\nwhere = \"!draft\"\n";
    let dir = tmp_site(
        "no-flags",
        &[
            ("about.md", "---\ntitle: About\n---\n\nHi.\n"),
            ("grackle.toml", with_base),
        ],
    );
    urls(&dir.join("grackle.toml"));

    let alone = [
        "extends = \"none\"\n[site]\nurl = \"u\"\ntitle = \"t\"\nauthor = \"a\"\n\
         [[collections]]\nname = \"pages\"\nsource = \".\"\n\
         [[collections.rules]]\nmatch = \"**/*\"\nroute = \"/{path}\"\n",
        with_base,
    ]
    .concat();
    let bare = tmp_site("no-flags-bare", &[("grackle.toml", &alone)]);
    let cfg = grackle_source::config::Config::load(&bare.join("grackle.toml")).unwrap();
    let e = grackle_source::load(&cfg).unwrap_err();
    let e = format!("{e:#}");
    assert!(e.contains("unknown field `draft`"), "{e}");
}

#[test]
fn extends_none_inherits_nothing() {
    let cfg = grackle_source::config::Config::from_toml(
        "extends = \"none\"\n[site]\nurl = \"u\"\ntitle = \"t\"\nauthor = \"a\"\n",
    )
    .expect("a site may decline the base entirely");
    assert!(cfg.collections.is_empty(), "{:?}", cfg.collections.keys());
    assert!(cfg.views.is_empty(), "{:?}", cfg.views.keys());
    assert!(cfg.markers.is_empty(), "{:?}", cfg.markers.keys());
}

#[test]
fn every_sites_effective_config_parses_back() {
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    for rel in [
        "examples/theme-preview/grackle.toml",
        "examples/minimal/grackle.toml",
        "examples/raw/grackle.toml",
        "examples/field-notes/grackle.toml",
    ] {
        let path = repo.join(rel);
        let printed = grackle_source::config::Config::effective(&path, None)
            .unwrap_or_else(|e| panic!("{rel}: {e:#}"));
        let back: toml::Value = toml::from_str(&printed)
            .unwrap_or_else(|e| panic!("{rel} printed something that is not TOML: {e}\n{printed}"));
        let t = back.as_table().expect("a config is a table");
        assert!(t.contains_key("site"), "{rel} lost [site]");
        assert!(t.contains_key("collections"), "{rel} lost the collections");
    }
}

#[test]
fn the_empty_sites_effective_config_is_entirely_inherited() {
    let path = examples().join("minimal/grackle.toml");
    let printed = grackle_source::config::Config::effective(&path, None).unwrap();
    let body: Vec<&str> = printed
        .lines()
        .skip_while(|l| l.starts_with('#') || l.is_empty())
        .collect();
    assert!(body.len() > 50, "suspiciously short:\n{printed}");
    for line in &body {
        let Some((_, comment)) = line.split_once("# ") else {
            continue;
        };
        assert!(
            comment.starts_with("base") || comment.starts_with("default"),
            "the empty site wrote something: {line}"
        );
    }
    assert!(
        body.iter().any(|l| l.contains("# default")),
        "the defaulted keys are missing:\n{printed}"
    );
}

/// `Config::effective_toml` prints the merged table before serde fills the
/// `#[serde(default = "f")]` fields, so `engine_defaults()` re-lists those
/// defaults by hand. This is the only check that the two lists agree.
#[test]
fn every_defaulted_scalar_is_printed() {
    let defaulted = defaulted_scalars();
    assert!(
        defaulted.len() >= 2,
        "the extraction found almost nothing. Has `Config` moved? {defaulted:?}"
    );
    let path = examples().join("minimal/grackle.toml");
    let printed = grackle_source::config::Config::effective(&path, None).unwrap();
    let top: Vec<&str> = printed
        .lines()
        .take_while(|l| !l.starts_with('['))
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| l.split_once(" =").map(|(k, _)| k.trim()))
        .collect();
    for key in &defaulted {
        assert!(
            top.contains(&key.as_str()),
            "`{key}` has an engine default and the empty site's effective config \
             never mentions it. Add it to `engine_defaults()`. Printed:\n{printed}"
        );
    }
}

fn defaulted_scalars() -> Vec<String> {
    defaulted_scalars_in(include_str!("../../source/src/config/types.rs"))
}

fn defaulted_scalars_in(src: &str) -> Vec<String> {
    let body = src
        .split_once("pub struct Config {")
        .expect("`Config` is declared in crates/source/src/config/types.rs")
        .1
        .split_once("\n}\n")
        .expect("the struct is closed")
        .0;
    let (mut out, mut armed, mut renamed) = (Vec::new(), false, false);
    for line in body.lines().map(str::trim) {
        if line.starts_with("#[serde(default = \"") {
            armed = true;
            renamed |= line.contains("rename");
        } else if line.starts_with("#[serde(") && line.contains("rename") {
            renamed = true;
        } else if line.is_empty() || line.starts_with("//") || line.starts_with('#') {
        } else {
            if armed {
                assert!(
                    !renamed,
                    "a defaulted field is renamed, and this reads Rust names: {line}"
                );
                let name = line.trim_start_matches("pub ").split(':').next().unwrap();
                out.push(name.to_string());
            }
            (armed, renamed) = (false, false);
        }
    }
    out
}

fn synthetic(attrs: &str) -> String {
    format!("pub struct Config {{\n    {attrs}\n    pub extends: String,\n}}\n")
}

#[test]
fn the_extractor_collects_defaults_that_name_a_function() {
    assert_eq!(
        defaulted_scalars_in(&synthetic("#[serde(default = \"default_extends\")]")),
        vec!["extends".to_string()]
    );
    assert!(defaulted_scalars_in(&synthetic("#[serde(default)]")).is_empty());
    assert!(defaulted_scalars_in(&synthetic("#[serde(rename = \"inherits\")]")).is_empty());
}

#[test]
#[should_panic(expected = "a defaulted field is renamed")]
fn a_default_and_a_rename_on_one_line_is_refused() {
    defaulted_scalars_in(&synthetic(
        "#[serde(default = \"default_extends\", rename = \"inherits\")]",
    ));
}

#[test]
#[should_panic(expected = "a defaulted field is renamed")]
fn a_default_and_a_rename_on_two_lines_is_refused() {
    defaulted_scalars_in(&synthetic(
        "#[serde(default = \"default_extends\")]\n    #[serde(rename = \"inherits\")]",
    ));
}

#[test]
fn the_uninheriting_sites_effective_config_is_entirely_its_own() {
    let path = examples().join("raw/grackle.toml");
    let printed = grackle_source::config::Config::effective(&path, None).unwrap();
    let body: Vec<&str> = printed
        .lines()
        .skip_while(|l| l.starts_with('#') || l.is_empty())
        .collect();
    for line in &body {
        let Some((_, comment)) = line.split_once("# ") else {
            continue;
        };
        assert!(
            comment.starts_with("site") || comment.starts_with("default"),
            "extends = \"none\" inherited something: {line}"
        );
    }
}

/// `effective` returns Ok for a profile name nothing declares and prints the
/// merged table unprojected. `build --profile nosuch` is a load error.
#[test]
fn an_unknown_profile_is_named_in_the_effective_preamble() {
    let path = examples().join("field-notes/grackle.toml");
    let printed = grackle_source::config::Config::effective(&path, Some("nosuch")).unwrap();
    assert!(
        printed.contains("\"nosuch\" names no profile"),
        "{}",
        &printed[..600.min(printed.len())]
    );
    assert!(
        printed.contains("knowns: dev, drafts"),
        "the knowns include the implicit `dev`: {}",
        &printed[..600.min(printed.len())]
    );
    assert!(
        !printed.contains("Projected through"),
        "it must not also claim a projection"
    );
    let back: toml::Value = toml::from_str(&printed).expect("still TOML");
    assert!(back.as_table().expect("a table").contains_key("site"));

    let ok = grackle_source::config::Config::effective(&path, Some("drafts")).unwrap();
    assert!(ok.contains("Projected through profile \"drafts\""));
    assert!(!ok.contains("names no profile"));
}

/// A profile overlay replaces a view whole, so its note sits on the
/// `[views.published]` header and the keys under it carry none.
#[test]
fn the_effective_config_shows_the_projection() {
    let path = examples().join("field-notes/grackle.toml");
    let plain = grackle_source::config::Config::effective(&path, None).unwrap();
    let drafts = grackle_source::config::Config::effective(&path, Some("drafts")).unwrap();
    assert!(
        !plain.contains("# profile"),
        "without a profile there is no profile class"
    );

    assert!(plain.contains(r#"where = "!draft && !hidden""#));
    assert!(drafts.contains(r#"where = "!hidden""#));
    let line = drafts
        .lines()
        .find(|l| l.starts_with("[views.published]"))
        .expect("the projected set");
    assert!(line.contains("# profile drafts, whole"), "{line}");
    let block: Vec<&str> = drafts
        .lines()
        .skip_while(|l| !l.starts_with("[views.published]"))
        .skip(1)
        .take_while(|l| !l.starts_with('['))
        .collect();
    for key in ["from = ", "order_by = "] {
        let line = block
            .iter()
            .find(|l| l.trim_start().starts_with(key))
            .unwrap_or_else(|| panic!("{key} in [views.published]"));
        assert!(
            !line.contains('#'),
            "a definition's keys carry no provenance comment: {line}"
        );
    }
    let untouched = |text: &str| -> Vec<String> {
        text.lines()
            .filter(|l| l.starts_with("url = ") || l.starts_with("[markers."))
            .map(str::to_string)
            .collect()
    };
    assert_eq!(
        untouched(&plain),
        untouched(&drafts),
        "the overlay wrote none of these, so their provenance is unmoved"
    );
    assert!(untouched(&plain)
        .iter()
        .any(|l| l.contains("# site over base")));
    assert!(
        drafts.contains("# base"),
        "the base rung survives the overlay"
    );
    let legend = "#   # profile drafts  the profile's overlay";
    assert!(drafts.contains(legend), "the legend names the class");
    assert!(!plain.contains(legend), "and only when there is one");

    assert!(drafts.contains("[profiles.drafts.force]"));
    assert!(drafts.contains("[profiles.drafts.force] is NOT part of that overlay"));

    toml::from_str::<toml::Value>(&drafts).expect("the projected config parses back");
}
