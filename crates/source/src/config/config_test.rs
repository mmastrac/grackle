use super::*;
use crate::shape::Law;

fn serde_keys<T: serde::de::DeserializeOwned>() -> Vec<String> {
    let e = toml::from_str::<T>("no_such_key = 1")
        .err()
        .expect("deny_unknown_fields should reject an invented key")
        .to_string();
    let listed = e
        .split_once("expected ")
        .expect("the error names the fields it knows")
        .1
        .lines()
        .next()
        .expect("the list is on one line");
    let mut keys: Vec<String> = listed
        .split('`')
        .skip(1)
        .step_by(2)
        .map(str::to_string)
        .collect();
    keys.sort();
    assert!(!keys.is_empty(), "no fields parsed out of: {e}");
    keys
}

#[test]
fn the_shape_covers_the_config_surface() {
    for (what, shape, serde) in [
        ("Config", Config::shape(), serde_keys::<Config>()),
        (
            "Collection",
            Collection::shape(),
            serde_keys::<Collection>(),
        ),
        ("Site", Site::shape(), serde_keys::<Site>()),
        ("HtmlCfg", HtmlCfg::shape(), serde_keys::<HtmlCfg>()),
        ("HeadCfg", HeadCfg::shape(), serde_keys::<HeadCfg>()),
        ("AttrCfg", AttrCfg::shape(), serde_keys::<AttrCfg>()),
        ("I18nCfg", I18nCfg::shape(), serde_keys::<I18nCfg>()),
        ("LinksCfg", LinksCfg::shape(), serde_keys::<LinksCfg>()),
    ] {
        let mut named: Vec<String> = shape.fields().iter().map(|(k, _)| k.to_string()).collect();
        named.sort();
        assert_eq!(named, serde, "{what}'s shape and its serde keys drifted");
    }
}

#[test]
fn merge_depths_fall_out_of_the_types() {
    let law = |key: &str| law_of(&Config::shape(), key);
    let collection_law = |key: &str| law_of(&Collection::shape(), key);
    assert_eq!(law("site"), Law::Descend(1));
    assert_eq!(law("axes"), Law::Descend(1));
    assert_eq!(law("links"), Law::Descend(1));
    assert_eq!(law("schema"), Law::Descend(2));
    assert_eq!(law("records"), Law::Descend(2));
    assert_eq!(law("i18n"), Law::Descend(2));
    assert_eq!(law("html"), Law::Descend(3));
    assert_eq!(law("markers"), Law::Descend(1));
    assert_eq!(law("extends"), Law::Atom);
    assert_eq!(law("collections"), Law::Collections);
    assert_eq!(collection_law("rules"), Law::Prepend);
    assert_eq!(
        collection_law("relations"),
        Law::Descend(1),
        "a named relation is a definition"
    );
}
