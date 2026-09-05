//! The pull half of `serve`: one output on request, and what a save
//! invalidates. `route` renders one planned route through the emitters.
//! `on_demand` reads a lazily-routed row a request reached before any
//! citation did, so `serve` can publish rows an AOT build would not.
//! [`Facts`] and [`invalidation`] scope a save: `Graph::fanout` for a body
//! edit, everything for a change planning can see.

use anyhow::{Context, Result};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::hash::{Hash, Hasher};

use crate::model::graph::{Graph, Node};
use crate::model::{Key, Route, Row, SiteDb};
use crate::passes::Ctx;
use crate::pipeline::types::{SiteOutput, Stats};
use crate::pipeline::{emit, postpass, Backlink, Prep};

/// Materialized `(url, bytes)` pairs from one render.
pub type Outputs = Vec<(String, Vec<u8>)>;

/// Renders one route. Returns every pair the render produced: one for most
/// shapes, several for a search fold (index, loader, wasm). Returns `None`
/// for a route that emits nothing (a skipped page).
pub fn route(ctx: &Ctx, r: &Route, trees: &mut emit::Trees) -> Result<Option<Outputs>> {
    let one = |bytes: Vec<u8>| Some(vec![(r.url.clone(), bytes)]);
    if let Some(view) = &r.view {
        let Some(v) = ctx.cfg.views.get(view) else {
            return Ok(None);
        };
        // Emit order decides collisions in `run`, so a fold shell beats a
        // layout here too.
        if v.shell.as_deref() == Some("search") {
            return Ok(Some(search(ctx)?));
        }
        if let Some(bytes) = crate::shells::fold(ctx, r)? {
            return Ok(one(bytes));
        }
        if v.content.is_some() || r.content.is_some() {
            return Ok(emit::landing(ctx, r, trees)?
                .map(|h| stripped(h.into_bytes()))
                .and_then(one));
        }
        if v.layout.is_some() {
            let mut scratch = SiteOutput::new();
            let mut stats = Stats::default();
            for p in crate::passes::all() {
                p.render(ctx, r, view, v, &mut scratch, &mut stats)?;
            }
            return Ok(Some(
                scratch.into_iter().map(|(u, b)| (u, stripped(b))).collect(),
            ));
        }
        return Ok(None);
    }
    if let Some(html) = emit::post(ctx, r)? {
        return Ok(one(stripped(html.into_bytes())));
    }
    Ok(match emit::page(ctx, r, trees)? {
        Some(emit::PageOut::Page(b)) => one(stripped(b)),
        Some(emit::PageOut::Copied(b)) => one(b),
        Some(emit::PageOut::Skipped) | None => None,
    })
}

/// Every search artifact from one index build: each fold's index, the loader
/// and the wasm. One pass reads every body, so `serve` refreshes these per
/// version rather than per request.
pub fn search(ctx: &Ctx) -> Result<Outputs> {
    let mut scratch = SiteOutput::new();
    let mut stats = Stats::default();
    crate::shells::search::search_pass(
        ctx.cfg,
        ctx.db,
        ctx.bodies,
        ctx.page_bodies,
        &mut scratch,
        &mut stats,
    )?;
    Ok(scratch.into_iter().collect())
}

fn stripped(mut bytes: Vec<u8>) -> Vec<u8> {
    postpass::strip_markers(&mut bytes);
    bytes
}

/// A lazily-published row's bytes for a URL no planned route answers:
/// its strong address, or an `on_demand` rule's URL. Returns `None` when no
/// row publishes there.
pub fn on_demand(db: &SiteDb, url: &str) -> Result<Option<(Key, Vec<u8>)>> {
    for key in postpass::resolve_citation(db, url) {
        let Some(row) = db.rows.get(&key) else {
            continue;
        };
        let lazy = row.strong_url.as_deref() == Some(url) || (row.on_demand && row.url == url);
        if !lazy {
            continue;
        }
        let bytes = std::fs::read(&row.path)
            .with_context(|| format!("on-demand publish: reading {}", row.path.display()))?;
        return Ok(Some((key, bytes)));
    }
    Ok(None)
}

/// The rows a rendered output's citations resolve to, rendition addresses
/// included. `serve` records these per materialized URL: they are the edges
/// `join_citations` would add at build, discovered the same way, so a change
/// to a cited row invalidates its citers.
pub fn cited_keys(ctx: &Ctx, url: &str, bytes: &[u8]) -> HashSet<Key> {
    let mut keys = HashSet::new();
    let Ok(text) = std::str::from_utf8(bytes) else {
        return keys;
    };
    // A rendition address names its source rows, as `join_renditions` reads it.
    let mut thumb_src: HashMap<&str, &str> = HashMap::new();
    for (ask, t) in ctx.thumbs {
        thumb_src.insert(t.address.as_str(), ask.src.as_str());
        thumb_src.insert(t.url.as_str(), ask.src.as_str());
    }
    for cited in postpass::cited_urls(text, url, &ctx.cfg.site.url) {
        keys.extend(postpass::resolve_citation(ctx.db, &cited));
        if let Some(src) = thumb_src.get(cited.as_str()) {
            keys.insert(Key::new(src));
        }
    }
    keys
}

/// One version's planning outcome, kept across rebuilds so [`invalidation`]
/// can compare the world before a save with the world after it.
pub struct Facts {
    /// The planning graph, for the fanout and the pull order.
    pub graph: Graph,
    /// Per-row planning fingerprint: every fact except the body-tracking
    /// columns (`version`, `body_bytes`, `size`) and the load-derived output
    /// links.
    prints: HashMap<Key, u64>,
    /// Every planned URL.
    pub urls: BTreeSet<String>,
    backlinks: HashMap<String, Vec<Backlink>>,
    rel_groups: HashMap<String, Vec<crate::relate::Group>>,
}

impl Facts {
    /// Reads one loaded version's planning outcome.
    pub fn of(db: &SiteDb, prep: &Prep) -> Facts {
        Facts {
            graph: Graph::of(db),
            prints: db
                .rows
                .iter()
                .map(|p| (p.key.clone(), row_print(p)))
                .collect(),
            urls: db.routes.iter().map(|r| r.url.clone()).collect(),
            backlinks: prep.backlinks.clone(),
            rel_groups: prep.rel_groups.clone(),
        }
    }
}

/// The row's serialized form minus the columns a body edit moves, hashed.
/// Equal prints across a save mean planning saw the same row.
fn row_print(p: &Row) -> u64 {
    let mut v = serde_json::to_value(p).unwrap_or_default();
    if let Some(m) = v.as_object_mut() {
        for body_tracking in [
            "version",
            "body_bytes",
            "size",
            "output",
            "alternates",
            "viewed_by",
        ] {
            m.remove(body_tracking);
        }
    }
    let mut h = std::hash::DefaultHasher::new();
    v.to_string().hash(&mut h);
    h.finish()
}

/// What a save invalidates.
pub enum Invalidate {
    /// Every cached output.
    All,
    /// Only these URLs.
    Urls(BTreeSet<String>),
}

/// Decides what `changed` row keys invalidate, comparing planning on each
/// side of the save. A body-only edit invalidates the changed inputs'
/// `Graph::fanout`, the URLs whose recorded citations reach a changed row,
/// and the URLs whose backlinks or relation groups moved. Anything else — a
/// planning fact, a file that is no row, an empty change set — invalidates
/// all, because planning facts can reach any output.
pub fn invalidation(
    old: &Facts,
    new: &Facts,
    changed: &[Key],
    cited: &HashMap<String, HashSet<Key>>,
) -> Invalidate {
    if changed.is_empty()
        || changed.iter().any(|k| !new.prints.contains_key(k))
        || old.prints != new.prints
        || old.urls != new.urls
    {
        return Invalidate::All;
    }
    let mut urls: BTreeSet<String> = BTreeSet::new();
    // Equal prints and URLs mean both sides planned the same graph, so the
    // new one answers for both.
    for k in changed {
        for out in new.graph.fanout(&Node::Input(k.clone())) {
            urls.insert(out.key().to_string());
        }
    }
    for (url, keys) in cited {
        if changed.iter().any(|k| keys.contains(k)) {
            urls.insert(url.clone());
        }
    }
    // Cross-page reads the graph does not carry: a backlink box reads its
    // citers' titles, a relation group its neighbours' bodies.
    for url in old.backlinks.keys().chain(new.backlinks.keys()) {
        if old.backlinks.get(url) != new.backlinks.get(url) {
            urls.insert(url.clone());
        }
    }
    for url in old.rel_groups.keys().chain(new.rel_groups.keys()) {
        if old.rel_groups.get(url) != new.rel_groups.get(url) {
            urls.insert(url.clone());
        }
    }
    Invalidate::Urls(urls)
}

/// Changed paths as row keys, root-relative. `None` when a path is outside
/// the root (a watched theme symlink target, the dev base), which no row key
/// can name.
pub fn changed_keys(root: &std::path::Path, paths: &[std::path::PathBuf]) -> Option<Vec<Key>> {
    paths
        .iter()
        .map(|p| {
            p.strip_prefix(root)
                .ok()
                .map(|rel| Key::new(rel.to_string_lossy()))
        })
        .collect()
}
