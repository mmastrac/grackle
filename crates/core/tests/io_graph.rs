//! The graph: the `inputs` and `route_members` columns read as nodes and
//! edges.
//!
//! These hold the claims the reading makes rather than the join beneath it:
//!
//! 1. one graph, two edge kinds: a fold's edges are both kinds, a listing's
//!    are one, and the labels say which stage each demands;
//! 2. the pull orders dependencies before dependents, the output last;
//! 3. a pool fold selecting its own route is legal, which holds only while the
//!    two edge kinds are told apart;
//! 4. `materialize_referenced` pulls along the edges: a citation is an edge,
//!    and the output it mints is a node like any other, rung 0 included.
//!
//! Tests build a site where the claim needs bytes (the citation edge exists
//! only after the write pass, the minted output only after the pull), and load
//! one elsewhere.

use grackle_core::model::graph::{Demand, Graph, Node};
use grackle_core::model::Key;
use std::path::PathBuf;

mod support;
use support::{load, render_profile as built};

/// A 2x3 PNG, so an image row carries real image bytes.
const PNG: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x03, 0x08, 0x02, 0x00, 0x00, 0x00, 0x36, 0x88, 0x49,
    0xd6, 0x00, 0x00, 0x00, 0x16, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0x60, 0x10, 0x91, 0x03,
    0x21, 0x2e, 0x11, 0x39, 0x2e, 0x10, 0x4b, 0x44, 0x0e, 0x88, 0x00, 0x0d, 0x49, 0x01, 0x69, 0x37,
    0x8b, 0x8f, 0x82, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
];

/// One site with four shapes beside each other: two documents, a listing that
/// arranges them, a pool fold that arranges every output including its own, a
/// byte copy, and two on-demand images of which one is cited.
///
/// `extends = "none"` because the base's feed carries a wall-clock `<updated>`
/// and one test below builds the same site twice and diffs the bytes.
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

/// The edges into one node, as `("content"|"facts", label)` pairs, sorted so a
/// test compares sets rather than construction order.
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

// ---------------------------------------------------------------------------

/// The two columns name keys in different stores, and `/all.xml` carries both
/// edge kinds at once, so a traversal that knew only one could not
/// materialize it. A listing carries only content edges, a document one.
///
/// A content edge says the dependent's bytes read the dependency. A facts edge
/// says it reads only what planning already knows. The fold's facts edges
/// point at outputs and its content edges at the rows behind them, which is
/// what `join_arrangement` means.
///
/// Mutations, each red and each restored:
///
/// - drop the `route_members` loop from `graph::Graph::of`: the fold's facts
///   edges vanish and the two-kinds assertion fails, while every content edge
///   still stands;
/// - drop the `inputs` loop: every content edge goes, and with it the pull.
#[test]
fn one_graph_holds_both_edge_kinds() {
    let db = load(&site("edges"));
    let g = Graph::of(&db);

    assert_eq!(
        needs(&g, &out("/a/")),
        vec![("content", "a.md".to_string())]
    );

    // A listing arranges inputs, so it has no facts edge to carry.
    assert_eq!(
        needs(&g, &out("/list/")),
        vec![
            ("content", "a.md".to_string()),
            ("content", "b.md".to_string())
        ]
    );

    // The fold's facts edges name every route it selected, its own included,
    // and its content edges name the rows behind them.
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

    // Both stores are nodes whether or not anything joins them: the uncited
    // image has no output and is still in the graph.
    assert!(g.has(&inp("pics/unseen.png")));
    assert_eq!(needs(&g, &inp("pics/unseen.png")), vec![]);
}

/// The pull orders dependencies before dependents, the output last. It is
/// tested standalone because `serve` still rebuilds the world, so the entry
/// point has no caller yet.
///
/// The fold is where the two labels do different work. A content edge
/// recurses, so whatever the dependency itself needs comes before it. A facts
/// edge does not, because planning finished those, so the member appears as a
/// prerequisite and the walk stops. That is why `/all.xml`, which selects its
/// own route, yields a finite order.
///
/// Mutation, red and restored: reverse the content edge in `Graph::of`
/// (`g.add(to, from, ...)`) and `/a/` pulls nothing, so the order assertion
/// fails on the first case.
///
/// Making `pull` recurse into facts edges leaves every order here unchanged
/// (measured). A fold's `inputs` already holds the rows behind its members, so
/// the recursion re-finds what the fold's content edges named. The label earns
/// its keep at the cycle check below instead.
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

    // The fold's order is finite and ends at itself: its own facts edge is
    // not a step.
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

/// A pool fold with no `where` selects every route including its own, which is
/// what `io_folds.rs` asserts in `<loc>` form and what `/all.xml` does here.
/// Read as one undifferentiated graph that is a cycle, and every site with
/// such a fold would stop loading. The labels make it a facts edge: the fold
/// needs its member's URL and shell, which planning finished before any
/// content existed.
///
/// `load::check_graph` passes on every corpus site for a structural reason:
/// content edges run input to output, and an input has no incoming edge, so
/// the content subgraph is bipartite. `graph.rs`'s unit tests exercise the
/// detector itself, handing it an output-to-output content edge directly. A
/// strong address hashes an input's bytes, as does a rendition's transform,
/// while the page embedding a rendition reads only its address, which the
/// hashing rule makes a planning fact, so that edge is `Facts`.
/// `io_renditions.rs` asserts the predicate over a whole built site.
///
/// Mutations, each red and each restored:
///
/// - label `route_members` as `Demand::Content` in `Graph::of`: this site
///   stops loading with `dependency cycle: output /all.xml -> output
///   /all.xml`. The corpus does not tell the two apart, since grack.com's
///   sitemap says `dir || ext == "html"` and so excludes its own `.xml` route.
///   A from-less fold is what makes the loop;
/// - delete `check_graph`'s call in `load` alone and nothing goes red, because
///   nothing can build a cycle today. Delete it together with the mislabel
///   above and the site loads clean, publishing a fold that is its own content
///   dependency.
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

    // The graph carries that as a facts edge and stays acyclic.
    let g = Graph::of(&db);
    assert!(g
        .needs(&out("/all.xml"))
        .any(|e| e.from == out("/all.xml") && e.demand == Demand::Facts));
    assert!(
        g.check_acyclic().is_ok(),
        "a facts loop is legal: only content edges can cycle"
    );
}

/// `materialize_referenced` pulls along the graph's edges. A citation names a
/// URL, and `db.by_url` is the inputs database's address index, so resolving
/// one walks a content edge to the input at its far end. An input that
/// publishes on demand and has no `output` yet is a node the pull reached and
/// planning did not materialize, so the pass mints its output and the edge to
/// it. The `output` column is the "already done" test.
///
/// The uncited twin is the control: same rule, same extension, same directory,
/// no edge, no output.
///
/// Mutations, each red and each restored:
///
/// - seed `frontier` with an empty vector instead of `cited`: the edge is
///   dropped and the cited asset is not published, while the citing page still
///   ships with a link to nothing;
/// - drop the `row.output.is_some()` half of the guard: the asset is cited
///   from two finished documents, so it is minted twice, giving two outputs at
///   one URL and a doubled edge in the graph (measured);
/// - drop the minted route's `inputs: vec![key]`: the asset publishes with no
///   content edge, so its own output stands on nothing and `fanout` loses it.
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

    // The citing page gained the edge the render pass discovered in
    // `join_citations`.
    assert!(
        needs(&g, &out("/a/")).contains(&("content", "pics/kite.png".to_string())),
        "{:?}",
        needs(&g, &out("/a/"))
    );
}

/// `force_route_fields` cannot reach a route minted after the load returns, so
/// rung 0 is applied at every seam that mints an output. The typed values are
/// computed once at load (`SiteDb::forced_fields`) and applied at both seams.
///
/// These routes are byte publishes with no head, so nothing here moves bytes
/// today. The hole grows every time an output is minted at a new seam, and
/// strong addressing already mints inside the same loop under the same
/// `forced_fields`.
///
/// Mutations, each red and each restored: delete the `forced` loop in
/// `materialize_referenced` and the minted route carries nothing while every
/// other route on the build carries `draft`; delete `db.forced_fields = ...`
/// in `force_route_fields` and the same happens from the other end, while the
/// route half still passes, so the two lines are separately required.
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
    // The control: the value comes from the profile, so the default build's
    // minted route carries no `draft`.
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

/// Invalidation is a traversal of this graph, so every output whose bytes move
/// after an edit must lie inside `fanout(that input)`. `serve` rebuilds the
/// world today, so there is no live key set to compare against, and the test
/// compares the fanout against a rebuild instead. An output that moves and is
/// outside the set is a missing edge, which an incremental rebuild would ship
/// as a stale page.
///
/// The fanout is asserted non-trivial first, because a subset test that passes
/// by covering everything checks nothing.
///
/// Mutations, each red and each restored:
///
/// - drop the `if let Some(k) = &r.row` term in `load::join_arrangement` and
///   `/a/` leaves the fanout while its own bytes move;
/// - drop the `for rk in &r.route_members` term and `/search.bin` leaves. A
///   search index is binary and cites nothing, so the citation half of the
///   closure cannot cover for the arrangement half as it does for a listing.
///
/// Dropping `ins.extend(r.members...)` leaves this test green (measured),
/// because a listing links what it arranges, so `join_citations` re-derives
/// the same edge from the finished bytes. Arrangement and citation overlap
/// wherever an arrangement renders as links, which is why `viewed_by` and
/// `linked_from` are still two fields and why `inputs` may hold one edge from
/// two sources without double-counting.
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
