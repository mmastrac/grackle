use anyhow::{Context, Result};

use grackle_model::{Route, Row, SiteDb};
use grackle_source::config::{Config, View};

fn crumb_tmpl(v: &View) -> Option<&grackle_source::config::LocalizedStr> {
    v.crumb.as_ref().or(v.title.as_ref())
}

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

pub(crate) fn trail_root(cfg: &Config, db: &SiteDb, member: &str) -> Vec<(String, Option<String>)> {
    vec![(
        cfg.i18n_string("home", member).to_string(),
        Some(home_url(cfg, db, member)),
    )]
}

fn base_trail(cfg: &Config, db: &SiteDb, member: &str, url: &str) -> Vec<(String, Option<String>)> {
    let mut trail = trail_root(cfg, db, member);
    for (url, label) in ancestors(cfg, db, url) {
        trail.push((label, Some(url)));
    }
    trail
}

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
        let (ns, k) = grackle_db::template::classify(tok);
        if matches!(ns, Some(n) if n != "group") {
            return None;
        }
        let raw = grackle_db::template::param(&r.params, k)?;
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
    let text = |t: &grackle_source::config::LocalizedStr| -> Result<String> {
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
    let mut trail = base_trail(cfg, db, loc, &r.url);
    for anc in cfg.grouped_chain(view).iter().filter(|n| *n != view) {
        let av = &cfg.views[anc.as_str()];
        if let (Some(t), Some(route_t)) = (crumb_tmpl(av), av.route.as_deref()) {
            let label = text(t).with_context(|| format!("view {anc}: crumb"))?;
            let url = grackle_db::template::render(route_t, param)?;
            trail.push((label, Some(url)));
        }
    }
    if let Some(t) = tail {
        trail.push((t, None));
    }
    Ok((title, trail))
}

pub fn post_trail(cfg: &Config, db: &SiteDb, p: &Row) -> Vec<(String, Option<String>)> {
    let loc_owned = cfg.pairing_member(p);
    let loc = loc_owned.as_str();
    let mut t = base_trail(cfg, db, loc, &p.url);
    let trail_view = cfg.collections.values().find_map(|c| c.trail.as_deref());
    let mut chained = false;
    if let Some(trail_view) = trail_view {
        for name in cfg.grouped_chain(trail_view) {
            let v = &cfg.views[name.as_str()];
            let specs = cfg.group_specs(&name);
            let combos = grackle_source::views::key_combos(p, &specs);
            let Some(combo) = combos.first() else { break };
            let params: Vec<(String, String)> =
                combo.iter().flat_map(|k| k.params.clone()).collect();
            let get = |tok: &str| {
                let (ns, k) = grackle_db::template::classify(tok);
                match ns {
                    None | Some("group") => grackle_db::template::param(&params, k),
                    _ => None,
                }
            };
            if let (Some(tm), Some(rt)) = (crumb_tmpl(v), v.route.as_deref()) {
                if let (Ok(label), Ok(url)) = (
                    cfg.render_localized(tm, loc, &get),
                    grackle_db::template::render(rt, get),
                ) {
                    t.push((label, Some(url)));
                    chained = true;
                }
            }
        }
    }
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

pub fn ancestors(cfg: &Config, db: &SiteDb, url: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut cur = url.trim_end_matches('/');
    while let Some(i) = cur.rfind('/') {
        cur = &cur[..i];
        if cur.is_empty() {
            break;
        }
        let parent = format!("{cur}/");
        if let Some((_, axis)) = cfg.pairing_axis() {
            if axis.values.iter().any(|l| parent == format!("/{l}/")) {
                continue;
            }
        }
        if let Some(label) = crumb_label(cfg, db, &parent) {
            out.push((parent, label));
        }
    }
    out.reverse();
    out
}

fn crumb_label(cfg: &Config, db: &SiteDb, parent: &str) -> Option<String> {
    if let Some(p) = db
        .by_url
        .get(parent)
        .and_then(|k| db.rows.get(k))
        .filter(|p| p.rendered)
    {
        return p.title.clone();
    }
    let r = db.routes.iter().find(|r| {
        r.view.is_some() && r.url == parent && r.params.is_empty() && r.page.is_none_or(|n| n == 1)
    })?;
    let v = r.view.as_deref().and_then(|n| cfg.views.get(n))?;
    let t = crumb_tmpl(v)?;
    let loc_owned = cfg.pairing_member(r);
    cfg.render_localized(t, &loc_owned, &|_: &str| None).ok()
}
