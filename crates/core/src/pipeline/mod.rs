//! Render the database to a set of URL -> bytes outputs.
//!
//! `prepare` computes everything the route emitters share (bodies, themes,
//! the link graph, stylesheets). `render_site` runs it and emits the whole
//! site in memory, keyed by URL. `build` writes that map to disk (AOT).
//! `serve` holds a [`Prep`] resident and materializes routes on request
//! (`pull`).

use anyhow::{Context, Result};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use crate::config::Config;
use crate::markdown::Doc;
use crate::model::SiteDb;
use crate::passes::preview;
use crate::render::{self, Site};
use crate::theme;

pub mod bodies;
pub mod emit;
pub mod postpass;
pub mod prepass;
pub mod pull;
pub mod types;

pub use crate::shells::search::search_docs;
pub(crate) use preview::asset_url;
pub(crate) use types::Backlink;
pub use types::{PageBody, SiteOutput, Stats};

/// A URL ending in `/` is served as that directory's index.html.
fn out_path(out: &Path, url: &str) -> PathBuf {
    let rel = url.trim_start_matches('/');
    if url.ends_with('/') || rel.is_empty() {
        out.join(rel).join("index.html")
    } else {
        out.join(rel)
    }
}

fn write(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    std::fs::write(path, bytes).with_context(|| format!("writing {}", path.display()))
}

/// Write a rendered site to a directory (AOT). Thin wrapper over `render_site`.
pub fn build(cfg: &Config, db: &mut SiteDb, out: &Path) -> Result<Stats> {
    // AOT builds publish, so they wait for fresh embeddings: bring the cache
    // current first, then render once with nothing pending.
    let cache = cfg.root().join("_cache/embeddings");
    if let Ok(l) = crate::embed::load(db, cfg, &cache) {
        if !l.pending.is_empty() {
            println!("grackle: embedding {} changed posts…", l.pending.len());
            if let Err(e) = crate::embed::embed_pending(&cache, &l.pending) {
                eprintln!("grackle: embedding failed, using stale/absent vectors: {e:#}");
            }
        }
    }
    let (map, stats) = render_site(cfg, db)?;
    // A publishing build refuses a stylesheet that did not compile. `serve`
    // makes the opposite call on the same data, see `Stats::css_errors`.
    // Nothing is written when this fires, so a failed build leaves the last
    // good output in place.
    if !stats.css_errors.is_empty() {
        anyhow::bail!(
            "{} stylesheet(s) failed to compile; refusing to publish:\n  {}",
            stats.css_errors.len(),
            stats.css_errors.join("\n  ")
        );
    }
    let _ = std::fs::remove_dir_all(out);
    std::fs::create_dir_all(out)?;
    for (url, bytes) in &map {
        write(&out_path(out, url), bytes)?;
    }
    Ok(stats)
}

pub fn render_site(cfg: &Config, db: &mut SiteDb) -> Result<(SiteOutput, Stats)> {
    render_site_forced(cfg, db, None)
}

/// `render_site` with `serve`'s `?theme=` override applied.
pub fn render_site_forced(
    cfg: &Config,
    db: &mut SiteDb,
    force_theme: Option<&str>,
) -> Result<(SiteOutput, Stats)> {
    let (mut prep, mut stats) = prepare(cfg, db, force_theme)?;
    let mut out_map = std::mem::take(&mut prep.base);
    let warnings = {
        let db = &*db;
        let site = prep.site(cfg);
        let ctx = prep.ctx(cfg, db, &site);
        emit::run(&ctx, &mut out_map, &mut stats)?;
        postpass::search(
            cfg,
            db,
            &prep.bodies,
            &prep.page_bodies,
            &prep.linkspace,
            &mut out_map,
            &mut stats,
        )?
    };
    db.warnings.extend(warnings);
    postpass::citations(cfg, db, &prep.thumbs, &mut out_map, &mut stats)?;

    Ok((out_map, stats))
}

/// Everything the route emitters share, computed once per database load.
///
/// Owns its data, so `serve` can keep one beside the `SiteDb` it came from
/// and render single routes across requests. [`Prep::ctx`] borrows it back
/// into the [`crate::passes::Ctx`] the emitters read.
pub struct Prep {
    /// The site icon's published URL, or empty when the tree has none.
    pub icon: String,
    pub metas: render::Metas,
    pub attrs: render::HtmlAttrs,
    pub themes: theme::Themes,
    pub thumbs: crate::thumbs::Renditions,
    /// Post bodies by row key. Tree bodies live in `page_bodies`.
    pub bodies: HashMap<grackle_db::Key, Doc>,
    pub page_bodies: HashMap<String, PageBody>,
    pub linkspace: crate::links::LinkSpace,
    pub backlinks: HashMap<String, Vec<Backlink>>,
    /// Relation groups per rendered row URL.
    pub rel_groups: HashMap<String, Vec<crate::relate::Group>>,
    pub css_urls: crate::assets::CssUrls,
    pub chrome: preview::ChromeFacts,
    /// Outputs the prepass already produced: thumbnails and stylesheets.
    pub base: SiteOutput,
}

impl Prep {
    /// The site facts at the canonical locale. Emitters re-title per route.
    pub fn site<'a>(&'a self, cfg: &'a Config) -> Site<'a> {
        let canon = cfg.pairing_canonical().unwrap_or("");
        Site {
            url: &cfg.site.url,
            baseurl: &cfg.site.baseurl,
            title: cfg.site_title(canon),
            author: &cfg.site.author,
            email: cfg.site.email.as_deref(),
            icon: &self.icon,
        }
    }

    /// The emitters' read context over this prep and the database it came
    /// from.
    pub fn ctx<'a>(
        &'a self,
        cfg: &'a Config,
        db: &'a SiteDb,
        site: &'a Site<'a>,
    ) -> crate::passes::Ctx<'a> {
        crate::passes::Ctx {
            cfg,
            db,
            site,
            themes: &self.themes,
            thumbs: &self.thumbs,
            bodies: &self.bodies,
            page_bodies: &self.page_bodies,
            linkspace: &self.linkspace,
            backlinks: &self.backlinks,
            rel_groups: &self.rel_groups,
            css_urls: &self.css_urls,
            root: cfg.root(),
            profile: cfg.profile.as_deref(),
            metas: &self.metas,
            attrs: &self.attrs,
            objects: db.by_name.values().flatten().collect(),
            chrome: &self.chrome,
        }
    }
}

/// Runs every prepass: bodies, themes, the link graph, relations, thumbnails
/// and stylesheets. Load warnings land in `db.warnings`. Pending embeddings
/// and stylesheet errors land in the returned [`Stats`] for the caller to
/// act on.
pub fn prepare(cfg: &Config, db: &mut SiteDb, force_theme: Option<&str>) -> Result<(Prep, Stats)> {
    let icon = prepass::site_icon(cfg, db);
    let canon = cfg.pairing_canonical().unwrap_or("");
    let site = Site {
        url: &cfg.site.url,
        baseurl: &cfg.site.baseurl,
        title: cfg.site_title(canon),
        author: &cfg.site.author,
        email: cfg.site.email.as_deref(),
        icon: &icon,
    };
    let metas = render::compile_metas(cfg, &db.declared)?;
    let attrs = render::compile_attrs(cfg, &db.declared)?;
    let mut stats = Stats::default();

    let root = cfg.root();
    let theme_dir = root.join("themes/default");

    let mut base: SiteOutput = BTreeMap::new();
    let thumbs = prepass::thumbs_pass(cfg, db, &root, &mut base, &mut stats)?;

    // Every theme directory under themes/, loaded once. Theme errors
    // (malformed fragment, unknown slot, arity violation) surface here, before
    // anything renders. Part vocabulary comes from fragments plus declared
    // field schemas.
    let fields = part_fields_from_cfg(cfg);
    let mut themes = theme::Themes::load_all(
        &root.join("themes"),
        &root,
        &fields,
        cfg.site.theme.as_deref(),
        &cfg.not_content()?,
    )
    .context("loading themes")?;
    if let Some(spec) = force_theme {
        themes.force_spec(spec).context("?theme= override")?;
    }
    let themes = themes;
    prepass::check_theme_names(cfg, db, &themes)?;
    // A `.slots/` file whose stem names no slot any loaded theme places fills
    // nothing, silently. The check lives here because slot names come from the
    // themes, which only exist once `load_all` has run. It warns rather than
    // failing the build. See `slots::unknown_stems`.
    {
        let locales: Vec<&str> = match cfg.pairing_axis() {
            Some((_, a)) => a.values.iter().map(String::as_str).collect(),
            None => Vec::new(),
        };
        crate::slots::check_chrome_fills(themes.fills(), &root)?;
        // `chrome` is the cluster override, consumed at theme load, but it
        // lives in `.slots/` like an identity slot.
        let mut known = themes.identity_slots();
        known.push("chrome");
        for w in crate::slots::unknown_stems(themes.fills(), &known, &locales) {
            eprintln!("grackle: {w}");
            db.warnings.push(w);
        }
    }

    // row/view links: the resolution space, once per build.
    let linkspace = crate::links::LinkSpace::new(cfg, db, &root);
    let bodies = bodies::render_bodies(cfg, db, &thumbs, &linkspace)?;
    let page_bodies = bodies::render_page_bodies(cfg, db, &site, &themes, &thumbs, &linkspace)?;

    // The link graph: scan every rendered body once, posts and pages alike,
    // and invert. The scan reads the same bytes that ship, so link and index
    // cannot desync.
    let (backlinks, links_to) = prepass::backlinks_map(db, &bodies, &page_bodies, &cfg.site.url);

    // Related posts: cache-only load. Fresh vectors where the cache has them,
    // stale ones where a post's text changed, None for never-seen posts.
    // Pending work goes back to the caller via Stats: `build` embeds before
    // rendering, `serve` embeds on a background thread and re-renders.
    let loaded = match crate::embed::load(db, cfg, &root.join("_cache/embeddings")) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("grackle: embeddings unavailable, skipping related posts: {e:#}");
            crate::embed::Loaded {
                keys: Vec::new(),
                vectors: Vec::new(),
                pending: Vec::new(),
            }
        }
    };
    stats.embed_pending = loaded.pending;

    // The relation engine: declared neighbour queries evaluated per row, with
    // the embedding vectors and the link graph in hand. Evaluated for every
    // rendered row up front into an owned map, so the engine's borrow of `db`
    // ends before the render passes need `&mut db` again.
    let rel_groups: HashMap<String, Vec<crate::relate::Group>> = {
        let relate = crate::relate::Engine::new(
            cfg,
            db,
            &loaded.keys,
            &loaded.vectors,
            &links_to,
            &backlinks,
        )?;
        db.rows
            .iter()
            .filter(|r| r.rendered)
            .map(|r| (r.url.clone(), relate.groups_for(r)))
            .collect()
    };

    // Stylesheets compile ahead of the pages that link them: in `hashed` mode
    // a sheet's URL is its content address, so the `<head>` must know it at
    // render time.
    let css_urls =
        postpass::stylesheets(cfg, db, &themes, &root, &theme_dir, &mut base, &mut stats)?;

    let chrome = preview::ChromeFacts::of(cfg, db);
    prepass::check_required_expands(&metas, db)?;

    Ok((
        Prep {
            icon,
            metas,
            attrs,
            themes,
            thumbs,
            bodies,
            page_bodies,
            linkspace,
            backlinks,
            rel_groups,
            css_urls,
            chrome,
            base,
        },
        stats,
    ))
}

/// Declared `[schema]` fields as part types for vocabulary derivation.
pub(crate) fn part_fields_from_cfg(
    cfg: &Config,
) -> Vec<(String, grackle_source::schema::FieldType)> {
    cfg.schema
        .decls
        .iter()
        .filter_map(|(name, val)| {
            let ty = val.get("type")?.as_str()?;
            Some((name.clone(), grackle_source::schema::FieldType::parse(ty)?))
        })
        .collect()
}
