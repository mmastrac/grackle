use super::*;

fn site(who: &str, files: &[(&str, &str)]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("grackle-load-warning-{who}"));
    let _ = std::fs::remove_dir_all(&dir);
    for (rel, body) in files {
        let p = dir.join(rel);
        std::fs::create_dir_all(p.parent().expect("a file has a directory")).unwrap();
        std::fs::write(&p, body).unwrap();
    }
    dir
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

#[test]
fn an_inherited_rule_governing_nothing_says_nothing() {
    let dir = site(
        "inherited",
        &[
            (
                "grackle.toml",
                "[site]\nurl = \"https://example.com\"\ntitle = \"T\"\nauthor = \"A\"\n",
            ),
            ("about.md", PAGE),
        ],
    );
    assert_eq!(warnings(&dir), Vec::<String>::new());
}

#[test]
fn a_collection_with_no_rows_reports_nothing() {
    let dir = site(
        "no-rows",
        &[
            (
                "grackle.toml",
                r#"
extends = "none"
[site]
url = "https://example.com"
title = "T"
author = "A"

[[collections]]
name = "objects"

  [[collections.rules]]
  match = "covers/**/*.{png,jpg}"
  route = "/covers/{path}"

  [[collections.rules]]
  match = "art/**/*.{png,jpg}"
  route = "/art/{path}"

  [[collections.rules]]
  match = "**/*.{png,jpg}"
  route = "/{path}"

[[collections]]
name = "entries"
source = "."

  [[collections.rules]]
  match = "**/*"
  route = "/{path}"
"#,
            ),
            ("about.md", PAGE),
        ],
    );
    assert_eq!(warnings(&dir), Vec::<String>::new());
}

#[test]
fn a_rule_shadowed_for_the_route_is_not_dead() {
    let dir = site(
        "shadowed",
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
  match = { pattern = "**/*.md", front_matter = true }
  route = "/{stem}/"

  # Never wins the route — it is partial — but it fills a default, which
  # is governing.
  [[collections.rules]]
  partial = true
  match = "**/*.md"
  defaults = { hidden = true }
"#,
            ),
            ("about.md", PAGE),
        ],
    );
    assert_eq!(warnings(&dir), Vec::<String>::new());
}

#[test]
fn a_sourced_scope_offered_files_and_claiming_none_warns() {
    let dir = site(
        "empty-source",
        &[
            ("grackle.toml", TYPO_CONFIG),
            (
                "_posts/2020-01-01-hello.md",
                "---\ntitle: Hello\n---\n\nHi.\n",
            ),
            (
                "_posts/2020-02-02-again.md",
                "---\ntitle: Again\n---\n\nHi.\n",
            ),
            ("about.md", PAGE),
        ],
    );
    let w = warnings(&dir);
    assert_eq!(w.len(), 1, "one empty scope, and only one: {w:?}");
    assert!(w[0].contains("collection posts"), "names the scope: {w:?}");
    assert!(w[0].contains(r#""_posts""#), "names the source: {w:?}");
    assert!(w[0].contains("`**/*.markdwn`"), "names the globs: {w:?}");
    assert!(
        w[0].contains("2 files"),
        "says how many were offered: {w:?}"
    );
}

#[test]
fn an_absent_source_stays_silent() {
    let dir = site(
        "absent-source",
        &[("grackle.toml", TYPO_CONFIG), ("about.md", PAGE)],
    );
    assert_eq!(warnings(&dir), Vec::<String>::new());
}

#[test]
fn an_empty_present_source_stays_silent() {
    let dir = site(
        "empty-dir-source",
        &[("grackle.toml", TYPO_CONFIG), ("about.md", PAGE)],
    );
    std::fs::create_dir_all(dir.join("_posts")).unwrap();
    assert_eq!(warnings(&dir), Vec::<String>::new());
}

#[test]
fn a_claiming_scope_with_unclaimed_extras_stays_silent() {
    let dir = site(
        "unclaimed-extras",
        &[
            (
                "grackle.toml",
                r#"
extends = "none"
[site]
url = "https://example.com"
title = "T"
author = "A"

[[collections]]
name = "posts"
source = "_drafts"

  [[collections.rules]]
  match = "**/*.{md,markdown}"
  route = "/blog/{slug}/"

[[collections]]
name = "entries"
source = "."

  [[collections.rules]]
  match = "**/*"
  route = "/{path}"
"#,
            ),
            ("_drafts/caret/index.md", "---\ntitle: Caret\n---\n\nHi.\n"),
            ("_drafts/caret/sketch.rtf", "{\\rtf1}\n"),
            ("_drafts/caret/cursor.xcf", "gimp\n"),
            ("about.md", PAGE),
        ],
    );
    assert_eq!(warnings(&dir), Vec::<String>::new());
}

const TYPO_CONFIG: &str = r#"
extends = "none"
[site]
url = "https://example.com"
title = "T"
author = "A"

[[collections]]
name = "posts"
source = "_posts"

  [[collections.rules]]
  match = "**/*.markdwn"
  route = "/blog/{slug}/"

[[collections]]
name = "entries"
source = "."

  [[collections.rules]]
  match = "**/*"
  route = "/{path}"
"#;
