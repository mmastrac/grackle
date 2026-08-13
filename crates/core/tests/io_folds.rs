//! A fold with no `from` reads every output.
//!
//! These build a site rather than calling the loader, because the mechanisms
//! between a missing config line and a `<loc>` are five files apart
//! (`Config::check` admits it, `build_views` skips it, `build_pool_folds`
//! mints its route, `force_route_fields` fills the pool, `resolve_pool_folds`
//! filters it).

use std::path::PathBuf;

mod support;
use support::render;

/// One corpus with a document, a byte copy, and the base's own feed.
///
/// `all` is a fold shell with no `from` and no `where`, so its `<loc>` list is
/// every route the site publishes. `documents` is the same shape with a
/// predicate.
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

/// A fold shell with no `from` lists every output, its own artifact and its
/// neighbour's included.
///
/// `/all.xml` names the `.txt` byte copy, the feed, and both fold artifacts,
/// none of which a row query can reach. `/documents.xml` is the same pool
/// narrowed by a predicate.
///
/// Mutations, each restored:
///
/// - make `View::reads_all_outputs` return `false`: `build_pool_folds` mints
///   nothing and `/all.xml` does not exist;
/// - make it return `true` unconditionally: the base's `[views.blog_index]`
///   becomes a listing with no pool and the load fails on it.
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

/// A `from` naming a set selects that set's rows, so `[views.feed]
/// from = "published"` reads the query's members.
///
/// The route pool's sourceless artifacts (the sitemap, the feed itself) can
/// never appear in the feed, because a row query cannot reach them.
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

/// A script shell with no `from` once loaded clean and published `"rows":[]`
/// at the URL its author asked a query for. The engine's folds read the route
/// pool themselves (`resolve_pool_folds` fills `route_members`), while
/// `build.rs`'s script pass reads `r.members`, which a pool fold never fills.
///
/// Mutation: delete the `registered` arm in `shell::check_absent_from` and
/// this site loads, publishing `/probe.json` with an empty `rows`.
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

/// The control for the guard above: a script shell with a `from` still reads
/// its rows, and the engine's own folds are still legal without one.
///
/// `examples/field-notes` is the live user (`[shells.llms]` with
/// `[views.llms] from = "published"`). `cat` is the identity shell, so the
/// payload the engine wrote is the artifact it published.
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

/// Absent `from` is legal only under a fold. Any other view is a listing, and
/// a listing has to say what it lists.
///
/// Without the check the entry succeeds as a fold, because `reads_all_outputs`
/// is one field: `build_views` skips it, `build_pool_folds` mints its route,
/// and the author gets an empty listing where they asked for a query.
///
/// Mutation: delete the `check_absent_from` call in `Config::check` and the
/// site loads, publishing `/orphan/` with no members at all.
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

/// `from = "*"` is a value rather than a key, so `deny_unknown_fields` never
/// sees it. It is a name that names nothing, and it lands in `check_base` with
/// every other typo.
///
/// The generic arm's sentence sends the reader looking for a collection called
/// `*` when the fix is to delete a line, so the literal gets its own sentence.
///
/// Mutation: delete the `From::One("*")` arm in `Config::check_base` and the
/// load still fails, by the generic sentence.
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
