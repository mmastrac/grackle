//! The pull consumer: every URL a full `render_site` produces, the pull
//! side (`pull::route`, the prepass base map, or `on_demand`) reproduces
//! byte for byte, a body-only edit invalidates the changed input's fanout
//! and nothing else, a planning-visible change invalidates everything, and
//! a recorded citation invalidates its citer, which the planning graph
//! alone would miss.

use grackle_core::build::{self, pull};
use grackle_core::config::Config;
use grackle_core::model::{Key, SiteDb};
use grackle_core::pipeline::emit::Trees;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

mod support;

/// A 2x3 PNG, so an image row carries real image bytes.
const PNG: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x03, 0x08, 0x02, 0x00, 0x00, 0x00, 0x36, 0x88, 0x49,
    0xd6, 0x00, 0x00, 0x00, 0x16, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0x60, 0x10, 0x91, 0x03,
    0x21, 0x2e, 0x11, 0x39, 0x2e, 0x10, 0x4b, 0x44, 0x0e, 0x88, 0x00, 0x0d, 0x49, 0x01, 0x69, 0x37,
    0x8b, 0x8f, 0x82, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
];

/// `io_graph.rs`'s site with dates added, so the feed's `<updated>` is a pure
/// function of the rows and two renders agree byte for byte.
const SITE: &str = r#"
extends = "none"
[site]
url = "https://example.com"
title = "Pull"
author = "Tester"

[schema]
shell = { type = "string" }
date = { type = "date" }

[[collections]]
name = "objects"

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

[views.list]
path = "/list/"
from = "entries"
where = 'shell == "html"'
layout = "card"
title = "List"
content = "index.md"

[views.all]
path = "/all.xml"
shell = "sitemap"

[views.feed]
path = "/atom.xml"
shell = "atom"
from = "entries"
where = 'shell == "html"'

[views.search]
path = "/search.bin"
shell = "search"
where = 'shell == "html"'
"#;

const A_MD: &[u8] =
    b"---\ntitle: Ay\ndate: 2020-01-02\n---\nProse, and a picture: ![kite](/pics/kite.png)\n";
const B_MD: &[u8] = b"---\ntitle: Bee\ndate: 2020-01-03\n---\nMore prose.\n";

fn site(who: &str) -> PathBuf {
    let files: &[(&str, &[u8])] = &[
        ("grackle.toml", SITE.as_bytes()),
        ("a.md", A_MD),
        ("b.md", B_MD),
        // The landing body: `/list/` renders through the landing arm and its
        // spliced arrangement leaves view markers for the strip to remove.
        (
            "index.md",
            b"---\ntitle: Home\n---\nAll entries:\n\n{% view list %}\n",
        ),
        ("notes.txt", b"Bytes, verbatim.\n"),
        ("pics/kite.png", PNG),
        ("pics/unseen.png", PNG),
    ];
    support::site("io-pull", who, files)
}

/// Load and run the prepasses without emitting any route.
fn prepped(dir: &Path) -> (Config, SiteDb, build::Prep) {
    let cfg = Config::load(&dir.join("grackle.toml")).expect("the config loads");
    let mut db = grackle_source::load(&cfg).expect("the site loads");
    let (prep, _) = build::prepare(&cfg, &mut db, None).expect("the prepasses run");
    (cfg, db, prep)
}

fn planned(dir: &Path) -> pull::Facts {
    let (_, db, prep) = prepped(dir);
    pull::Facts::of(&db, &prep)
}

fn urls_of(inv: pull::Invalidate) -> std::collections::BTreeSet<String> {
    match inv {
        pull::Invalidate::All => panic!("expected a scoped invalidation"),
        pull::Invalidate::Urls(u) => u,
    }
}

/// Every URL the build produces, the pull reproduces byte for byte. The full
/// map is the oracle: a route materialized alone must not see different
/// prepass state than one materialized in company. Mutation, red and
/// restored: empty `pull`'s `stripped` and `/list/` ships its view markers,
/// which the build's `strip_view_markers` removes.
#[test]
fn a_pulled_route_matches_the_full_build() {
    let dir = site("parity");
    let (full, _) = support::built(&dir);

    let (cfg, db, prep) = prepped(&dir);
    let site = prep.site(&cfg);
    let ctx = prep.ctx(&cfg, &db, &site);
    let mut trees = Trees::new();
    let search: HashMap<String, Vec<u8>> = pull::search(&ctx)
        .expect("the search pass runs")
        .into_iter()
        .collect();

    for (url, expect) in &full {
        let got: Option<Vec<u8>> = match db.routes.get(&Key::new(url)) {
            Some(r) => pull::route(&ctx, r, &mut trees)
                .expect("the route renders")
                .and_then(|pairs| pairs.into_iter().find(|(u, _)| u == url).map(|(_, b)| b)),
            None => prep
                .base
                .get(url)
                .cloned()
                .or_else(|| search.get(url).cloned())
                .or_else(|| {
                    pull::on_demand(&db, url)
                        .expect("the row reads")
                        .map(|(_, b)| b)
                }),
        };
        let got = got.unwrap_or_else(|| panic!("{url} did not materialize"));
        assert!(got == *expect, "{url}: pulled bytes differ from the build");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A body-only edit keeps every planning fact, so the fanout is the whole
/// invalidation: the post, the listing that arranges it, and the folds whose
/// content edges reach it. `/a/` stays cached. Mutations, each red and each
/// restored: stop masking `version` in `row_print` and the edit reads as a
/// planning change (everything invalidates). Drop `invalidation`'s fanout
/// loop and the edit ships a stale `/b/`.
#[test]
fn a_body_edit_invalidates_the_fanout_and_nothing_else() {
    let dir = site("body-edit");
    let old = planned(&dir);
    std::fs::write(
        dir.join("b.md"),
        b"---\ntitle: Bee\ndate: 2020-01-03\n---\nMore prose, revised.\n",
    )
    .unwrap();
    let new = planned(&dir);

    let inv = pull::invalidation(&old, &new, &[Key::new("b.md")], &HashMap::new());
    let urls = urls_of(inv);
    for expect in ["/b/", "/list/", "/all.xml", "/search.bin", "/atom.xml"] {
        assert!(urls.contains(expect), "{expect} in {urls:?}");
    }
    assert!(!urls.contains("/a/"), "{urls:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A title is a planning fact: a listing card, a feed entry, or a trail can
/// carry it, so the edit invalidates everything. Mutation, red and restored:
/// drop the `old.prints != new.prints` term and the rename is treated as a
/// body edit.
#[test]
fn a_title_edit_invalidates_everything() {
    let dir = site("title-edit");
    let old = planned(&dir);
    std::fs::write(
        dir.join("b.md"),
        b"---\ntitle: Bee, renamed\ndate: 2020-01-03\n---\nMore prose.\n",
    )
    .unwrap();
    let new = planned(&dir);
    assert!(matches!(
        pull::invalidation(&old, &new, &[Key::new("b.md")], &HashMap::new()),
        pull::Invalidate::All
    ));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A changed file that is not a row (config, a theme, a slot fill) has no
/// input node to fan out from, so everything goes. An empty change set (the
/// re-embed poke) does the same.
#[test]
fn a_change_outside_the_rows_invalidates_everything() {
    let dir = site("typed-keys");
    let old = planned(&dir);
    let new = planned(&dir);
    assert!(matches!(
        pull::invalidation(&old, &new, &[Key::new("grackle.toml")], &HashMap::new()),
        pull::Invalidate::All
    ));
    let old = planned(&dir);
    let new = planned(&dir);
    assert!(matches!(
        pull::invalidation(&old, &new, &[], &HashMap::new()),
        pull::Invalidate::All
    ));
    let _ = std::fs::remove_dir_all(&dir);
}

/// A citation is an edge planning never sees: `/a/` embeds the kite and the
/// planning graph gives `/a/` no input edge to it. The record `serve` keeps
/// per materialized URL supplies the edge, so the image edit still
/// invalidates its citer. Mutation, red and restored: drop `invalidation`'s
/// cited loop and `/a/` stays cached with the old image.
#[test]
fn a_recorded_citation_invalidates_its_citer() {
    let dir = site("cited");
    let old = planned(&dir);
    let new = planned(&dir);
    let kite = Key::new("pics/kite.png");

    // The control: without the record, the planning fanout misses `/a/`.
    let bare = urls_of(pull::invalidation(
        &old,
        &new,
        std::slice::from_ref(&kite),
        &HashMap::new(),
    ));
    assert!(!bare.contains("/a/"), "{bare:?}");

    let old = planned(&dir);
    let new = planned(&dir);
    let cited = HashMap::from([
        ("/a/".to_string(), HashSet::from([kite.clone()])),
        ("/pics/kite.png".to_string(), HashSet::from([kite.clone()])),
    ]);
    let urls = urls_of(pull::invalidation(&old, &new, &[kite], &cited));
    assert!(urls.contains("/a/"), "{urls:?}");
    assert!(urls.contains("/pics/kite.png"), "{urls:?}");
    assert!(!urls.contains("/b/"), "{urls:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// `cited_keys` resolves what a materialized page cites, so the record above
/// is derivable from bytes alone: the kite resolves, the external link and
/// the unpublished twin do not appear.
#[test]
fn cited_keys_resolve_from_finished_bytes() {
    let dir = site("cited-keys");
    let (cfg, db, prep) = prepped(&dir);
    let site = prep.site(&cfg);
    let ctx = prep.ctx(&cfg, &db, &site);
    let mut trees = Trees::new();
    let r = db.routes.get(&Key::new("/a/")).expect("/a/ is planned");
    let pairs = pull::route(&ctx, r, &mut trees)
        .expect("the route renders")
        .expect("a post emits");
    let (_, bytes) = pairs.into_iter().find(|(u, _)| u == "/a/").unwrap();
    let keys = pull::cited_keys(&ctx, "/a/", &bytes);
    assert!(keys.contains(&Key::new("pics/kite.png")), "{keys:?}");
    assert!(!keys.contains(&Key::new("pics/unseen.png")), "{keys:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A watched path outside the root has no row key, and `serve` reads `None`
/// as "invalidate everything".
#[test]
fn a_path_outside_the_root_has_no_key() {
    assert_eq!(
        pull::changed_keys(Path::new("/site"), &[PathBuf::from("/elsewhere/x.md")]),
        None
    );
    assert_eq!(
        pull::changed_keys(Path::new("/site"), &[PathBuf::from("/site/a.md")]),
        Some(vec![Key::new("a.md")])
    );
}
