//! Views whose `shell` is a fold, and the rule that a fold with no `from`
//! reads every output.
//!
//! These build a whole site because the pieces sit in different functions:
//! `Config::validate` admits the missing `from`, `build_views` skips the view,
//! `build_pool_folds` adds its route, and `resolve_pool_folds` fills its
//! members from the final route list.

use std::path::PathBuf;

mod support;
use support::render;

/// The `notes.txt` rule gives the site an output with shell `raw`. The base
/// config routes only `.html` and `.md` files.
fn site(who: &str) -> PathBuf {
    let files = [
        (
            "grackle.toml",
            "[site]\nurl = \"https://example.com\"\ntitle = \"T\"\nauthor = \"A\"\n\n\
             [views.all]\npath = \"/all.xml\"\nshell = \"sitemap\"\n\n\
             [views.documents]\npath = \"/documents.xml\"\n\
             shell = \"sitemap\"\nwhere = 'shell == \"html\"'\n\n\
             [[collections]]\nname = \"entries\"\nsource = \".\"\n\n  \
             [[collections.rules]]\n  match = \"notes.txt\"\n  \
             route = \"/{path}\"\n  defaults = { shell = \"raw\" }\n",
        ),
        (
            "_posts/2020-01-01-hello.md",
            "---\ntitle: Hello\n---\n\nProse.\n",
        ),
        ("notes.txt", "Bytes, verbatim.\n"),
    ];
    support::site("io-folds", who, &files)
}

fn text(out: &grackle_core::build::SiteOutput, route: &str) -> String {
    String::from_utf8(
        out.get(route)
            .unwrap_or_else(|| panic!("no route at {route} (routes: {:?})", out.keys()))
            .clone(),
    )
    .expect("the artifact is utf-8")
}

fn locs(out: &grackle_core::build::SiteOutput, route: &str) -> Vec<String> {
    support::sitemap_locs(&text(out, route))
}

/// `/blog/` matches `shell == "html"` because a view route that declares no
/// shell takes the view default, `html`.
#[test]
fn a_fold_with_no_from_reads_every_output() {
    let out = render(&site("all"));
    let all = locs(&out, "/all.xml");
    for url in [
        "/",
        "/blog/",
        "/blog/2020/01/01/hello/",
        "/notes.txt",
        "/atom.xml",
        "/all.xml",
        "/documents.xml",
        "/sitemap.xml",
    ] {
        assert!(all.contains(&url.to_string()), "{url} missing from {all:?}");
    }
    let docs = locs(&out, "/documents.xml");
    assert!(
        docs.contains(&"/blog/2020/01/01/hello/".to_string()),
        "{docs:?}"
    );
    assert!(docs.contains(&"/blog/".to_string()), "{docs:?}");
    for url in ["/notes.txt", "/atom.xml", "/all.xml"] {
        assert!(!docs.contains(&url.to_string()), "{url} in {docs:?}");
    }
}

/// `/atom.xml` is the base config's `[views.feed]`, which declares
/// `from = "posts"`. A `from` selects rows. The sitemaps and the feed itself
/// are view routes with no row behind them, so they stay out of the feed.
#[test]
fn a_fold_over_a_set_still_reads_that_set() {
    let out = render(&site("feed"));
    let feed = text(&out, "/atom.xml");
    assert!(feed.contains("<![CDATA[Hello]]>"), "{feed}");
    assert_eq!(feed.matches("<entry>").count(), 1, "{feed}");
    for absent in ["/all.xml", "/documents.xml", "/sitemap.xml", "/notes.txt"] {
        assert!(!feed.contains(absent), "{absent} in the feed:\n{feed}");
    }
}

/// A script shell with no `from` once loaded and published `"rows":[]`. The
/// script pass reads `Route::members`, and a fold with no `from` fills
/// `route_members` instead.
#[test]
fn a_script_shell_with_no_from_is_a_load_error() {
    let dir = site("script-orphan");
    let cfg = dir.join("grackle.toml");
    let base = std::fs::read_to_string(&cfg).expect("the fixture wrote it");
    std::fs::write(
        &cfg,
        format!(
            "{base}\n[shells.echo]\ncommand = \"cat\"\n\n\
             [views.probe]\npath = \"/probe.json\"\nshell = \"echo\"\n"
        ),
    )
    .unwrap();
    let e = format!(
        "{:#}",
        grackle_core::config::Config::load(&cfg)
            .expect_err("a script shell must name what it reads")
    );
    assert!(e.contains("view probe: shell = \"echo\""), "{e}");
    assert!(e.contains("is a script shell and has no `from`"), "{e}");
    assert!(e.contains("the payload's `rows`"), "{e}");
    assert!(e.contains("atom, sitemap, search"), "{e}");
}

/// `command = "cat"` publishes the JSON payload the engine piped to the
/// script, so the assertions read that payload.
#[test]
fn a_script_shell_with_a_from_still_eats_its_rows() {
    let dir = site("script-fed");
    let cfg = dir.join("grackle.toml");
    let base = std::fs::read_to_string(&cfg).expect("the fixture wrote it");
    std::fs::write(
        &cfg,
        format!(
            "{base}\n[shells.echo]\ncommand = \"cat\"\n\n\
             [views.probe]\npath = \"/probe.json\"\nfrom = \"posts\"\n\
             shell = \"echo\"\n"
        ),
    )
    .unwrap();
    let out = render(&dir);
    let payload = text(&out, "/probe.json");
    assert!(payload.contains("\"shell\":\"echo\""), "{payload}");
    assert!(payload.contains("\"title\":\"Hello\""), "{payload}");
    assert!(!payload.contains("\"rows\":[]"), "{payload}");
    assert!(locs(&out, "/all.xml").contains(&"/probe.json".to_string()));
}

/// Without the check, `reads_all_outputs` is true for `orphan` and the site
/// publishes `/orphan/` as an empty listing.
#[test]
fn absent_from_without_a_fold_is_a_load_error() {
    let dir = site("orphan");
    let cfg = dir.join("grackle.toml");
    let base = std::fs::read_to_string(&cfg).expect("the fixture wrote it");
    std::fs::write(
        &cfg,
        format!("{base}\n[views.orphan]\npath = \"/orphan/\"\nlayout = \"card\"\n"),
    )
    .unwrap();
    let e = format!(
        "{:#}",
        grackle_core::config::Config::load(&cfg).expect_err("a listing must say what it lists")
    );
    assert!(e.contains("view orphan: no `from`"), "{e}");
    assert!(e.contains("Only a FOLD shell reads every output"), "{e}");
    assert!(e.contains("the HTML listing"), "{e}");
    assert!(e.contains("atom, sitemap, search"), "{e}");
}

/// `Config::load` accepts the line. The check is `Config::check_base`, which
/// runs from `Config::query` during site load.
#[test]
fn the_star_spelling_is_gone() {
    let dir = site("star");
    let cfg = dir.join("grackle.toml");
    let base = std::fs::read_to_string(&cfg).expect("the fixture wrote it");
    std::fs::write(
        &cfg,
        base.replace(
            "[views.all]\npath = \"/all.xml\"\n",
            "[views.all]\npath = \"/all.xml\"\nfrom = \"*\"\n",
        ),
    )
    .unwrap();
    let cfg = grackle_core::config::Config::load(&cfg)
        .expect("the config still parses because `*` is a value");
    let e = format!(
        "{:#}",
        grackle_source::load(&cfg).expect_err("and it names nothing")
    );
    assert!(e.contains("all: `from = \"*\"` names nothing"), "{e}");
    assert!(e.contains("having no `from` at all"), "{e}");
    assert!(
        !e.contains("is neither a collection"),
        "the literal gets its own sentence: {e}"
    );
}
