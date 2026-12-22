use anyhow::{Context, Result};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use crate::passes::preview;
use grackle_assemble::render::{self, Site};
use grackle_assemble::theme;
use grackle_config::Config;
use grackle_markup::markdown::Doc;
use grackle_model::SiteDb;

pub mod bodies;
pub mod emit;
pub mod postpass;
pub mod prepass;
pub mod pull;
pub mod types;

pub use crate::shells::search::search_docs;
pub(crate) use types::Backlink;
pub use types::{PageBody, SiteOutput, Stats};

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

pub fn build(cfg: &Config, db: &mut SiteDb, out: &Path) -> Result<Stats> {
    if let Err(e) = embed_changed(cfg, db) {
        eprintln!("grackle: embedding failed, using stale/absent vectors: {e:#}");
    }
    let (map, stats) = render_site(cfg, db)?;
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

/// Embeds changed posts. Call before a render.
pub fn embed_changed(cfg: &Config, db: &SiteDb) -> Result<()> {
    let cache = cfg.root().join("_cache/embeddings");
    let read_body = &grackle_source::store::read_body;
    let pending = grackle_graph::embed::load(db, cfg, &cache, read_body)?.pending;
    if pending.is_empty() {
        return Ok(());
    }
    println!("grackle: embedding {} changed posts…", pending.len());
    grackle_graph::embed::embed_pending(&cache, &pending)
}

pub fn render_site(cfg: &Config, db: &mut SiteDb) -> Result<(SiteOutput, Stats)> {
    render_site_forced(cfg, db, None)
}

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

pub struct Prep {
    pub icon: String,
    pub metas: render::Metas,
    pub attrs: render::HtmlAttrs,
    pub themes: theme::Themes,
    pub thumbs: grackle_media::thumbs::Renditions,
    pub bodies: HashMap<grackle_db::Key, Doc>,
    pub page_bodies: HashMap<String, PageBody>,
    pub linkspace: grackle_graph::links::LinkSpace,
    pub backlinks: HashMap<String, Vec<Backlink>>,
    pub rel_groups: HashMap<String, Vec<grackle_graph::relate::Group>>,
    pub css_urls: grackle_assemble::assets::CssUrls,
    pub chrome: preview::ChromeFacts,
    pub base: SiteOutput,
}

impl Prep {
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

    let fields = part_fields(cfg);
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
    {
        let locales: Vec<&str> = match cfg.pairing_axis() {
            Some((_, a)) => a.values.iter().map(String::as_str).collect(),
            None => Vec::new(),
        };
        grackle_assemble::slots::check_chrome_fills(themes.fills(), &root)?;
        let mut known = themes.identity_slots();
        known.push("chrome");
        for w in grackle_assemble::slots::unknown_stems(themes.fills(), &known, &locales) {
            eprintln!("grackle: {w}");
            db.warnings.push(w);
        }
    }

    let linkspace = grackle_graph::links::LinkSpace::new(cfg, db, &root);
    let bodies = bodies::render_bodies(cfg, db, &thumbs, &linkspace)?;
    let page_bodies = bodies::render_page_bodies(cfg, db, &site, &themes, &thumbs, &linkspace)?;

    let (backlinks, links_to) = prepass::backlinks_map(db, &bodies, &page_bodies, &cfg.site.url);

    let loaded = match grackle_graph::embed::load(
        db,
        cfg,
        &root.join("_cache/embeddings"),
        &grackle_source::store::read_body,
    ) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("grackle: embeddings unavailable, skipping related posts: {e:#}");
            grackle_graph::embed::Loaded {
                keys: Vec::new(),
                vectors: Vec::new(),
                pending: Vec::new(),
            }
        }
    };

    let rel_groups: HashMap<String, Vec<grackle_graph::relate::Group>> = {
        let relate = grackle_graph::relate::Engine::new(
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

pub(crate) fn part_fields(cfg: &Config) -> Vec<(String, grackle_config::schema::FieldType)> {
    cfg.schema
        .decls
        .iter()
        .filter_map(|(name, val)| {
            let ty = val.get("type")?.as_str()?;
            Some((name.clone(), grackle_config::schema::FieldType::parse(ty)?))
        })
        .collect()
}
