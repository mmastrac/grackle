mod claims;
mod declared;
mod join;
mod routes;
mod row;
mod walk;

use anyhow::{bail, Context, Result};
use chrono::NaiveDate;
use globset::{GlobBuilder, GlobMatcher, GlobSet};
use rayon::prelude::*;
use std::cell::Cell;
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use grackle_db::template;
use grackle_model::{AxisMember, Route, Row, SiteDb};

use crate::markers::Markers;
use crate::sidecar::Sidecars;
use crate::store;
use declared::Declared;
use grackle_config::filename;
use grackle_config::schema::{self, Schemas};
use grackle_config::{pairing_coord, select_path, spends, tidy, Coord, Defaults};
use grackle_config::{Collection, Config};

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
    parts
        .next()
        .is_some_and(|c| c.as_os_str() == grackle_config::THEMES)
        && parts.next().is_some()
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
    let declared = Declared::read(cfg, &mut db)?;

    let t = std::time::Instant::now();
    let scopes = scopes(cfg)?;
    let (rows, pictures) =
        walk::walk_site(cfg, &scopes, declared.declarations(), &mut db.warnings)?;
    db.stats.read_ms += t.elapsed().as_secs_f64() * 1000.0;
    for w in &db.warnings {
        eprintln!("grackle: {w}");
    }

    let t = std::time::Instant::now();
    let schemas = &declared.schemas;
    insert_rows(cfg, &mut db, rows, &pictures)?;
    walk::resolve_image_fields(&db, schemas)?;
    if cfg.metadata.iter().any(|m| m == "git") {
        stamp_git(&cfg.root(), &mut db);
    }
    db.stats.index_ms += t.elapsed().as_secs_f64() * 1000.0;

    let t = std::time::Instant::now();
    routes::route_rows(cfg, &mut db)?;
    join::join_outputs(&mut db);
    crate::views::build_adjacency(cfg, &mut db, schemas)?;
    crate::views::build_views(cfg, &mut db, schemas)?;
    crate::views::build_pool_folds(cfg, &mut db)?;
    force_route_fields(cfg, &mut db, schemas)?;
    crate::relations::build_relations(cfg, &mut db, schemas)?;
    db.stats.views_ms = t.elapsed().as_secs_f64() * 1000.0;

    claims::claim_content(cfg, &mut db)?;
    claims::address_claimed_rows(cfg, &mut db);
    routes::check_urls_unique(&db)?;
    routes::check_rows_unique(&db)?;

    db.routes.sort_by(|a, b| a.url.cmp(&b.url));
    stamp_media_types(cfg, &mut db);
    crate::views::resolve_pool_folds(cfg, &mut db, schemas)?;
    join::join_arrangement(cfg, &mut db);
    join::check_graph(&db)?;
    Ok(db)
}

fn insert_rows(
    cfg: &Config,
    db: &mut SiteDb,
    mut rows: Vec<Row>,
    pictures: &[PathBuf],
) -> Result<()> {
    let pairing_keep = cfg
        .pairing_axis()
        .map(|(_, a)| (a.field.as_str(), a.canonical().unwrap_or("")));
    let dated: std::collections::HashSet<String> = cfg
        .collections
        .iter()
        .filter(|(_, c)| c.source.as_deref().is_some_and(|s| s != "."))
        .map(|(n, _)| n.clone())
        .collect();
    rows.sort_by_cached_key(|r| (!dated.contains(&r.collection), r.path.clone()));
    let pictures = pictures
        .iter()
        .map(|r| grackle_db::Key::new(r.to_string_lossy()))
        .collect();
    db.insert_rows(rows, pairing_keep, &dated, &pictures)
}

fn stamp_git(root: &Path, db: &mut SiteDb) {
    use grackle_db::Value::Str;
    let commits = crate::git::last_commits_cached(root, &root.join("_cache/metadata"));
    for row in db.rows.iter_mut() {
        let Some(m) = commits.get(&row.rel) else {
            continue;
        };
        let md = &mut row.metadata;
        md.insert("git.commit".into(), Str(m.commit.clone()));
        md.insert("git.lastmod".into(), Str(m.lastmod.clone()));
        md.insert("git.author".into(), Str(m.author.clone()));
        md.insert("git.comment".into(), Str(m.comment.clone()));
    }
}

#[cfg(test)]
mod load_warning_test;
