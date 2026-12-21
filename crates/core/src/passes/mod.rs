use anyhow::Result;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::pipeline::{Backlink, PageBody, SiteOutput, Stats};
use grackle_assemble::render::Site;
use grackle_assemble::theme;
use grackle_markup::markdown::Doc;
use grackle_model::{Route, SiteDb};
use grackle_source::config::{Config, View};

pub mod listing;
pub mod preview;

pub struct Ctx<'a> {
    pub cfg: &'a Config,
    pub db: &'a SiteDb,
    pub site: &'a Site<'a>,
    pub themes: &'a theme::Themes,
    pub thumbs: &'a grackle_media::thumbs::Renditions,
    pub bodies: &'a HashMap<grackle_db::Key, Doc>,
    pub page_bodies: &'a HashMap<String, PageBody>,
    pub linkspace: &'a grackle_graph::links::LinkSpace,
    pub backlinks: &'a HashMap<String, Vec<Backlink>>,
    pub rel_groups: &'a HashMap<String, Vec<grackle_graph::relate::Group>>,
    pub css_urls: &'a grackle_assemble::assets::CssUrls,
    pub root: PathBuf,
    pub profile: Option<&'a str>,
    pub metas: &'a grackle_assemble::render::Metas,
    pub attrs: &'a grackle_assemble::render::HtmlAttrs,
    pub objects: std::collections::HashSet<&'a grackle_model::Key>,
    pub chrome: &'a preview::ChromeFacts,
}

impl<'a> Ctx<'a> {
    pub fn css_of(&self, theme: Option<&str>) -> String {
        self.css_urls.of(&self.cfg.site.baseurl, theme)
    }

    pub fn pairing_member(&self, r: &Route) -> String {
        self.cfg.pairing_member(r)
    }

    pub fn asset_of(&self, src: &str) -> String {
        grackle_media::thumbs::default_of(self.thumbs, src)
            .map(|t| t.url.clone())
            .unwrap_or_else(|| grackle_assemble::assets::asset_url(&self.cfg.site.baseurl, src))
    }

    pub fn root_path(&self) -> &Path {
        &self.root
    }

    pub fn unanimous_theme(&self, r: &Route) -> Option<&'a str> {
        let mut names = r.members.iter().map(|k| {
            self.db
                .rows
                .get(k)
                .and_then(|row| row.theme.as_deref())
                .map(|s| theme::split_spec(s).0)
        });
        match names.next().flatten() {
            Some(first) if names.all(|n| n == Some(first)) => Some(first),
            _ => None,
        }
    }
}

pub trait Pass {
    fn render(
        &self,
        ctx: &Ctx,
        r: &Route,
        view: &str,
        v: &View,
        out: &mut SiteOutput,
        stats: &mut Stats,
    ) -> Result<()>;
}

pub fn all() -> Vec<Box<dyn Pass>> {
    vec![Box::new(listing::Listing)]
}

pub fn run(
    ctx: &Ctx,
    passes: &[Box<dyn Pass>],
    out: &mut SiteOutput,
    stats: &mut Stats,
) -> Result<()> {
    for r in &ctx.db.routes {
        let Some(view) = &r.view else { continue };
        let Some(v) = ctx.cfg.views.get(view) else {
            continue;
        };
        if v.content.is_some() || r.content.is_some() {
            continue;
        }
        if v.layout.is_none() {
            continue;
        }
        for p in passes {
            p.render(ctx, r, view, v, out, stats)?;
        }
    }
    Ok(())
}
