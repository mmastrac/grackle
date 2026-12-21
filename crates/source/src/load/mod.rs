mod join;
mod walk;

use anyhow::{bail, Context, Result};
use chrono::NaiveDate;
use globset::{Glob, GlobBuilder, GlobMatcher, GlobSet, GlobSetBuilder};
use rayon::prelude::*;
use std::cell::Cell;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use grackle_db::template;
use grackle_model::{AxisMember, Route, Row, SiteDb};

use crate::config::{Collection, Config};
use crate::filename;
use crate::markers::{Defaults, Markers};
use crate::schema::{self, Schemas};
use crate::sidecar::Sidecars;
use crate::store;

mod rules;
mod tokens;

pub(crate) use rules::*;
pub(crate) use tokens::*;

fn stamp_media_types(cfg: &Config, db: &mut SiteDb) {
    for r in db.routes.iter_mut() {
        let mt = if r.url.ends_with('/') {
            Some("text/html".to_string())
        } else {
            match r.url.rsplit('/').next().and_then(|f| f.rsplit_once('.')) {
                Some((_, "html")) | Some((_, "htm")) => Some("text/html".to_string()),
                Some((_, ext)) => cfg.media_types.get(ext).cloned(),
                None => None,
            }
        };
        if let Some(mt) = mt {
            r.fields
                .insert("media_type".to_string(), grackle_db::Value::Str(mt));
        }
    }
}

fn force_route_fields(cfg: &Config, db: &mut SiteDb, schemas: &Schemas) -> Result<()> {
    if cfg.forced.is_empty() {
        return Ok(());
    }
    let declared = schemas.declared();
    let mut values: Vec<(String, grackle_db::Value)> = Vec::new();
    for (name, v) in &cfg.forced {
        let Some(ty) = declared.get(name.as_str()) else {
            bail!("the profile forces {name:?}, which no schema declares");
        };
        values.push((name.clone(), schema::typed(ty, name, v, "the profile")?));
    }
    for r in db.routes.iter_mut() {
        for (name, value) in &values {
            r.fields.insert(name.clone(), value.clone());
        }
    }
    db.forced_fields = values.into_iter().collect();
    Ok(())
}

fn row_axes(
    cfg: &Config,
    templates: &[String],
    file: &[filename::FilePattern],
) -> Vec<grackle_model::RowAxis> {
    let file_spent: std::collections::HashSet<&str> =
        file.iter().flat_map(|p| p.consumed_axes()).collect();
    cfg.axes
        .keys()
        .filter(|n| templates.iter().any(|t| spends(t, n)))
        .filter(|n| !file_spent.contains(n.as_str()))
        .map(|name| grackle_model::RowAxis { name: name.clone() })
        .collect()
}

pub fn spends(tmpl: &str, axis: &str) -> bool {
    tmpl.contains(&format!("{{{axis}}}")) || tmpl.contains(&format!("{{axis:{axis}}}"))
}

pub(crate) fn fill_axis(tmpl: &str, axis: &str, value: &str) -> String {
    tmpl.replace(&format!("{{{axis}}}"), value)
        .replace(&format!("{{axis:{axis}}}"), value)
}

pub struct Coord<'a> {
    pub axis: &'a str,
    pub value: &'a str,
    pub canonical: bool,
}

pub fn select_path(templates: &[String], coords: &[Coord]) -> Result<String> {
    let required: Vec<&str> = coords
        .iter()
        .filter(|c| !c.canonical)
        .map(|c| c.axis)
        .collect();
    let tmpl = templates
        .iter()
        .filter(|t| required.iter().all(|r| spends(t, r)))
        .min_by_key(|t| coords.iter().filter(|c| spends(t, c.axis)).count())
        .ok_or_else(|| {
            anyhow::anyhow!(
                "no route template spends {required:?} together; add one that does\n  \
                 templates: {templates:?}"
            )
        })?;
    let mut url = tmpl.clone();
    for c in coords.iter().filter(|c| spends(tmpl, c.axis)) {
        url = fill_axis(&url, c.axis, c.value);
    }
    Ok(tidy(url))
}

fn build_globset<S: AsRef<str>>(pats: &[S]) -> Result<GlobSet> {
    let mut b = GlobSetBuilder::new();
    for p in pats {
        let p = p.as_ref();
        b.add(Glob::new(p).with_context(|| format!("bad glob {p:?}"))?);
    }
    Ok(b.build()?)
}

impl Config {
    pub fn not_content(&self) -> Result<store::NotContent> {
        self.files.check()?;
        Ok(store::NotContent::new(
            build_globset(&self.files.exclude_globs())?,
            build_globset(&self.files.include)?,
        ))
    }
}

pub(crate) enum Source {
    Objects,
    Tree,
    Owned(PathBuf),
}

pub(crate) struct Scope<'a> {
    name: &'a str,
    source: Source,
    rules: Vec<CompiledRule<'a>>,
    formats: Vec<filename::FilePattern>,
    found: Cell<usize>,
    offered: Cell<usize>,
}

impl Scope<'_> {
    fn owned(&self) -> Option<&Path> {
        match &self.source {
            Source::Owned(p) => Some(p.as_path()),
            Source::Objects | Source::Tree => None,
        }
    }

    fn is_objects(&self) -> bool {
        matches!(self.source, Source::Objects)
    }

    fn relative(&self, rel: &Path) -> Option<PathBuf> {
        match &self.source {
            Source::Owned(src) => rel.strip_prefix(src).ok().map(Path::to_path_buf),
            Source::Objects | Source::Tree => Some(rel.to_path_buf()),
        }
    }
}

fn scopes(cfg: &Config) -> Result<Vec<Scope<'_>>> {
    let axes = cfg.axis_values_for_file();
    let mut out: Vec<Scope> = Vec::new();
    for (name, c) in &cfg.collections {
        let source = match c.source.as_deref() {
            None => Source::Objects,
            Some(".") => Source::Tree,
            Some(owned) => Source::Owned(PathBuf::from(owned)),
        };
        out.push(Scope {
            name,
            source,
            rules: compile_rules(c, &axes, cfg.profile.as_deref())?,
            formats: compile_formats(&c.file, &axes)?,
            found: Cell::new(0),
            offered: Cell::new(0),
        });
    }
    out.sort_by(|a, b| walk_order(a).cmp(&walk_order(b)));
    Ok(out)
}

fn walk_order<'s>(s: &'s Scope) -> (u8, std::cmp::Reverse<usize>, &'s Path, bool, &'s str) {
    let (class, depth, path) = match &s.source {
        Source::Owned(p) => (0u8, p.components().count(), p.as_path()),
        Source::Objects => (1, 0, Path::new("")),
        Source::Tree => (2, 0, Path::new("")),
    };
    let inherited = !s.rules.is_empty() && s.rules.iter().all(|r| r.inherited);
    (class, std::cmp::Reverse(depth), path, inherited, s.name)
}

fn path_key(rel: &Path) -> String {
    let s = rel.to_string_lossy();
    let s = match rel.extension().and_then(|e| e.to_str()) {
        Some(ext) => s
            .strip_suffix(ext)
            .and_then(|h| h.strip_suffix('.'))
            .unwrap_or(&s),
        None => &s,
    };
    s.replace('\\', "/")
}

fn with_logical(physical: &Path, logical: &str) -> PathBuf {
    if logical.contains('/') {
        let mut out = PathBuf::from(logical);
        if let Some(e) = physical.extension() {
            out.set_extension(e);
        }
        return out;
    }
    let mut out = physical.to_path_buf();
    let ext = out.extension().map(|e| e.to_os_string());
    out.set_file_name(logical);
    if let Some(e) = ext {
        out.set_extension(e);
    }
    out
}

fn under_themes(rel: &Path) -> bool {
    let mut parts = rel.components();
    parts.next().is_some_and(|c| c.as_os_str() == store::THEMES) && parts.next().is_some()
}

pub(crate) fn pairing_coord<'a>(
    cfg: &'a Config,
    templates: &[impl AsRef<str>],
    value: &'a str,
) -> Option<Coord<'a>> {
    let (axis, a) = cfg.pairing_axis()?;
    if !templates.iter().any(|t| spends(t.as_ref(), axis)) {
        return None;
    }
    Some(Coord {
        axis,
        value,
        canonical: value == a.canonical().unwrap_or(""),
    })
}

fn canonical_url(
    cfg: &Config,
    templates: &[String],
    pairing_value: &str,
    file: &[filename::FilePattern],
) -> Result<String> {
    let row_axis = row_axes(cfg, templates, file);
    let mut coords: Vec<Coord> = row_axis
        .iter()
        .map(|ra| Coord {
            axis: &ra.name,
            value: cfg.axes[&ra.name].canonical().unwrap_or_default(),
            canonical: true,
        })
        .collect();
    coords.extend(pairing_coord(cfg, templates, pairing_value));
    select_path(templates, &coords)
}

pub fn load(cfg: &Config) -> Result<SiteDb> {
    let mut db = SiteDb::default();
    let root = cfg.root();

    let not_content = cfg.not_content()?;

    let t_m = std::time::Instant::now();
    let markers = Markers::scan(&root, &cfg.markers, cfg.files.gitignore(), &not_content)?;
    db.stats.markers_ms = t_m.elapsed().as_secs_f64() * 1000.0;
    db.stats.markers = markers.found;

    let mut schemas = Schemas::new();
    schemas.set_site(cfg.schema.decls.clone(), "grackle.toml [schema]")?;
    for (cname, c) in &cfg.collections {
        schemas.add_collection(
            cname,
            c.schema.clone(),
            &format!("grackle.toml [collections.{cname}.schema]"),
        )?;
    }
    let mut sidecars = Sidecars::default();
    let dir_patterns = filename::compile_dirs(&cfg.files.dirs)?;
    let b = store::walker_declarations(&root, &not_content, cfg.files.gitignore());
    for entry in b.build().filter_map(|e| e.ok()) {
        if !entry.file_type().is_some_and(|t| t.is_file()) {
            continue;
        }
        let Ok(rel) = entry.path().strip_prefix(&root) else {
            continue;
        };
        let Some(dir) = rel.parent() else { continue };
        if entry.file_name() == ".section" {
            db.sections.push(dir.to_path_buf());
        } else if entry.file_name() == ".style.scss" {
            db.style_dirs.push(dir.to_path_buf());
        } else if entry.file_name() == ".schema.toml" {
            let text = std::fs::read_to_string(entry.path())
                .with_context(|| format!("reading {}", entry.path().display()))?;
            match dir_patterns.is_empty() {
                true => schemas.add(dir, &text, rel)?,
                false => schemas.add(&filename::logical_dir(&dir_patterns, dir).0, &text, rel)?,
            }
        } else {
            sidecars.offer(entry.path(), rel)?;
        }
    }
    db.stats.sidecars = sidecars.found;
    db.sections.sort();
    db.style_dirs
        .sort_by(|a, b| (a.components().count(), a).cmp(&(b.components().count(), b)));
    db.declared = schemas.declared_schema();

    let t = std::time::Instant::now();
    let scopes = scopes(cfg)?;
    let (mut rows, picture_rels) = walk::walk_site(
        cfg,
        &scopes,
        walk::Declarations {
            markers: &markers,
            sidecars: &sidecars,
            schemas: &schemas,
            dirs: &dir_patterns,
            not_content: &not_content,
        },
        &mut db.warnings,
    )?;
    db.stats.read_ms += t.elapsed().as_secs_f64() * 1000.0;
    for w in &db.warnings {
        eprintln!("grackle: {w}");
    }

    let t_index = std::time::Instant::now();
    let pairing_keep = cfg
        .pairing_axis()
        .map(|(_, a)| (a.field.as_str(), a.canonical().unwrap_or("")));
    let dated: std::collections::HashSet<String> = cfg
        .collections
        .iter()
        .filter(|(_, c)| c.source.as_deref().is_some_and(|s| s != "."))
        .map(|(n, _)| n.clone())
        .collect();
    rows.sort_by(|a, b| {
        let a_d = dated.contains(&a.collection);
        let b_d = dated.contains(&b.collection);
        match (a_d, b_d) {
            (true, true) => a.path.cmp(&b.path),
            (true, false) => std::cmp::Ordering::Less,
            (false, true) => std::cmp::Ordering::Greater,
            (false, false) => a.path.cmp(&b.path),
        }
    });
    let pictures: std::collections::HashSet<grackle_db::Key> = picture_rels
        .iter()
        .map(|r| grackle_db::Key::new(r.to_string_lossy()))
        .collect();
    db.insert_rows(rows, pairing_keep, &dated, &pictures)?;
    walk::resolve_image_fields(&db, &schemas)?;
    if cfg.metadata.iter().any(|m| m == "git") {
        let commits = crate::git::last_commits_cached(&root, &root.join("_cache/metadata"));
        for row in db.rows.iter_mut() {
            let Some(m) = commits.get(&row.rel) else {
                continue;
            };
            use grackle_db::Value::Str;
            let md = &mut row.metadata;
            md.insert("git.commit".into(), Str(m.commit.clone()));
            md.insert("git.lastmod".into(), Str(m.lastmod.clone()));
            md.insert("git.author".into(), Str(m.author.clone()));
            md.insert("git.comment".into(), Str(m.comment.clone()));
        }
    }
    db.stats.index_ms += t_index.elapsed().as_secs_f64() * 1000.0;

    let t = std::time::Instant::now();
    let mut new_routes: Vec<Route> = Vec::new();
    for p in db
        .rows
        .iter()
        .filter(|p| !p.claimed && !p.on_demand && p.strong_url.is_none())
    {
        let one = |url: String, axis: Vec<AxisMember>| {
            let mut fields = {
                let mut f = p.fields.clone();
                if let Some(sh) = &p.shell {
                    f.insert("shell".to_string(), grackle_db::Value::Str(sh.clone()));
                }
                for m in axis.iter().filter(|m| m.field == "shell") {
                    f.insert("shell".to_string(), grackle_db::Value::Str(m.value.clone()));
                }
                f
            };
            if let Some((name, _)) = cfg.pairing_axis() {
                if let Some(value) = cfg.axis_on(p, name) {
                    cfg.stamp_axis_field(&mut fields, name, &value);
                }
            }
            Route {
                row: Some(p.key.clone()),
                source: Some(p.path.clone()),
                fields,
                axis,
                front_mattered: p.front_mattered,
                collection: Some(p.collection.clone()),
                ..Route::new(url)
            }
        };
        let axes: &[grackle_model::RowAxis] = if p.rendered { &p.axis } else { &[] };
        if axes.is_empty() {
            new_routes.push(one(p.url.clone(), Vec::new()));
            continue;
        }
        let mut tuples: Vec<Vec<AxisMember>> = vec![Vec::new()];
        for ra in axes {
            let axis = &cfg.axes[&ra.name];
            tuples = tuples
                .into_iter()
                .flat_map(|t| {
                    axis.values.iter().map(move |value| {
                        let mut t2 = t.clone();
                        t2.push(AxisMember {
                            axis: ra.name.clone(),
                            value: value.clone(),
                            field: axis.field.clone(),
                            canonical: axis.canonical() == Some(value.as_str()),
                        });
                        t2
                    })
                })
                .collect();
        }
        let pairing_value = cfg
            .pairing_axis()
            .and_then(|(n, _)| cfg.axis_on(p, n))
            .unwrap_or_default();
        for tuple in tuples {
            let url = {
                let mut coords: Vec<Coord> = tuple
                    .iter()
                    .map(|m| Coord {
                        axis: &m.axis,
                        value: &m.value,
                        canonical: m.canonical,
                    })
                    .collect();
                coords.extend(pairing_coord(cfg, &p.route_templates, &pairing_value));
                select_path(&p.route_templates, &coords)?
            };
            new_routes.push(one(url, tuple));
        }
    }
    db.routes.extend(new_routes);
    join::join_outputs(&mut db);
    crate::views::build_adjacency(cfg, &mut db, &schemas)?;
    crate::views::build_views(cfg, &mut db, &schemas)?;
    crate::views::build_pool_folds(cfg, &mut db)?;
    force_route_fields(cfg, &mut db, &schemas)?;
    crate::relations::build_relations(cfg, &mut db, &schemas)?;
    db.stats.views_ms = t.elapsed().as_secs_f64() * 1000.0;

    {
        let mut set_content: Vec<(grackle_db::Key, String)> = Vec::new();
        let mut owner_of: HashMap<String, String> = HashMap::new();
        let mut errors: Vec<String> = Vec::new();
        for r in &db.routes {
            let Some(view) = r.view.as_deref() else {
                continue;
            };
            let Some(v) = cfg.views.get(view) else {
                continue;
            };
            let (tmpl, promise) = match (v.content.as_deref(), v.default_content.as_deref()) {
                (Some(c), _) if crate::config::is_templated(c) => (c, true),
                (_, Some(d)) if crate::config::is_templated(d) => (d, false),
                _ => continue,
            };
            let cp = template::render(tmpl, |tok| {
                let (ns, k) = template::classify(tok);
                let g = || template::param(&r.params, k);
                let a = || r.axis.iter().find(|m| m.axis == k).map(|m| m.value.clone());
                match ns {
                    Some("group") => g(),
                    Some("axis") => a(),
                    Some(_) => None,
                    None => match (g(), a()) {
                        (Some(x), None) | (None, Some(x)) => Some(x),
                        _ => None,
                    },
                }
            });
            let cp = match cp {
                Ok(c) => c,
                Err(e) => {
                    errors.push(format!("view {view}: content template {tmpl:?}: {e:#}"));
                    continue;
                }
            };
            let sibs = db.by_logical.get(&cp);
            let exists = sibs.is_some_and(|s| !s.is_empty());
            if !exists {
                if promise {
                    errors.push(format!(
                        "view {view}: content {cp:?} names no row in the tree \
                         (resolved from template {tmpl:?} for {})",
                        r.url
                    ));
                }
                continue;
            }
            if !promise {
                let tag = format!("{{% view {view} %}}");
                let places = sibs
                    .into_iter()
                    .flatten()
                    .filter_map(|k| db.rows.get(k))
                    .any(|row| {
                        std::fs::read_to_string(&row.path)
                            .map(|t| store::split_front_matter(&t).2.contains(&tag))
                            .unwrap_or(false)
                    });
                if !places {
                    continue;
                }
            }
            if let Some(prev) = owner_of.insert(cp.clone(), view.to_string()) {
                if prev != view {
                    errors.push(format!(
                        "row {cp:?} is claimed as content by two views ({prev} and \
                         {view}) — a row serves one landing"
                    ));
                }
            }
            set_content.push((r.id.clone(), cp));
        }
        if !errors.is_empty() {
            errors.sort();
            errors.dedup();
            bail!("{}", errors.join("\n"));
        }

        let claimed_paths: std::collections::HashSet<&str> =
            set_content.iter().map(|(_, cp)| cp.as_str()).collect();
        let claimed_keys: std::collections::HashSet<grackle_db::Key> = db
            .rows
            .iter()
            .filter(|p| claimed_paths.contains(p.logical.as_str()))
            .map(|p| p.key.clone())
            .collect();
        for (rid, cp) in set_content {
            if let Some(r) = db.routes.get_mut(&rid) {
                r.content = Some(cp);
            }
        }
        for k in &claimed_keys {
            if let Some(row) = db.rows.get_mut(k) {
                row.claimed = true;
            }
        }
        db.routes
            .retain(|r| r.row.as_ref().is_none_or(|k| !claimed_keys.contains(k)));
        join::join_outputs(&mut db);
        for r in db.routes.iter_mut() {
            if r.members.iter().any(|k| claimed_keys.contains(k)) {
                r.members.retain(|k| !claimed_keys.contains(k));
                r.rows = Some(r.members.len());
            }
        }
        for vr in db.views.values_mut() {
            let before = vr.members.len();
            vr.members.retain(|k| !claimed_keys.contains(k));
            if vr.members.len() != before {
                vr.rows = vr.members.len();
            }
        }
    }

    {
        let claims = cfg.content_claims();
        let mut fixed: Vec<(grackle_db::Key, String)> = Vec::new();
        for (k, p) in db
            .rows
            .iter()
            .filter(|p| p.claimed)
            .map(|p| (p.key.clone(), p))
        {
            let url = db
                .routes
                .iter()
                .find(|r| {
                    r.view.is_some()
                        && r.content.as_deref() == Some(p.logical.as_str())
                        && match cfg.pairing_axis() {
                            Some((n, _)) => cfg.same_on(*r, p, n),
                            None => true,
                        }
                })
                .map(|r| r.url.clone())
                .or_else(|| {
                    let owner = *claims.get(p.logical.as_str())?;
                    db.routes
                        .iter()
                        .find(|r| {
                            r.view.as_deref() == Some(owner)
                                && match cfg.pairing_axis() {
                                    Some((n, _)) => cfg.same_on(*r, p, n),
                                    None => true,
                                }
                                && r.params.is_empty()
                                && r.page.is_none_or(|n| n == 1)
                        })
                        .map(|r| r.url.clone())
                });
            fixed.push((k, url.unwrap_or_default()));
        }
        for (k, url) in fixed {
            if let Some(r) = db.rows.get_mut(&k) {
                r.url = url;
            }
        }
    }

    let mut seen: HashMap<&str, &Route> = HashMap::new();
    let mut collisions = Vec::new();
    for r in &db.routes {
        if let Some(prev) = seen.insert(&r.url, r) {
            collisions.push(format!(
                "  {}\n    {}\n    {}",
                r.url,
                prev.source
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|| format!("view {:?}", prev.view)),
                r.source
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|| format!("view {:?}", r.view)),
            ));
        }
    }
    if !collisions.is_empty() {
        bail!("route collisions:\n{}", collisions.join("\n"));
    }

    let mut by_row: HashMap<(&grackle_db::Key, String), &Route> = HashMap::new();
    for r in &db.routes {
        let Some(k) = &r.row else { continue };
        let mut members: Vec<(&str, &str)> = r
            .axis
            .iter()
            .map(|a| (a.axis.as_str(), a.value.as_str()))
            .collect();
        members.sort_unstable();
        let member_desc = members
            .iter()
            .map(|(a, v)| format!("{a}={v:?}"))
            .collect::<Vec<_>>()
            .join(", ");
        if let Some(prev) = by_row.insert((k, member_desc.clone()), r) {
            bail!(
                "one row, two routes:\n  {}\n    {}\n    {}\n\
                 A row renders at one URL. Publishing it at several is an AXIS \
                 , which is the only thing allowed to break this{}.",
                r.source
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_default(),
                prev.url,
                r.url,
                if member_desc.is_empty() {
                    String::new()
                } else {
                    format!(" — and these are both its ({member_desc}) member")
                }
            );
        }
    }

    db.routes.sort_by(|a, b| a.url.cmp(&b.url));
    stamp_media_types(cfg, &mut db);
    crate::views::resolve_pool_folds(cfg, &mut db, &schemas)?;
    join::join_arrangement(cfg, &mut db);
    join::check_graph(&db)?;
    Ok(db)
}

#[cfg(test)]
mod cascade_test;

#[cfg(test)]
mod load_warning_test;

#[cfg(test)]
mod profile_filter_test;
