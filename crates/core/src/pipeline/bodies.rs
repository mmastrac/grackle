use anyhow::Result;
use rayon::prelude::*;
use std::collections::{BTreeSet, HashMap};
use std::path::Path;

use crate::passes::preview::resolve_theme;
use crate::pipeline::emit::Kind;
use crate::tags;
use grackle_assemble::render::Site;
use grackle_assemble::theme::{Theme, Themes};
use grackle_config::Config;
use grackle_markup::markdown::Doc;
use grackle_media::thumbs::Renditions;
use grackle_model::{Route, Row, SiteDb};

/// The rendered body of every post and page, by URL.
pub struct Bodies(HashMap<String, Doc>);

impl Bodies {
    pub(crate) fn at(&self, url: &str) -> Option<&Doc> {
        self.0.get(url)
    }

    /// Returns the body at the row's canonical URL.
    pub(crate) fn of_row(&self, p: &Row) -> Option<&Doc> {
        self.at(&p.url)
    }

    pub(crate) fn html(&self, p: &Row) -> &str {
        self.of_row(p).map_or("", |d| d.whole.as_str())
    }
}

/// What every body on a site is rendered against.
pub(crate) struct Renderer<'a> {
    pub cfg: &'a Config,
    pub db: &'a SiteDb,
    pub site: &'a Site<'a>,
    pub thumbs: &'a Renditions,
    pub links: &'a grackle_graph::links::LinkSpace,
}

/// The page that shows a body.
pub(crate) struct Place<'a> {
    pub url: &'a str,
    pub lang: &'a str,
    pub theme: &'a Theme,
    /// A view and the text that stands for it.
    pub embed: Option<(&'a str, &'a str)>,
}

impl Renderer<'_> {
    /// Also returns the unknown tags that expansion left in place.
    pub(crate) fn all(&self, themes: &Themes) -> Result<(Bodies, Vec<String>)> {
        let shown: Vec<(&Route, &Row)> = self
            .db
            .routes
            .iter()
            .filter_map(|r| match Kind::of(self.cfg, self.db, r)? {
                Kind::Post(p) | Kind::Page(p) => Some((r, p)),
                _ => None,
            })
            .filter(|(_, p)| !has_extension(p, &["scss", "sass"]))
            .collect();
        // The first error in route order is reported.
        let docs: Vec<Result<(Doc, bool)>> = shown
            .par_iter()
            .map(|(r, p)| {
                let theme = resolve_theme(themes, r, p.theme.as_deref()).0;
                let place = Place {
                    url: &r.url,
                    lang: &self.cfg.pairing_member(*p),
                    theme: themes.get(theme)?,
                    embed: None,
                };
                self.one(p, &place)
            })
            .collect();
        let mut bodies = HashMap::new();
        let mut unknown = Vec::new();
        for ((r, _), doc) in shown.iter().zip(docs) {
            let (doc, leftover) = doc?;
            if leftover {
                unknown.push(r.url.clone());
            }
            bodies.insert(r.url.clone(), doc);
        }
        Ok((Bodies(bodies), unknown))
    }

    /// Renders one body. The flag marks an unknown tag.
    pub(crate) fn one(&self, p: &Row, place: &Place) -> Result<(Doc, bool)> {
        let cfg = self.cfg;
        let source = p.path.display().to_string();
        let cx = tags::Ctx {
            includes: Some(cfg.root().join("_includes")),
            site: Some(self.site),
            thumbs: Some(self.thumbs),
            theme: Some(place.theme),
            widgets: Some(&cfg.widgets),
            cfg: Some(cfg),
            row: Some(p),
            links: Some(self.links),
            embed: place.embed,
            ..tags::Ctx::new(self.db, &cfg.site.baseurl, source.clone())
        };
        let body = grackle_source::store::read_body(&p.path)?;
        let body = tags::desugar_math(&body, &source, cfg.widgets.contains_key("math"))?;
        let mut used = BTreeSet::new();
        let expanded = tags::expand_used(&body, &cx, &mut used)?;
        let dir = p.rel.parent().map(Path::to_path_buf).unwrap_or_default();
        let rel = p.rel.to_string_lossy();
        let embeds = body.contains("{% view");
        let resolve = |form: grackle_markup::Cite, href: &str| {
            if embeds && self.links.is_route(href) {
                return Ok(None);
            }
            let (url, lang) = (place.url, place.lang);
            grackle_graph::links::resolve(cfg, self.links, &dir, url, lang, &rel, form, href)
        };
        let markdown = has_extension(p, &["md", "markdown"]);
        let doc = grackle_markup::markdown::render_source(&expanded, markdown, &resolve)?;
        let doc = Doc {
            heads: widget_heads(cfg, &used),
            ..doc
        };
        Ok((doc, expanded.contains("{%")))
    }
}

fn has_extension(p: &Row, known: &[&str]) -> bool {
    let ext = p.path.extension().and_then(|e| e.to_str());
    ext.is_some_and(|e| known.contains(&e))
}

fn widget_heads(cfg: &Config, used: &BTreeSet<String>) -> Vec<String> {
    let mut heads = Vec::new();
    for name in used {
        if let Some(h) = cfg.widgets.get(name).and_then(|d| d.head.as_ref()) {
            if !heads.contains(h) {
                heads.push(h.clone());
            }
        }
    }
    heads
}
