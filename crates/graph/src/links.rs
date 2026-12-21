use anyhow::{bail, Result};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;

use grackle_markup::util::decode_url;
use grackle_model::SiteDb;
use grackle_source::config::{Config, LinkPolicy};
use grackle_source::load::{select_path, spends, Coord};

use grackle_model::Cite;

pub struct LinkSpace {
    source_to_url: HashMap<String, String>,
    routes: HashSet<String>,
    url_form: HashMap<String, String>,
    source_to_axis: HashMap<String, Vec<grackle_model::RowAxis>>,
    member_url: HashMap<MemberKey, String>,
    warnings: Mutex<BTreeSet<String>>,
    source_to_logical: HashMap<String, String>,
    sibling: HashMap<MemberKey, String>,
    source_to_strong: HashMap<String, String>,
}

#[derive(PartialEq, Eq, Hash)]
struct MemberKey {
    path: String,
    axis: String,
    member: String,
}

impl MemberKey {
    fn new(path: &str, axis: &str, member: &str) -> MemberKey {
        MemberKey {
            path: path.to_string(),
            axis: axis.to_string(),
            member: member.to_string(),
        }
    }
}

struct AxisSel<'a> {
    name: &'a str,
    axis: &'a grackle_source::config::Axis,
    value: &'a str,
}

impl LinkSpace {
    pub fn strong_of_source(&self, rel: &str) -> Option<&str> {
        self.source_to_strong.get(rel).map(String::as_str)
    }

    pub fn is_route(&self, url: &str) -> bool {
        self.routes.contains(&decode_url(url))
    }

    pub fn take_warnings(&self) -> Vec<String> {
        std::mem::take(&mut *self.warnings.lock().unwrap())
            .into_iter()
            .collect()
    }

    fn warn(&self, w: String) {
        self.warnings.lock().unwrap().insert(w);
    }

    pub fn new(cfg: &Config, db: &SiteDb, root: &Path) -> LinkSpace {
        let mut source_to_url = HashMap::new();
        let mut source_to_axis: HashMap<String, Vec<grackle_model::RowAxis>> = HashMap::new();
        let mut source_to_logical = HashMap::new();
        let mut sibling = HashMap::new();
        let mut source_to_strong = HashMap::new();
        let file_axes: Vec<(&str, &str)> = cfg
            .axes
            .iter()
            .filter(|(n, _)| cfg.is_file_axis(n))
            .map(|(n, a)| (n.as_str(), a.field.as_str()))
            .collect();
        for p in db.rows.iter() {
            if let Some(strong) = &p.strong_url {
                source_to_strong.insert(p.rel.to_string_lossy().to_string(), strong.clone());
                continue;
            }
            if p.url.is_empty() {
                continue;
            }
            let rel = p.rel.to_string_lossy().to_string();
            source_to_url.insert(rel.clone(), p.url.clone());
            if !p.axis.is_empty() {
                source_to_axis.insert(rel.clone(), p.axis.clone());
            }
            source_to_logical.insert(rel, p.logical.clone());
            for &(axis_name, field) in &file_axes {
                let member = match p.string(field) {
                    Some(s) if !s.is_empty() => s.to_owned(),
                    _ => match cfg.axes.get(axis_name).and_then(|a| a.canonical()) {
                        Some(c) => c.to_owned(),
                        None => continue,
                    },
                };
                sibling.insert(
                    MemberKey::new(&p.logical, axis_name, &member),
                    p.url.clone(),
                );
            }
        }
        let mut routes = HashSet::new();
        let mut url_form = HashMap::new();
        let mut member_url: HashMap<MemberKey, String> = HashMap::new();
        for p in db.rows.iter().filter(|p| p.on_demand && !p.url.is_empty()) {
            routes.insert(p.url.clone());
        }
        for r in &db.routes {
            routes.insert(r.url.clone());
            let form = match &r.view {
                Some(v) => {
                    let chain = cfg.group_specs(v);
                    if chain.is_empty() {
                        Some(format!("view:{v}"))
                    } else {
                        chain
                            .iter()
                            .map(|f| {
                                r.params
                                    .iter()
                                    .find(|(k, _)| k == f)
                                    .map(|(_, v)| v.as_str())
                            })
                            .collect::<Option<Vec<_>>>()
                            .map(|segs| format!("view:{v}/{}", segs.join("/")))
                    }
                }
                None => r.source.as_ref().and_then(|s| {
                    s.strip_prefix(root)
                        .ok()
                        .map(|rel| format!("/{}", rel.to_string_lossy()))
                }),
            };
            if let Some(f) = form {
                url_form.insert(r.url.clone(), f);
            }
            if r.axis.is_empty() {
                continue;
            }
            let Some(rel) = r
                .row
                .as_ref()
                .and_then(|k| db.rows.get(k))
                .map(|p| p.rel.to_string_lossy().to_string())
            else {
                continue;
            };
            for m in &r.axis {
                if r.axis.iter().any(|o| o.axis != m.axis && !o.canonical) {
                    continue;
                }
                member_url.insert(MemberKey::new(&rel, &m.axis, &m.value), r.url.clone());
            }
        }
        LinkSpace {
            source_to_url,
            routes,
            url_form,
            source_to_axis,
            member_url,
            source_to_logical,
            sibling,
            source_to_strong,
            warnings: Mutex::new(BTreeSet::new()),
        }
    }
}

fn normalize(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

fn closest_source<'a>(space: &'a LinkSpace, wanted: &str) -> Option<&'a str> {
    let name = Path::new(wanted).file_name()?.to_string_lossy().to_string();
    let stem = Path::new(wanted).file_stem()?.to_string_lossy().to_string();
    space
        .source_to_url
        .keys()
        .find(|k| Path::new(k).file_name().is_some_and(|f| *f == *name))
        .or_else(|| space.source_to_url.keys().find(|k| k.contains(&stem)))
        .map(String::as_str)
}

pub(crate) fn misspelled_axis(cfg: &Config, source: &str, href: &str, key: &str) -> Option<String> {
    let names: Vec<&str> = cfg.axes.keys().map(String::as_str).collect();
    if names.contains(&key) {
        return None;
    }
    let say = |hint: String| {
        format!(
            "{source}: link {href:?} — {key:?} names no axis, so it ships as a literal \
             query string{hint}\n  declared axes: {}",
            grackle_markup::util::join_or_none(&names)
        )
    };
    let lowered = key.to_ascii_lowercase();
    if let Some(n) = names.iter().find(|n| n.to_ascii_lowercase() == lowered) {
        return Some(say(format!(
            " (did you mean `?{n}=`? axis names are matched exactly, so case counts)"
        )));
    }
    if let Some((n, _)) = cfg
        .axes
        .iter()
        .find(|(_, a)| a.field.eq_ignore_ascii_case(key))
    {
        return Some(say(format!(
            " ({key:?} is the FIELD the {n:?} axis sets — select the axis: `?{n}=`)"
        )));
    }
    names
        .iter()
        .map(|n| (grackle_db::filter::levenshtein(key, n), *n))
        .filter(|(d, n)| *d <= 2 && *d < key.len().min(n.len()))
        .min_by_key(|(d, _)| *d)
        .map(|(_, n)| say(format!(" (did you mean `?{n}=`?)")))
}

#[allow(clippy::too_many_arguments)]
pub fn resolve(
    cfg: &Config,
    space: &LinkSpace,
    linking_dir: &Path,
    url_dir: &str,
    locale: &str,
    source: &str,
    form: Cite,
    href: &str,
) -> Result<Option<String>> {
    if href.is_empty()
        || href.starts_with('#')
        || href.starts_with("//")
        || href.contains("://")
        || href.starts_with("mailto:")
        || href.starts_with("data:")
        || href.starts_with("javascript:")
    {
        return Ok(None);
    }

    if let Some(rest) = href.strip_prefix("view:") {
        return view_link(cfg, space, locale, source, rest).map(Some);
    }

    if form == Cite::Embed {
        return Ok(embed_target(space, linking_dir, href));
    }

    let cut = href.find(['#', '?']).unwrap_or(href.len());
    let (path_part, suffix) = href.split_at(cut);

    let axis_sel: Option<AxisSel> = suffix
        .strip_prefix('?')
        .and_then(|q| q.split_once('='))
        .and_then(|(k, v)| {
            cfg.axes.get(k).map(|a| AxisSel {
                name: k,
                axis: a,
                value: v,
            })
        });
    if let Some(sel) = &axis_sel {
        if !sel.axis.values.iter().any(|x| x == sel.value) {
            bail!(
                "{source}: link {href:?} names no member of that axis\n  \
                 members: {}",
                sel.axis.values.join(", ")
            );
        }
    }
    if axis_sel.is_none() {
        if let Some(k) = suffix.strip_prefix('?').and_then(|q| q.split_once('=')) {
            if let Some(w) = misspelled_axis(cfg, source, href, k.0) {
                space.warn(w);
            }
        }
    }

    let mut candidates: Vec<(String, bool)> = Vec::new();
    if (path_part.is_empty() || path_part == "." || path_part == "./") && axis_sel.is_some() {
        candidates.push((source.to_string(), false));
    }
    candidates.extend(source_candidates(linking_dir, path_part));
    for (c, was_relative) in candidates.clone() {
        for index in ["index.md", "index.html"] {
            let joined = if c.is_empty() {
                index.to_string()
            } else {
                format!("{}/{index}", c.trim_end_matches('/'))
            };
            candidates.push((joined, was_relative));
        }
    }
    for (c, was_relative) in &candidates {
        if let Some(strong) = space.source_to_strong.get(c) {
            bail!(
                "{source}: link {href:?} names {c:?}, which no rule routes — \
                 the embed policy gives it a content address ({strong}) and \
                 nothing else, and that address is not a link's to make. Add a \
                 rule routing it (e.g. `route = \"/{{path}}\"`), or embed it \
                 instead."
            );
        }
        if let Some(url) = space.source_to_url.get(c) {
            if *was_relative {
                let browser = format!(
                    "/{}",
                    normalize(&Path::new(url_dir.trim_matches('/')).join(path_part))
                        .to_string_lossy()
                );
                if browser == *url {
                    return Ok(None);
                }
            }
            if let Some(sel) = &axis_sel {
                return member_url_for(cfg, space, source, href, c, url, sel).map(Some);
            }
            return Ok(Some(format!("{url}{suffix}")));
        }
    }

    match cfg.links.policy {
        LinkPolicy::Loose => Ok(None),
        LinkPolicy::Strict => {
            if space.routes.contains(path_part) {
                match space.url_form.get(path_part) {
                    Some(form) => bail!(
                        "{source}: link {href:?} is a raw URL to routable content — \
                         URLs are derived; link the source instead: {form:?}"
                    ),
                    None => Ok(None),
                }
            } else {
                match closest_source(space, path_part) {
                    Some(s) => bail!(
                        "{source}: link {href:?} matches no source file or route \
                         (closest source: {s:?})"
                    ),
                    None => bail!("{source}: link {href:?} matches no source file or route"),
                }
            }
        }
    }
}

fn source_candidates(linking_dir: &Path, path_part: &str) -> Vec<(String, bool)> {
    let mut candidates = Vec::new();
    if !path_part.starts_with('/') {
        candidates.push((
            normalize(&linking_dir.join(path_part))
                .to_string_lossy()
                .to_string(),
            true,
        ));
    }
    candidates.push((path_part.trim_start_matches('/').to_string(), false));
    candidates
}

fn member_url_for(
    cfg: &Config,
    space: &LinkSpace,
    source: &str,
    href: &str,
    path: &str,
    url: &str,
    sel: &AxisSel,
) -> Result<String> {
    let AxisSel {
        name: sel_name,
        value,
        ..
    } = *sel;
    if cfg.is_file_axis(sel_name) {
        let url = space
            .source_to_logical
            .get(path)
            .and_then(|lg| space.sibling.get(&MemberKey::new(lg, sel_name, value)));
        return match url {
            Some(u) => Ok(u.clone()),
            None => bail!(
                "{source}: link {href:?} selects {sel_name}={value:?}, but {path:?} \
                 has no such sibling"
            ),
        };
    }
    let spent = space
        .source_to_axis
        .get(path)
        .is_some_and(|axes| axes.iter().any(|a| a.name == sel_name));
    if !spent {
        bail!(
            "{source}: link {href:?} selects an axis member that does not \
             exist — {url:?} is not on that axis, because the rule that routed \
             it does not spend a {{{sel_name}}} segment"
        );
    }
    if let Some(u) = space.member_url.get(&MemberKey::new(path, sel_name, value)) {
        return Ok(u.clone());
    }
    if cfg.axes.get(sel_name).and_then(|a| a.canonical()) == Some(value) {
        return Ok(url.to_string());
    }
    bail!(
        "{source}: link {href:?} selects {sel_name}={value:?}, which is not \
         materialized — {path:?} spends the {sel_name:?} axis but publishes no \
         route for that member"
    );
}

fn embed_target(space: &LinkSpace, linking_dir: &Path, href: &str) -> Option<String> {
    let cut = href.find(['#', '?']).unwrap_or(href.len());
    let (path_part, suffix) = href.split_at(cut);
    if path_part.is_empty() {
        return None;
    }
    source_candidates(linking_dir, path_part)
        .iter()
        .find_map(|(c, _)| space.source_to_strong.get(c))
        .map(|s| format!("{s}{suffix}"))
}

fn view_link(
    cfg: &Config,
    space: &LinkSpace,
    locale: &str,
    source: &str,
    rest: &str,
) -> Result<String> {
    let (rest, query) = match rest.split_once('?') {
        Some((r, q)) => (r, Some(q)),
        None => (rest, None),
    };
    let mut parts = rest.split('/').filter(|s| !s.is_empty());
    let name = parts.next().unwrap_or_default();
    let keys: Vec<&str> = parts.collect();
    let Some(v) = cfg.views.get(name) else {
        let mut known: Vec<&str> = cfg.views.keys().map(String::as_str).collect();
        known.sort_unstable();
        bail!(
            "{source}: view:{name} names no view (views: {})",
            known.join(", ")
        );
    };
    let selectors: Vec<(&str, &str)> = query
        .map(|q| q.split('&').filter_map(|s| s.split_once('=')).collect())
        .unwrap_or_default();
    let mut pinned: Vec<(String, String, bool)> = Vec::new();
    for (k, val) in &selectors {
        let Some(axis) = cfg.axes.get(*k) else {
            let known: Vec<&str> = cfg.axes.keys().map(String::as_str).collect();
            bail!(
                "{source}: view:{name}?{k}= names no axis\n  declared axes: {}",
                grackle_markup::util::join_or_none(&known)
            );
        };
        if !v.axis.iter().any(|a| a == k) {
            bail!("{source}: view:{name}?{k}= — {name} is not materialized across {k:?}");
        }
        if !axis.values.iter().any(|x| x == val) {
            bail!(
                "{source}: view:{name}?{k}={val} names no member of that axis\n  members: {}",
                axis.values.join(", ")
            );
        }
        pinned.push((
            (*k).to_string(),
            (*val).to_string(),
            axis.canonical() == Some(val),
        ));
    }
    for a in &v.axis {
        if !selectors.iter().any(|(k, _)| k == a) {
            bail!(
                "{source}: view:{name} is materialized across the {a:?} axis, so it \
                 lands at several URLs — name one with view:{name}?{a}=<value>{}",
                if v.axis.len() > 1 {
                    format!(
                        " (this view spends {} axes: {})",
                        v.axis.len(),
                        v.axis.join(", ")
                    )
                } else {
                    String::new()
                }
            );
        }
    }
    let tmpls: Vec<String> = if v.routes.is_empty() {
        v.route.iter().cloned().collect()
    } else {
        v.routes.clone()
    };
    let page1: Vec<String> = tmpls.into_iter().filter(|t| !t.contains("{n}")).collect();
    if page1.is_empty() {
        bail!("{source}: view {name} has no route (is it embed-only?)");
    }
    let chain = cfg.group_specs(name);
    let mut params: Vec<(String, String)> = Vec::new();
    if chain.is_empty() {
        if !keys.is_empty() {
            bail!("{source}: view:{rest} — {name} is not grouped; drop the key");
        }
    } else {
        if keys.len() != chain.len() {
            bail!(
                "{source}: view:{rest} — {name} groups by {} and needs {} key(s)",
                chain.join(", "),
                chain.len()
            );
        }
        for (field, key) in chain.iter().zip(&keys).rev() {
            let value = cfg.record_slug(field, key).to_string();
            params.extend(grackle_source::views::group_params(field, &value));
        }
    }
    let rendered: Vec<String> = page1
        .iter()
        .map(|t| {
            grackle_db::template::render(t, |tok| {
                let (ns, k) = grackle_db::template::classify(tok);
                match ns {
                    Some("axis") => Some(format!("{{{tok}}}")),
                    None if cfg.axes.contains_key(k) => Some(format!("{{{k}}}")),
                    None | Some("group") => grackle_db::template::param(&params, k),
                    _ => None,
                }
            })
        })
        .collect::<Result<_>>()?;
    let pick = |loc: &str| -> Result<String> {
        let mut coords: Vec<Coord> = pinned
            .iter()
            .map(|(axis, value, canonical)| Coord {
                axis,
                value,
                canonical: *canonical,
            })
            .collect();
        if let Some((axis_name, axis)) = cfg.pairing_axis() {
            if rendered.iter().any(|t| spends(t, axis_name)) {
                let canon = axis.canonical().unwrap_or("");
                coords.push(Coord {
                    axis: axis_name,
                    value: loc,
                    canonical: loc == canon,
                });
            }
        }
        select_path(&rendered, &coords)
    };
    let canon = cfg.pairing_canonical().unwrap_or("");
    let url = pick(locale)?;
    let url = if locale != canon && !space.routes.contains(&url) {
        pick(canon)?
    } else {
        url
    };
    if !space.routes.contains(&url) {
        let mut have: Vec<String> = space
            .url_form
            .iter()
            .filter(|(_, f)| f.starts_with(&format!("view:{name}")))
            .map(|(_, f)| f.clone())
            .collect();
        have.sort_unstable();
        have.dedup();
        bail!(
            "{source}: view:{rest} renders {url:?}, which is not materialized \
             (have: {})",
            if have.is_empty() {
                "none".to_string()
            } else {
                have.join(", ")
            }
        );
    }
    Ok(url)
}

#[cfg(test)]
mod links_test;

#[cfg(test)]
mod axis_test;
