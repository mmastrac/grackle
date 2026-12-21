use anyhow::{Context, Result};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::hash::{Hash, Hasher};

use crate::passes::Ctx;
use crate::pipeline::types::{SiteOutput, Stats};
use crate::pipeline::{emit, postpass, Backlink, Prep};
use grackle_model::graph::{Graph, Node};
use grackle_model::{Key, Route, Row, SiteDb};

pub type Outputs = Vec<(String, Vec<u8>)>;

pub fn route(ctx: &Ctx, r: &Route, trees: &mut emit::Trees) -> Result<Option<Outputs>> {
    let one = |bytes: Vec<u8>| Some(vec![(r.url.clone(), bytes)]);
    if let Some(view) = &r.view {
        let Some(v) = ctx.cfg.views.get(view) else {
            return Ok(None);
        };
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

pub fn cited_keys(ctx: &Ctx, url: &str, bytes: &[u8]) -> HashSet<Key> {
    let mut keys = HashSet::new();
    let Ok(text) = std::str::from_utf8(bytes) else {
        return keys;
    };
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

pub struct Facts {
    pub graph: Graph,
    prints: HashMap<Key, u64>,
    pub urls: BTreeSet<String>,
    backlinks: HashMap<String, Vec<Backlink>>,
    rel_groups: HashMap<String, Vec<grackle_graph::relate::Group>>,
}

impl Facts {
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

pub enum Invalidate {
    All,
    Urls(BTreeSet<String>),
}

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
