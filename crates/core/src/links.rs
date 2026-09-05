//! Resolves the hrefs in a body against the loaded database. URLs are derived
//! at build time, so a body names a source path or a view and the engine
//! renders the URL. A `view:name/key...` href renders a view's route. A source
//! path, relative to the linking file or root-relative, gives the row's URL,
//! with an optional `?axis=member` selector. Anything else falls to
//! `[links] policy`, and in strict mode a raw URL to a route fails the build.

use anyhow::{bail, Result};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;

use crate::config::{Config, LinkPolicy};
use crate::model::SiteDb;
use grackle_source::load::{select_path, spends, Coord};

/// Which form of citation is asking. `Link` demands a route and fails the
/// build without one. `Embed` resolves only to a content address, and
/// `[links] policy` never applies to it.
pub use grackle_model::Cite;

/// Lookup tables built once per build. Every href in every body resolves
/// against them from rayon worker threads.
pub struct LinkSpace {
    source_to_url: HashMap<String, String>,
    /// Every route URL, plus on-demand rows that no reference has reached
    /// yet. A link is such a reference, so it must resolve before the route
    /// exists.
    routes: HashSet<String>,
    /// URL -> the form strict mode suggests for a raw URL: `view:name/keys`
    /// or `/source/path`.
    url_form: HashMap<String, String>,
    /// Source path -> the axes the row's route templates consume. A selector
    /// on an axis absent here names a member the row cannot have.
    source_to_axis: HashMap<String, Vec<grackle_model::RowAxis>>,
    /// Source path plus axis member -> the URL the build issued for that
    /// member with every other axis at its canonical member. A lookup,
    /// because `select_path` picks the shortest template covering the
    /// non-canonical members, and rebuilding the URL from the first template
    /// names a URL the build never issued.
    member_url: HashMap<MemberKey, String>,
    /// Collected under a lock because `resolve` runs on rayon workers. A set,
    /// so a link repeated across pages warns once.
    warnings: Mutex<BTreeSet<String>>,
    /// Source path -> the logical path its file-axis twins share.
    source_to_logical: HashMap<String, String>,
    /// Logical path plus axis member -> URL. A file axis puts each member in
    /// its own row, so a selector on one resolves to a sibling row here.
    sibling: HashMap<MemberKey, String>,
    /// Source path -> content address, for rows an `embed = true` rule left
    /// unrouted. Kept apart from `source_to_url` so an embed can reach it and
    /// an authored link cannot. The address changes with the bytes, so a link
    /// to it would break on the next edit.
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
    axis: &'a crate::config::Axis,
    value: &'a str,
}

impl LinkSpace {
    /// Returns the content address of an unrouted source path. `{% image %}`
    /// puts it in the `<a href>` around the image, where an authored link to
    /// the same row would be refused.
    pub fn strong_of_source(&self, rel: &str) -> Option<&str> {
        self.source_to_strong.get(rel).map(String::as_str)
    }

    /// Returns true when `url` is a route or an on-demand row's URL. The body
    /// passes use it to leave `{% view %}` output alone.
    pub fn is_route(&self, url: &str) -> bool {
        self.routes.contains(url)
    }

    /// Drains the axis-selector warnings, sorted and deduplicated.
    pub fn take_warnings(&self) -> Vec<String> {
        std::mem::take(&mut *self.warnings.lock().unwrap())
            .into_iter()
            .collect()
    }

    fn warn(&self, w: String) {
        self.warnings.lock().unwrap().insert(w);
    }

    /// Indexes `db` for `resolve`. `root` is the directory route source paths
    /// are made relative to.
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
                // The canonical twin carries no axis token in its filename,
                // so load stamps no field on it.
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
            // Group values come from `params`. `key` is one display string
            // (`page 2` for a paginated view, all levels joined for a nested
            // group), and `view_link` refuses both.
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
            // Only routes whose other axes are all canonical, which is what a
            // one-axis selector means.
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

/// Returns a warning when `key` reads as a typo for a declared axis name or
/// names an axis's field. A declared name or an unrelated key returns None.
pub fn misspelled_axis(cfg: &Config, source: &str, href: &str, key: &str) -> Option<String> {
    let names: Vec<&str> = cfg.axes.keys().map(String::as_str).collect();
    if names.contains(&key) {
        return None;
    }
    let say = |hint: String| {
        format!(
            "{source}: link {href:?} — {key:?} names no axis, so it ships as a literal \
             query string{hint}\n  declared axes: {}",
            crate::util::join_or_none(&names)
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
        .map(|n| (crate::filter::levenshtein(key, n), *n))
        // The edit must be smaller than the shorter word, or a short key
        // (`id`) matches a short axis (`ab`) while sharing no letter.
        .filter(|(d, n)| *d <= 2 && *d < key.len().min(n.len()))
        .min_by_key(|(d, _)| *d)
        .map(|(_, n)| say(format!(" (did you mean `?{n}=`?)")))
}

/// Resolves one href. `Ok(Some(url))` replaces the href, `Ok(None)` leaves
/// it as written, and `Err` fails the build. `linking_dir` is the linking
/// row's source directory, `url_dir` its URL, `locale` its pairing-axis
/// member, and `source` a label for messages.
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

    // An embed resolves to a content address or stays as written.
    // `[links] policy` never applies to a `src`.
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

    // With a selector, `.` and an empty path name the linking row itself, so
    // `.?look=fancy` is the row's own member. Without one, `.` is the
    // directory index.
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
                // A relative link the browser already resolves to this URL
                // stays as written.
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
                    None => Ok(None), // nothing better to suggest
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

// The bool marks the candidate relative to `linking_dir`.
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

// A file-axis member is a sibling row. A route-axis member is a route of
// this row.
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
    // A row absent from `member_url` (on demand, with no route yet) still
    // answers for its canonical member with its own URL.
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
                crate::util::join_or_none(&known)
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
    // Read every template, as `build_view` does. With a path list the
    // canonical member takes the shorter template, so reading only the first
    // renders `/plain/all/` where the route is `/all/`. `{n}` templates are
    // pagination, and a link names page one.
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
        // Innermost level first: `group_params` emits `key` at every level
        // and `template::param` takes the first match.
        for (field, key) in chain.iter().zip(&keys).rev() {
            let value = cfg.record_slug(field, key).to_string();
            params.extend(grackle_source::views::group_params(field, &value));
        }
    }
    // Axis tokens go back verbatim for `select_path` to fill, because
    // `render` fails on a token with no value. Reusing `select_path` keeps a
    // link on the template the build chose.
    let rendered: Vec<String> = page1
        .iter()
        .map(|t| {
            crate::template::render(t, |tok| {
                let (ns, k) = crate::template::classify(tok);
                match ns {
                    Some("axis") => Some(format!("{{{tok}}}")),
                    None if cfg.axes.contains_key(k) => Some(format!("{{{k}}}")),
                    None | Some("group") => crate::template::param(&params, k),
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
        // The pairing axis counts only when a template consumes it. A view at
        // one URL for every locale would otherwise refuse a non-canonical
        // locale.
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
    // The row's own locale first, then the canonical locale when that
    // variant did not materialize.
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
mod tests {
    use super::*;
    use crate::model::Route;

    #[allow(clippy::too_many_arguments)]
    pub(super) fn resolve(
        cfg: &Config,
        space: &LinkSpace,
        linking_dir: &Path,
        url_dir: &str,
        locale: &str,
        source: &str,
        href: &str,
    ) -> Result<Option<String>> {
        super::resolve(
            cfg,
            space,
            linking_dir,
            url_dir,
            locale,
            source,
            Cite::Link,
            href,
        )
    }

    #[test]
    fn a_directory_link_resolves_to_its_index() {
        let cfg: Config =
            Config::from_toml("root = \".\"\nextends = \"none\"\n[site]\nurl = \"u\"\ntitle = \"t\"\nauthor = \"a\"\n")
                .unwrap();
        let mut db = SiteDb::seed(Vec::new());
        db.rows.push(crate::model::Row {
            key: grackle_db::Key::new("writing/saturn/index.md"),
            path: PathBuf::from("writing/saturn/index.md"),
            rel: PathBuf::from("writing/saturn/index.md"),
            version: 0,
            url: "/writing/saturn/".into(),
            rendered: true,
            size: 0,
            title: None,
            order: None,
            theme: None,
            shell: None,
            fields: std::collections::BTreeMap::from([(
                "locale".into(),
                grackle_db::Value::Str("en".into()),
            )]),
            images: Default::default(),
            logical: "writing/saturn/index.md".into(),
            claimed: false,
            ..Default::default()
        });
        let space = LinkSpace::new(&cfg, &db, Path::new("."));

        let got = resolve(
            &cfg,
            &space,
            Path::new(""),
            "/",
            "en",
            "index.md",
            "writing/saturn/",
        )
        .unwrap();
        assert_eq!(got.as_deref(), Some("/writing/saturn/"));

        let got = resolve(
            &cfg,
            &space,
            Path::new(""),
            "/",
            "en",
            "index.md",
            "/writing/saturn#rings",
        )
        .unwrap();
        assert_eq!(got.as_deref(), Some("/writing/saturn/#rings"));

        let e = resolve(
            &cfg,
            &space,
            Path::new(""),
            "/",
            "en",
            "i.md",
            "writing/pluto/",
        )
        .unwrap_err()
        .to_string();
        assert!(e.contains("matches no source file or route"), "{e}");
    }

    #[test]
    fn view_links_are_locale_aware() {
        let cfg: Config = Config::from_toml(
            "root = \".\"\nextends = \"none\"\n[site]\nurl = \"u\"\ntitle = \"t\"\nauthor = \"a\"\n\
             [[collections]]\nname = \"blog\"\nsource = \"_posts\"\n\
             [axes.locale]\nvalues = [\"en\", \"fr\"]\nfield = \"locale\"\n\
             [views.published]\nfrom = \"blog\"\n\
             [views.tag_index]\nfrom = \"published\"\ngroup_by = \"tags\"\n\
             paths = [\"/{axis:locale}/blog/tags/{key}/\", \"/blog/tags/{key}/\"]\nlayout = \"card\"\n",
        )
        .unwrap();
        let mut db = SiteDb::default();
        for url in [
            "/blog/tags/meta/",
            "/fr/blog/tags/meta/",
            "/blog/tags/rust/",
        ] {
            db.routes.push(Route::new(url.to_string()));
        }
        let space = LinkSpace::new(&cfg, &db, Path::new("."));
        let go = |locale: &str, href: &str| {
            resolve(&cfg, &space, Path::new(""), "/", locale, "test.md", href)
        };

        let url = go("fr", "view:tag_index/meta").unwrap().unwrap();
        assert_eq!(url, "/fr/blog/tags/meta/");
        let url = go("en", "view:tag_index/meta").unwrap().unwrap();
        assert_eq!(url, "/blog/tags/meta/");
        let url = go("fr", "view:tag_index/rust").unwrap().unwrap();
        assert_eq!(url, "/blog/tags/rust/");
        let err = format!("{:#}", go("en", "view:tag_index/nope").unwrap_err());
        assert!(err.contains("not materialized"), "{err}");
    }

    #[test]
    fn a_view_link_into_a_date_grouped_view_resolves() {
        let cfg: Config = Config::from_toml(
            "root = \".\"\nextends = \"none\"\n[site]\nurl = \"u\"\ntitle = \"t\"\nauthor = \"a\"\n\
             [[collections]]\nname = \"blog\"\nsource = \"_posts\"\n\
             [views.published]\nfrom = \"blog\"\n\
             [views.yearly]\nfrom = \"published\"\ngroup_by = \"date.year\"\n\
             path = \"/blog/{year}/\"\nlayout = \"card\"\n",
        )
        .unwrap();
        let mut db = SiteDb::default();
        db.routes.push(Route::new("/blog/2022/".to_string()));
        let space = LinkSpace::new(&cfg, &db, Path::new("."));
        let got = resolve(
            &cfg,
            &space,
            Path::new(""),
            "/",
            "en",
            "test.md",
            "view:yearly/2022",
        );
        let url = got.unwrap().unwrap();
        assert_eq!(url, "/blog/2022/");
    }

    #[test]
    fn the_suggested_citation_round_trips() {
        let cfg: Config = Config::from_toml(
            "root = \".\"\nextends = \"none\"\n[site]\nurl = \"u\"\ntitle = \"t\"\nauthor = \"a\"\n\
             [[collections]]\nname = \"blog\"\nsource = \"_posts\"\n\
             [views.published]\nfrom = \"blog\"\n\
             [views.feed]\nfrom = \"published\"\nlayout = \"card\"\n\
             [views.yearly]\nfrom = \"published\"\ngroup_by = \"date.year\"\n\
             path = \"/blog/{year}/\"\nlayout = \"card\"\n\
             [views.monthly]\nfrom = \"yearly\"\ngroup_by = \"date.month\"\n\
             path = \"/blog/{year}/{month}/\"\nlayout = \"card\"\n",
        )
        .unwrap();
        let mut db = SiteDb::default();

        let mut paged = Route::new("/feed/page/2/".to_string());
        paged.view = Some("feed".to_string());
        paged.key = Some("page 2".to_string());
        db.routes.push(paged);

        let mut deep = Route::new("/blog/2022/3/".to_string());
        deep.view = Some("monthly".to_string());
        deep.key = Some("2022-03".to_string());
        deep.params = vec![
            ("date.year".to_string(), "2022".to_string()),
            ("date.month".to_string(), "3".to_string()),
        ];
        db.routes.push(deep);

        let space = LinkSpace::new(&cfg, &db, Path::new("."));
        let raw = |href: &str| {
            format!(
                "{:#}",
                resolve(&cfg, &space, Path::new(""), "/", "en", "test.md", href).unwrap_err()
            )
        };

        let err = raw("/feed/page/2/");
        assert!(err.contains("\"view:feed\""), "{err}");

        let err = raw("/blog/2022/3/");
        assert!(err.contains("\"view:monthly/2022/3\""), "{err}");
    }

    #[test]
    fn key_names_the_innermost_group_level() {
        let cfg: Config = Config::from_toml(
            "root = \".\"\nextends = \"none\"\n[site]\nurl = \"u\"\ntitle = \"t\"\nauthor = \"a\"\n\
             [[collections]]\nname = \"blog\"\nsource = \"_posts\"\n\
             [records.topic.rust]\nslug = \"rs\"\n\
             [records.ext.markdown]\nslug = \"md\"\n\
             [views.published]\nfrom = \"blog\"\n\
             [views.bytopic]\nfrom = \"published\"\ngroup_by = \"topic\"\n\
             path = \"/x/{topic}/\"\nlayout = \"card\"\n\
             [views.byext]\nfrom = \"bytopic\"\ngroup_by = \"ext\"\n\
             path = \"/x/{topic}/{key}/\"\nlayout = \"card\"\n",
        )
        .unwrap();
        let mut db = SiteDb::default();
        db.routes.push(Route::new("/x/rs/md/".to_string()));
        let space = LinkSpace::new(&cfg, &db, Path::new("."));
        let url = resolve(
            &cfg,
            &space,
            Path::new(""),
            "/",
            "en",
            "test.md",
            "view:byext/rust/markdown",
        )
        .unwrap()
        .unwrap();
        assert_eq!(url, "/x/rs/md/");
    }
}

#[cfg(test)]
mod axis_tests {
    use super::tests::resolve;
    use super::*;
    use crate::model::Route;
    use grackle_model::AxisMember;

    fn cfg_with(spell: &str) -> Config {
        Config::from_toml(&format!(
            "root = \".\"\nextends = \"none\"\n\
             [site]\nurl = \"u\"\ntitle = \"t\"\nauthor = \"a\"\n\
             [axes.look]\nvalues = [\"plain\", \"fancy\"]\nfield = \"look\"\n\
             [[collections]]\nname = \"blog\"\nsource = \"_posts\"\n\
             [views.published]\nfrom = \"blog\"\n\
             [views.hub]\nfrom = \"published\"\nlayout = \"card\"\naxis = \"look\"\n\
             paths = [\"/{{{spell}}}/all/\", \"/all/\"]\n"
        ))
        .unwrap()
    }

    #[test]
    /// Guards against reading only the first path, which renders
    /// `/plain/all/` where the route is `/all/`.
    fn a_view_link_reads_both_axis_spellings_and_the_whole_path_list() {
        for spell in ["look", "axis:look"] {
            let cfg = cfg_with(spell);
            let mut db = SiteDb::default();
            for url in ["/all/", "/fancy/all/"] {
                db.routes.push(Route::new(url.to_string()));
            }
            let space = LinkSpace::new(&cfg, &db, Path::new("."));
            let go = |href: &str| {
                resolve(&cfg, &space, Path::new(""), "/", "en", "test.md", href)
                    .unwrap()
                    .unwrap()
            };
            assert_eq!(go("view:hub?look=plain"), "/all/", "spelled {{{spell}}}");
            assert_eq!(
                go("view:hub?look=fancy"),
                "/fancy/all/",
                "spelled {{{spell}}}"
            );
        }
    }

    fn axis_db() -> SiteDb {
        let mut db = SiteDb::seed(Vec::new());
        let key = grackle_db::Key::new("note.md");
        db.rows.push(crate::model::Row {
            key: key.clone(),
            path: PathBuf::from("note.md"),
            rel: PathBuf::from("note.md"),
            url: "/note/".into(),
            rendered: true,
            fields: std::collections::BTreeMap::from([(
                "locale".into(),
                grackle_db::Value::Str("en".into()),
            )]),
            logical: "note.md".into(),
            axis: vec![grackle_model::RowAxis {
                name: "look".into(),
            }],
            ..Default::default()
        });
        let member = |value: &str, canonical: bool, url: &str| Route {
            row: Some(key.clone()),
            source: Some(PathBuf::from("note.md")),
            axis: vec![AxisMember {
                axis: "look".into(),
                value: value.into(),
                field: "look".into(),
                canonical,
            }],
            ..Route::new(url.to_string())
        };
        db.routes.push(member("plain", true, "/note/"));
        db.routes.push(member("fancy", false, "/fancy/note/"));

        let flat = grackle_db::Key::new("flat.md");
        db.rows.push(crate::model::Row {
            key: flat.clone(),
            path: PathBuf::from("flat.md"),
            rel: PathBuf::from("flat.md"),
            url: "/flat/".into(),
            rendered: true,
            fields: std::collections::BTreeMap::from([(
                "locale".into(),
                grackle_db::Value::Str("en".into()),
            )]),
            logical: "flat.md".into(),
            ..Default::default()
        });
        db.routes.push(Route {
            row: Some(flat),
            source: Some(PathBuf::from("flat.md")),
            ..Route::new("/flat/".to_string())
        });

        let later = grackle_db::Key::new("later.md");
        db.rows.push(crate::model::Row {
            key: later,
            path: PathBuf::from("later.md"),
            rel: PathBuf::from("later.md"),
            url: "/later/".into(),
            rendered: true,
            on_demand: true,
            fields: std::collections::BTreeMap::from([(
                "locale".into(),
                grackle_db::Value::Str("en".into()),
            )]),
            logical: "later.md".into(),
            axis: vec![grackle_model::RowAxis {
                name: "look".into(),
            }],
            ..Default::default()
        });
        db
    }

    #[test]
    fn the_two_axis_link_failures_say_different_things() {
        let cfg = cfg_with("axis:look");
        let db = axis_db();
        let space = LinkSpace::new(&cfg, &db, Path::new("."));
        let err = |href: &str| {
            format!(
                "{:#}",
                resolve(&cfg, &space, Path::new(""), "/", "en", "index.md", href).unwrap_err()
            )
        };

        let e = err("flat.md?look=fancy");
        assert!(e.contains("does not spend a {look} segment"), "{e}");
        let e = err("later.md?look=fancy");
        assert!(e.contains("is not materialized"), "{e}");
        assert!(!e.contains("does not spend"), "{e}");

        let got = resolve(
            &cfg,
            &space,
            Path::new(""),
            "/",
            "en",
            "index.md",
            "later.md?look=plain",
        )
        .unwrap();
        assert_eq!(got.as_deref(), Some("/later/"));
    }

    #[test]
    fn a_row_link_takes_the_members_url_from_the_route_it_landed_at() {
        let cfg = cfg_with("axis:look");
        let db = axis_db();
        let space = LinkSpace::new(&cfg, &db, Path::new("."));
        let go = |href: &str| resolve(&cfg, &space, Path::new(""), "/", "en", "index.md", href);

        assert_eq!(go("note.md?look=plain").unwrap().as_deref(), Some("/note/"));
        assert_eq!(
            go("note.md?look=fancy").unwrap().as_deref(),
            Some("/fancy/note/")
        );
        let self_pivot = resolve(
            &cfg,
            &space,
            Path::new(""),
            "/note/",
            "en",
            "note.md",
            ".?look=fancy",
        )
        .unwrap();
        assert_eq!(self_pivot.as_deref(), Some("/fancy/note/"));
    }

    #[test]
    fn a_one_axis_selector_leaves_the_other_axes_canonical() {
        let cfg = Config::from_toml(
            "root = \".\"\nextends = \"none\"\n\
             [site]\nurl = \"u\"\ntitle = \"t\"\nauthor = \"a\"\n\
             [axes.look]\nvalues = [\"plain\", \"fancy\"]\nfield = \"look\"\n\
             [axes.flavor]\nvalues = [\"sweet\", \"salty\"]\nfield = \"flavor\"\n",
        )
        .unwrap();
        let mut db = SiteDb::seed(Vec::new());
        let key = grackle_db::Key::new("page.md");
        db.rows.push(crate::model::Row {
            key: key.clone(),
            path: PathBuf::from("page.md"),
            rel: PathBuf::from("page.md"),
            url: "/plain/sweet/page/".into(),
            rendered: true,
            fields: std::collections::BTreeMap::from([(
                "locale".into(),
                grackle_db::Value::Str("en".into()),
            )]),
            logical: "page.md".into(),
            axis: ["look", "flavor"]
                .into_iter()
                .map(|n| grackle_model::RowAxis { name: n.into() })
                .collect(),
            ..Default::default()
        });
        for look in ["plain", "fancy"] {
            for flavor in ["sweet", "salty"] {
                db.routes.push(Route {
                    row: Some(key.clone()),
                    source: Some(PathBuf::from("page.md")),
                    axis: vec![
                        AxisMember {
                            axis: "look".into(),
                            value: look.into(),
                            field: "look".into(),
                            canonical: look == "plain",
                        },
                        AxisMember {
                            axis: "flavor".into(),
                            value: flavor.into(),
                            field: "flavor".into(),
                            canonical: flavor == "sweet",
                        },
                    ],
                    ..Route::new(format!("/{look}/{flavor}/page/"))
                });
            }
        }
        let space = LinkSpace::new(&cfg, &db, Path::new("."));
        let go = |href: &str| {
            resolve(&cfg, &space, Path::new(""), "/", "en", "index.md", href)
                .unwrap()
                .unwrap()
        };
        assert_eq!(go("page.md?look=fancy"), "/fancy/sweet/page/");
        assert_eq!(go("page.md?flavor=salty"), "/plain/salty/page/");
    }

    #[test]
    fn a_misspelled_axis_ships_literally_and_warns() {
        let cfg = cfg_with("axis:look");
        let db = axis_db();
        let space = LinkSpace::new(&cfg, &db, Path::new("."));
        let go =
            |href: &str| resolve(&cfg, &space, Path::new(""), "/", "en", "index.md", href).unwrap();

        assert_eq!(go("note.md?lok=fancy").as_deref(), Some("/note/?lok=fancy"));
        assert_eq!(go("note.md?utm=x").as_deref(), Some("/note/?utm=x"));

        let w = space.take_warnings();
        assert_eq!(w.len(), 1, "{w:?}");
        assert!(
            w[0].starts_with("index.md: link \"note.md?lok=fancy\""),
            "{}",
            w[0]
        );
        assert!(w[0].contains("did you mean `?look=`"), "{}", w[0]);
        assert!(space.take_warnings().is_empty());
    }

    #[test]
    fn only_a_legible_axis_typo_warns() {
        let cfg = Config::from_toml(
            "root = \".\"\nextends = \"none\"\n\
             [site]\nurl = \"u\"\ntitle = \"t\"\nauthor = \"a\"\n\
             [axes.palette]\nvalues = [\"plain\"]\nfield = \"theme\"\n\
             [axes.ab]\nvalues = [\"x\"]\nfield = \"ab\"\n",
        )
        .unwrap();
        let say = |k: &str| misspelled_axis(&cfg, "p.md", "x.md?k=v", k);

        assert!(say("Palette").unwrap().contains("case counts"));
        assert!(say("palete").unwrap().contains("did you mean `?palette=`"));
        assert!(say("theme").unwrap().contains("is the FIELD"));
        assert_eq!(say("palette"), None);
        assert_eq!(say("utm"), None);
        assert_eq!(say("page"), None);
        assert_eq!(say("id"), None);
        assert!(say("ib").unwrap().contains("did you mean `?ab=`"));
    }

    #[test]
    fn locale_is_only_suggested_where_it_is_declared() {
        let head = "root = \".\"\nextends = \"none\"\n\
                    [site]\nurl = \"u\"\ntitle = \"t\"\nauthor = \"a\"\n";
        let mono = Config::from_toml(head).unwrap();
        assert_eq!(misspelled_axis(&mono, "p.md", "x?locle=fr", "locle"), None);

        let multi = Config::from_toml(&format!(
            "{head}[axes.locale]\nvalues = [\"en\", \"fr\"]\nfield = \"locale\"\n"
        ))
        .unwrap();
        assert!(misspelled_axis(&multi, "p.md", "x?locle=fr", "locle")
            .unwrap()
            .contains("did you mean `?locale=`"));
    }
}
