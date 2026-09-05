//! A theme's `root.html`: a bare body fragment, or a top-level `<head>` and
//! `<body>` pair. `binder::split_root` sends the head's `<style>` to the
//! theme's CSS layer and makes the body the `root` fragment. The head half
//! is only observable in the built sheet, which is why these build a site.

use std::path::{Path, PathBuf};

mod support;

fn site(who: &str, root_html: &str) -> PathBuf {
    site_with(who, root_html, &[])
}

fn site_with(who: &str, root_html: &str, extra: &[(&str, &str)]) -> PathBuf {
    let mut files = vec![
        (
            "grackle.toml".to_string(),
            "[site]\nurl = \"https://example.com\"\ntitle = \"T\"\nauthor = \"A\"\n\
             theme = \"mine\"\n"
                .to_string(),
        ),
        (
            "_posts/2020-01-01-hello.md".to_string(),
            "---\ntitle: Hello\n---\n\nProse.\n".to_string(),
        ),
        ("themes/mine/root.html".to_string(), root_html.to_string()),
        // `copyright` has no default fill, and an unfilled slot drops its
        // element. The fill keeps the `<footer>` the assertions look for.
        (
            ".slots/copyright.md".to_string(),
            "Copyright the tree.\n".to_string(),
        ),
    ];
    files.extend(
        extra
            .iter()
            .map(|(rel, body)| (rel.to_string(), body.to_string())),
    );
    let refs: Vec<(&str, &str)> = files
        .iter()
        .map(|(r, b)| (r.as_str(), b.as_str()))
        .collect();
    support::site("io-root", who, &refs)
}

fn render(dir: &Path) -> grackle_core::build::SiteOutput {
    render_stats(dir).0
}

fn render_stats(dir: &Path) -> (grackle_core::build::SiteOutput, grackle_core::build::Stats) {
    let cfg =
        grackle_core::config::Config::load(&dir.join("grackle.toml")).expect("the config loads");
    let mut db = grackle_source::load(&cfg).expect("the site loads");
    let out = grackle_core::build::render_site(&cfg, &mut db).expect("the site renders");
    let _ = std::fs::remove_dir_all(dir.join("_cache"));
    out
}

fn fails(dir: &Path) -> String {
    let cfg =
        grackle_core::config::Config::load(&dir.join("grackle.toml")).expect("the config loads");
    let mut db = grackle_source::load(&cfg).expect("the site loads");
    let e = grackle_core::build::render_site(&cfg, &mut db)
        .map(|_| ())
        .expect_err("this root must not load");
    let _ = std::fs::remove_dir_all(dir.join("_cache"));
    format!("{e:#}")
}

fn page(out: &grackle_core::build::SiteOutput, route: &str) -> String {
    String::from_utf8(
        out.get(route)
            .unwrap_or_else(|| panic!("no route at {route} (routes: {:?})", out.keys()))
            .clone(),
    )
    .expect("the page is utf-8")
}

const CHROME: &str = "<header><a data-slot=\"site_title\" href=\"/\"></a>\
                      <nav data-slot=\"nav\"></nav></header>\
                      <main data-slot=\"content\"></main>\
                      <footer><p data-slot=\"copyright\"></p></footer>";

#[test]
fn the_body_wrapper_is_optional_and_inert() {
    let bare = render(&site("bare", CHROME));
    let wrapped = render(&site("wrapped", &format!("<body>{CHROME}</body>")));
    let url = "/blog/2020/01/01/hello/";
    assert_eq!(
        page(&bare, url),
        page(&wrapped, url),
        "a bare fragment is the body"
    );
    let html = page(&bare, url);
    assert!(
        html.contains("<footer><p data-slot=\"copyright\">Copyright the tree.</p></footer>"),
        "{html}"
    );
    assert!(
        html.contains("<html data-kind=\"root\" lang=\"en\">"),
        "{html}"
    );
}

#[test]
fn a_theme_head_may_hold_style_and_nothing_else() {
    let e = fails(&site(
        "fence",
        &format!(
            "<head>\n\t<meta name=\"theme-color\" content=\"#123456\">\n</head>\n\
             <body>{CHROME}</body>\n"
        ),
    ));
    assert!(e.contains("root.html:2"), "it names the file and line: {e}");
    assert!(e.contains("<meta>"), "it names the element: {e}");
    assert!(e.contains("<style> and nothing else"), "{e}");
    assert!(e.contains("The engine computes the head"), "{e}");

    for tag in [
        "<title>x</title>",
        "<link rel=\"stylesheet\" href=\"/x.css\">",
        "<script></script>",
    ] {
        let name = tag.split_once([' ', '>']).map(|(n, _)| n).unwrap_or(tag);
        let e = fails(&site(
            "fence-each",
            &format!("<head>{tag}</head><body>{CHROME}</body>"),
        ));
        assert!(e.contains(&format!("{name}>")), "{tag}: {e}");
    }
}

#[test]
fn a_head_style_lands_in_the_css_and_not_in_the_head() {
    let out = render(&site(
        "style",
        &format!(
            "<head><style>:root {{ --accent: rebeccapurple; }}</style></head>\
             <body>{CHROME}</body>"
        ),
    ));
    let html = page(&out, "/blog/2020/01/01/hello/");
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

    let css = page(&out, "/css/mine.css");
    let at = css.find("rebeccapurple").unwrap_or_else(|| panic!("{css}"));
    let theme_layer = css
        .find("@layer theme.mine {")
        .unwrap_or_else(|| panic!("the sheet opens the theme's sub-layer: {css}"));
    let base_layer = css
        .find("@layer base {")
        .unwrap_or_else(|| panic!("the sheet opens a base layer: {css}"));
    assert!(base_layer < theme_layer && theme_layer < at, "{css}");
    // `border-left` is from the base's `_skin.scss`, which `css_pass` adds only
    // when no member has a `theme.scss`.
    assert!(css.contains("border-left"), "the skins still ship: {css}");
}

#[test]
fn a_root_head_style_outranks_the_themes_own_sheet() {
    let out = render(&site_with(
        "order",
        &format!("<head><style>main {{ color: teal; }}</style></head><body>{CHROME}</body>"),
        &[("themes/mine/theme.scss", "main { color: peru; }\n")],
    ));
    let css = page(&out, "/css/mine.css");
    let scss = css
        .find("peru")
        .unwrap_or_else(|| panic!("theme.scss reaches the sheet: {css}"));
    let root = css
        .find("teal")
        .unwrap_or_else(|| panic!("the head style reaches the sheet: {css}"));
    assert!(scss < root, "the root's head style comes last: {css}");
    assert_eq!(css.matches("@layer theme.mine {").count(), 1, "{css}");
    let layer = css.find("@layer theme.mine {").expect("a theme sub-layer");
    assert!(layer < scss, "both are inside it: {css}");
}

/// `render_site` records the failure in `Stats::css_errors` and still returns
/// the output. `build` refuses on that list, so the assertion on it is the
/// refusal.
#[test]
fn a_head_style_is_scss_and_a_broken_one_refuses_to_publish() {
    let out = render(&site_with(
        "scss",
        &format!(
            "<head><style>@import \"tokens\";\n\
             main {{ color: var(--edge); a {{ color: teal; }} }}</style></head>\
             <body>{CHROME}</body>"
        ),
        &[("themes/mine/_tokens.scss", ":root { --edge: peru; }\n")],
    ));
    let css = page(&out, "/css/mine.css");
    assert!(css.contains("main a"), "nesting compiled: {css}");
    assert!(css.contains("--edge: peru"), "the partial resolved: {css}");

    let (out, stats) = render_stats(&site(
        "scss-broken",
        &format!("<head><style>@include nothing;</style></head><body>{CHROME}</body>"),
    ));
    assert_eq!(stats.css_errors.len(), 1, "{:?}", stats.css_errors);
    assert!(
        stats.css_errors[0].contains("root.html"),
        "it names the file the style came from: {:?}",
        stats.css_errors
    );
    assert!(
        !page(&out, "/css/mine.css").contains("@layer theme {"),
        "nothing half-compiled reached the layer"
    );
}

/// Guards a warning that fired for every shape below, because the check read
/// only the `theme.scss` compile's import list. The list pools the head
/// style's imports as well, and a tokens-only theme is exempt.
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
        page(&out, "/css/mine.css").contains("--edge: peru"),
        "and they reach it"
    );

    // `inline_imports` scans line by line. The `@import` must sit on its own
    // line, or the partial still resolves and the warning fires anyway.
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
        page(&out, "/css/mine.css").contains("--edge: peru"),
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
        !page(&out, "/css/mine.css").contains("--edge"),
        "the palette reaches no sheet"
    );
}

#[test]
fn a_head_only_root_inherits_the_base_chrome() {
    let out = render(&site(
        "head-only",
        "<head><style>a { color: red; }</style></head>",
    ));
    let html = page(&out, "/blog/2020/01/01/hello/");
    assert!(
        page(&out, "/css/mine.css").contains("color: red"),
        "the style lands in the sheet"
    );
    assert!(!html.contains("color: red"), "and not in the page: {html}");
    assert!(
        html.contains("<main data-frame id=\"content\" data-slot=\"content\">"),
        "{html}"
    );
    assert!(
        html.contains("<p data-slot=\"copyright\">Copyright the tree.</p>"),
        "{html}"
    );
}

#[test]
fn nothing_may_sit_beside_a_roots_head_and_body() {
    let e = fails(&site(
        "sibling",
        &format!("<body>{CHROME}</body>\n<footer>orphan</footer>\n"),
    ));
    assert!(
        e.contains("<footer> beside a theme root's <head>/<body>"),
        "{e}"
    );
    assert!(e.contains("Move it inside <body>"), "{e}");

    let e = fails(&site(
        "sibling-style",
        &format!("<head></head>\n<style>a {{ color: red; }}</style>\n<body>{CHROME}</body>"),
    ));
    assert!(
        e.contains("<style> beside a theme root's <head>/<body>"),
        "{e}"
    );
    assert!(
        e.contains("Move it inside <head>"),
        "a style's home is the head: {e}"
    );
}

#[test]
fn an_html_wrapper_is_refused_and_says_what_to_unwrap() {
    let skeleton = format!(
        "<html>\n<head>\n\t<title>My Theme</title>\n\
         \t<meta name=\"description\" content=\"themed\">\n</head>\n\
         <body>{CHROME}</body>\n</html>\n"
    );
    let e = fails(&site("wrapper", &skeleton));
    assert!(e.contains("root.html:1"), "it names the file and line: {e}");
    assert!(e.contains("<html> at the top of a theme root"), "{e}");
    assert!(e.contains("the engine writes the document skeleton"), "{e}");
    assert!(
        e.contains("Unwrap to a bare <head>/<body> pair"),
        "the message says which edit to make: {e}"
    );
    assert!(e.contains("would ship inside <body> on every page"), "{e}");
}

#[test]
fn a_doctype_in_a_theme_root_is_the_wrapper_mistake_too() {
    for (who, root) in [
        ("doctype-fragment", format!("<!DOCTYPE html>\n{CHROME}")),
        (
            "doctype-document",
            format!("<!doctype html>\n<head></head>\n<body>{CHROME}</body>\n"),
        ),
    ] {
        let e = fails(&site(who, &root));
        assert!(e.contains("root.html:1"), "{who}: {e}");
        assert!(
            e.contains("a doctype at the top of a theme root"),
            "{who}: {e}"
        );
        assert!(
            e.contains("Unwrap to a bare <head>/<body> pair"),
            "{who}: {e}"
        );
    }
}

/// Guards a `continue` that let authored text through with the whitespace
/// and comments, so the words vanished with no error.
#[test]
fn authored_text_beside_a_roots_head_and_body_is_an_error() {
    let e = fails(&site(
        "stray-text",
        &format!(
            "<head><style>a {{ color: red; }}</style></head>\n\
             Words the theme meant to say.\n\
             <body>{CHROME}</body>\n"
        ),
    ));
    assert!(
        e.contains("root.html:2"),
        "the line is the words' own, not the whitespace run's: {e}"
    );
    assert!(
        e.contains("text beside a theme root's <head>/<body>"),
        "{e}"
    );
    assert!(
        e.contains("`Words the theme meant to say.`"),
        "it quotes the dropped words: {e}"
    );
    assert!(e.contains("Move it inside <body>"), "{e}");
}

#[test]
fn a_fragment_root_may_still_hold_comments_and_styles() {
    let out = render(&site(
        "fragment-controls",
        &format!(
            "<!-- the theme's own note -->\n\n{CHROME}\n\
             <style>footer {{ color: teal; }}</style>\n"
        ),
    ));
    let html = page(&out, "/blog/2020/01/01/hello/");
    assert!(html.contains("<!-- the theme's own note -->"), "{html}");
    assert!(
        html.contains("<style>footer { color: teal; }</style>"),
        "{html}"
    );
    assert!(
        html.contains("<footer><p data-slot=\"copyright\">Copyright the tree.</p></footer>"),
        "the chrome still renders: {html}"
    );
    let body = html.split_once("<body>").expect("a body").1;
    assert!(body.contains("footer { color: teal; }"), "{html}");
}

/// Without the check, the file loads as a fragment of kind `shell` and fails
/// with "fragment names no layout kind `shell`", which points at a kind when
/// the fix is a rename.
#[test]
fn a_stale_shell_html_names_root_html() {
    let dir = site("stale", CHROME);
    std::fs::rename(
        dir.join("themes/mine/root.html"),
        dir.join("themes/mine/shell.html"),
    )
    .unwrap();
    let e = fails(&dir);
    assert!(e.contains("`shell.html` is `root.html` now"), "{e}");
    assert!(e.contains("themes/mine"), "it names the theme: {e}");
    assert!(
        e.contains("body chrome, unchanged"),
        "the fix is a rename: {e}"
    );
}
