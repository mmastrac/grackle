//! Rendering passes over the route table.
//!
//! One walk of `db.routes`. Aggregate (layouted, non-landing) routes go through
//! the listing pass. `layout` / `variant` only pick the member face. Everything
//! a pass may read is in [`Ctx`], built once and borrowed immutably.

use anyhow::Result;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::config::{Config, View};
use crate::markdown::Doc;
use crate::model::{Route, SiteDb};
use crate::pipeline::{Backlink, PageBody, SiteOutput, Stats};
use crate::render::Site;
use crate::theme;

pub mod listing;
pub mod preview;

/// Everything a pass may read. A pass renders from the database and the
/// prepasses. No pass reads another pass's output.
pub struct Ctx<'a> {
    pub cfg: &'a Config,
    pub db: &'a SiteDb,
    pub site: &'a Site<'a>,
    /// Every theme. A pass resolves the row's own. No default-theme handle
    /// here: reaching for one is how two themes end up rendering one route.
    pub themes: &'a theme::Themes,
    pub thumbs: &'a crate::thumbs::Renditions,
    /// Post bodies, held from the loader. Tree bodies are re-read into
    /// `page_bodies`, and a listing over tree rows finds them there.
    pub bodies: &'a HashMap<grackle_db::Key, Doc>,
    pub page_bodies: &'a HashMap<String, PageBody>,
    pub linkspace: &'a crate::links::LinkSpace,
    pub backlinks: &'a HashMap<String, Vec<Backlink>>,
    /// Relation groups per row URL, evaluated once after the link graph.
    pub rel_groups: &'a HashMap<String, Vec<crate::relate::Group>>,
    /// Theme-to-URL map for stylesheets, resolved once after they compile.
    pub css_urls: &'a crate::assets::CssUrls,
    pub root: PathBuf,
    pub profile: Option<&'a str>,
    /// `[html.head.meta]`, compiled once.
    pub metas: &'a crate::render::Metas,
    /// `[html.html.attribute]` / `[html.body.attribute]`, compiled once.
    pub attrs: &'a crate::render::HtmlAttrs,
    /// Picture rows (`width` set). A listing asks per member whether the row is
    /// the picture, and the membership list is a Vec.
    pub objects: std::collections::HashSet<&'a crate::model::Key>,
    /// Chrome-part facts, computed once per build.
    pub chrome: &'a preview::ChromeFacts,
}

impl<'a> Ctx<'a> {
    /// The URL a theme's stylesheet is linked at, resolved per
    /// `[assets] addressing`: `stable` keeps `/css/main.css`, `hashed` a
    /// content address.
    pub fn css_of(&self, theme: Option<&str>) -> String {
        self.css_urls.of(&self.cfg.site.baseurl, theme)
    }

    /// The route's pairing-axis member, or the site default.
    pub fn pairing_member(&self, r: &Route) -> String {
        self.cfg.pairing_member(r)
    }

    /// A source's published asset URL: its default rendition when one exists,
    /// else the original under `baseurl`.
    pub fn asset_of(&self, src: &str) -> String {
        crate::thumbs::default_of(self.thumbs, src)
            .map(|t| t.url.clone())
            .unwrap_or_else(|| preview::asset_url(&self.cfg.site.baseurl, src))
    }

    pub fn root_path(&self) -> &Path {
        &self.root
    }

    /// The members' theme when they all name the same one, else `None`.
    /// Only the name lifts, since a subtheme token belongs to one row.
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

/// One rendering pass over aggregate (layouted, non-landing) routes.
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

/// Walk the route table once, sending every layouted non-landing route to the
/// aggregate passes.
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
        // A route that claims a content row renders in the landing pass, from
        // the view's literal `content` or from a templated one that resolved to
        // a row for this route. A route that declined a templated
        // `default_content` has no `Route.content` and lists here as usual.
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
