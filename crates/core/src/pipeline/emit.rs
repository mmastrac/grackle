use anyhow::{Context, Result};
use rayon::prelude::*;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::passes::Ctx;
use crate::passes::{listing, preview};
use crate::pipeline::postpass::strip_markers;
use crate::pipeline::prepass;
use crate::pipeline::types::{SiteOutput, Stats};
use grackle_assemble::chain;
use grackle_assemble::outline;
use grackle_assemble::parts;
use grackle_assemble::render;
use grackle_config::{Config, View};
use grackle_db::filter;
use grackle_model::{Route, Row, SiteDb};

pub type Trees = HashMap<PathBuf, Vec<grackle_model::OutlineNode>>;

/// What renders a route.
pub(crate) enum Kind<'a> {
    Post(&'a Row),
    Page(&'a Row),
    Copy(&'a Path),
    Landing(&'a str, &'a View),
    Listing(&'a str, &'a View),
    Fold(&'a str, &'a str),
    Search,
}

impl<'a> Kind<'a> {
    /// Returns nothing for a route that has no output.
    pub(crate) fn of(cfg: &'a Config, db: &'a SiteDb, r: &'a Route) -> Option<Kind<'a>> {
        let Some(name) = r.view.as_deref() else {
            let row = r.row.as_ref().and_then(|k| db.rows.get(k));
            return match row.filter(|p| p.rendered) {
                Some(p) if cfg.body_held(p) => Some(Kind::Post(p)),
                Some(p) => Some(Kind::Page(p)),
                None => r.source.as_deref().map(Kind::Copy),
            };
        };
        let v = cfg.views.get(name)?;
        match v.shell.as_deref() {
            Some("search") => Some(Kind::Search),
            Some(shell) => Some(Kind::Fold(name, shell)),
            None if r.content.is_some() || v.content.is_some() => Some(Kind::Landing(name, v)),
            None => v.layout.as_ref().map(|_| Kind::Listing(name, v)),
        }
    }

    fn count<'s>(&self, stats: &'s mut Stats) -> &'s mut usize {
        match self {
            Kind::Post(_) => &mut stats.posts,
            Kind::Page(_) => &mut stats.pages,
            Kind::Copy(_) => &mut stats.copied,
            Kind::Landing(..) | Kind::Listing(..) => &mut stats.listings,
            Kind::Fold(..) | Kind::Search => &mut stats.serialized,
        }
    }
}

pub(crate) fn run(ctx: &Ctx, out_map: &mut SiteOutput, stats: &mut Stats) -> Result<()> {
    let kinds = ctx
        .db
        .routes
        .iter()
        .filter_map(|r| Some((r, Kind::of(ctx.cfg, ctx.db, r)?)));
    let (posts, rest): (Vec<_>, Vec<_>) = kinds.partition(|(_, k)| matches!(k, Kind::Post(_)));
    let rendered: Vec<Option<Vec<u8>>> = posts
        .par_iter()
        .map(|(r, kind)| render(ctx, r, kind, &mut Trees::new()))
        .collect::<Result<_>>()?;
    let mut keep = |r: &Route, kind: &Kind, bytes: Option<Vec<u8>>| match bytes {
        Some(bytes) => {
            out_map.insert(r.url.clone(), bytes);
            *kind.count(stats) += 1;
        }
        None if ctx.page_bodies.get(&r.url).is_some_and(|b| b.skipped) => {
            stats.skipped.push(r.url.clone());
        }
        None => {}
    };
    for ((r, kind), bytes) in posts.iter().zip(rendered) {
        keep(r, kind, bytes);
    }
    let mut trees = Trees::new();
    for (r, kind) in &rest {
        // The search index is built after the other outputs.
        if !matches!(kind, Kind::Search) {
            keep(r, kind, render(ctx, r, kind, &mut trees)?);
        }
    }
    Ok(())
}

/// Renders one route for `build` and `serve`.
pub(crate) fn render(
    ctx: &Ctx,
    r: &Route,
    kind: &Kind,
    trees: &mut Trees,
) -> Result<Option<Vec<u8>>> {
    let html = match kind {
        Kind::Copy(src) => {
            let bytes = std::fs::read(src).with_context(|| format!("reading {}", src.display()))?;
            return Ok(Some(bytes));
        }
        Kind::Search => return Ok(None),
        Kind::Fold(view, shell) => Some(crate::shells::fold(ctx, r, view, shell)?),
        Kind::Post(p) => Some(post(ctx, r, p)?.into_bytes()),
        Kind::Page(p) => page(ctx, r, p, trees)?.map(String::into_bytes),
        Kind::Landing(view, v) => listing::landing(ctx, r, view, v, trees)?.map(String::into_bytes),
        Kind::Listing(view, v) => Some(listing::render(ctx, r, view, v)?.into_bytes()),
    };
    Ok(html.map(|mut bytes| {
        strip_markers(&mut bytes);
        bytes
    }))
}

fn post(ctx: &Ctx, r: &Route, p: &Row) -> Result<String> {
    let body = &ctx.bodies[&p.key];
    let frame = Frame::of_row(ctx, r, p, &body.heads);
    let main = Main {
        row: p,
        body: &body.whole,
        blocks: Some(&body.blocks),
        tree: false,
        trail: grackle_graph::trails::post_trail(ctx.cfg, ctx.db, p),
        section: Vec::new(),
    };
    document(ctx, r, &frame, main)
}

fn page(ctx: &Ctx, r: &Route, p: &Row, trees: &mut Trees) -> Result<Option<String>> {
    let Some(pb) = ctx.page_bodies.get(&r.url).filter(|pb| !pb.skipped) else {
        return Ok(None);
    };
    let own = outline::own_toc(p, pb.doc.as_ref());
    let body = format!("{}{}", pb.frag, outline::target_rules(&own));
    let frame = Frame::of_row(ctx, r, p, &pb.heads);
    let main = Main {
        row: p,
        body: &body,
        blocks: pb.doc.as_ref().map(|d| d.blocks.as_slice()),
        tree: true,
        trail: tree_trail(ctx, r, &frame),
        section: section_parts(ctx, trees, &p.rel, &r.url, &own),
    };
    document(ctx, r, &frame, main).map(Some)
}

/// What surrounds the content of every kind of page.
pub(crate) struct Frame<'a> {
    pub row: Option<&'a Row>,
    pub title: String,
    /// The address that the head declares.
    pub url: &'a str,
    pub lang: String,
    pub theme: Option<&'a str>,
    pub subtheme: Option<String>,
    pub heads: &'a [String],
}

impl<'a> Frame<'a> {
    fn of_row(ctx: &Ctx<'a>, r: &'a Route, p: &'a Row, heads: &'a [String]) -> Frame<'a> {
        let (theme, subtheme) = preview::resolve_theme(ctx.themes, r, p.theme.as_deref());
        Frame {
            row: Some(p),
            title: p.title.clone().unwrap_or_default(),
            url: &p.url,
            lang: ctx.cfg.pairing_member(p),
            theme,
            subtheme,
            heads,
        }
    }
}

/// Reads a field from the row, then the route.
struct Fields<'a>(Option<&'a Row>, &'a Route);

impl filter::Row for Fields<'_> {
    fn field(&self, name: &str) -> filter::Value {
        let own = self.0.map(|p| p.field(name));
        own.filter(|v| !matches!(v, filter::Value::Null))
            .unwrap_or_else(|| self.1.field(name))
    }
}

/// The content of a page that one row fills.
pub(crate) struct Main<'a> {
    pub row: &'a Row,
    pub body: &'a str,
    pub blocks: Option<&'a [String]>,
    pub tree: bool,
    pub trail: Vec<(String, Option<String>)>,
    pub section: Vec<parts::PartMap>,
}

pub(crate) fn document(ctx: &Ctx, r: &Route, frame: &Frame, main: Main) -> Result<String> {
    let shell = preview::axis_field(r, "shell").or(main.row.shell.as_deref());
    match shell {
        Some("raw") => return Ok(main.body.to_string()),
        Some("light_html") => return Ok(light(ctx, r, frame, main.body)),
        _ => {}
    }
    let theme = ctx.themes.get(frame.theme)?;
    let resolve_asset = |src: &str| ctx.asset_of(src);
    let groups = parts::relation_groups(
        ctx.cfg,
        ctx.db,
        theme.schemas(),
        &resolve_asset,
        ctx.rel_groups.get(frame.url).cloned().unwrap_or_default(),
    )?;
    let mut doc = parts::row(
        frame.title.clone(),
        r.url.clone(),
        main.tree,
        main.trail,
        main.section,
        main.body,
        groups,
    );
    doc.set_scope(parts::scope_chain(&main.row.rel));
    let fill = parts::FillOpts {
        blocks: main.blocks,
        thumbs: Some(ctx.thumbs),
        ..Default::default()
    };
    let inner = chain::document(
        theme,
        ctx.cfg,
        main.row,
        doc,
        main.body,
        &resolve_asset,
        fill,
    )?;
    wrap(ctx, r, frame, inner)
}

fn light(ctx: &Ctx, r: &Route, frame: &Frame, body: &str) -> String {
    let site = ctx.site.with_title(ctx.cfg.site_title(&frame.lang));
    let (head, html, attrs) = declared(ctx, r, frame, &site);
    chain::light_page(&head, &html, &attrs, ctx.profile, &r.axis, body)
}

type Attrs = Vec<(String, String)>;

/// Evaluates the declared head and element attributes.
fn declared(
    ctx: &Ctx,
    r: &Route,
    frame: &Frame,
    site: &render::Site,
) -> (render::Head, Attrs, Attrs) {
    let fields = Fields(frame.row, r);
    let attrs =
        |of: &_| render::eval_attrs(of, ctx.cfg, &fields, site, &frame.title, frame.url, &r.url);
    (
        prepass::page_head(ctx, r, site, &frame.title, frame.url, &fields, frame.heads),
        attrs(&ctx.attrs.html),
        attrs(&ctx.attrs.body),
    )
}

/// Puts the head and the theme around a page.
pub(crate) fn wrap(ctx: &Ctx, r: &Route, frame: &Frame, inner: String) -> Result<String> {
    let cfg = ctx.cfg;
    let lang = frame.lang.as_str();
    let site = ctx.site.with_title(cfg.site_title(lang));
    let (head, html_attrs, body_attrs) = declared(ctx, r, frame, &site);
    let dir = frame.row.and_then(|p| p.path.parent());
    chain::wrap(
        chain::Page {
            theme: ctx.themes.get(frame.theme)?,
            head_html: render::head_html(&head, &ctx.css_of(frame.theme), &cfg.html.head.include),
            site_title: site.title,
            source_dir: dir.unwrap_or(ctx.root_path()),
            lang,
            html_attrs,
            body_attrs,
            resolve_link: &preview::fill_link_resolver(cfg, ctx.linkspace, lang),
            subtheme: frame.subtheme.as_deref(),
            profile: ctx.profile,
            axis: &r.axis,
            axes: preview::axes_part(cfg, ctx.db, r),
            chrome: preview::chrome_input(cfg, ctx.chrome, lang),
        },
        inner,
    )
}

pub(crate) fn tree_trail(ctx: &Ctx, r: &Route, frame: &Frame) -> Vec<(String, Option<String>)> {
    parts::tree_trail(
        ctx.cfg,
        &frame.lang,
        &grackle_graph::trails::home_url(ctx.cfg, ctx.db, &frame.lang),
        &frame.title,
        &grackle_graph::trails::ancestors(ctx.cfg, ctx.db, &r.url),
    )
}

pub(crate) fn section_parts(
    ctx: &Ctx,
    trees: &mut Trees,
    rel: &Path,
    page_url: &str,
    own: &[grackle_model::OutlineNode],
) -> Vec<parts::PartMap> {
    let axis = ctx.cfg.pairing_axis();
    let pairing_keep = axis.map(|(_, a)| (a.field.as_str(), a.canonical().unwrap_or("")));
    outline::nearest(&ctx.db.sections, rel)
        .map(|sec| {
            let tree = trees
                .entry(sec.to_path_buf())
                .or_insert_with(|| outline::section_tree(ctx.db, sec, pairing_keep));
            match own.is_empty() {
                true => outline::to_parts(tree, page_url),
                false => outline::to_parts(&outline::graft_own(tree, page_url, own), page_url),
            }
        })
        .unwrap_or_default()
}
