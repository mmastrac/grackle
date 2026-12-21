use super::*;

fn site(who: &str, files: &[(&str, &str)]) -> PathBuf {
    grackle_testkit::site("load-warning", who, files)
}

fn warnings(dir: &Path) -> Vec<String> {
    let cfg = Config::load(&dir.join("grackle.toml")).expect("the test site should load");
    load(&cfg).expect("the test site should build").warnings
}

const PAGE: &str = "---\ntitle: About\n---\n\nProse.\n";

#[test]
fn a_site_declared_rule_that_matches_nothing_warns() {
    let dir = site(
        "unmatched",
        &[
            (
                "grackle.toml",
                r#"
[site]
url = "https://example.com"
title = "T"
author = "A"

[[collections]]
name = "entries"
source = "."

  [[collections.rules]]
  match = "photos/**"
  route = "/pics/{path}"

  [[collections.rules]]
  match = { pattern = "**/*.md", front_matter = true }
  route = "/{stem}/"
"#,
            ),
            ("about.md", PAGE),
        ],
    );
    let w = warnings(&dir);
    assert_eq!(w.len(), 1, "one dead rule, and only one: {w:?}");
    assert!(w[0].contains("entries"), "names the collection: {w:?}");
    assert!(w[0].contains(r#""photos/**""#), "names the glob: {w:?}");
}
