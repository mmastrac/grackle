use super::*;

#[test]
fn the_fence_classifies_every_top_level_key() {
    let shape = Config::shape();
    let keys: Vec<&str> = shape.fields().iter().map(|(k, _)| *k).collect();
    for k in &keys {
        let projectable = PROJECTABLE.contains(k);
        assert!(
            projectable != NOT_PROJECTABLE.contains(k),
            "{k} is on both sides of the fence, or on neither"
        );
    }
    for k in PROJECTABLE.iter().chain(NOT_PROJECTABLE) {
        assert!(
            keys.contains(k),
            "the fence names {k}, which is no config key"
        );
    }
    assert!(!keys.contains(&FORCE));
}

const BASE_LEANING: &str = "root = \".\"\n[site]\nurl = \"u\"\n";

#[test]
fn a_genuine_error_in_the_sites_own_text_keeps_its_span() {
    let e = Config::from_toml(&format!("{BASE_LEANING}nope = 1\n"))
        .expect_err("`nope` is not a `[site]` key")
        .to_string();
    assert!(e.contains("unknown field `nope`"), "{e}");
    assert!(e.contains("line 4"), "the span is the point: {e}");
}

#[test]
fn printing_the_merged_config_loses_nothing() {
    for site in [
        "",
        "[site]\ntitle = \"Mine\"\n",
        "extends = \"none\"\n[site]\nurl=\"u\"\ntitle=\"t\"\nauthor=\"a\"\n",
        "root = \"..\"\n[site]\nurl=\"u\"\ntitle=\"t\"\nauthor=\"a\"\n\
             [[collections]]\nname = \"posts\"\nsource = \"_posts\"\n\
             [collections.schema]\ncover = { type = \"image\" }\n\
             [[collections.rules]]\nmatch = \"**\"\ndefaults = { layout = \"post\" }\n\
             [collections.relations.related]\nfrom = \"published\"\nlimit = 3\n\
             [axes.locale]\nvalues = [\"en\", \"fr\"]\nfield = \"locale\"\n\
             [html.head.meta]\n\"apple-title\" = 'site.title'\n\
             [i18n.strings]\nhome = { en = \"Home\", fr = \"Accueil\" }\n\
             [records.course.dinner]\nname = { en = \"Dinner\", fr = \"Dîner\" }\n\
             [widgets]\nnote = \"<aside>{body}</aside>\"\n",
    ] {
        let printed = Config::effective_toml(site, "test", None).expect("prints");
        let back: toml::Value = toml::from_str(&printed)
            .unwrap_or_else(|e| panic!("the printed config is not TOML: {e}\n{printed}"));

        let value: toml::Value = toml::from_str(site).unwrap();
        let mut want = match Config::extends_of(&value).unwrap() {
            true => merge_base(value).unwrap(),
            false => value,
        };
        let t = want.as_table_mut().unwrap();
        for (k, v) in engine_defaults() {
            if !t.contains_key(k) {
                t.insert(k.to_string(), v);
            }
        }
        assert_eq!(back, want, "printed:\n{printed}");
    }
}
