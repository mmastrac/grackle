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
    let cfg = grackle_config::Config::load(&dir.join("grackle.toml")).expect("the config loads");
    let db = grackle_source::load(&cfg).expect("the site loads");
    let out = grackle_core::pipeline::render_site(&cfg, &db).expect("the site renders");
    let _ = std::fs::remove_dir_all(dir.join("_cache"));
    out
}

const CHROME: &str = "<header><a data-slot=\"site_title\" href=\"/\"></a>\
                      <nav data-slot=\"nav\"></nav></header>\
                      <main data-slot=\"content\"></main>\
                      <footer><p data-slot=\"copyright\"></p></footer>";

#[test]
fn head_style_moves() {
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
fn orphaned_tokens_warn() {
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

#[test]
fn widget_heads_reach_pages() {
    let config = "[site]\nurl = \"https://example.com\"\ntitle = \"T\"\nauthor = \"A\"\n\
         [widgets.w]\ntemplate = \"<b>{body}</b>\"\n\
         head = \"<script src=/w.js></script>\"\n";
    let page = "---\ntitle: P\n---\n{% w %}hi{% endw %}\n";
    let landing = format!("{page}\n{{% view home %}}\n");
    let files = [
        ("grackle.toml", config),
        ("index.md", landing.as_str()),
        ("about.md", page),
        ("plain.html", page),
        ("_posts/2020-01-01-hello.md", "Hello.\n"),
    ];
    let out = render(&support::site("io-heads", "widget", &files));
    for url in ["/", "/about/", "/plain/"] {
        assert!(text(&out, url).contains("/w.js"), "{url} lacks the script");
    }
}

#[test]
fn front_matter_applies() {
    let config = "[site]\nurl = \"https://example.com\"\ntitle = \"T\"\nauthor = \"A\"\n";
    let home = "---\ntitle: H\ndescription: About.\nnoindex: true\n---\n{% view home %}\n";
    let files = [
        ("grackle.toml", config),
        ("index.md", home),
        ("_posts/2020-01-01-raw.md", "---\nshell: raw\n---\nHello.\n"),
    ];
    let out = render(&support::site("io-root", "front-matter", &files));
    let landing = text(&out, "/");
    assert!(landing.contains(r#"name="robots" content="noindex,follow""#));
    assert!(landing.contains(r#"name="description" content="About.""#));
    assert_eq!(text(&out, "/blog/2020/01/01/raw/").trim(), "<p>Hello.</p>");
}

#[test]
fn page_url_per_member() {
    let config = r#"
[site]
url = "https://example.com"
title = "T"
author = "A"
[axes.look]
values = ["plain", "fancy"]
field = "look"
[html.body.attribute]
data-canonical = "url"
data-page = "page_url"
[[collections]]
name = "pages"
source = "."
[[collections.rules]]
match = "twin.md"
route = "/{look}/twin/"
"#;
    let files = [
        ("grackle.toml", config),
        ("twin.md", "---\ntitle: Twin\n---\nHi.\n"),
    ];
    let out = render(&support::site("io-root", "page-url", &files));
    for look in ["plain", "fancy"] {
        let page = text(&out, &format!("/{look}/twin/"));
        assert!(page.contains(r#"data-canonical="https://example.com/plain/twin/""#));
        let own = format!(r#"data-page="https://example.com/{look}/twin/""#);
        assert!(page.contains(&own), "{look} names another page");
    }
}
