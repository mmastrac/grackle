//! Tests for the base config.
//!
//! `examples/raw` is the base config spelled out under `extends = "none"`.
//! `examples/minimal` is an empty file over the same content tree. If the two
//! stop agreeing, either the compiled base changed without its printed copy, or
//! the merge does not do what the printed copy says. Neither failure is visible
//! by inspection, since a site never sees the base.

use std::path::{Path, PathBuf};

fn examples() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples")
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

/// Checks URLs rather than a count, so one route that stops materializing
/// fails the test.
#[test]
fn zero_lines_of_config_is_a_whole_site() {
    let u = urls(&examples().join("minimal/grackle.toml"));
    for want in [
        "/",                       // the homepage listing
        "/about/",                 // a page, pretty URL
        "/blog/",                  // the archive
        "/blog/2026/01/01/hello/", // a post
        "/atom.xml",               // the feed
        "/sitemap.xml",            // the sitemap
    ] {
        assert!(u.iter().any(|x| x == want), "{want} missing from {u:?}");
    }
}

/// The base never adds a URL for content that does not exist: a site with no
/// `_posts/` gets no `/blog/` and no feed.
#[test]
fn an_inherited_route_with_nothing_to_show_does_not_materialize() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("no-posts");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("grackle.toml"), "").unwrap();
    std::fs::write(dir.join("about.md"), "---\ntitle: About\n---\n\nHello.\n").unwrap();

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

/// `base.toml` declares `draft`, so a site inheriting the base can filter on
/// it. Under `extends = "none"` a site that never declared it cannot, and the
/// load error names the field.
#[test]
fn the_flag_family_is_the_sites_vocabulary_not_the_engines() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("no-flags");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("about.md"), "---\ntitle: About\n---\n\nHi.\n").unwrap();

    let with_base = "[views.s]\nfrom = \"pages\"\nwhere = \"!draft\"\n";
    std::fs::write(dir.join("grackle.toml"), with_base).unwrap();
    urls(&dir.join("grackle.toml")); // inherits [schema]; parses.

    // A second directory, with no content: the filter is type-checked at load
    // whether or not any row exists.
    let bare = Path::new(env!("CARGO_TARGET_TMPDIR")).join("no-flags-bare");
    std::fs::create_dir_all(&bare).unwrap();
    let alone = format!(
        "extends = \"none\"\n[site]\nurl = \"u\"\ntitle = \"t\"\nauthor = \"a\"\n\
         [[collections]]\nname = \"pages\"\nsource = \".\"\n\
         [[collections.rules]]\nmatch = \"**/*\"\nroute = \"/{{path}}\"\n{with_base}"
    );
    std::fs::write(bare.join("grackle.toml"), &alone).unwrap();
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

// ------------------------------------------------------ `config --effective`
//
// No reference file: `examples/raw` is already the printed base, and a
// generated second copy would need re-blessing on every `base.toml` edit. The
// tests below assert what such a file would be consulted for, and none of it
// churns: the output is TOML, and the two example sites with an absolute
// answer about provenance give it.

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

/// Every line of the empty site's effective config is labelled `base`, except
/// the keys neither file writes, which are labelled `default`. Fails if the
/// merge starts attributing the base's own values to the site.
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

/// Every field with an engine default appears in minimal's effective config.
///
/// `engine_defaults()` is the one hand-maintained list in `--effective`, and a
/// new defaulted field has to be added to it by hand. Deleting an entry from
/// that list once passed the whole suite: a defaulted field missing from it
/// prints nowhere, and minimal is the site where nowhere is the whole output.
#[test]
fn every_defaulted_scalar_is_printed() {
    let defaulted = defaulted_scalars();
    assert!(
        defaulted.len() >= 2,
        "the extraction found almost nothing. Has `Config` moved? {defaulted:?}"
    );
    let path = examples().join("minimal/grackle.toml");
    let printed = grackle_source::config::Config::effective(&path, None).unwrap();
    // A key of `Config`'s own appears before the first table header.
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

/// The defaulted set, read off `Config`'s own text rather than restated here.
///
/// `#[serde(default = "...")]` names a function that returns a value, which is
/// what `engine_defaults()` must call. A plain `#[serde(default)]` is an empty
/// container such as `[sets]`, with no value to print, so an effective config
/// leaves it out.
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
            // The one-line spelling `#[serde(default = "f", rename = "n")]`
            // arms the extraction here, so it must arm the refusal here too.
            // The `else if` below never sees it.
            renamed |= line.contains("rename");
        } else if line.starts_with("#[serde(") && line.contains("rename") {
            renamed = true;
        } else if line.is_empty() || line.starts_with("//") || line.starts_with('#') {
            // Doc comments and the other attributes say nothing about defaults.
        } else {
            // A field declaration: `pub name: Type,`.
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

/// A synthetic `Config` whose one field carries `attrs`, so the extractor's
/// arms can be exercised without those lines existing in the real `Config`.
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

/// The `if` arm watching for `default` skips the `else if` watching for
/// `rename`, so without the refusal a renamed field is collected under its
/// Rust name and then reported missing from a config that prints its TOML name.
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

/// `examples/raw` inherits nothing, so no line of its effective config may be
/// attributed to the base.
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

/// The preamble claimed a projection without checking there was one, so
/// `--effective --profile nosuch` explained the effect of a profile that does
/// not exist, while `build --profile nosuch` refuses the same name outright.
///
/// The config still prints, deliberately. The merge is what was asked for and
/// a name that names nothing does not change it; only the projection is gone.
#[test]
fn an_unknown_profile_is_named_in_the_effective_preamble() {
    // field-notes declares a `drafts` profile.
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

    // The declared one is projected, and says so.
    let ok = grackle_source::config::Config::effective(&path, Some("drafts")).unwrap();
    assert!(ok.contains("Projected through profile \"drafts\""));
    assert!(!ok.contains("names no profile"));
}

/// `--effective --profile NAME` prints the projected config. The overlay is
/// one more writer in the same traced merge, so a key the profile wrote reads
/// `# profile NAME` just as a key the site wrote reads `# site`. One traversal
/// covers both, so the provenance cannot disagree with the projection.
///
/// A set is a definition, so the provenance comment sits on its header and its
/// keys carry none. A site inherits a whole set, which is why the drafts
/// profile restates `published` in full.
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
    // A key the overlay did not write keeps the provenance the merge below
    // gave it.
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

    // Rung 0 prints under `[profiles]`, where it is written.
    assert!(drafts.contains("[profiles.drafts.force]"));
    assert!(drafts.contains("[profiles.drafts.force] is NOT part of that overlay"));

    toml::from_str::<toml::Value>(&drafts).expect("the projected config parses back");
}
