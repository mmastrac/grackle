use anyhow::{Context, Result};
use std::collections::{HashMap, HashSet};
use std::path::Path;

use crate::config::Config;
use crate::markdown::Doc;
use crate::model::{Ask, Route, SiteDb};
use crate::passes::preview::{is_absolute_url, view_base_collection};
use crate::pipeline::bodies::row_body_html;
use crate::pipeline::postpass::cited_urls_cited;
use crate::pipeline::types::{Backlink, PageBody, SiteOutput, Stats};
use crate::store::split_front_matter;
use crate::tags;
use crate::theme;

pub(crate) fn axis_alternates(
    db: &SiteDb,
    site_url: &str,
    r: &Route,
    media_types: &std::collections::BTreeMap<String, String>,
) -> Vec<crate::model::Alternate> {
    let Some(row) = &r.row else {
        return Vec::new();
    };
    if r.axis.is_empty() {
        return Vec::new();
    }
    db.routes
        .iter()
        .filter(|o| o.row.as_ref() == Some(row) && o.url != r.url)
        .map(|o| crate::model::Alternate {
            href: format!("{site_url}{}", o.url),
            hreflang: None,
            media_type: alt_media_type(&o.url, media_types),
        })
        .collect()
}

pub(crate) fn head_alternates<'a>(
    metas: &crate::render::Metas,
    site: &crate::render::Site,
    title: &str,
    cfg: &'a Config,
    db: &'a SiteDb,
    r: &'a Route,
    media_types: &std::collections::BTreeMap<String, String>,
) -> Vec<crate::model::Alternate> {
    let mut alternates = crate::render::eval_expands(metas, site, title, cfg, |name| {
        let mut members: Vec<crate::render::ExpandMember<'a>> =
            crate::passes::preview::axis_pool(cfg, db, r, name)
                .into_iter()
                .map(|m| crate::render::ExpandMember {
                    row: m.row,
                    url: if m.current { r.url.as_str() } else { m.url },
                    member: m.member,
                })
                .collect();
        members.sort_by_key(|m| m.url != r.url.as_str());
        members
    });
    alternates.extend(axis_alternates(db, &cfg.site.url, r, media_types));
    alternates
}

pub(crate) fn head_fold_links(
    metas: &crate::render::Metas,
    site: &crate::render::Site,
    title: &str,
    db: &SiteDb,
) -> Vec<crate::render::MetaItem> {
    crate::render::eval_fold_expands(metas, site, title, |filter| where_pool(db, filter))
}

fn where_pool<'a>(
    db: &'a SiteDb,
    filter: &crate::filter::Filter,
) -> Vec<(&'a dyn crate::filter::Row, &'a str)> {
    db.routes
        .iter()
        .filter(|r| crate::model::queryable(&r.fields))
        .filter(|r| filter.eval(*r))
        .map(|r| (r as &dyn crate::filter::Row, r.url.as_str()))
        .collect()
}

pub(crate) fn check_required_expands(metas: &crate::render::Metas, db: &SiteDb) -> Result<()> {
    for d in &metas.tags {
        let crate::render::Decl::Expand {
            tag,
            key,
            pool,
            require,
            ..
        } = d
        else {
            continue;
        };
        let crate::render::ExpandPool::Where(filter) = pool else {
            continue;
        };
        if *require && where_pool(db, filter).is_empty() {
            anyhow::bail!(
                "{} {key}: require = true but no materialized route matches \
                 its `where` pool — declare the route or drop require",
                crate::render::table_name(*tag),
            );
        }
    }
    Ok(())
}

pub(crate) fn alt_media_type(
    url: &str,
    media_types: &std::collections::BTreeMap<String, String>,
) -> Option<String> {
    let ext = url.rsplit('/').next()?.rsplit_once('.')?.1;
    media_types.get(ext).cloned()
}

const ICON_URLS: &[&str] = &[
    "/favicon.svg",
    "/favicon.png",
    "/favicon.ico",
    "/favicon.webp",
    "/favicon.gif",
];

pub(crate) fn site_icon(cfg: &Config, db: &SiteDb) -> String {
    ICON_URLS
        .iter()
        .find(|u| db.row_by_url(u).is_some())
        .map(|u| format!("{}{u}", cfg.site.baseurl))
        .unwrap_or_default()
}

pub(crate) fn check_theme_names(cfg: &Config, db: &SiteDb, themes: &theme::Themes) -> Result<()> {
    for (name, axis) in &cfg.axes {
        if axis.field != "theme" {
            continue;
        }
        for value in &axis.values {
            themes
                .check_spec(value)
                .with_context(|| format!("[axes.{name}] values: {value:?}"))?;
        }
    }
    for (name, v) in &cfg.views {
        if let Some(spec) = v.theme.as_deref() {
            themes
                .check_spec(spec)
                .with_context(|| format!("view {name}: theme = {spec:?}"))?;
        }
    }
    for row in db.rows.iter() {
        if let Some(spec) = row.theme.as_deref() {
            themes
                .check_spec(spec)
                .with_context(|| format!("{}: theme = {spec:?}", row.path.display()))?;
        }
    }
    Ok(())
}

pub(crate) fn thumbs_pass(
    cfg: &Config,
    db: &SiteDb,
    root: &Path,
    out_map: &mut SiteOutput,
    stats: &mut Stats,
) -> Result<crate::thumbs::Renditions> {
    let mut asks: Vec<Ask> = Vec::new();
    for p in db.rows.iter().filter(|p| cfg.body_held(p)) {
        asks.extend(tags::image_asks(&crate::store::read_body(&p.path)?));
    }
    for p in db.rows.iter() {
        asks.extend(
            p.images
                .values()
                .filter(|s| !is_absolute_url(s))
                .map(|s| Ask::thumb(s.clone())),
        );
    }
    for r in &db.routes {
        let row = r.row.as_ref().and_then(|k| db.rows.get(k));
        if row.is_some_and(|p| p.rendered) {
            let in_bodies = row.is_some_and(|p| cfg.body_held(p));
            if !in_bodies {
                if let Some(src) = &r.source {
                    if let Ok(text) = std::fs::read_to_string(src) {
                        let (_, _, body) = split_front_matter(&text);
                        asks.extend(tags::image_asks(body));
                    }
                }
            }
        }
        if let Some(view) = &r.view {
            if view_base_collection(cfg, view).is_some_and(|c| c.is_objects()) {
                for k in &r.members {
                    if let Some(o) = db.rows.get(k) {
                        asks.push(Ask::thumb(o.rel.to_string_lossy().to_string()));
                    }
                }
            }
        }
    }
    let cache_dir = root.join("_cache/thumbs");
    let thumbs = crate::thumbs::generate(root, &cache_dir, &cfg.site.baseurl, &asks)?;
    let mut published: HashSet<String> = HashSet::new();
    for t in thumbs.values() {
        if published.insert(t.address.clone()) {
            let bytes = std::fs::read(&t.cache_path)
                .with_context(|| format!("reading thumb {}", t.cache_path.display()))?;
            out_map.insert(t.address.clone(), bytes);
            stats.thumbs += 1;
        }
    }
    Ok(thumbs)
}

pub(crate) fn backlinks_map(
    db: &SiteDb,
    bodies: &HashMap<grackle_db::Key, Doc>,
    page_bodies: &HashMap<String, PageBody>,
    site_url: &str,
) -> (HashMap<String, Vec<Backlink>>, HashMap<String, Vec<String>>) {
    let is_target: HashSet<&str> = db
        .rows
        .iter()
        .filter(|p| p.rendered)
        .map(|p| p.url.as_str())
        .collect();

    let mut sources: Vec<(&str, String, Option<chrono::NaiveDate>, &str)> = Vec::new();
    for p in &db.rows {
        if !crate::model::queryable(&p.fields) {
            continue;
        }
        if let Some(html) = row_body_html(p, bodies, page_bodies) {
            sources.push((
                p.url.as_str(),
                p.title.clone().unwrap_or_default(),
                p.as_date("date"),
                html,
            ));
        }
    }

    let mut map: HashMap<String, Vec<Backlink>> = HashMap::new();
    let mut links_to: HashMap<String, Vec<String>> = HashMap::new();
    for (src_url, title, date, html) in sources {
        let mut seen: HashSet<String> = HashSet::new();
        for t in cited_urls_cited(html, src_url, site_url) {
            if t != src_url && is_target.contains(t.as_str()) && seen.insert(t.clone()) {
                map.entry(t.clone())
                    .or_default()
                    .push((title.clone(), src_url.to_string(), date));
                links_to.entry(src_url.to_string()).or_default().push(t);
            }
        }
    }
    for v in map.values_mut() {
        v.sort_by(|a, b| {
            b.2.cmp(&a.2)
                .then_with(|| a.0.to_lowercase().cmp(&b.0.to_lowercase()))
                .then_with(|| a.1.cmp(&b.1))
        });
    }
    (map, links_to)
}

#[cfg(test)]
mod alternates_tests {
    use super::*;
    use std::collections::BTreeMap;

    fn base_types() -> BTreeMap<String, String> {
        BTreeMap::from([
            ("md".into(), "text/markdown".into()),
            ("xml".into(), "application/xml".into()),
            ("json".into(), "application/json".into()),
            ("txt".into(), "text/plain".into()),
            ("png".into(), "image/png".into()),
            ("jpg".into(), "image/jpeg".into()),
            ("jpeg".into(), "image/jpeg".into()),
            ("gif".into(), "image/gif".into()),
            ("webp".into(), "image/webp".into()),
            ("svg".into(), "image/svg+xml".into()),
            ("ico".into(), "image/x-icon".into()),
            ("avif".into(), "image/avif".into()),
        ])
    }

    #[test]
    fn alt_media_type_names_only_non_html_forms() {
        let types = base_types();
        assert_eq!(
            alt_media_type("/notes/one.md", &types),
            Some("text/markdown".into())
        );
        assert_eq!(
            alt_media_type("/feed.xml", &types),
            Some("application/xml".into())
        );
        assert_eq!(
            alt_media_type("/static/cover.jpg", &types),
            Some("image/jpeg".into())
        );
        assert_eq!(
            alt_media_type("/favicon.ico", &types),
            Some("image/x-icon".into())
        );
        assert_eq!(alt_media_type("/ledger/notes/one/", &types), None);
        assert_eq!(alt_media_type("/page.html", &types), None);
    }
}
