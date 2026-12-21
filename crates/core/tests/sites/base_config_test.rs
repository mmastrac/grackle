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
