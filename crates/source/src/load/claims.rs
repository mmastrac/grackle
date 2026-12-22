use super::*;
use grackle_config::View;
use grackle_db::Key;
use std::collections::HashSet;

/// Gives each landing the row its content template names.
pub(crate) fn claim_content(cfg: &Config, db: &mut SiteDb) -> Result<()> {
    let content = templated_content(cfg, db)?;
    let paths: HashSet<&str> = content.iter().map(|(_, path)| path.as_str()).collect();
    let claimed: HashSet<Key> = db
        .rows
        .iter()
        .filter(|p| paths.contains(p.logical.as_str()))
        .map(|p| p.key.clone())
        .collect();
    for (route, path) in content {
        if let Some(r) = db.routes.get_mut(&route) {
            r.content = Some(path);
        }
    }
    for k in &claimed {
        if let Some(row) = db.rows.get_mut(k) {
            row.claimed = true;
        }
    }
    db.routes
        .retain(|r| r.row.as_ref().is_none_or(|k| !claimed.contains(k)));
    join::join_outputs(db);
    remove_members(db, &claimed);
    Ok(())
}

fn remove_members(db: &mut SiteDb, claimed: &HashSet<Key>) {
    for r in db.routes.iter_mut() {
        if r.members.iter().any(|k| claimed.contains(k)) {
            r.members.retain(|k| !claimed.contains(k));
            r.rows = Some(r.members.len());
        }
    }
    for v in db.views.values_mut() {
        let before = v.members.len();
        v.members.retain(|k| !claimed.contains(k));
        if v.members.len() != before {
            v.rows = v.members.len();
        }
    }
}

fn templated_content(cfg: &Config, db: &SiteDb) -> Result<Vec<(Key, String)>> {
    let mut content: Vec<(Key, String)> = Vec::new();
    let mut owner_of: HashMap<String, &str> = HashMap::new();
    let mut errors: Vec<String> = Vec::new();
    for r in &db.routes {
        let Some(view) = r.view.as_deref() else {
            continue;
        };
        let Some((tmpl, required)) = cfg.views.get(view).and_then(content_template) else {
            continue;
        };
        let path = match content_path(tmpl, r) {
            Ok(path) => path,
            Err(e) => {
                errors.push(format!("view {view}: content template {tmpl:?}: {e:#}"));
                continue;
            }
        };
        let rows = db.by_logical.get(&path).map_or(&[][..], |rows| rows);
        if required && rows.is_empty() {
            errors.push(format!(
                "view {view}: content {path:?} names no row in the tree \
                 (resolved from template {tmpl:?} for {})",
                r.url
            ));
        }
        if rows.is_empty() || !required && !places_view(db, rows, view) {
            continue;
        }
        if let Some(prev) = owner_of.insert(path.clone(), view) {
            if prev != view {
                errors.push(format!(
                    "row {path:?} is claimed as content by two views ({prev} and \
                     {view}) — a row serves one landing"
                ));
            }
        }
        content.push((r.id.clone(), path));
    }
    if !errors.is_empty() {
        errors.sort();
        errors.dedup();
        bail!("{}", errors.join("\n"));
    }
    Ok(content)
}

/// The template, and whether its row must exist.
fn content_template(v: &View) -> Option<(&str, bool)> {
    let templated =
        |t: &Option<String>| t.as_ref().is_some_and(|t| grackle_config::is_templated(t));
    if templated(&v.content) {
        return v.content.as_deref().map(|t| (t, true));
    }
    if templated(&v.default_content) {
        return v.default_content.as_deref().map(|t| (t, false));
    }
    None
}

fn content_path(tmpl: &str, r: &Route) -> Result<String> {
    template::render(tmpl, |tok| {
        let (ns, k) = template::classify(tok);
        let group = || template::param(&r.params, k);
        let axis = || r.axis.iter().find(|m| m.axis == k).map(|m| m.value.clone());
        match ns {
            Some("group") => group(),
            Some("axis") => axis(),
            Some(_) => None,
            None => match (group(), axis()) {
                (Some(x), None) | (None, Some(x)) => Some(x),
                _ => None,
            },
        }
    })
}

fn places_view(db: &SiteDb, rows: &[Key], view: &str) -> bool {
    let tag = format!("{{% view {view} %}}");
    rows.iter().filter_map(|k| db.rows.get(k)).any(|row| {
        std::fs::read_to_string(&row.path)
            .is_ok_and(|t| store::split_front_matter(&t).2.contains(&tag))
    })
}

/// A claimed row answers at the URL of its landing.
pub(crate) fn address_claimed_rows(cfg: &Config, db: &mut SiteDb) {
    let claims = cfg.content_claims();
    let urls: Vec<(Key, String)> = db
        .rows
        .iter()
        .filter(|p| p.claimed)
        .map(|p| {
            let url = landing(cfg, db, &claims, p).map(|r| r.url.clone());
            (p.key.clone(), url.unwrap_or_default())
        })
        .collect();
    for (k, url) in urls {
        if let Some(r) = db.rows.get_mut(&k) {
            r.url = url;
        }
    }
}

fn landing<'a>(
    cfg: &Config,
    db: &'a SiteDb,
    claims: &BTreeMap<&str, &str>,
    row: &Row,
) -> Option<&'a Route> {
    let same_member = |r: &Route| match cfg.pairing_axis() {
        Some((name, _)) => cfg.same_on(r, row, name),
        None => true,
    };
    let by_template = db.routes.iter().find(|r| {
        r.view.is_some() && r.content.as_deref() == Some(row.logical.as_str()) && same_member(r)
    });
    by_template.or_else(|| {
        let owner = *claims.get(row.logical.as_str())?;
        db.routes.iter().find(|r| {
            r.view.as_deref() == Some(owner)
                && same_member(r)
                && r.params.is_empty()
                && r.page.is_none_or(|n| n == 1)
        })
    })
}
