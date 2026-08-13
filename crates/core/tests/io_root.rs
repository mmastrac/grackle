//! `root.html`: a theme root may be document-shaped.
//!
//! The claims:
//!
//! 1. a body-only root is the old chrome fragment byte for byte. The `<body>`
//!    wrapper is optional, and a file with neither wrapper is the body, which
//!    made `shell.html` to `root.html` a rename across nine themes;
//! 2. a theme root's `<head>` may hold `<style>` and nothing else, because the
//!    engine computes the head: title, charset, canonical, the
//!    `[html.head.*]` tables, hreflang, the one stylesheet link. A theme
//!    `<title>` would shadow every page's silently, and a second stylesheet
//!    `<link>` would break the one-artifact rule the CSS assembly rests on, so
//!    either is a load error naming the file and the element;
//! 3. a head `<style>` compiles into the theme layer of the theme's own sheet,
//!    after `theme.scss`, so the page keeps one stylesheet link and no inline
//!    `<style>`;
//! 4. a stale `shell.html` is a load error naming `root.html`.
//!    `Fragments::load` would reject it anyway, but "fragment names no layout
//!    kind `shell`" sends the reader hunting for a kind when the fix is a
//!    rename;
//! 5. a top-level `<html>` or doctype is refused. Inside an `<html>` the head
//!    and body are invisible to the split, so the file reads as a fragment and
//!    the theme's `<title>` and metas ship inside `<body>` on every page.
//!    Authored words beside the two halves are the same mistake one size down;
//! 6. the orphaned-tokens check reads every source the theme has. Giving the
//!    head style its own compile pass gave it its own import list, and the
//!    "`_tokens.scss` that nothing imports" warning read only `theme.scss`'s,
//!    so a theme whose head imported the tokens was told nothing did.
//!
//! These build a site rather than calling the loader, because the head half is
//! only observable after the computed head, the theme merge and the root shell
//! have run.

use std::path::{Path, PathBuf};

mod support;

/// One post and one theme, whose `root.html` is whatever the caller says.
fn site(who: &str, root_html: &str) -> PathBuf {
    site_with(who, root_html, &[])
}

/// The same, plus any extra theme files the caller needs, such as a
/// `theme.scss` for the tests about where a head style lands relative to it.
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
        // An identity slot with words in it: the derivation reads the root
        // kind's schema and the root fragment's slots, so a fill that lands
        // shows both followed the rename.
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

/// The chrome every case here arranges, as a bare fragment, which is what a
/// `shell.html` was.
const CHROME: &str = "<header><a data-slot=\"site_title\" href=\"/\"></a>\
                      <nav data-slot=\"nav\"></nav></header>\
                      <main data-slot=\"content\"></main>\
                      <footer><p data-slot=\"copyright\"></p></footer>";

/// A `<body>`-wrapped root and a bare fragment carrying the same chrome render
/// the same site character for character, so the wrapper is optional rather
/// than a second code path.
///
/// Mutation: make `split_root` require the wrapper (drop the `wrapped` early
/// return) and the bare site fails to load, because its chrome parses as a
/// `<header>` beside no `<head>` or `<body>`.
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
    // The theme's chrome, with the tree's own words in the identity slot the
    // root left for them.
    assert!(
        html.contains("<footer><p data-slot=\"copyright\">Copyright the tree.</p></footer>"),
        "{html}"
    );
    // The engine owns <html>, stamped `root`.
    assert!(
        html.contains("<html data-kind=\"root\" lang=\"en\">"),
        "{html}"
    );
}

/// A `<meta>` in a theme root's head is a load error naming the file and the
/// element, and saying what the engine owns instead.
///
/// Mutation, measured on the mutant: delete the `check_head_fence(el, file)?`
/// call in `binder::split_root` and a probe root carrying
/// `<meta name="theme-color">`, `<title>Themed</title>` and a `<style>` builds
/// clean, publishing a page with neither the meta nor the title, only the
/// style in the sheet.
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

    // The fence admits `<style>` alone, so it refuses each of these by name
    // rather than from a blocklist that could forget one.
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

/// A `<style>` passes the fence and leaves through the CSS assembly. The head
/// carries no theme styles, the rule the theme declared is in the theme layer
/// of the theme's own sheet, and the page links that sheet alone.
///
/// Mutations: emit the head inline again (`head_html.push_str(&self.head)` in
/// `Theme::page`) and the `!contains` and `<style` assertions go red; drop the
/// `head_style` argument at `shells::css::css_pass`'s call sites (pass `""`)
/// and the sheet loses the rule while the theme still loads clean.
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
    // The rule appears nowhere in the document, in a `<style>` or otherwise.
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

    // The rule lands in the theme layer, after the base layer, so it beats the
    // engine's whatever the selectors say.
    let css = page(&out, "/css/mine.css");
    let at = css.find("rebeccapurple").unwrap_or_else(|| panic!("{css}"));
    let theme_layer = css
        .find("@layer theme {")
        .unwrap_or_else(|| panic!("the sheet opens a theme layer: {css}"));
    let base_layer = css
        .find("@layer base {")
        .unwrap_or_else(|| panic!("the sheet opens a base layer: {css}"));
    assert!(base_layer < theme_layer && theme_layer < at, "{css}");
    // A head style is no `theme.scss`, so the theme never declined the
    // decorative half of the base.
    assert!(css.contains("border-left"), "the skins still ship: {css}");
}

/// Given the same selector and property in `theme.scss` and in the root's
/// head, the root's wins. Both land in the one `theme` layer, so the cascade
/// decides on source order, and `theme.scss` goes first. It matches the old
/// inline behaviour, where a `<style>` last in a `<head>` beat the stylesheet
/// link above it.
///
/// Mutation: swap the two pushes in `shells::css::css_pass` so the head style
/// goes in first, and `from-scss` wins instead.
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
    // One layer block, so source order decides rather than a second
    // `@layer theme` sorting after the first.
    assert_eq!(css.matches("@layer theme {").count(), 1, "{css}");
    let layer = css.find("@layer theme {").expect("a theme layer");
    assert!(layer < scss, "both are inside it: {css}");
}

/// A head style is SCSS, compiled through grass as `theme.scss` is: nesting
/// works and `@import "tokens"` reaches the theme's own partial. A style that
/// does not compile is the same event as a `theme.scss` that does not, so it
/// is reported on stderr, recorded in `Stats::css_errors`, and a publishing
/// build refuses rather than shipping a sheet with a hole in it.
///
/// Mutation: drop the `Err` arm's `css_errors.push` for the head style and the
/// broken style is silently absent from a sheet that publishes fine.
#[test]
fn a_head_style_is_scss_and_a_broken_one_refuses_to_publish() {
    // Nesting and a partial the theme owns, neither available to a style
    // passed through verbatim.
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
    // The sheet is still emitted so `serve` shows the page, with no theme
    // layer. `build` is where the refusal happens.
    assert!(
        !page(&out, "/css/mine.css").contains("@layer theme {"),
        "nothing half-compiled reached the layer"
    );
}

/// The orphaned-tokens warning asks the whole theme. It fires for one of the
/// three shapes below and once fired for all three, by asking a single compile
/// pass's import list a question about every source the theme has:
///
/// - tokens-only (`_tokens.scss`, no `theme.scss`): the partial is the
///   compiled sheet, so nothing imports it and nothing can. The advice named a
///   `theme.scss` the theme does not have;
/// - the head imports them: `root.html`'s `<style>` says `@import "tokens";`
///   and `theme.scss` does not, so the tokens are read on every page while the
///   check reads the wrong list;
/// - a `theme.scss` beside a `_tokens.scss` that nothing in the theme pulls
///   in, a dead palette, which is what the warning is for.
///
/// Mutations, one per false shape: pool only `theme.scss`'s imports (drop the
/// head pass's `imported.append`) and the head-style case warns again; drop
/// the `!tokens_only` term and the tokens-only case warns again. The third
/// assertion is the control, since a warning deleted rather than narrowed
/// passes the first two and fails this.
#[test]
fn the_orphaned_tokens_warning_asks_the_whole_theme() {
    const TOKENS: (&str, &str) = ("themes/mine/_tokens.scss", ":root { --edge: peru; }\n");
    // No `@import "tokens"`: in the two silent cases something else reads
    // them, and in the loud case nothing does.
    const SHEET: (&str, &str) = ("themes/mine/theme.scss", "main { color: teal; }\n");

    // (1) Tokens-only: the theme has no `theme.scss`, so the partial is
    // compiled as the sheet itself. The bytes say so as well as the silence.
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

    // (2) The head style imports them and `theme.scss` does not.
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

    // (3) A sheet, a palette, and no line joining them.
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
    // The symptom: the palette is absent from the sheet the theme publishes.
    assert!(
        !page(&out, "/css/mine.css").contains("--edge"),
        "the palette reaches no sheet"
    );
}

/// A root with a `<head>` and no `<body>` is legal and inherits the base's
/// chrome: the fragment merge is by name, so a theme contributing no `root`
/// body keeps the base's. It is the cheapest theme the design allows.
///
/// Mutation: make the head-only case keep an empty body fragment instead of
/// dropping out of `own`, and `<body>` comes out empty, the page's own content
/// included.
#[test]
fn a_head_only_root_inherits_the_base_chrome() {
    let out = render(&site(
        "head-only",
        "<head><style>a { color: red; }</style></head>",
    ));
    let html = page(&out, "/blog/2020/01/01/hello/");
    // The style lands in the sheet, where every root head style lands.
    assert!(
        page(&out, "/css/mine.css").contains("color: red"),
        "the style lands in the sheet"
    );
    assert!(!html.contains("color: red"), "and not in the page: {html}");
    // The base's chrome keys its geometry on [data-frame], and its identity
    // slots read the tree's words.
    assert!(
        html.contains("<main data-frame id=\"content\" data-slot=\"content\">"),
        "{html}"
    );
    assert!(
        html.contains("<p data-slot=\"copyright\">Copyright the tree.</p>"),
        "{html}"
    );
}

/// A document-shaped root holds `<head>` and `<body>` and nothing beside them:
/// the engine writes `<html>`, so a stray sibling has nowhere to go and would
/// be dropped without this.
///
/// The advice depends on the sibling. A `<footer>` belongs in the body, while
/// the head fence takes a `<style>` and the assembly compiles it into the
/// theme's own sheet. Sending a `<style>` to `<body>` would land the theme's
/// CSS in its chrome: valid HTML, unlayered, on every page, with no build
/// saying a word.
///
/// Mutation: make the arm's advice unconditional `<body>` again and the
/// `<style>` half goes red while the `<footer>` half stays green.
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

/// A `root.html` opening with `<html>` is a page skeleton pasted into a file
/// that is not a page, the authoring mistake the fence could not see. Inside
/// an `<html>` the `<head>` and `<body>` are not at the top level, so the file
/// reads as a fragment, the whole document becomes body chrome, and the
/// theme's `<title>` and metas are published inside `<body>` of every page.
///
/// Mutation, measured on the mutant: delete the
/// `Node::Element(el) if el.tag == "html"` arm in `split_root`'s first loop
/// and this site builds clean. The post's page comes out as the engine's
/// document (doctype, `<html data-kind="root" lang="en">`, the computed head
/// with `<title>Hello</title>` and the one stylesheet link) whose `<body>`
/// then opens `<html>`, `<head>`, `<title>My Theme</title>`,
/// `<meta name="description" content="themed">`, `</head>`, `<body>`, a second
/// skeleton and a second title nested inside the first, closing with two spare
/// `</body></html>` pairs. No build and no browser complains, and every page
/// of the site carries it.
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
    // The reason (the engine writes the skeleton) then the fix (unwrap).
    assert!(e.contains("the engine writes the document skeleton"), "{e}");
    assert!(
        e.contains("Unwrap to a bare <head>/<body> pair"),
        "the message says which edit to make: {e}"
    );
    // It also names the symptom, which is invisible from the outside.
    assert!(e.contains("would ship inside <body> on every page"), "{e}");
}

/// A doctype is the same mistake: the engine writes the document skeleton,
/// doctype and `<html>` both, so a theme root declaring one has copied a page.
/// One message covers both shapes, ahead of the fragment/document test: a
/// doctype in front of a fragment rides into `<body>` as chrome on every page,
/// and a doctype in front of a document is dropped.
///
/// Mutation, measured on the mutant: delete the
/// `Node::Text { .. } if is_doctype(text)` arm and the fragment shape builds
/// clean, publishing `<!DOCTYPE html>` as the first bytes inside every page's
/// `<body>`. The document shape falls through to the stray-text rule, which
/// refuses it for the right reason with the wrong advice ("move it inside
/// `<body>`", of a doctype).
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

/// Authored words beside the halves are named. The `continue` that lets
/// whitespace and comments through was letting prose through with them, and a
/// document's top level has nowhere to put prose, so a theme's sentence
/// vanished with no error and no output.
///
/// The message quotes the words, because a line number alone in a file whose
/// halves are hundreds of lines apart is a search rather than a fix.
///
/// Mutation, measured: restore the bare `else continue` (drop the
/// `is_comment`/`trim` test) and the site builds clean, stderr says nothing,
/// and the sentence is nowhere in the page.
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

/// The fragment shape is untouched, which is the parity claim: every theme in
/// the repository is a bare fragment, and the two refusals must leave them
/// alone. A fragment may hold comments, blank lines and an inline `<style>`,
/// and the head fence applies to a `<head>`, which a fragment has none of.
///
/// The `<style>` case is worth stating: at the top level of a document it is
/// an error pointing at the head, and here, inside the chrome the theme is
/// writing, it is ordinary markup that reaches the page.
///
/// This is a control, so it is mutation-checked against a refusal that is too
/// wide. Drop the `!is_comment(text)` half of `is_doctype` (a comment does
/// start with `<!`) and this test goes red on the leading comment while every
/// refusal above stays green, telling nine corpus themes' worth of ordinary
/// markup that it declared a doctype.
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
    // Still a fragment, so still the body: the engine's head is the only head,
    // and the theme's inline style stays in the body where it was written.
    let body = html.split_once("<body>").expect("a body").1;
    assert!(body.contains("footer { color: teal; }"), "{html}");
}

/// A theme still carrying `shell.html` is a load error naming `root.html`,
/// because silence here would be silent chrome loss.
///
/// Without this check the failure names a missing layout kind and sends the
/// reader looking for a kind when the fix is `git mv`.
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
