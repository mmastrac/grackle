//! Crumb trails for rows and listing routes.
//!
//! A trail is `(label, url)` pairs, outermost first. The last pair carries no
//! url and names the current page.

use anyhow::{Context, Result};

use crate::config::{Config, View};
use crate::model::{Route, Row, SiteDb};

fn crumb_tmpl(v: &View) -> Option<&crate::config::LocalizedStr> {
    v.crumb.as_ref().or(v.title.as_ref())
}

/// Site root url for one pairing-axis member.
///
/// If `member` is not the canonical member and a rendered row whose logical
/// path is `index.md`, `index.html` or `index.markdown` carries it, this
/// returns that row's url. Otherwise this returns "/".
///
/// A file-axis twin such as `index.fr.md` shares the logical path `index.md`
/// with its canonical form, so the member is read off the axis field.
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

/// The trail's first crumb: the `home` i18n string linked to the member's
/// site root.
pub fn trail_root(cfg: &Config, db: &SiteDb, member: &str) -> Vec<(String, Option<String>)> {
    vec![(
        cfg.i18n_string("home", member).to_string(),
        Some(home_url(cfg, db, member)),
    )]
}

/// Heading and trail for a listing route.
///
/// The heading is the view's `title`, else the route's group key, else the
/// i18n string named by the view. A view declaring none of these gets "", so
/// a config key such as `uncharted` never reaches a heading.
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
        // A group route stamps `key` with the innermost group_by value, and
        // `group_specs` is outermost first. A group value can be a record id,
        // so a crumb shows the record's declared name rather than the id.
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
    // `ancestors` supplies a view's unparameterized routes. This loop supplies
    // the group routes it skips, so each crumb comes from exactly one of them.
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

/// Crumb trail for a row.
///
/// The trail view is the one declared by the first collection in name order
/// that declares any, and it applies to every row. If a row's own collection
/// declares no `trail`, this still appends that view's crumbs.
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
            // A row with several values for one group_by field (tags) yields
            // several combinations. The first one is taken, so a row gets one
            // trail.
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
        // The group crumbs already name the year and the month.
        let tail = if chained {
            d.format("%-d").to_string()
        } else {
            cfg.format_date(d, "medium_date", loc)
        };
        t.push((tail, None));
    }
    t
}

/// Ancestor crumbs for a url, outermost first, as `(url, label)` pairs.
///
/// A parent path contributes a crumb when a rendered row with a title
/// publishes there, or when a view's unparameterized route does. A rendered
/// row with no title yields no crumb and shadows the view route at that path.
pub fn ancestors(cfg: &Config, db: &SiteDb, url: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut cur = url.trim_end_matches('/');
    while let Some(i) = cur.rfind('/') {
        cur = &cur[..i];
        if cur.is_empty() {
            break;
        }
        let parent = format!("{cur}/");
        // A top-level pairing-axis directory such as `/fr/` is that member's
        // site root, and `trail_root` already put it at the head of the trail.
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
            // Only a view's unparameterized route becomes a crumb here. A
            // group route carries params, and a row's declared trail supplies
            // that crumb instead. A paginated view stamps page 1 on its first
            // route, so page 1 qualifies. That same route carries `"page 1"`
            // in `key`, so a test on `key` here would hide `/blog/`.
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
