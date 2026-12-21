use anyhow::{Context, Result};
use rayon::prelude::*;
use std::collections::HashMap;
use std::path::Path;

use crate::passes::preview::resolve_theme;
use crate::pipeline::types::PageBody;
use crate::tags;
use grackle_assemble::render::Site;
use grackle_assemble::theme;
use grackle_markup::markdown::Doc;
use grackle_model::{Row, SiteDb};
use grackle_source::config::Config;
use grackle_source::store::split_front_matter;

fn widget_heads(cfg: &Config, used: &std::collections::BTreeSet<String>) -> Vec<String> {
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

pub(crate) fn render_bodies(
    cfg: &Config,
    db: &SiteDb,
    thumbs: &grackle_media::thumbs::Renditions,
    linkspace: &grackle_graph::links::LinkSpace,
) -> Result<HashMap<grackle_db::Key, Doc>> {
    let root = cfg.root();
    let held: Vec<&Row> = db.rows.iter().filter(|p| cfg.body_held(p)).collect();
    held.into_par_iter()
        .map(|p| -> Result<(grackle_db::Key, Doc)> {
            let cx = tags::Ctx {
                thumbs: Some(thumbs),
                widgets: Some(&cfg.widgets),
                cfg: Some(cfg),
                row: Some(p),
                links: Some(linkspace),
                ..tags::Ctx::new(db, &cfg.site.baseurl, p.path.display().to_string())
            };
            let body = grackle_source::store::read_body(&p.path)?;
            let body = tags::desugar_math(
                &body,
                &p.path.display().to_string(),
                cfg.widgets.contains_key("math"),
            )?;
            let mut used = std::collections::BTreeSet::new();
            let expanded = tags::expand_used(&body, &cx, &mut used)?;
            let dir = p
                .path
                .strip_prefix(&root)
                .ok()
                .and_then(|r| r.parent().map(Path::to_path_buf))
                .unwrap_or_default();
            let embeds = body.contains("{% view");
            let doc = grackle_markup::markdown::render_doc_with(&expanded, &|form, href| {
                if embeds && linkspace.is_route(href) {
                    return Ok(None);
                }
                grackle_graph::links::resolve(
                    cfg,
                    linkspace,
                    &dir,
                    &p.url,
                    &cfg.pairing_member(p),
                    &p.rel.to_string_lossy(),
                    form,
                    href,
                )
            })?;
            let doc = grackle_markup::markdown::Doc {
                heads: widget_heads(cfg, &used),
                ..doc
            };
            Ok((p.key.clone(), doc))
        })
        .collect()
}

pub(crate) fn render_page_bodies(
    cfg: &Config,
    db: &SiteDb,
    site: &Site,
    themes: &theme::Themes,
    thumbs: &grackle_media::thumbs::Renditions,
    linkspace: &grackle_graph::links::LinkSpace,
) -> Result<HashMap<String, PageBody>> {
    let mut out = HashMap::new();
    for r in &db.routes {
        if !r
            .row
            .as_ref()
            .and_then(|k| db.rows.get(k))
            .is_some_and(|p| p.rendered)
        {
            continue;
        }
        if r.row
            .as_ref()
            .is_some_and(|k| db.rows.get(k).is_some_and(|p| cfg.body_held(p)))
        {
            continue;
        }
        let Some(src) = &r.source else { continue };
        if src.extension().is_some_and(|e| e == "scss" || e == "sass") {
            continue;
        }
        let text =
            std::fs::read_to_string(src).with_context(|| format!("reading {}", src.display()))?;
        let (_, _, body) = split_front_matter(&text);
        let row = r.row.as_ref().and_then(|k| db.rows.get(k));
        let row_thm =
            themes.get(resolve_theme(themes, r, row.and_then(|p| p.theme.as_deref())).0)?;
        let cx = tags::Ctx {
            includes: Some(cfg.root().join("_includes")),
            site: Some(site),
            thumbs: Some(thumbs),
            theme: Some(row_thm),
            widgets: Some(&cfg.widgets),
            cfg: Some(cfg),
            row,
            links: Some(linkspace),
            ..tags::Ctx::new(db, &cfg.site.baseurl, src.display().to_string())
        };
        let body = tags::desugar_math(
            body,
            &src.display().to_string(),
            cfg.widgets.contains_key("math"),
        )?;
        let mut used = std::collections::BTreeSet::new();
        let expanded = tags::expand_used(&body, &cx, &mut used)?;
        if expanded.contains("{%") {
            out.insert(
                r.url.clone(),
                PageBody {
                    frag: String::new(),
                    doc: None,
                    skipped: true,
                },
            );
            continue;
        }
        let dir = row
            .map(|p| p.rel.parent().map(Path::to_path_buf).unwrap_or_default())
            .unwrap_or_default();
        let locale_owned = row.map(|p| cfg.pairing_member(p)).unwrap_or_default();
        let locale = locale_owned.as_str();
        let rel = row
            .map(|p| p.rel.to_string_lossy().to_string())
            .unwrap_or_default();
        let resolve = |form: grackle_markup::Cite, href: &str| {
            grackle_graph::links::resolve(cfg, linkspace, &dir, &r.url, locale, &rel, form, href)
        };
        let embeds = body.contains("{% view");
        let guarded = |form: grackle_markup::Cite, href: &str| {
            if embeds && linkspace.is_route(href) {
                return Ok(None);
            }
            resolve(form, href)
        };
        let (frag, doc) = if src.extension().is_some_and(|e| e == "md") {
            grackle_markup::markdown::render_source(&expanded, true, &guarded)?
        } else {
            (
                grackle_markup::rewrite::resolve_links(&expanded, &guarded)?,
                None,
            )
        };
        let doc = doc.map(|mut d| {
            d.heads = widget_heads(cfg, &used);
            d
        });
        out.insert(
            r.url.clone(),
            PageBody {
                frag,
                doc,
                skipped: false,
            },
        );
    }
    Ok(out)
}

pub(crate) fn row_body_html<'a>(
    p: &Row,
    bodies: &'a HashMap<grackle_model::Key, Doc>,
    page_bodies: &'a HashMap<String, PageBody>,
) -> Option<&'a str> {
    bodies.get(&p.key).map(|d| d.whole.as_str()).or_else(|| {
        page_bodies
            .get(&p.url)
            .filter(|pb| !pb.skipped)
            .map(|pb| pb.frag.as_str())
    })
}
