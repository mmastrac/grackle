use grackle_core::model::graph::{Demand, Graph, Node};
use grackle_core::model::Key;
use std::path::PathBuf;

mod support;
use support::{load, render_profile as built};

const PNG: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x03, 0x08, 0x02, 0x00, 0x00, 0x00, 0x36, 0x88, 0x49,
    0xd6, 0x00, 0x00, 0x00, 0x16, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0x60, 0x10, 0x91, 0x03,
    0x21, 0x2e, 0x11, 0x39, 0x2e, 0x10, 0x4b, 0x44, 0x0e, 0x88, 0x00, 0x0d, 0x49, 0x01, 0x69, 0x37,
    0x8b, 0x8f, 0x82, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
];

const SITE: &str = r#"
extends = "none"
[site]
url = "https://example.com"
title = "Graph"
author = "Tester"

[schema]
shell = { type = "string" }
draft = { type = "bool" }

[[collections]]
name = "objects"

  # on-demand: the URL is computed at load, the output is minted only when
  # the pull reaches it. grack.com's own images rule, minimised.
  [[collections.rules]]
  match = "pics/**/*.png"
  route = "/{path}"
  on_demand = true
  defaults = { shell = "raw" }

[[collections]]
name = "entries"
source = "."

  [[collections.rules]]
  match = { pattern = "**/*.md", front_matter = true }
  route = "/{stem}/"
  defaults = { shell = "html" }

  [[collections.rules]]
  match = "**/*"
  route = "/{path}"
  defaults = { shell = "raw" }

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
    let files: &[(&str, &[u8])] = &[
        ("grackle.toml", SITE.as_bytes()),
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

fn needs(g: &Graph, n: &Node) -> Vec<(&'static str, String)> {
    let mut v: Vec<(&'static str, String)> = g
        .needs(n)
        .map(|e| {
            let kind = match e.demand {
                Demand::Content => "content",
                Demand::Facts => "facts",
            };
            (kind, e.from.key().to_string())
        })
        .collect();
    v.sort();
    v
}

#[test]
fn one_graph_holds_both_edge_kinds() {
    let db = load(&site("edges"));
    let g = Graph::of(&db);

    assert_eq!(
        needs(&g, &out("/a/")),
        vec![("content", "a.md".to_string())]
    );

    assert_eq!(
        needs(&g, &out("/list/")),
        vec![
            ("content", "a.md".to_string()),
            ("content", "b.md".to_string())
        ]
    );

    let fold = needs(&g, &out("/all.xml"));
    let facts: Vec<&String> = fold
        .iter()
        .filter(|(k, _)| *k == "facts")
        .map(|(_, u)| u)
        .collect();
    let content: Vec<&String> = fold
        .iter()
        .filter(|(k, _)| *k == "content")
        .map(|(_, u)| u)
        .collect();
    assert!(
        facts.iter().any(|u| *u == "/list/") && facts.iter().any(|u| *u == "/a/"),
        "the fold arranges outputs: {facts:?}"
    );
    assert!(
        content.iter().any(|u| *u == "a.md") && content.iter().any(|u| *u == "notes.txt"),
        "and holds the rows behind them: {content:?}"
    );
    assert!(
        !facts.is_empty() && !content.is_empty(),
        "one graph: a fold's edges are both kinds"
    );

    assert!(g.has(&inp("pics/unseen.png")));
    assert_eq!(needs(&g, &inp("pics/unseen.png")), vec![]);
}

#[test]
fn the_pull_orders_dependencies_before_dependents() {
    let db = load(&site("pull"));
    let g = Graph::of(&db);

    assert_eq!(g.pull(&out("/a/")), vec![inp("a.md"), out("/a/")]);

    let order = g.pull(&out("/list/"));
    assert_eq!(order.last(), Some(&out("/list/")), "{order:?}");
    for m in [inp("a.md"), inp("b.md")] {
        let at = order.iter().position(|n| *n == m).expect("a member");
        assert!(at < order.len() - 1, "{m:?} comes before the listing");
    }

    let order = g.pull(&out("/all.xml"));
    assert_eq!(order.last(), Some(&out("/all.xml")), "{order:?}");
    assert_eq!(
        order.iter().filter(|n| **n == out("/all.xml")).count(),
        1,
        "a fold that selects itself appears once: {order:?}"
    );
    assert!(order.contains(&out("/list/")), "{order:?}");
    assert!(order.contains(&inp("a.md")), "{order:?}");

    assert_eq!(g.pull(&out("/nowhere/")), Vec::<Node>::new());
}

#[test]
fn a_pool_fold_that_selects_itself_is_not_a_cycle() {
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
fn the_pull_publishes_a_cited_input_and_only_a_cited_one() {
    let dir = site("materialize");
    let (out_map, db) = built(&dir, None);

    assert!(
        out_map.contains_key("/pics/kite.png"),
        "the citation pulled it"
    );
    assert!(
        !out_map.contains_key("/pics/unseen.png"),
        "nothing cited it"
    );

    let g = Graph::of(&db);
    assert_eq!(
        needs(&g, &out("/pics/kite.png")),
        vec![("content", "pics/kite.png".to_string())]
    );
    assert!(!g.has(&out("/pics/unseen.png")), "no output, no node");

    assert!(
        needs(&g, &out("/a/")).contains(&("content", "pics/kite.png".to_string())),
        "{:?}",
        needs(&g, &out("/a/"))
    );
}

#[test]
fn an_output_minted_by_the_pull_sees_rung_zero() {
    let dir = site("rung0");
    let (_, db) = built(&dir, Some("hide"));
    let minted = db
        .routes
        .get(&Key::new("/pics/kite.png"))
        .expect("the pull minted it");
    assert_eq!(
        minted.fields.get("draft"),
        Some(&grackle_core::filter::Value::Bool(true)),
        "the profile forces `draft` on every route, minted ones included"
    );
    let (_, plain) = built(&site("rung0-plain"), None);
    assert_eq!(
        plain
            .routes
            .get(&Key::new("/pics/kite.png"))
            .expect("minted here too")
            .fields
            .get("draft"),
        None
    );
}

#[test]
fn a_changed_inputs_bytes_move_only_inside_its_fanout() {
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
