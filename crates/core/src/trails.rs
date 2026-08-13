//! Breadcrumb trails: where a row or a route sits in the site.
//!
//! Entry points: `home_url` (the i18n member's root), `trail_root` (Home),
//! `ancestors` (what the URL nests under), `listing_title_and_trail` (a view
//! route's own naming), `post_trail` (a row's archive chain).
//!
//! The URL climb supplies every level the path nests under. A collection's
//! declared `trail` view supplies the subdivision chain, which renders from a
//! row's own group keys and cannot be recovered from the path.

use anyhow::{Context, Result};

use crate::config::{Config, View};
use crate::model::{Route, Row, SiteDb};

fn crumb_tmpl(v: &View) -> Option<&crate::config::LocalizedStr> {
    v.crumb.as_ref().or(v.title.as_ref())
}

/// The URL "Home" means for an i18n member: that member's homepage when a
/// translated root index exists, else `/`. A member with translated posts but
/// no translated homepage keeps linking `/`.
pub fn home_url(cfg: &Config, db: &SiteDb, member: &str) -> String {
    let pairing = cfg.pairing_axis();
    let canon = pairing.and_then(|(_, a)| a.canonical()).unwrap_or("");
    if member != canon {
        if let Some((_, axis)) = pairing {
            if let Some(p) = db.rows.iter().find(|p| {
                p.rendered
                    && p.string(&axis.field) == Some(member)
                    && matches!(
                        p.logical.as_str(),
                        "index.md" | "index.html" | "index.markdown"
                    )
            }) {
                return p.url.clone();
            }
        }
    }
    "/".to_string()
}

/// The single root crumb every trail starts with: the engine's "home" string
/// at the i18n member, linked to [`home_url`].
///
/// Crumbs between the root and the current page come from climbing the URL
/// through [`ancestors`], so `/fr/blog/` is found there rather than built by
/// string-prefixing a configured index.
pub fn trail_root(cfg: &Config, db: &SiteDb, member: &str) -> Vec<(String, Option<String>)> {
    vec![(
        cfg.i18n_string("home", member).to_string(),
        Some(home_url(cfg, db, member)),
    )]
}

/// A listing route's title and trail: the view's declared `title`/`crumb`
/// templates rendered over the route's group params, each grouped ancestor
/// linked to its own archive, this route's crumb as the unlinked tail.
#[allow(clippy::type_complexity)]
pub fn listing_title_and_trail(
    cfg: &Config,
    db: &SiteDb,
    view: &str,
    v: &View,
    r: &Route,
) -> Result<(String, Vec<(String, Option<String>)>)> {
    // Listings render at the view's i18n member. A partitioned
    // materialization carries it on the route. Absent, it is the canonical.
    let loc_owned = cfg.pairing_member(r);
    let loc = loc_owned.as_str();
    // A grouped param renders its record's localized name ("méta" on the
    // French tag page, "Dinner" for a course), while routes keep slugs and
    // keys and params keep ids.
    let fields = cfg.group_specs(view);
    let param = |tok: &str| -> Option<String> {
        // Bare and `group:`-qualified tokens name the same group param. No
        // other namespace is in scope in a listing trail.
        let (ns, k) = crate::template::classify(tok);
        if matches!(ns, Some(n) if n != "group") {
            return None;
        }
        let raw = crate::template::param(&r.params, k)?;
        let field = if k == "key" {
            fields.last().map(String::as_str)
        } else if fields.iter().any(|f| f == k) {
            Some(k)
        } else {
            None
        };
        match field {
            Some(f) => Some(cfg.record_name(f, &raw, loc).to_string()),
            None => Some(raw),
        }
    };
    let text = |t: &crate::config::LocalizedStr| -> Result<String> {
        cfg.render_localized(t, loc, &param)
    };
    let title = match &v.title {
        Some(t) => text(t).with_context(|| format!("view {view}: title"))?,
        // Empty title falls through the i18n string keyed on the view name
        // (base `@home`/`@blog`). An unknown view collapses to "" rather than
        // leaking the config key.
        None => r
            .key
            .clone()
            .unwrap_or_else(|| cfg.i18n_string(view, loc).to_string()),
    };
    let tail = match r.page {
        // Crumb templates for paginated views are unsupported, so a page past
        // the first takes the engine's `page` string. Page one is the view's
        // root and names itself in the tail like any other listing.
        Some(p) if p > 1 => Some(cfg.i18n_string("page", loc).replace("{n}", &p.to_string())),
        _ => match crumb_tmpl(v) {
            Some(t) => Some(text(t).with_context(|| format!("view {view}: crumb"))?),
            None => r.key.clone(),
        },
    };
    let mut trail = trail_root(cfg, db, loc);
    // URL ancestors between the root and this route become crumbs:
    // /recipes/courses/dinner/ climbs through the /recipes/ landing,
    // /blog/tags/rust/ through /blog/.
    for (url, label) in ancestors(cfg, db, &r.url) {
        trail.push((label, Some(url)));
    }
    for anc in cfg.grouped_chain(view).iter().filter(|n| *n != view) {
        let av = &cfg.views[anc.as_str()];
        if let (Some(t), Some(route_t)) = (crumb_tmpl(av), av.route.as_deref()) {
            let label = text(t).with_context(|| format!("view {anc}: crumb"))?;
            let url = crate::template::render(route_t, param)?;
            trail.push((label, Some(url)));
        }
    }
    if let Some(t) = tail {
        trail.push((t, None));
    }
    Ok((title, trail))
}

/// A post's breadcrumb trail: Home, landings under its URL, then the
/// collection's `trail` view chain rendered with the post's group keys,
/// ending in the unlinked day. Drafts trail like any other row.
///
/// [`ancestors`] matches only ungrouped view roots, so year and month
/// archives come from the `trail` view's group keys.
pub fn post_trail(cfg: &Config, db: &SiteDb, p: &Row) -> Vec<(String, Option<String>)> {
    let loc_owned = cfg.pairing_member(p);
    let loc = loc_owned.as_str();
    let mut t = trail_root(cfg, db, loc);
    for (url, label) in ancestors(cfg, db, &p.url) {
        t.push((label, Some(url)));
    }
    let trail_view = cfg.collections.values().find_map(|c| c.trail.as_deref());
    let mut chained = false;
    if let Some(trail_view) = trail_view {
        for name in cfg.grouped_chain(trail_view) {
            let Some(v) = cfg.views.get(&name) else {
                continue;
            };
            let specs = cfg.group_specs(&name);
            let combos = crate::views::key_combos(p, &specs);
            let Some(combo) = combos.first() else { break }; // undated: no trail
            let params: Vec<(String, String)> =
                combo.iter().flat_map(|k| k.params.clone()).collect();
            // Bare or `group:`-qualified, one group namespace in scope here.
            let get = |tok: &str| {
                let (ns, k) = crate::template::classify(tok);
                match ns {
                    None | Some("group") => crate::template::param(&params, k),
                    _ => None,
                }
            };
            if let (Some(tm), Some(rt)) = (crumb_tmpl(v), v.route.as_deref()) {
                if let (Ok(label), Ok(url)) = (
                    cfg.render_localized(tm, loc, &get),
                    crate::template::render(rt, get),
                ) {
                    t.push((label, Some(url)));
                    chained = true;
                }
            }
        }
    }
    // A bare day only reads after year and month crumbs, so without an
    // archive chain the tail is the whole date.
    if let Some(d) = p.as_date("date") {
        let tail = if chained {
            d.format("%-d").to_string()
        } else {
            cfg.format_date(d, "medium_date", loc)
        };
        t.push((tail, None));
    }
    t
}

/// Ancestor pages of a URL, outermost first.
///
/// Walks the URL upward and keeps the levels that are themselves rendered
/// pages.
pub fn ancestors(cfg: &Config, db: &SiteDb, url: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut cur = url.trim_end_matches('/');
    while let Some(i) = cur.rfind('/') {
        cur = &cur[..i];
        if cur.is_empty() {
            break;
        }
        let parent = format!("{cur}/");
        // An i18n-axis URL prefix makes the homepage look like a directory
        // ancestor of every /fr/... URL. The trail root already supplies
        // Home, so skipping here avoids a duplicate crumb.
        if let Some((_, axis)) = cfg.pairing_axis() {
            if axis.values.iter().any(|l| parent == format!("/{l}/")) {
                continue;
            }
        }
        if let Some(p) = db
            .by_url
            .get(parent.as_str())
            .and_then(|k| db.rows.get(k))
            .filter(|p| p.rendered)
        {
            if let Some(t) = &p.title {
                out.push((parent, t.clone()));
            }
        } else if let Some(r) = db.routes.iter().find(|r| {
            r.view.is_some()
                && r.url == parent
                // The view's root route rather than one of its grouped
                // archives: group keys accumulate in `params` along the
                // subdivision chain, so empty means ungrouped. A paginated
                // view stamps a synthetic `"page 1"` into `key` on its first
                // route, so testing `key` here would hide `/blog/` from the
                // climb.
                && r.params.is_empty()
                && r.page.is_none_or(|n| n == 1)
        }) {
            // A materialized landing above this URL is an ancestor like any
            // index page. Its crumb is the view's `crumb`, else its `title`,
            // at the route's i18n member. A landing that claims a row took
            // the branch above, where the row's own title wins.
            if let Some(v) = r.view.as_deref().and_then(|n| cfg.views.get(n)) {
                if let Some(t) = crumb_tmpl(v) {
                    let loc_owned = cfg.pairing_member(r);
                    let empty = |_: &str| None;
                    if let Ok(label) = cfg.render_localized(t, &loc_owned, &empty) {
                        out.push((parent, label));
                    }
                }
            }
        }
    }
    out.reverse();
    out
}
