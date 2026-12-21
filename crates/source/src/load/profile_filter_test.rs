use super::*;

fn site(who: &str, files: &[(&str, &str)]) -> PathBuf {
    grackle_testkit::site("profile", who, files)
}

fn files(filter: &str) -> Vec<(String, String)> {
    vec![
        (
            "grackle.toml".to_string(),
            format!(
                r#"
[site]
url = "https://example.com"
title = "T"
author = "A"

[[collections]]
name = "entries"
source = "."

  [[collections.rules]]
  match = {{ pattern = "**/*.md", front_matter = true }}
  route = "/{{stem}}/"

[views.published]
from = "entries"

[profiles.p.views.published]
from = "entries"
where = "{filter}"
"#
            ),
        ),
        (
            "notes/.schema.toml".to_string(),
            "cover = { type = \"bool\" }\n".to_string(),
        ),
        (
            "notes/one.md".to_string(),
            "---\ntitle: One\ncover: true\n---\n\nProse.\n".to_string(),
        ),
    ]
}

fn load_with_profile(who: &str, filter: &str) -> Result<()> {
    let owned = files(filter);
    let refs: Vec<(&str, &str)> = owned
        .iter()
        .map(|(a, b)| (a.as_str(), b.as_str()))
        .collect();
    let dir = site(who, &refs);
    let cfg = Config::load_profile(&dir.join("grackle.toml"), Some("p"))?;
    load(&cfg)?;
    Ok(())
}

#[test]
fn a_profile_where_may_name_a_positional_declaration() {
    load_with_profile("positional", "!cover").expect("`cover` is declared by notes/.schema.toml");
}

#[test]
fn a_profile_where_naming_nothing_still_fails_the_load() {
    let e = load_with_profile("typo", "!cvoer").expect_err("`cvoer` is nobody's field");
    let e = format!("{e:#}");
    assert!(e.contains("unknown field `cvoer`"), "{e}");
    assert!(e.contains("did you mean `cover`?"), "{e}");
    assert!(
        e.contains("profile p replaced view published's `where`"),
        "names the profile: {e}"
    );
}
