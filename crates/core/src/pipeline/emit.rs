use anyhow::{bail, Context, Result};
use rayon::prelude::*;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::passes::Ctx;
use crate::passes::{listing, preview};
use crate::pipeline::bodies::widget_heads;
use crate::pipeline::postpass::strip_markers;
use crate::pipeline::prepass;
use crate::pipeline::types::{SiteOutput, Stats};
use crate::tags;
use grackle_assemble::chain;
use grackle_assemble::parts;
use grackle_assemble::render::{self, Theme};
use grackle_config::{Config, View};
use grackle_model::{Route, Row, SiteDb};
use grackle_source::store::split_front_matter;

pub type Trees = HashMap<PathBuf, Vec<grackle_assemble::outline::Node>>;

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
        Kind::Post(p) => post(ctx, r, p)?.map(String::into_bytes),
        Kind::Page(p) => page(ctx, r, p, trees)?.map(String::into_bytes),
        Kind::Landing(view, v) => landing(ctx, r, view, v, trees)?.map(String::into_bytes),
        Kind::Listing(view, v) => Some(listing::render(ctx, r, view, v)?.into_bytes()),
    };
    Ok(html.map(|mut bytes| {
        strip_markers(&mut bytes);
        bytes
    }))
}

fn post(ctx: &Ctx, r: &Route, p: &Row) -> Result<Option<String>> {
    let (cfg, db) = (ctx.cfg, ctx.db);
    let resolve_asset = |src: &str| ctx.asset_of(src);
    let lang = cfg.pairing_member(p);
    let site = ctx.site.with_title(cfg.site_title(lang.as_str()));
    let title = p.title.as_deref().unwrap_or_default();
    let heads = &ctx.bodies[&p.key].heads;
    let head = prepass::page_head(ctx, r, &site, title, &p.url, p, heads);
    let trail = grackle_graph::trails::post_trail(cfg, db, p);
    let whole = ctx.bodies[&p.key].whole.as_str();
    let (theme_name, subtheme) = preview::resolve_theme(ctx.themes, r, p.theme.as_deref());
    let row_thm = ctx.themes.get(theme_name)?;
    let groups = parts::relation_groups(
        cfg,
        db,
        row_thm.schemas(),
        &resolve_asset,
        ctx.rel_groups.get(&p.url).cloned().unwrap_or_default(),
    )?;
    let doc = parts::document(p, whole, trail, groups);
    let dir = p.path.parent().unwrap_or(ctx.root_path());
    let (html_attrs, body_attrs) = (
        render::eval_attrs(&ctx.attrs.html, cfg, p, &site, &head.title, &p.url),
        render::eval_attrs(&ctx.attrs.body, cfg, p, &site, &head.title, &p.url),
    );
    let html = chain::document_page(
        chain::Page {
            theme: row_thm,
            head_html: render::head_html(
                &head,
                &ctx.css_urls.of(&cfg.site.baseurl, theme_name),
                &cfg.html.head.include,
            ),
            site_title: site.title,
            source_dir: dir,
            lang: lang.as_str(),
            html_attrs,
            body_attrs,
            resolve_link: &preview::fill_link_resolver(cfg, ctx.linkspace, lang.as_str()),
            subtheme: subtheme.as_deref(),
            profile: ctx.profile,
            axis: &r.axis,
            axes: preview::axes_part(cfg, db, r),
            chrome: preview::chrome_input(cfg, ctx.chrome, lang.as_str()),
        },
        cfg,
        Some(p),
        doc,
        whole,
        &resolve_asset,
        parts::FillOpts {
            blocks: Some(ctx.bodies[&p.key].blocks.as_slice()),
            thumbs: Some(ctx.thumbs),
            ..Default::default()
        },
    )?;
    Ok(Some(html))
}

fn landing(
    ctx: &Ctx,
    r: &Route,
    view: &str,
    v: &View,
    trees: &mut Trees,
) -> Result<Option<String>> {
    let (cfg, db) = (ctx.cfg, ctx.db);
    let resolve_asset = |src: &str| ctx.asset_of(src);
    let Some(content) = r.content.as_deref().or(v.content.as_deref()) else {
        return Ok(None);
    };
    let loc_owned = cfg.pairing_member(r);
    let loc = loc_owned.as_str();

    let sibs = db.by_logical.get(content).cloned().unwrap_or_default();
    let row = sibs
        .iter()
        .filter_map(|k| db.rows.get(k))
        .find(|p| cfg.pairing_member(*p) == loc)
        .or_else(|| {
            let canon = cfg.pairing_canonical().unwrap_or("");
            sibs.iter()
                .filter_map(|k| db.rows.get(k))
                .find(|p| cfg.pairing_member(*p) == canon)
        });
    let Some(row) = row else { return Ok(None) };
    let src = &row.path;

    if preview::view_base_collection(cfg, view).is_none() {
        return Ok(None);
    }
    let (theme_name, subtheme) =
        preview::resolve_view_theme(ctx.themes, r, v.theme.as_deref(), || {
            ctx.themes.resolve(row.theme.as_deref())
        });
    let row_thm = ctx.themes.get(theme_name)?;
    let items = preview::member_rows(
        cfg,
        row_thm.schemas(),
        &resolve_asset,
        db,
        view,
        &r.members,
        ctx.thumbs,
        ctx.bodies,
        ctx.page_bodies,
        |k| ctx.objects.contains(k),
    )?;
    let layout = v
        .layout
        .as_deref()
        .with_context(|| format!("view {view}: landing embed needs a layout (member face)"))?;
    let mut embed_html = match layout {
        "tree" => {
            let member_rows: Vec<&grackle_model::Row> =
                r.members.iter().filter_map(|k| db.rows.get(k)).collect();
            let outline_of = |row: &grackle_model::Row| -> Vec<grackle_assemble::outline::Node> {
                let doc = ctx
                    .bodies
                    .get(&row.key)
                    .or_else(|| ctx.page_bodies.get(&row.url).and_then(|pb| pb.doc.as_ref()));
                doc.map(|d| grackle_assemble::outline::heading_tree(&d.headings(), 2, 3))
                    .unwrap_or_default()
            };
            chain::tree_faces(
                chain::TreeSpec {
                    view,
                    first_child: v.first_child.as_deref(),
                    next_sibling: v.next_sibling.as_deref(),
                    depth: v.depth,
                },
                row_thm,
                &member_rows,
                &r.url,
                &outline_of,
            )
            .with_context(|| format!("view {view}"))?
        }
        _ => chain::member_faces(row_thm, layout, v.variant.as_deref(), &items)
            .with_context(|| format!("view {view}"))?,
    };
    if let Some(p) = preview::pagination_parts(cfg, db, view, v, r)? {
        embed_html.push_str(&row_thm.fragments.render(&p));
    }

    let text =
        std::fs::read_to_string(src).with_context(|| format!("reading {}", src.display()))?;
    let (_, _, body) = split_front_matter(&text);
    let tag = format!("{{% view {view} %}}");
    if !body.contains(&tag) {
        bail!(
            "view {view}: content {} never places {tag} — the claimed row \
             owns the arrangement, and without the embed the view's rows \
             are unreachable",
            row.rel.display()
        );
    }

    const SENTINEL: &str = "<!--grackle:landing-embed-->";
    let cx = tags::Ctx {
        includes: Some(cfg.root().join("_includes")),
        site: Some(ctx.site),
        thumbs: Some(ctx.thumbs),
        theme: Some(row_thm),
        widgets: Some(&cfg.widgets),
        cfg: Some(cfg),
        links: Some(ctx.linkspace),
        embed: Some((view, SENTINEL)),
        ..tags::Ctx::new(db, &cfg.site.baseurl, src.display().to_string())
    };
    let source = src.display().to_string();
    let body = tags::desugar_math(body, &source, cfg.widgets.contains_key("math"))?;
    let mut used = std::collections::BTreeSet::new();
    let expanded = tags::expand_used(&body, &cx, &mut used)?;
    let dir = row.rel.parent().map(Path::to_path_buf).unwrap_or_default();
    let rel = row.rel.to_string_lossy().to_string();
    let resolve = |form: grackle_markup::Cite, href: &str| {
        grackle_graph::links::resolve(cfg, ctx.linkspace, &dir, &r.url, loc, &rel, form, href)
    };
    let (frag, _) = grackle_markup::markdown::render_source(
        &expanded,
        src.extension().is_some_and(|e| e == "md"),
        &resolve,
    )?;
    let frag = frag.replace(SENTINEL, &embed_html);

    let (vtitle, mut trail) = grackle_graph::trails::listing_title_and_trail(cfg, db, view, v, r)?;
    let title = row.title.clone().unwrap_or(vtitle);
    if let Some(last) = trail.last_mut() {
        if last.1.is_none() {
            last.0 = title.clone();
        }
    }

    let pairing_keep = cfg
        .pairing_axis()
        .map(|(_, a)| (a.field.as_str(), a.canonical().unwrap_or("")));
    let own = grackle_assemble::outline::own_toc(
        row,
        ctx.bodies
            .get(&row.key)
            .or_else(|| ctx.page_bodies.get(&r.url).and_then(|pb| pb.doc.as_ref())),
    );
    let section = section_parts(ctx, trees, &row.rel, &r.url, pairing_keep, &own);
    let groups = parts::relation_groups(
        cfg,
        db,
        row_thm.schemas(),
        &resolve_asset,
        ctx.rel_groups.get(&r.url).cloned().unwrap_or_default(),
    )?;
    let mut doc = parts::document_tree(
        cfg,
        loc,
        &grackle_graph::trails::home_url(cfg, db, loc),
        &title,
        &r.url,
        &grackle_graph::trails::ancestors(cfg, db, &r.url),
        section,
        groups,
        &frag,
    );
    doc.set_scope(parts::scope_chain(&row.rel));
    let site = ctx.site.with_title(cfg.site_title(loc));
    let heads = widget_heads(cfg, &used);
    let head = prepass::page_head(ctx, r, &site, &title, &r.url, r, &heads);
    let dir = src.parent().unwrap_or(ctx.root_path());
    let (html_attrs, body_attrs) = (
        render::eval_attrs(&ctx.attrs.html, cfg, row, &site, &title, &r.url),
        render::eval_attrs(&ctx.attrs.body, cfg, row, &site, &title, &r.url),
    );
    let html = chain::document_page(
        chain::Page {
            theme: row_thm,
            head_html: render::head_html(
                &head,
                &ctx.css_urls.of(&cfg.site.baseurl, theme_name),
                &cfg.html.head.include,
            ),
            site_title: site.title,
            source_dir: dir,
            lang: loc,
            html_attrs,
            body_attrs,
            resolve_link: &preview::fill_link_resolver(cfg, ctx.linkspace, loc),
            subtheme: subtheme.as_deref(),
            profile: ctx.profile,
            axis: &r.axis,
            axes: preview::axes_part(cfg, db, r),
            chrome: preview::chrome_input(cfg, ctx.chrome, loc),
        },
        cfg,
        Some(row),
        doc,
        &frag,
        &resolve_asset,
        parts::FillOpts {
            thumbs: Some(ctx.thumbs),
            ..Default::default()
        },
    )?;
    Ok(Some(html))
}

fn page(ctx: &Ctx, r: &Route, p: &Row, trees: &mut Trees) -> Result<Option<String>> {
    let (cfg, db) = (ctx.cfg, ctx.db);
    let resolve_asset = |src: &str| ctx.asset_of(src);
    let title = p.title.clone().unwrap_or_default();

    let Some(pb) = ctx.page_bodies.get(&r.url) else {
        return Ok(None);
    };
    if pb.skipped {
        return Ok(None);
    }
    let pairing_keep = cfg
        .pairing_axis()
        .map(|(_, a)| (a.field.as_str(), a.canonical().unwrap_or("")));
    let own = grackle_assemble::outline::own_toc(p, pb.doc.as_ref());
    let section = section_parts(ctx, trees, &p.rel, &r.url, pairing_keep, &own);
    let spy = grackle_assemble::outline::target_rules(&own);
    let frag = match spy.is_empty() {
        true => pb.frag.clone(),
        false => format!("{}{spy}", pb.frag),
    };
    let frag = &frag;

    let (theme_name, subtheme) = preview::resolve_theme(ctx.themes, r, p.theme.as_deref());
    let row_thm = ctx.themes.get(theme_name)?;
    let row_css = ctx.css_urls.of(&cfg.site.baseurl, theme_name);
    let lang = cfg.pairing_member(p);
    let lang = lang.as_str();
    let site = ctx.site.with_title(cfg.site_title(lang));
    let head = prepass::page_head(ctx, r, &site, &title, &p.url, p, &pb.heads);
    let shell = preview::axis_field(r, "shell").or(p.shell.as_deref());
    if shell == Some("raw") {
        return Ok(Some(frag.clone()));
    }
    let tier = match shell {
        Some("light_html") => Theme::Light,
        _ => Theme::Default,
    };
    let (html_attrs, body_attrs) = (
        render::eval_attrs(&ctx.attrs.html, cfg, p, &site, &title, &r.url),
        render::eval_attrs(&ctx.attrs.body, cfg, p, &site, &title, &r.url),
    );
    let html = match tier {
        Theme::Light => {
            chain::light_page(&head, &html_attrs, &body_attrs, ctx.profile, &r.axis, frag)
        }
        Theme::Default => {
            let groups = parts::relation_groups(
                cfg,
                db,
                row_thm.schemas(),
                &resolve_asset,
                ctx.rel_groups.get(&r.url).cloned().unwrap_or_default(),
            )?;
            let mut doc = parts::document_tree(
                cfg,
                lang,
                &grackle_graph::trails::home_url(cfg, db, lang),
                &title,
                &r.url,
                &grackle_graph::trails::ancestors(cfg, db, &r.url),
                section,
                groups,
                frag,
            );
            doc.set_scope(parts::scope_chain(&p.rel));
            let dir = p.path.parent().unwrap_or(ctx.root_path());
            chain::document_page(
                chain::Page {
                    theme: row_thm,
                    head_html: render::head_html(&head, &row_css, &cfg.html.head.include),
                    site_title: site.title,
                    source_dir: dir,
                    lang,
                    html_attrs,
                    body_attrs,
                    resolve_link: &preview::fill_link_resolver(cfg, ctx.linkspace, lang),
                    subtheme: subtheme.as_deref(),
                    profile: ctx.profile,
                    axis: &r.axis,
                    axes: preview::axes_part(cfg, db, r),
                    chrome: preview::chrome_input(cfg, ctx.chrome, lang),
                },
                cfg,
                Some(p),
                doc,
                frag,
                &resolve_asset,
                parts::FillOpts {
                    blocks: pb.doc.as_ref().map(|d| d.blocks.as_slice()),
                    thumbs: Some(ctx.thumbs),
                    ..Default::default()
                },
            )?
        }
    };
    Ok(Some(html))
}

fn section_parts(
    ctx: &Ctx,
    trees: &mut Trees,
    rel: &Path,
    page_url: &str,
    pairing_keep: Option<(&str, &str)>,
    own: &[grackle_assemble::outline::Node],
) -> Vec<parts::PartMap> {
    grackle_assemble::outline::nearest(&ctx.db.sections, rel)
        .map(|sec| {
            let tree = trees.entry(sec.to_path_buf()).or_insert_with(|| {
                grackle_assemble::outline::section_tree(ctx.db, sec, pairing_keep)
            });
            match own.is_empty() {
                true => grackle_assemble::outline::to_parts(tree, page_url),
                false => grackle_assemble::outline::to_parts(
                    &grackle_assemble::outline::graft_own(tree, page_url, own),
                    page_url,
                ),
            }
        })
        .unwrap_or_default()
}
