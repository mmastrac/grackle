use grackle_model::graph::{Demand, Graph, Node};
use grackle_model::Key;
use std::path::PathBuf;

use crate::support;
use crate::support::PNG;
use crate::support::{load, render_profile as built};

const HEAD: &str = r#"
extends = "none"
[site]
url = "https://example.com"
title = "Graph"
author = "Tester"

[schema]
shell = { type = "string" }
draft = { type = "bool" }

"#;

const VIEWS: &str = r#"
# A listing: its edges are its MEMBERS, rows every one of them.
[views.list]
path = "/list/"
from = "entries"
where = 'shell == "html"'
layout = "card"
title = "List"

# A fold over the output pool with no `where`: it selects every route,
# its own included. Both edge kinds meet here.
[views.all]
path = "/all.xml"
shell = "sitemap"

# A fold that reads member CONTENT, and publishes BINARY — so it is the one
# output whose dependence on a row cannot also arrive as a citation.
[views.search]
path = "/search.bin"
shell = "search"
where = 'shell == "html"'

[profiles.hide]
force = { draft = true }
"#;

fn site(who: &str) -> PathBuf {
    let toml = [HEAD, support::COLLECTIONS, VIEWS].concat();
    let files: &[(&str, &[u8])] = &[
        ("grackle.toml", toml.as_bytes()),
        (
            "a.md",
            b"---\ntitle: Ay\n---\nProse, and a picture: ![kite](/pics/kite.png)\n",
        ),
        ("b.md", b"---\ntitle: Bee\n---\nMore prose.\n"),
        ("notes.txt", b"Bytes, verbatim.\n"),
        ("pics/kite.png", PNG),
        ("pics/unseen.png", PNG),
    ];
    support::site("io-graph", who, files)
}

fn out(url: &str) -> Node {
    Node::Output(Key::new(url))
}
fn inp(rel: &str) -> Node {
    Node::Input(Key::new(rel))
}

#[test]
fn self_fold_acyclic() {
    let dir = site("cycle");
    let db = load(&dir);

    let fold = db
        .routes
        .get(&Key::new("/all.xml"))
        .expect("the fold has a route");
    assert!(
        fold.route_members.contains(&Key::new("/all.xml")),
        "the pool includes the fold's own route: {:?}",
        fold.route_members
    );

    let g = Graph::of(&db);
    assert!(g
        .needs(&out("/all.xml"))
        .any(|e| e.from == out("/all.xml") && e.demand == Demand::Facts));
    assert!(
        g.check_acyclic().is_ok(),
        "a facts loop is legal: only content edges can cycle"
    );
}

#[test]
fn bytes_move_fanout() {
    let dir = site("fanout");
    let (before, db) = built(&dir, None);

    let g = Graph::of(&db);
    let fan: Vec<String> = g
        .fanout(&inp("a.md"))
        .iter()
        .map(|n| n.key().to_string())
        .collect();
    for expect in ["/a/", "/list/", "/all.xml", "/search.bin"] {
        assert!(fan.iter().any(|u| u == expect), "{expect} in {fan:?}");
    }
    assert!(
        !fan.iter().any(|u| u == "/b/"),
        "and not everything: {fan:?}"
    );

    std::fs::write(
        dir.join("a.md"),
        b"---\ntitle: Ay, revised\n---\nProse, and a picture: ![kite](/pics/kite.png)\n",
    )
    .unwrap();
    let (after, _) = built(&dir, None);

    let moved: Vec<&String> = after
        .iter()
        .filter(|(u, b)| before.get(*u).is_none_or(|old| old != *b))
        .map(|(u, _)| u)
        .collect();
    assert!(!moved.is_empty(), "the edit moved something");
    for u in &moved {
        assert!(
            fan.contains(u),
            "{u} moved but is not in the fanout {fan:?}: a missing edge"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn stable_link_hint() {
    let page = "---\ntitle: P\n---\nProse.\n";
    let files = [
        (
            "grackle.toml",
            "[site]\nurl = \"https://example.com\"\ntitle = \"T\"\nauthor = \"A\"\n",
        ),
        ("c/thing.md", page),
        ("a/thing.md", page),
        ("b/thing.md", page),
        ("links.md", "---\ntitle: L\n---\n[x](nowhere/thing.md)\n"),
    ];
    let err = crate::support::try_render(&crate::support::site("io-heads", "hint", &files))
        .expect_err("the link is broken");
    assert!(format!("{err:#}").contains("\"a/thing.md\""), "{err:#}");
}
