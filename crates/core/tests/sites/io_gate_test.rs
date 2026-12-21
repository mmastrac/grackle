use std::path::PathBuf;

use crate::support;

const HEAD: &str = "extends = \"none\"\n\
     [site]\nurl = \"https://example.com\"\ntitle = \"T\"\nauthor = \"A\"\n\n\
     [schema]\nshell = { type = \"string\" }\n\n\
     [html.head.property]\n\"og:title\" = 'title'\n\n\
     [[collections]]\nname = \"entries\"\nsource = \".\"\n";

fn site(who: &str, config: &str, files: &[(&str, &str)]) -> PathBuf {
    let mut all: Vec<(&str, &str)> = vec![("grackle.toml", config)];
    all.extend_from_slice(files);
    support::site("io-gate", who, &all)
}

#[test]
fn an_unclosed_fence_is_refused() {
    let dir = site(
        "unclosed",
        &format!(
            "{HEAD}\n  [[collections.rules]]\n  match = \"**/*.md\"\n  \
             route = \"/{{stem}}/\"\n"
        ),
        &[("note.md", "---\ntitle: X\n\nBody with no closing fence.\n")],
    );
    let e = support::load_err(&dir);
    assert!(e.contains("note.md"), "{e}");
    assert!(e.contains("no later line closes"), "{e}");
    let _ = std::fs::remove_dir_all(&dir);
}
