use anyhow::{bail, Context, Result};
use rayon::prelude::*;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::passes::preview;
use crate::passes::Ctx;
use crate::pipeline::prepass;
use crate::pipeline::types::{SiteOutput, Stats};
use crate::tags;
use grackle_assemble::chain;
use grackle_assemble::parts;
use grackle_assemble::render::{self, Theme};
use grackle_model::Route;
use grackle_source::store::split_front_matter;

pub type Trees = HashMap<PathBuf, Vec<grackle_assemble::outline::Node>>;

pub(crate) enum PageOut {
    Page(Vec<u8>),
    Copied(Vec<u8>),
    Skipped,
}

pub(crate) fn run(ctx: &Ctx, out_map: &mut SiteOutput, stats: &mut Stats) -> Result<()> {
    let db = ctx.db;
    let body_routes: Vec<&Route> = db
        .routes
        .iter()
        .filter(|r| r.row.as_ref().is_some_and(|k| ctx.bodies.contains_key(k)))
        .collect();
    let rendered: Vec<(String, String)> = body_routes
        .par_iter()
        .map(|r| {
            Ok((
                r.url.clone(),
                post(ctx, r)?.expect("filtered to post routes"),
            ))
        })
        .collect::<Result<Vec<_>>>()?;
    for (url, html) in rendered {
        out_map.insert(url, html.into_bytes());
        stats.posts += 1;
    }

    crate::passes::run(ctx, &crate::passes::all(), out_map, stats)?;

    let mut trees: Trees = HashMap::new();
    for r in &db.routes {
        if let Some(html) = landing(ctx, r, &mut trees)? {
            out_map.insert(r.url.clone(), html.into_bytes());
            stats.listings += 1;
        }
    }

    for r in &db.routes {
        if let Some(bytes) = crate::shells::fold(ctx, r)? {
            out_map.insert(r.url.clone(), bytes);
            stats.serialized += 1;
        }
    }

    for r in &db.routes {
        match page(ctx, r, &mut trees)? {
            Some(PageOut::Page(bytes)) => {
                out_map.insert(r.url.clone(), bytes);
                stats.pages += 1;
            }
            Some(PageOut::Copied(bytes)) => {
                out_map.insert(r.url.clone(), bytes);
                stats.copied += 1;
            }
            Some(PageOut::Skipped) => stats.skipped.push(r.url.clone()),
            None => {}
        }
    }

    Ok(())
}

pub(crate) fn post(ctx: &Ctx, r: &Route) -> Result<Option<String>> {
    let (cfg, db) = (ctx.cfg, ctx.db);
    let Some(p) = r
        .row
        .as_ref()
        .filter(|k| ctx.bodies.contains_key(*k))
        .and_then(|k| db.rows.get(k))
    else {
        return Ok(None);
    };
    let resolve_asset = |src: &str| ctx.asset_of(src);
    let lang = cfg.pairing_member(p);
    let site = ctx.site.with_title(cfg.site_title(lang.as_str()));
    let mut head = render::head_for_post(p, &site, ctx.metas);
    head.meta = render::eval_metas(ctx.metas, p, &site, &head.title, &p.url);
    head.meta
        .extend(prepass::head_fold_links(ctx.metas, &site, &head.title, db));
    head.injected = ctx.bodies[&p.key].heads.clone();
    let trail = grackle_graph::trails::post_trail(cfg, db, p);
    let whole = ctx.bodies[&p.key].whole.as_str();
    head.alternates =
        prepass::head_alternates(ctx.metas, &site, &head.title, cfg, db, r, &cfg.media_types);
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

pub(crate) fn landing(ctx: &Ctx, r: &Route, trees: &mut Trees) -> Result<Option<String>> {
    let (cfg, db) = (ctx.cfg, ctx.db);
    let resolve_asset = |src: &str| ctx.asset_of(src);
    let Some(view) = &r.view else { return Ok(None) };
    let Some(v) = cfg.views.get(view) else {
        return Ok(None);
    };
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
        embed: Some((view.as_str(), SENTINEL)),
        ..tags::Ctx::new(db, &cfg.site.baseurl, src.display().to_string())
    };
    let expanded = tags::expand(body, &cx)?;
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
    let mut head = render::head_for(&title, &r.url, &site, ctx.metas, r);
    head.meta
        .extend(prepass::head_fold_links(ctx.metas, &site, &title, db));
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

pub(crate) fn page(ctx: &Ctx, r: &Route, trees: &mut Trees) -> Result<Option<PageOut>> {
    let (cfg, db) = (ctx.cfg, ctx.db);
    if r.view.is_some() {
        return Ok(None);
    }
    let resolve_asset = |src: &str| ctx.asset_of(src);
    let row = r.row.as_ref().and_then(|k| db.rows.get(k));
    if !row.is_some_and(|p| p.rendered) {
        let Some(src) = &r.source else {
            return Ok(None);
        };
        let bytes = std::fs::read(src).with_context(|| format!("reading {}", src.display()))?;
        return Ok(Some(PageOut::Copied(bytes)));
    }
    if r.row.as_ref().is_some_and(|k| ctx.bodies.contains_key(k)) {
        return Ok(None);
    }
    let Some(src) = &r.source else {
        return Ok(None);
    };
    let title = row.and_then(|p| p.title.clone()).unwrap_or_default();

    let Some(pb) = ctx.page_bodies.get(&r.url) else {
        return Ok(None);
    };
    if pb.skipped {
        return Ok(Some(PageOut::Skipped));
    }
    let pairing_keep = cfg
        .pairing_axis()
        .map(|(_, a)| (a.field.as_str(), a.canonical().unwrap_or("")));
    let own = row
        .map(|p| grackle_assemble::outline::own_toc(p, pb.doc.as_ref()))
        .unwrap_or_default();
    let section = row
        .map(|p| section_parts(ctx, trees, &p.rel, &r.url, pairing_keep, &own))
        .unwrap_or_default();
    let spy = grackle_assemble::outline::target_rules(&own);
    let frag = match spy.is_empty() {
        true => pb.frag.clone(),
        false => format!("{}{spy}", pb.frag),
    };
    let frag = &frag;

    let (theme_name, subtheme) =
        preview::resolve_theme(ctx.themes, r, row.and_then(|p| p.theme.as_deref()));
    let row_thm = ctx.themes.get(theme_name)?;
    let row_css = ctx.css_urls.of(&cfg.site.baseurl, theme_name);
    let lang = row.map(|p| cfg.pairing_member(p)).unwrap_or_default();
    let lang = lang.as_str();
    let site = ctx.site.with_title(cfg.site_title(lang));
    let mut head = match row {
        Some(p) => render::head_for(&title, &p.url, &site, ctx.metas, p),
        None => render::head_for(&title, &r.url, &site, ctx.metas, r),
    };
    head.meta
        .extend(prepass::head_fold_links(ctx.metas, &site, &title, db));
    if let Some(doc) = &pb.doc {
        head.injected = doc.heads.clone();
    }
    let shell = preview::axis_field(r, "shell").or(row.and_then(|p| p.shell.as_deref()));
    if shell == Some("raw") {
        return Ok(Some(PageOut::Page(frag.clone().into_bytes())));
    }
    let tier = match shell {
        Some("light_html") => Theme::Light,
        _ => Theme::Default,
    };
    let attr_row: &dyn grackle_db::filter::Row = match row {
        Some(p) => p,
        None => r,
    };
    let (html_attrs, body_attrs) = (
        render::eval_attrs(&ctx.attrs.html, cfg, attr_row, &site, &title, &r.url),
        render::eval_attrs(&ctx.attrs.body, cfg, attr_row, &site, &title, &r.url),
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
            let mut head = head;
            head.alternates =
                prepass::head_alternates(ctx.metas, &site, &title, cfg, db, r, &cfg.media_types);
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
            if let Some(p) = row {
                doc.set_scope(parts::scope_chain(&p.rel));
            }
            let dir = src.parent().unwrap_or(ctx.root_path());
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
                row,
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
    Ok(Some(PageOut::Page(html.into_bytes())))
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
