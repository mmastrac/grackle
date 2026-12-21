use super::*;
use crate::pipeline::types::Stats;

fn compile_as(who: &str, files: &[(&str, &str)]) -> String {
    let dir = std::env::temp_dir().join(format!("grackle-css-pass-{who}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for (name, body) in files {
        std::fs::write(dir.join(name), body).unwrap();
    }
    let mut stats = Stats::default();
    let members = [CssMember {
        name: "t",
        dir: &dir,
        head_style: "",
    }];
    let bytes = css_pass(&members, "", None, &mut stats).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    String::from_utf8(bytes).unwrap()
}

#[test]
fn every_theme_keeps_the_heading_ladder() {
    for files in [
        vec![("theme.scss", ".x { color: var(--fg); }")],
        vec![("_tokens.scss", ":root { --measure: 33rem; }")],
        vec![],
    ] {
        let css = compile_as(&format!("ladder-{}", files.len()), &files);
        assert!(
            css.contains("text-wrap: balance"),
            "a theme cannot lose the ladder by accident: {css}"
        );
    }
}

#[test]
fn positional_style_scopes_and_refuses_scoped_root() {
    use std::path::PathBuf;
    let dir = std::env::temp_dir().join("grackle-css-positional");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("code/legacy")).unwrap();
    std::fs::write(dir.join(".style.scss"), ":root { --accent: red; }").unwrap();
    std::fs::write(dir.join("code/.style.scss"), ".gh { color: blue; }").unwrap();
    std::fs::write(dir.join("code/legacy/.style.scss"), ".gh { color: green; }").unwrap();
    let dirs: Vec<PathBuf> = vec!["".into(), "code".into(), "code/legacy".into()];

    let mut stats = Stats::default();
    let css = site_overlay(&dir, &dirs, &mut stats).unwrap();
    assert!(stats.css_errors.is_empty(), "{:?}", stats.css_errors);
    assert!(css.contains(":root"), "{css}");
    assert!(css.contains("[data-scope~=code] .gh"), "{css}");
    assert!(css.contains("[data-scope~=\"code/legacy\"] .gh"), "{css}");
    assert!(
        css.find("~=code]").unwrap() < css.find("~=\"code/legacy\"]").unwrap(),
        "outermost first: {css}"
    );

    std::fs::write(dir.join("code/.style.scss"), ":root { --x: 1; }").unwrap();
    let mut stats = Stats::default();
    let css = site_overlay(&dir, &dirs, &mut stats).unwrap_or_default();
    assert_eq!(stats.css_errors.len(), 1, "{:?}", stats.css_errors);
    assert!(
        stats.css_errors[0].contains("never applies"),
        "{:?}",
        stats.css_errors
    );
    assert!(!css.contains("--x"), "the dead block must not ship: {css}");
    let _ = std::fs::remove_dir_all(&dir);
}
