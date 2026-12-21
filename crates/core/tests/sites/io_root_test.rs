use std::path::{Path, PathBuf};

use crate::support;
use crate::support::{render, text};

fn site(who: &str, root_html: &str) -> PathBuf {
    site_with(who, root_html, &[])
}

fn site_with(who: &str, root_html: &str, extra: &[(&str, &str)]) -> PathBuf {
    let files: Vec<(&str, &str)> = [
        (
            "grackle.toml",
            "[site]\nurl = \"https://example.com\"\ntitle = \"T\"\nauthor = \"A\"\n\
             theme = \"mine\"\n",
        ),
        (
            "_posts/2020-01-01-hello.md",
            "---\ntitle: Hello\n---\n\nProse.\n",
        ),
        ("themes/mine/root.html", root_html),
        (".slots/copyright.md", "Copyright the tree.\n"),
    ]
    .iter()
    .chain(extra)
    .copied()
    .collect();
    support::site("io-root", who, &files)
}

fn render_stats(
    dir: &Path,
) -> (
    grackle_core::pipeline::SiteOutput,
    grackle_core::pipeline::Stats,
) {
    let cfg =
        grackle_source::config::Config::load(&dir.join("grackle.toml")).expect("the config loads");
    let mut db = grackle_source::load(&cfg).expect("the site loads");
    let out = grackle_core::pipeline::render_site(&cfg, &mut db).expect("the site renders");
    let _ = std::fs::remove_dir_all(dir.join("_cache"));
    out
}

const CHROME: &str = "<header><a data-slot=\"site_title\" href=\"/\"></a>\
                      <nav data-slot=\"nav\"></nav></header>\
                      <main data-slot=\"content\"></main>\
                      <footer><p data-slot=\"copyright\"></p></footer>";

#[test]
fn a_head_style_lands_in_the_css_and_not_in_the_head() {
    let out = render(&site(
        "style",
        &format!(
            "<head><style>:root {{ --accent: rebeccapurple; }}</style></head>\
             <body>{CHROME}</body>"
        ),
    ));
    let html = text(&out, "/blog/2020/01/01/hello/");
    assert!(!html.contains("rebeccapurple"), "{html}");
    assert!(
        !html.contains("<style"),
        "the head carries no styles: {html}"
    );
    assert_eq!(
        html.matches("rel='stylesheet'").count(),
        1,
        "exactly one stylesheet link: {html}"
    );
    assert!(html.contains("/css/mine.css"), "{html}");

    let css = text(&out, "/css/mine.css");
    let at = css.find("rebeccapurple").unwrap_or_else(|| panic!("{css}"));
    let theme_layer = css
        .find("@layer theme.mine {")
        .unwrap_or_else(|| panic!("the sheet opens the theme's sub-layer: {css}"));
    let base_layer = css
        .find("@layer base {")
        .unwrap_or_else(|| panic!("the sheet opens a base layer: {css}"));
    assert!(base_layer < theme_layer && theme_layer < at, "{css}");
    assert!(css.contains("border-left"), "the skins still ship: {css}");
}

#[test]
fn the_orphaned_tokens_warning_asks_the_whole_theme() {
    const TOKENS: (&str, &str) = ("themes/mine/_tokens.scss", ":root { --edge: peru; }\n");
    const SHEET: (&str, &str) = ("themes/mine/theme.scss", "main { color: teal; }\n");

    let (out, stats) = render_stats(&site_with("tokens-only", CHROME, &[TOKENS]));
    assert!(
        stats.css_warnings.is_empty(),
        "the tokens are the sheet: {:?}",
        stats.css_warnings
    );
    assert!(
        text(&out, "/css/mine.css").contains("--edge: peru"),
        "and they reach it"
    );

    let (out, stats) = render_stats(&site_with(
        "tokens-in-head",
        &format!(
            "<head><style>@import \"tokens\";\n\
             main {{ color: var(--edge); }}</style></head><body>{CHROME}</body>"
        ),
        &[TOKENS, SHEET],
    ));
    assert!(
        stats.css_warnings.is_empty(),
        "the root's head imports them: {:?}",
        stats.css_warnings
    );
    assert!(
        text(&out, "/css/mine.css").contains("--edge: peru"),
        "and they reach the sheet through it"
    );

    let (out, stats) = render_stats(&site_with("tokens-orphan", CHROME, &[TOKENS, SHEET]));
    assert_eq!(stats.css_warnings.len(), 1, "{:?}", stats.css_warnings);
    assert!(
        stats.css_warnings[0].contains("themes/mine"),
        "it names the theme: {:?}",
        stats.css_warnings
    );
    assert!(
        stats.css_warnings[0].contains("_tokens.scss that nothing imports"),
        "{:?}",
        stats.css_warnings
    );
    assert!(
        !text(&out, "/css/mine.css").contains("--edge"),
        "the palette reaches no sheet"
    );
}
