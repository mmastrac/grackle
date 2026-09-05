//! Crumb trails for rows and listing routes.
//!
//! A trail is `(label, url)` pairs, root first. A pair with no url is the
//! current page. Callers rewrite that pair's label, so it stays last.

use anyhow::{Context, Result};

use crate::config::{Config, View};
use crate::model::{Route, Row, SiteDb};

fn crumb_tmpl(v: &View) -> Option<&crate::config::LocalizedStr> {
    v.crumb.as_ref().or(v.title.as_ref())
}

/// Returns the url of `member`'s root index row, or "/" when `member` is
/// the canonical member or has no rendered root index.
///
/// `logical` is the file name with axis captures removed, so `index.fr.md`
/// matches `index.md` and the axis field tells the members apart.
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

/// Returns the home crumb: the `home` i18n string linked to `home_url`.
pub fn trail_root(cfg: &Config, db: &SiteDb, member: &str) -> Vec<(String, Option<String>)> {
    vec![(
        cfg.i18n_string("home", member).to_string(),
        Some(home_url(cfg, db, member)),
    )]
}

/// Returns the title and trail for a view route.
///
/// The title is the view's `title`, else the route's group key, else the
/// i18n string keyed by the view's name, else "". A crumb or route template
/// that names a token the route lacks is an error.
#[allow(clippy::type_complexity)]
pub fn listing_title_and_trail(
    cfg: &Config,
    db: &SiteDb,
    view: &str,
    v: &View,
    r: &Route,
) -> Result<(String, Vec<(String, Option<String>)>)> {
    let loc_owned = cfg.pairing_member(r);
    let loc = loc_owned.as_str();
    let fields = cfg.group_specs(view);
    let param = |tok: &str| -> Option<String> {
        let (ns, k) = crate::template::classify(tok);
        if matches!(ns, Some(n) if n != "group") {
            return None;
        }
        let raw = crate::template::param(&r.params, k)?;
        // `group_specs` is root first, so `last` is this view's own group_by.
        // A group value can be a record id, and the crumb shows its name.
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
        None => r
            .key
            .clone()
            .unwrap_or_else(|| cfg.i18n_string(view, loc).to_string()),
    };
    let tail = match r.page {
        Some(p) if p > 1 => Some(cfg.i18n_string("page", loc).replace("{n}", &p.to_string())),
        _ => match crumb_tmpl(v) {
            Some(t) => Some(text(t).with_context(|| format!("view {view}: crumb"))?),
            None => r.key.clone(),
        },
    };
    let mut trail = trail_root(cfg, db, loc);
    for (url, label) in ancestors(cfg, db, &r.url) {
        trail.push((label, Some(url)));
    }
    // `ancestors` skips group routes. This loop adds them.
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

/// Returns the trail for a row: home, url ancestors, the trail view's group
/// crumbs, then the date.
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
            // A list field such as tags yields one combo per value. The first
            // wins.
            let Some(combo) = combos.first() else { break };
            let params: Vec<(String, String)> =
                combo.iter().flat_map(|k| k.params.clone()).collect();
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
    if let Some(d) = p.as_date("date") {
        // The chain crumbs are assumed to carry the year and month.
        let tail = if chained {
            d.format("%-d").to_string()
        } else {
            cfg.format_date(d, "medium_date", loc)
        };
        t.push((tail, None));
    }
    t
}

/// Returns `(url, label)` for each ancestor path of `url`, root first.
///
/// A path yields a crumb from the rendered row at it, else from a view's
/// ungrouped page-1 route at it. A rendered row with no title yields no
/// crumb and hides the route.
pub fn ancestors(cfg: &Config, db: &SiteDb, url: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut cur = url.trim_end_matches('/');
    while let Some(i) = cur.rfind('/') {
        cur = &cur[..i];
        if cur.is_empty() {
            break;
        }
        let parent = format!("{cur}/");
        // `/fr/` is the member's home, and `trail_root` already links it.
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
            // Group routes come from the trail view or the grouped chain
            // instead. Page 1 carries "page 1" in `key`, so `key` cannot
            // stand in for `params` here.
            r.view.is_some()
                && r.url == parent
                && r.params.is_empty()
                && r.page.is_none_or(|n| n == 1)
        }) {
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
