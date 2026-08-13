//! Pre-emit setup: icon, themes, thumbs, backlinks, alternates.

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

/// A row's other axis forms as `rel="alternate"`. One entry per member route
/// of the same row other than this one, so a member points at its siblings and
/// `rel="canonical"` names the one that counts. A form whose URL extension is
/// in `[media_types]` (the md twin) carries that `type`. A same-format restyle
/// (a theme member) carries none, being the same representation elsewhere.
///
/// Returns an empty vec for a row on no axis, so a page with one form
/// announces nothing.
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
            // `type` only where the form's media type differs from ordinary
            // HTML, which makes it a genuinely different representation.
            media_type: alt_media_type(&o.url, media_types),
        })
        .collect()
}

/// The full `<head>` alternate set for a route: the expand-driven `hreflang`
/// members (self first, then twins), then the axis alternates. The post
/// and page render paths build it identically.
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
                    // Self must name this route, since hreflang lists the page
                    // you are on. Twins keep the row's canonical URL.
                    url: if m.current { r.url.as_str() } else { m.url },
                    member: m.member,
                })
                .collect();
        // Self first, then twins.
        members.sort_by_key(|m| m.url != r.url.as_str());
        members
    });
    alternates.extend(axis_alternates(db, &cfg.site.url, r, media_types));
    alternates
}

/// Declared `where` expand tags for one page: one per materialized route the
/// predicate selects, evaluated in this page's env (the locale-resolved site
/// title travels with `site`). Appended to the page's metas wherever a
/// computed head is built.
pub(crate) fn head_fold_links(
    metas: &crate::render::Metas,
    site: &crate::render::Site,
    title: &str,
    db: &SiteDb,
) -> Vec<crate::render::MetaItem> {
    crate::render::eval_fold_expands(metas, site, title, |filter| where_pool(db, filter))
}

/// The routes a `where` expand selects, in route order.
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

/// `require = true` on a `where` expand: once routes materialize the pool must
/// be non-empty, so a site that demands its feed link fails the build rather
/// than shipping heads without it. `compile_metas` refuses an undeclared axis
/// at load.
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

/// The media type a member URL advertises as a `rel="alternate"` `type`, from
/// the URL's extension against `[media_types]`. Returns `None` for an ordinary
/// HTML page, since a restyle is the same representation.
pub(crate) fn alt_media_type(
    url: &str,
    media_types: &std::collections::BTreeMap<String, String>,
) -> Option<String> {
    let ext = url.rsplit('/').next()?.rsplit_once('.')?.1;
    media_types.get(ext).cloned()
}

/// The site-icon candidates, in the order a browser should prefer them.
/// SVG leads because it scales. `.ico` stays in the list even though browsers
/// probe `/favicon.ico` on their own, so a site whose only icon is an `.ico`
/// still declares it.
const ICON_URLS: &[&str] = &[
    "/favicon.svg",
    "/favicon.png",
    "/favicon.ico",
    "/favicon.webp",
    "/favicon.gif",
];

/// The site icon: the first candidate a row occupies, under `baseurl` like
/// every other published asset. Returns an empty string when the tree has
/// none, which makes every consumer drop its tag.
///
/// A URL convention, so this needs no config key. An icon living elsewhere in
/// the tree is pinned with an ordinary named object route
/// (`match = "brand/icon-v3.png"`, `route = "/favicon.png"`), and this finds it
/// at the URL.
///
/// Nothing here publishes the row. The `<link>` this feeds is a citation, and
/// `materialize_referenced` publishes what the chrome cites.
pub(crate) fn site_icon(cfg: &Config, db: &SiteDb) -> String {
    ICON_URLS
        .iter()
        .find(|u| db.row_by_url(u).is_some())
        .map(|u| format!("{}{u}", cfg.site.baseurl))
        .unwrap_or_default()
}

/// Check every declared theme spec against the registry. `load_all` already
/// checked the site default, and a themeless row has nothing to check.
pub(crate) fn check_theme_names(cfg: &Config, db: &SiteDb, themes: &theme::Themes) -> Result<()> {
    // `check_spec` covers both halves: the name against the registry, the
    // subtheme tokens against the theme's `[subthemes]` declaration (a theme
    // with no theme.toml declares nothing and validates nothing).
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

/// Collect the demand for renditions, run the transform once per distinct ask,
/// publish under `/static/`, and hand the render passes a map from ask ->
/// output so each citation reaches the rendition it asked for.
///
/// The asks come from citations: `{% image %}` in post bodies and in rendered
/// page bodies alike, image-typed schema fields, and the members a gallery
/// arranges. Nothing is declared and nothing is eager, so an image nothing
/// cites gets no rendition, and an image two pages cite at two widths gets two.
///
/// The cache is content-addressed the same way the URL is (input bytes plus
/// parameters), so a warm build only reads and hashes each source. A cold one
/// decodes, resizes and re-encodes.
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
    // Image-typed schema fields (covers and the like) render too, since heroes
    // and cards show them. No tag wrote these, so they ask for the engine's
    // default rendition.
    for p in db.rows.iter() {
        // An absolute url names something outside the site, so there is no
        // file here to transform.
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
        // Gallery members (object-backed views) render too: the gallery pass
        // shows renditions and links originals, same as {% image %}.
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
        // Two asks that produced identical bytes share one address and one
        // artifact.
        if published.insert(t.address.clone()) {
            let bytes = std::fs::read(&t.cache_path)
                .with_context(|| format!("reading thumb {}", t.cache_path.display()))?;
            out_map.insert(t.address.clone(), bytes);
            stats.thumbs += 1;
        }
    }
    Ok(thumbs)
}

/// The link graph, both directions, from one scan. The first map inverts the
/// citations (who points here), `links_to` keeps them forward (where this
/// points). The derived relation `related` reads these to avoid re-showing a
/// page you already linked. Both take the citation view of the graph and skip
/// a listing splice. On-demand publishing scans with `cited_urls` instead,
/// because it must see splice links.
pub(crate) fn backlinks_map(
    db: &SiteDb,
    bodies: &HashMap<&grackle_db::Key, Doc>,
    page_bodies: &HashMap<String, PageBody>,
    site_url: &str,
) -> (HashMap<String, Vec<Backlink>>, HashMap<String, Vec<String>>) {
    let is_target: HashSet<&str> = db
        .rows
        .iter()
        .filter(|p| p.rendered)
        .map(|p| p.url.as_str())
        .collect();

    // An undated row is allowed. Only the body map differs by origin: posts
    // hold their body, pages are re-read.
    let mut sources: Vec<(&str, String, Option<chrono::NaiveDate>, &str)> = Vec::new();
    for p in &db.rows {
        // An unqueryable row appears in nobody's backlink box.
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
    // Newest citation first, undated last, the same ordering `order` gives the
    // posts table, so a reader meets both lists the same way.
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
        // A restyle at a directory URL is the same representation.
        assert_eq!(alt_media_type("/ledger/notes/one/", &types), None);
        assert_eq!(alt_media_type("/page.html", &types), None);
    }
}
