//! Which scope claims each file the site walk finds, and which files the
//! walk leaves out.

use std::path::{Path, PathBuf};

mod support;
use support::{load, render};

/// `extends = "none"` keeps the base config's own collections out, so the
/// scopes under test are the only ones. A rule default and a `{date.*}` file
/// pattern both need their field declared in `[schema]`, or the load fails.
fn config(scopes: &[&str]) -> String {
    let mut out = String::from(
        "extends = \"none\"\n\
         [site]\nurl = \"https://example.com\"\ntitle = \"T\"\nauthor = \"A\"\n\n\
         [schema]\nshell = { type = \"string\" }\ndate = { type = \"date\" }\n\n",
    );
    out.extend(scopes.iter().copied());
    out
}

/// Claim order at load: scopes with a `source` (deepest first), then scopes
/// with no `source`, then `source = "."`. Declaration order in the TOML does
/// not matter.
const POSTS: &str = "[[collections]]\n\
     name = \"posts\"\nsource = \"_posts\"\n\
     file = [\"{date.year}-{date.month}-{date.day}-{slug}\"]\n\n  \
     [[collections.rules]]\n  match = \"**/*.{md,markdown}\"\n  \
     route = \"/blog/{slug}/\"\n  defaults = { shell = \"html\" }\n\n";

const DRAFTS: &str = "[[collections]]\n\
     name = \"drafts\"\nsource = \"_drafts\"\n\
     file = [\"{slug}\"]\n\n  \
     [[collections.rules]]\n  match = \"**/*.{md,markdown}\"\n  \
     route = \"/drafts/{slug}/\"\n  defaults = { shell = \"html\" }\n\n";

const OBJECTS: &str = "[[collections]]\n\
     name = \"objects\"\n\n  \
     [[collections.rules]]\n  match = \"**/*.{png,jpg,gif}\"\n  \
     route = \"/{path}\"\n  on_demand = true\n\n";

const TREE: &str = "[[collections]]\n\
     name = \"entries\"\n\
     source = \".\"\n\n  \
     [[collections.rules]]\n  match = { pattern = \"**/*.{html,md}\", front_matter = true }\n  \
     route = \"/{dir}/{stem}/\"\n  defaults = { shell = \"html\" }\n\n  \
     [[collections.rules]]\n  match = \"**/*\"\n  route = \"/{path}\"\n  \
     defaults = { shell = \"raw\" }\n\n";

const GIF: &[u8] = b"GIF89a\x01\x00\x01\x00\x80\x00\x00\x00\x00\x00\xff\xff\xff\
\x21\xf9\x04\x01\x00\x00\x00\x00\x2c\x00\x00\x00\x00\x01\x00\x01\x00\x00\x02\
\x02\x44\x01\x00\x3b";

fn site(who: &str, config: &str, files: &[(&str, &[u8])]) -> PathBuf {
    let mut all: Vec<(&str, &[u8])> = vec![("grackle.toml", config.as_bytes())];
    all.extend_from_slice(files);
    support::site("io-walk", who, &all)
}

fn published(dir: &Path) -> Vec<String> {
    let mut urls: Vec<String> = render(dir).keys().cloned().collect();
    urls.sort();
    urls
}

fn claim(dir: &Path, url: &str) -> (String, String) {
    let db = load(dir);
    let r = db
        .row_by_url(url)
        .unwrap_or_else(|| panic!("no row at {url}"));
    (
        r.collection.clone(),
        r.rule.clone().unwrap_or_else(|| "-".into()),
    )
}

#[test]
/// The search stops at the scope that owns `_drafts`. The objects and root
/// scopes never see the bundle's files. The draft cites `pic.gif` so that a
/// wrongly admitted on-demand row would publish and show up in the URL list.
fn a_scope_owns_its_source_so_a_drafts_bundle_is_not_content() {
    let dir = site(
        "owns",
        &config(&[POSTS, DRAFTS, OBJECTS, TREE]),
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

#[test]
fn the_same_files_outside_a_source_are_claimed_as_they_always_were() {
    let dir = site(
        "control",
        &config(&[POSTS, DRAFTS, OBJECTS, TREE]),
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

#[test]
fn a_source_beats_the_root_whatever_order_the_config_declared() {
    let dir = site(
        "order",
        &config(&[TREE, POSTS, OBJECTS]),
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

/// The scope sort ignored the source, so a third collection could sort
/// between two sharing one directory and end the walk before the second.
#[test]
fn co_owners_of_a_source_sit_together() {
    const APPLES: &str = "[[collections]]\nname = \"apples\"\nsource = \"_posts\"\n\
         \n  [[collections.rules]]\n  match = \"*.apple.md\"\n  \
         route = \"/apple/{stem}/\"\n  defaults = { shell = \"html\" }\n\n";
    const MID: &str = "[[collections]]\nname = \"mid\"\nsource = \"_notes\"\n\
         \n  [[collections.rules]]\n  match = \"**/*.md\"\n  \
         route = \"/note/{stem}/\"\n  defaults = { shell = \"html\" }\n\n";
    const ZEBRAS: &str = "[[collections]]\nname = \"zebras\"\nsource = \"_posts\"\n\
         \n  [[collections.rules]]\n  match = \"*.zebra.md\"\n  \
         route = \"/zebra/{stem}/\"\n  defaults = { shell = \"html\" }\n\n";
    let dir = site(
        "co-owners",
        &config(&[APPLES, MID, ZEBRAS]),
        &[
            ("_posts/one.apple.md", b"---\ntitle: A\n---\n\nA.\n"),
            ("_notes/n.md", b"---\ntitle: N\n---\n\nN.\n"),
            ("_posts/two.zebra.md", b"---\ntitle: Z\n---\n\nZ.\n"),
        ],
    );
    let urls = published(&dir);
    assert!(
        urls.iter().any(|u| u == "/zebra/two.zebra/"),
        "the second owner of _posts never saw the file: {urls:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_declared_source_punches_through_the_underscore_skip_and_nothing_else_does() {
    let dir = site(
        "punch",
        &config(&[POSTS, OBJECTS, TREE]),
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

#[test]
/// `/css/main.css` is the default theme's stylesheet. Every render emits it.
fn a_site_with_no_source_walks_exactly_as_it_did() {
    let dir = site(
        "nosource",
        &config(&[OBJECTS, TREE]),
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

#[test]
/// Without this check the exclude empties the posts scope and the load
/// reports nothing, since both empty-scope warnings gate on a count that
/// stays zero.
fn a_source_the_tree_excludes_is_a_load_error() {
    let dir = site(
        "excluded",
        &config(&[
            "[files]\nexclude = [\"_posts/**\"]\n\n",
            POSTS,
            OBJECTS,
            "[[collections]]\nname = \"entries\"\nsource = \".\"\n\n  \
             [[collections.rules]]\n  match = \"**/*\"\n  route = \"/{path}\"\n  \
             defaults = { shell = \"raw\" }\n\n",
        ]),
        &[
            (
                "_posts/2020-01-01-hello.md",
                b"---\ntitle: Hello\n---\n\nProse.\n",
            ),
            ("index.html", b"hi\n"),
        ],
    );

    let e = support::load_err(&dir);
    assert!(e.contains("posts"), "names the scope: {e}");
    assert!(e.contains("_posts"), "names the source: {e}");
    assert!(e.contains("exclude"), "names the key to delete: {e}");
    let _ = std::fs::remove_dir_all(&dir);
}
