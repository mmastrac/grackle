//! A `[schema]` `default =` checked through a full load and render.
//! `apply_schema_defaults` has unit tests of its own. Only a load shows that
//! `walk_site` calls it.

use std::path::{Path, PathBuf};

mod support;

// `description` feeds `[html.head.meta]`, and `eval_metas` drops a tag whose
// value is empty, so the rendered head shows which value won. `shell` is
// declared because a rule defaults it.
const HEAD: &str = "extends = \"none\"\n\
     [site]\nurl = \"https://example.com\"\ntitle = \"T\"\nauthor = \"A\"\n\n\
     [schema]\n\
     shell = { type = \"string\" }\n\
     description = { type = \"string\", default = \"fallback blurb\" }\n\n\
     [html.head.meta]\ndescription = 'description'\n\n\
     [[collections]]\nname = \"entries\"\nsource = \".\"\n\n\
     [[collections.rules]]\n\
     match = { pattern = \"**/*\", front_matter = true }\nroute = \"/{path}\"\n\
     defaults = { shell = \"html\" }\n";

fn site(who: &str, files: &[(&str, &str)]) -> PathBuf {
    let mut all: Vec<(&str, &str)> = vec![("grackle.toml", HEAD)];
    all.extend_from_slice(files);
    support::site("io-defaults", who, &all)
}

fn build(dir: &Path) -> std::collections::BTreeMap<String, String> {
    support::render(dir)
        .into_iter()
        .map(|(u, b)| (u, String::from_utf8_lossy(&b).into_owned()))
        .collect()
}

#[test]
fn a_default_fills_a_silent_row() {
    let dir = site(
        "silent",
        &[("quiet.md", "---\ntitle: Quiet\n---\n\nBody.\n")],
    );
    let out = build(&dir);
    let html = &out["/quiet.md"];
    assert!(
        html.contains(r#"<meta name="description" content="fallback blurb">"#),
        "the default reached the head:\n{html}"
    );
}

#[test]
fn front_matter_beats_the_default() {
    let dir = site(
        "spoken",
        &[(
            "loud.md",
            "---\ntitle: Loud\ndescription: its own words\n---\n\nBody.\n",
        )],
    );
    let out = build(&dir);
    let html = &out["/loud.md"];
    assert!(
        html.contains(r#"<meta name="description" content="its own words">"#),
        "front matter won:\n{html}"
    );
    assert!(
        !html.contains("fallback blurb"),
        "the default did not also leak in:\n{html}"
    );
}
