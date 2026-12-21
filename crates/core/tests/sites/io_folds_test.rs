use std::path::{Path, PathBuf};

use crate::support;
use crate::support::{render, text};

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

fn with_config(dir: &Path, edit: impl FnOnce(String) -> String) -> PathBuf {
    let cfg = dir.join("grackle.toml");
    let base = std::fs::read_to_string(&cfg).expect("the fixture wrote it");
    std::fs::write(&cfg, edit(base)).unwrap();
    cfg
}

fn locs(out: &grackle_core::pipeline::SiteOutput, route: &str) -> Vec<String> {
    support::sitemap_locs(&text(out, route))
}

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

#[test]
fn a_script_shell_with_no_from_is_a_load_error() {
    let cfg = with_config(&site("script-orphan"), |base| {
        format!(
            "{base}\n[shells.echo]\ncommand = \"cat\"\n\n\
             [views.probe]\npath = \"/probe.json\"\nshell = \"echo\"\n"
        )
    });
    let e = format!(
        "{:#}",
        grackle_source::config::Config::load(&cfg)
            .expect_err("a script shell must name what it reads")
    );
    assert!(e.contains("view probe: shell = \"echo\""), "{e}");
    assert!(e.contains("is a script shell and has no `from`"), "{e}");
    assert!(e.contains("the payload's `rows`"), "{e}");
    assert!(e.contains("atom, sitemap, search"), "{e}");
}

#[test]
fn a_script_shell_with_a_from_still_eats_its_rows() {
    let dir = site("script-fed");
    with_config(&dir, |base| {
        format!(
            "{base}\n[shells.echo]\ncommand = \"cat\"\n\n\
             [views.probe]\npath = \"/probe.json\"\nfrom = \"posts\"\n\
             shell = \"echo\"\n"
        )
    });
    let out = render(&dir);
    let payload = text(&out, "/probe.json");
    assert!(payload.contains("\"shell\":\"echo\""), "{payload}");
    assert!(payload.contains("\"title\":\"Hello\""), "{payload}");
    assert!(!payload.contains("\"rows\":[]"), "{payload}");
    assert!(locs(&out, "/all.xml").contains(&"/probe.json".to_string()));
}

#[test]
fn absent_from_without_a_fold_is_a_load_error() {
    let cfg = with_config(&site("orphan"), |base| {
        format!("{base}\n[views.orphan]\npath = \"/orphan/\"\nlayout = \"card\"\n")
    });
    let e = format!(
        "{:#}",
        grackle_source::config::Config::load(&cfg).expect_err("a listing must say what it lists")
    );
    assert!(e.contains("view orphan: no `from`"), "{e}");
    assert!(e.contains("Only a FOLD shell reads every output"), "{e}");
    assert!(e.contains("the HTML listing"), "{e}");
    assert!(e.contains("atom, sitemap, search"), "{e}");
}

#[test]
fn the_star_spelling_is_gone() {
    let cfg = with_config(&site("star"), |base| {
        base.replace(
            "[views.all]\npath = \"/all.xml\"\n",
            "[views.all]\npath = \"/all.xml\"\nfrom = \"*\"\n",
        )
    });
    let cfg = grackle_source::config::Config::load(&cfg)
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
