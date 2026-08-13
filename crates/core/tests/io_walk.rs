//! One walk, first rule wins.
//!
//! One walk of the site root decides which table a file lands in, by the first
//! rule to claim it. Three rules hold the answers in place, and the tests
//! below are one per rule plus their controls:
//!
//! - most-specific-source ordering: scopes are asked deepest source first,
//!   sourceless scopes above the root, so `_posts` beats the tree whatever
//!   order the config declared them in;
//! - a scope owns its source: a file under a scope's source that no rule of
//!   that scope claims is not content, so an image beside a draft never
//!   reaches the objects catch-all or the tree's passthrough;
//! - the punch-through: the dot/underscore skip survives, and a declared
//!   `source` is admitted through it while every undeclared `_dir` stays out.
//!
//! These build sites throughout, because the rules decide what the site
//! publishes and a test that asked the loader whether a row exists would pass
//! against an engine that emitted the file anyway. That is the failure mode of
//! dropping scope-owns-source: the rows become on-demand objects, which only a
//! build materializes.

use std::path::{Path, PathBuf};

mod support;
use support::{load, render};

/// A site that declines the base, so every rule under test is written here
/// rather than inherited. `$SCOPES` is the part each test varies.
fn config(scopes: &str) -> String {
    format!(
        "extends = \"none\"\n\
         [site]\nurl = \"https://example.com\"\ntitle = \"T\"\nauthor = \"A\"\n\n\
         [schema]\nshell = {{ type = \"string\" }}\ndate = {{ type = \"date\" }}\n\n{scopes}"
    )
}

/// The posts scope. The rule names the extensions, because a scope owns its
/// source and what its rules do not claim is not content.
const POSTS: &str = "[[collections]]\n\
     name = \"posts\"\nsource = \"_posts\"\n\
     file = [\"{date.year}-{date.month}-{date.day}-{slug}\"]\n\n  \
     [[collections.rules]]\n  match = \"**/*.{md,markdown}\"\n  \
     route = \"/blog/{slug}/\"\n  defaults = { shell = \"html\" }\n\n";

/// A second posts source with no dates, grack.com's `_drafts` minimised. Its
/// bundle of non-markdown neighbours is what the ownership rule is for.
const DRAFTS: &str = "[[collections]]\n\
     name = \"drafts\"\nsource = \"_drafts\"\n\
     file = [\"{slug}\"]\n\n  \
     [[collections.rules]]\n  match = \"**/*.{md,markdown}\"\n  \
     route = \"/drafts/{slug}/\"\n  defaults = { shell = \"html\" }\n\n";

/// The objects scope: sourceless, extension-gated, with the on-demand
/// catch-all grack.com carries, the rule that would publish a draft's images
/// the moment something cited them.
const OBJECTS: &str = "[[collections]]\n\
     name = \"objects\"\n\n  \
     [[collections.rules]]\n  match = \"**/*.{png,jpg,gif}\"\n  \
     route = \"/{path}\"\n  on_demand = true\n\n";

/// The tree: the root scope, catch-all last.
const TREE: &str = "[[collections]]\n\
     name = \"entries\"\n\
     source = \".\"\n\n  \
     [[collections.rules]]\n  match = { pattern = \"**/*.{html,md}\", front_matter = true }\n  \
     route = \"/{dir}/{stem}/\"\n  defaults = { shell = \"html\" }\n\n  \
     [[collections.rules]]\n  match = \"**/*\"\n  route = \"/{path}\"\n  \
     defaults = { shell = \"raw\" }\n\n";

/// A 1x1 GIF, so the object pass can read a header from an image under test.
const GIF: &[u8] = b"GIF89a\x01\x00\x01\x00\x80\x00\x00\x00\x00\x00\xff\xff\xff\
\x21\xf9\x04\x01\x00\x00\x00\x00\x2c\x00\x00\x00\x00\x01\x00\x01\x00\x00\x02\
\x02\x44\x01\x00\x3b";

fn site(who: &str, config: &str, files: &[(&str, &[u8])]) -> PathBuf {
    let mut all: Vec<(&str, &[u8])> = vec![("grackle.toml", config.as_bytes())];
    all.extend_from_slice(files);
    support::site("io-walk", who, &all)
}

/// Every URL the build publishes, the set `grackle urls` prints. An on-demand
/// row joins it once something cites it.
fn published(dir: &Path) -> Vec<String> {
    let mut urls: Vec<String> = render(dir).keys().cloned().collect();
    urls.sort();
    urls
}

/// `(collection, rule)` for the row at a URL, the two claim lines `grackle
/// explain` prints, where the ordering rule becomes observable.
fn claim(dir: &Path, url: &str) -> (String, String) {
    let db = load(dir);
    let r = db
        .by_url
        .get(url)
        .and_then(|k| db.rows.get(k))
        .unwrap_or_else(|| panic!("no row at {url}"));
    (
        r.collection.clone(),
        r.rule.clone().unwrap_or_else(|| "-".into()),
    )
}

/// A scope owns its source. `_drafts/caret/` on grack.com is a draft and
/// eighteen files beside it (fifteen images the draft cites with relative
/// paths, an `.rtf` and an `.xcf`), none of them content. This is that shape
/// minimised, with the citation included, because the citation makes the
/// failure visible: an unclaimed image falls to the objects catch-all as an
/// on-demand row, which publishes nothing until something references it.
///
/// The old code got this right by accident, because `store::load_dir` was
/// handed `["md", "markdown"]` and never saw the rest.
///
/// Mutation: widen `walk_site`'s `eligible` so an owned path also reaches the
/// sourceless and root scopes (`Some(o) => s.owned() == Some(o) ||
/// s.owned().is_none()`) and `/_drafts/caret/pic.gif` and
/// `/_drafts/caret/notes.rtf` join the published set, the first by the objects
/// catch-all and the citation, the second by the tree's passthrough. Measured
/// on the corpus too.
#[test]
fn a_scope_owns_its_source_so_a_drafts_bundle_is_not_content() {
    let dir = site(
        "owns",
        &config(&format!("{POSTS}{DRAFTS}{OBJECTS}{TREE}")),
        &[
            (
                "_drafts/caret/why-a-caret.md",
                b"---\ntitle: Caret\n---\n\n![pic](pic.gif)\n",
            ),
            ("_drafts/caret/pic.gif", GIF),
            ("_drafts/caret/notes.rtf", b"{\\rtf1}\n"),
            ("index.html", b"---\ntitle: Home\n---\nhi\n"),
        ],
    );

    let urls = published(&dir);
    assert!(
        urls.contains(&"/drafts/why-a-caret/".to_string()),
        "the draft itself is a post and lands at its scope's route: {urls:?}"
    );
    assert!(
        !urls.iter().any(|u| u.contains("caret/pic.gif")),
        "an image under a posts source that no posts rule claims is not \
         content: {urls:?}"
    );
    assert!(
        !urls.iter().any(|u| u.contains("caret/notes.rtf")),
        "and neither is anything else the scope's rules did not ask for: {urls:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// The same `.gif` and `.rtf` at the root are an object and a byte copy. It is
/// a separate site because a control sharing a tree with its subject says
/// nothing about position.
#[test]
fn the_same_files_outside_a_source_are_claimed_as_they_always_were() {
    let dir = site(
        "control",
        &config(&format!("{POSTS}{DRAFTS}{OBJECTS}{TREE}")),
        &[
            ("page.md", b"---\ntitle: P\n---\n\n![pic](/pic.gif)\n"),
            ("pic.gif", GIF),
            ("notes.rtf", b"{\\rtf1}\n"),
        ],
    );

    let urls = published(&dir);
    assert!(
        urls.contains(&"/pic.gif".to_string()),
        "cited, so the on-demand objects rule materializes it: {urls:?}"
    );
    assert!(
        urls.contains(&"/notes.rtf".to_string()),
        "and the tree's passthrough still copies bytes: {urls:?}"
    );
    assert_eq!(
        claim(&dir, "/pic.gif"),
        ("objects".into(), "**/*.{png,jpg,gif}".into()),
        "the sourceless scope claims by shape, above the root scope"
    );
    assert_eq!(
        claim(&dir, "/notes.rtf"),
        ("entries".into(), "**/*".into()),
        "the root scope's catch-all takes what nothing above it wanted"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// `theme-preview` declares its tree collection first and its posts scope
/// second. Under declaration order alone the tree's front-matter rule would
/// claim `_posts/2020-01-01-hello.md` and land it at `/_posts/hello/`, so the
/// blog would quietly cease to exist.
///
/// This asserts the claim rather than only the URL, because the URL alone
/// could be right for the wrong reason.
///
/// Mutation: sort `scopes()` by declaration order alone (drop the class/depth
/// key) and `entries` claims the post at `/_posts/hello/`.
#[test]
fn a_source_beats_the_root_whatever_order_the_config_declared() {
    let dir = site(
        "order",
        // Tree first, posts second: theme-preview's order.
        &config(&format!("{TREE}{POSTS}{OBJECTS}")),
        &[
            (
                "_posts/2020-01-01-hello.md",
                b"---\ntitle: Hello\n---\n\nProse.\n",
            ),
            ("about.md", b"---\ntitle: About\n---\n\nProse.\n"),
        ],
    );

    assert_eq!(
        claim(&dir, "/blog/hello/"),
        ("posts".into(), "**/*.{md,markdown}".into()),
        "the deeper source wins, so the post is the posts scope's"
    );
    assert_eq!(
        claim(&dir, "/about/"),
        ("entries".into(), "**/*.{html,md}".into()),
        "and a page outside every source is still the root scope's"
    );
    let urls = published(&dir);
    assert!(
        !urls.iter().any(|u| u.starts_with("/_posts/")),
        "nothing lands under the source directory's own path: {urls:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// Jekyll's dot/underscore skip survives, and a declared `source` is what
/// opens one of those directories.
///
/// Both halves sit in one site, because the claim is the difference: `_posts`
/// is walked and `_hidden` is not, and the only thing telling them apart is
/// that a scope named one.
///
/// Mutation: make `store::punches_through` return `false` and every post
/// leaves the corpus, one here and all 331 on grack.com.
#[test]
fn a_declared_source_punches_through_the_underscore_skip_and_nothing_else_does() {
    let dir = site(
        "punch",
        &config(&format!("{POSTS}{OBJECTS}{TREE}")),
        &[
            (
                "_posts/2020-01-01-hello.md",
                b"---\ntitle: Hello\n---\n\nProse.\n",
            ),
            ("_hidden/secret.md", b"---\ntitle: Secret\n---\n\nShh.\n"),
            ("_includes/social.html", b"<a>x</a>\n"),
            ("index.html", b"---\ntitle: Home\n---\nhi\n"),
        ],
    );

    let urls = published(&dir);
    assert!(
        urls.contains(&"/blog/hello/".to_string()),
        "the declared source is admitted: {urls:?}"
    );
    assert!(
        !urls.iter().any(|u| u.contains("secret")),
        "`_hidden/` is not declared by anything, so the skip still holds it: \
         {urls:?}"
    );
    assert!(
        !urls.iter().any(|u| u.contains("social")),
        "nor is `_includes/`: {urls:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A site with no posts scope declares no source, so nothing punches through
/// and no scope owns anything: the root scope claims or the load fails.
///
/// `examples/minimal` is this site. A declaration has to drive the
/// punch-through rather than the shape of a name, or every `_dir` on every
/// site would become content.
#[test]
fn a_site_with_no_source_walks_exactly_as_it_did() {
    let dir = site(
        "nosource",
        &config(&format!("{OBJECTS}{TREE}")),
        &[
            ("index.html", b"---\ntitle: Home\n---\nhi\n"),
            ("_posts/2020-01-01-hello.md", b"---\ntitle: H\n---\n\nx\n"),
            ("notes.txt", b"bytes\n"),
        ],
    );

    let urls = published(&dir);
    assert_eq!(
        urls,
        vec![
            "/css/main.css".to_string(),
            "/index/".to_string(),
            "/notes.txt".to_string()
        ],
        "an undeclared `_posts/` is another underscore directory"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A site whose tree `exclude` names a scope's `source` is refused.
///
/// The two once drove different walks, so the line was harmless: the
/// underscore skip kept `_posts` out of the tree anyway, and three fixtures
/// carried it as belt-and-braces. With one walk it empties the scope silently.
///
/// Mutation: delete the `keeps_dir` loop in `walk_site` and this site loads
/// clean, publishing a blog with no posts in it.
#[test]
fn a_source_the_tree_excludes_is_a_load_error() {
    let dir = site(
        "excluded",
        &config(&format!(
            "[files]\nexclude = [\"_posts/**\"]\n\n\
             {POSTS}{OBJECTS}[[collections]]\nname = \"entries\"\nsource = \".\"\n\n  \
             [[collections.rules]]\n  match = \"**/*\"\n  route = \"/{{path}}\"\n  \
             defaults = {{ shell = \"raw\" }}\n\n"
        )),
        &[
            (
                "_posts/2020-01-01-hello.md",
                b"---\ntitle: Hello\n---\n\nProse.\n",
            ),
            ("index.html", b"hi\n"),
        ],
    );

    let cfg =
        grackle_core::config::Config::load(&dir.join("grackle.toml")).expect("the config loads");
    let e = format!(
        "{:#}",
        grackle_source::load(&cfg).expect_err("the load must refuse the contradiction")
    );
    assert!(e.contains("posts"), "names the scope: {e}");
    assert!(e.contains("_posts"), "names the source: {e}");
    assert!(e.contains("exclude"), "names the key to delete: {e}");
    let _ = std::fs::remove_dir_all(&dir);
}
