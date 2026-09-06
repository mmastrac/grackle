use super::*;
use anyhow::{Context, Result};
use std::path::{Path, PathBuf};

pub(crate) struct Declarations<'a> {
    pub markers: &'a Markers,
    pub sidecars: &'a Sidecars,
    pub schemas: &'a Schemas,
    pub dirs: &'a [filename::FilePattern],
    pub not_content: &'a store::NotContent,
}

/// Turns the content tree into rows. The second value holds the rel of
/// every file an objects rule glob matches, whichever scope claimed it.
pub(crate) fn walk_site(
    cfg: &Config,
    scopes: &[Scope],
    declared: Declarations<'_>,
    warnings: &mut Vec<String>,
) -> Result<(Vec<Row>, Vec<PathBuf>)> {
    let Declarations {
        markers,
        sidecars,
        schemas,
        dirs,
        not_content,
    } = declared;
    let mut physical_by_logical_dir: std::collections::HashMap<PathBuf, PathBuf> =
        std::collections::HashMap::new();
    let root = cfg.root();
    let embed_subset = cfg.embeds.compiled()?;
    let sources: Vec<PathBuf> = scopes
        .iter()
        .filter_map(|s| s.owned())
        .map(|p| p.to_path_buf())
        .collect();
    for s in scopes {
        let Some(src) = s.owned() else { continue };
        if !not_content.keeps_dir(src) {
            bail!(
                "collection {}: `source = {:?}` declares that directory to be \
                 content, and `[files]` exclude takes it back out of the \
                 walk — so this scope would load nothing. There is one walk \
                 now: a declared source is content, and the dot/underscore \
                 skip already keeps it out of the tree. Delete the `exclude` \
                 entry that names it.",
                s.name,
                src.display()
            );
        }
    }
    let files = store::walk_tree(&root, not_content, cfg.files.gitignore(), &sources)?;

    let templates: Vec<PathBuf> = cfg
        .views
        .values()
        .filter_map(|v| v.template.as_ref())
        .map(PathBuf::from)
        .collect();
    let files: Vec<_> = files
        .into_iter()
        .filter(|f| !templates.contains(&f.rel))
        .filter(|f| !markers.is_marker(&f.path))
        .filter(|f| !sidecars.is_sidecar(&f.rel))
        .filter(|f| {
            std::fs::canonicalize(&f.path)
                .map(|p| p != cfg.config_file)
                .unwrap_or(true)
        })
        .filter(|f| not_content.included(&f.rel) || !under_themes(&f.rel))
        .collect();

    let claims = cfg.content_claims();

    let obj_globs: Vec<&GlobMatcher> = scopes
        .iter()
        .filter(|s| s.is_objects())
        .flat_map(|s| s.rules.iter().map(|r| &r.matcher))
        .collect();
    let is_obj = |rel: &Path| obj_globs.iter().any(|m| m.is_match(rel));

    // The peek skips object-shaped files, so their identity comes from a
    // sidecar alone.
    let mut files = files;
    files.par_iter_mut().for_each(|f| {
        if !is_obj(&f.rel) {
            f.has_front_matter = store::peek_front_matter(&f.path);
        }
    });

    let mut rows: Vec<Row> = Vec::new();
    let mut pictures: Vec<PathBuf> = Vec::new();

    let queryable_filter = match cfg.schema.fields.get("queryable").and_then(|f| f.as_expr()) {
        Some(src) => {
            let mut env = grackle_model::row_schema();
            for (k, t) in &schemas.declared_schema() {
                env.insert(k, *t);
            }
            Some(
                grackle_db::filter::Filter::parse(src, &env)
                    .with_context(|| format!("[schema.fields] queryable: {src:?}"))?,
            )
        }
        None => None,
    };

    // Front matter is read before routing only when a rule selects on
    // fields. Otherwise the read waits until the file is claimed and
    // published, so a skipped file is never opened.
    let any_selectors = scopes
        .iter()
        .any(|s| s.rules.iter().any(|r| !r.fields.is_empty()));

    for f in files {
        let object_shaped = is_obj(&f.rel);
        if object_shaped {
            pictures.push(f.rel.clone());
        }

        let sidecar = sidecars.get(&f.rel);
        if sidecar.is_some() && f.has_front_matter {
            bail!(
                "{}: identity twice — the file carries a front-matter block and \
                 {}.toml is a sidecar for it. A sidecar exists for files that \
                 CANNOT carry a block; nothing ranks the two, so pick one: \
                 delete the sidecar, or delete the block.",
                f.rel.display(),
                f.rel.display()
            );
        }
        let has_identity = f.has_front_matter || sidecar.is_some();

        // Selector facts. Later writers overwrite: marker defaults, then the
        // sidecar, then the block. Only scalars enter, so a selector whose
        // value is a list or table never matches.
        let marker_defaults = markers.defaults_for(&f.rel);
        let early_fm = match any_selectors && f.has_front_matter {
            true => Some(read_front_matter(&f.path)?),
            false => None,
        };
        let facts: std::collections::BTreeMap<String, toml::Value> = {
            let mut m: std::collections::BTreeMap<String, toml::Value> =
                std::collections::BTreeMap::new();
            for (k, v) in &marker_defaults {
                m.insert(k.clone(), v.clone());
            }
            if let Some(sc) = sidecar {
                for (k, v) in &sc.front.extra {
                    if let Some(t) = yaml_scalar_to_toml(v) {
                        m.insert(k.clone(), t);
                    }
                }
            }
            if let Some((fm, _)) = &early_fm {
                for (k, v) in &fm.extra {
                    if let Some(t) = yaml_scalar_to_toml(v) {
                        m.insert(k.clone(), t);
                    }
                }
            }
            m
        };

        // Once an owning scope has seen the file, the loop stops at the
        // first scope that owns a different source. A file under an owned
        // source that no scope claims is not content. It is skipped, and
        // `empty_source` warns when the source claimed nothing.
        let mut claim: Option<(&Scope, Routing, PathBuf)> = None;
        let mut owner_passed: Option<&Path> = None;
        for s in scopes {
            if let Some(o) = owner_passed {
                if s.owned() != Some(o) {
                    break;
                }
            }
            let Some(scope_rel) = s.relative(&f.rel) else {
                continue;
            };
            s.offered.set(s.offered.get() + 1);
            let r = apply_rules(&s.rules, &s.formats, &scope_rel, has_identity, &facts);
            if r.claimed.is_some() {
                claim = Some((s, r, scope_rel));
                break;
            }
            if let Some(o) = s.owned() {
                owner_passed = Some(o);
            }
        }
        let Some((scope, routing, scope_rel)) = claim else {
            if owner_passed.is_some() {
                continue;
            }
            bail!("no rule supplies a route for {}", f.path.display());
        };
        if !routing.published {
            scope.found.set(scope.found.get() + 1);
            continue;
        }
        let extracted = filename::extract(routing.formats, &path_key(&scope_rel));
        let pairing = cfg.pairing_axis();
        let pairing_default = pairing
            .and_then(|(_, a)| a.canonical().map(str::to_owned))
            .unwrap_or_default();
        let (logical_rel, pairing_value) = match &extracted {
            Some(m) => {
                let value = pairing
                    .and_then(|(n, _)| m.axes.get(n).cloned())
                    .unwrap_or_else(|| pairing_default.clone());
                (with_logical(&scope_rel, &m.logical_stem), value)
            }
            None => (scope_rel.clone(), pairing_default.clone()),
        };
        let (logical_rel, dir_order) = match dirs.is_empty() {
            true => (logical_rel, None),
            false => {
                let parent = logical_rel.parent().unwrap_or(Path::new(""));
                let (mapped, ord) = filename::logical_dir(dirs, parent);
                let file = logical_rel.file_name().map(|n| n.to_os_string());
                (
                    match file {
                        Some(n) => mapped.join(n),
                        None => mapped,
                    },
                    ord,
                )
            }
        };
        let logical_root: PathBuf = match scope.owned() {
            Some(src) => src.join(&logical_rel),
            None => logical_rel.clone(),
        };
        if !dirs.is_empty() {
            let logical_parent = logical_root.parent().unwrap_or(Path::new("")).to_path_buf();
            let physical_parent = f.rel.parent().unwrap_or(Path::new("")).to_path_buf();
            match physical_by_logical_dir.entry(logical_parent) {
                std::collections::hash_map::Entry::Vacant(e) => {
                    e.insert(physical_parent);
                }
                std::collections::hash_map::Entry::Occupied(e) => {
                    if *e.get() != physical_parent {
                        bail!(
                            "directories {:?} and {:?} share the logical name \
                             {:?} — two shelves, one identity; renumber one",
                            e.get().display().to_string(),
                            physical_parent.display().to_string(),
                            e.key().display().to_string(),
                        );
                    }
                }
            }
        }
        scope.found.set(scope.found.get() + 1);
        check_on_demand_cover(&logical_rel, &routing)?;
        let on_demand = routing.on_demand;
        let defaults = merged_defaults(&marker_defaults, routing.defaults);

        let stem = logical_rel
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        let captures = extracted.as_ref().map(|m| &m.captures);
        let slug = captures
            .and_then(|c| c.get("slug").cloned())
            .unwrap_or_else(|| stem.clone());

        let (fm, mut body_bytes) = match (early_fm, f.has_front_matter, sidecar) {
            (Some(early), _, _) => early,
            (None, true, _) => read_front_matter(&f.path)?,
            (None, false, Some(sc)) => (sc.front.clone(), 0),
            (None, false, None) => Default::default(),
        };
        let parent = logical_root.parent().unwrap_or(Path::new("")).to_path_buf();
        // `load` stores a `.schema.toml` under its logical directory, so the
        // lookup uses the logical parent.
        let schema = schemas.resolve(scope.name, &parent);
        let identity_path = sidecar.map_or(f.path.as_path(), |sc| sc.path.as_path());
        let mut checked = schema::validate(&schema, &fm.extra, identity_path)?;
        // Each writer below keeps a key an earlier writer set. `force`
        // overwrites.
        schema::cascade_front(&schema, &fm, &mut checked, identity_path)?;
        if let Some(m) = &extracted {
            for (field, iso) in filename::dates_from_captures(&m.captures)? {
                if checked.values.contains_key(&field) {
                    continue;
                }
                let Some(ty) = schema.get(field.as_str()) else {
                    bail!(
                        "{}: file pattern names {{{field}.*}} but {field:?} is \
                         not declared\n  declared fields: {}",
                        f.path.display(),
                        schema::knowns(&schema)
                    );
                };
                if *ty != schema::FieldType::Date {
                    bail!(
                        "{}: file pattern names {{{field}.*}} but {field:?} is \
                         declared {}, not date",
                        f.path.display(),
                        ty.name()
                    );
                }
                schema::write_typed(
                    ty.clone(),
                    &field,
                    &toml::Value::String(iso),
                    &mut checked,
                    &format!("{}: file pattern", f.path.display()),
                )?;
            }
        }
        schema::apply_defaults(&schema, &defaults, &mut checked, &f.path)?;
        let schema_defaults = schemas.schema_defaults(scope.name, &parent);
        schema::apply_schema_defaults(&schema, &schema_defaults, &mut checked, &f.path)?;
        schema::force(&cfg.forced, &schema, &mut checked, &f.path)?;
        let worn = cascade(&checked, &f.rel)?;

        // An `index` row stands for its directory, so it takes the
        // directory's `{order}` capture.
        let order = match fm.order {
            Some(o) => Some(o),
            None => {
                let captured = captures
                    .and_then(|c| c.get("order"))
                    .map(String::as_str)
                    .or(match stem == "index" {
                        true => dir_order.as_deref(),
                        false => None,
                    });
                match captured {
                    Some(raw) => Some(raw.parse::<i64>().with_context(|| {
                        format!(
                            "{}: {{order}} captured {raw:?}, which does not \
                             fit an integer",
                            f.rel.display()
                        )
                    })?),
                    None => None,
                }
            }
        };

        let rendered = crate::shell::renders(f.has_front_matter, worn.shell.as_deref());
        if rendered && object_shaped {
            bail!(
                "{}: shell = {:?} would render this file as a document, and its \
                 bytes are a picture. An image's own outputs are its bytes; \
                 a description PAGE for one is a second output and is not \
                 built yet. Route it `raw`{}.",
                f.rel.display(),
                worn.shell.as_deref().unwrap_or("-"),
                match sidecar.is_some() {
                    true =>
                        " — the sidecar still gives it a title, fields and a \
                             place in the link graph",
                    false => "",
                }
            );
        }
        if rendered && !f.has_front_matter {
            body_bytes = read_front_matter(&f.path)?.1;
        }
        // The date-typed field first by name is the row's date for the
        // `{year}`, `{month}` and `{day}` route tokens. `date_fields` in
        // model sorts the same way.
        let date = schema
            .iter()
            .filter(|(_, ty)| **ty == schema::FieldType::Date)
            .find_map(|(name, _)| match checked.values.get(*name) {
                Some(grackle_db::Value::Str(s)) => grackle_model::parse_date_str(s),
                _ => None,
            });
        let title = match (fm.title, rendered) {
            (Some(t), _) => Some(t),
            (None, true) => Some(implied_title(&slug)),
            (None, false) => None,
        };
        if let Some(sh) = crate::shell::degenerate(has_identity, worn.shell.as_deref()) {
            warnings.push(degenerate_warning(&f.rel, sh, &implied_title(&slug)));
        }

        let mut strong_url: Option<String> = None;
        if routing.embed && fm.permalink.is_none() {
            strong_url = Some(embed_address(cfg, &embed_subset, &f, routing.pattern)?);
        }
        let route_templates: Vec<String> = if let Some(p) = &fm.permalink {
            vec![p.clone()]
        } else if strong_url.is_some() {
            Vec::new()
        } else {
            RouteTokens {
                cfg,
                rel: &logical_rel,
                path: &f.path,
                hash: Default::default(),
                date,
                extracted: extracted.as_ref(),
                slug: &slug,
            }
            .render_all(routing.templates, routing.pattern, &f.path)?
        };
        let url = match route_templates.is_empty() {
            true => String::new(),
            false => canonical_url(cfg, &route_templates, &pairing_value, routing.formats)?,
        };

        let logical = logical_root.to_string_lossy().to_string();
        let claimed = claims.contains_key(logical.as_str());
        if claimed && !f.has_front_matter {
            bail!(
                "view {}: content {logical:?} has no front-matter block, so it \
                 is a static file, not a claimable row",
                claims[logical.as_str()]
            );
        }
        let mut row = Row {
            axis: row_axes(cfg, &route_templates, routing.formats),
            route_templates,
            width: None,
            height: None,
            key: Default::default(),
            on_demand,
            collection: scope.name.to_string(),
            rule: routing.claimed.map(str::to_string),
            slug,
            stem,
            body_bytes,
            path: f.path,
            rel: f.rel,
            version: match sidecar {
                Some(sc) => f.version ^ sc.version,
                None => f.version,
            },
            url,
            strong_url,
            rendered,
            front_mattered: has_identity,
            sidecar: sidecar.is_some(),
            size: f.size,
            title,
            order,
            theme: worn.theme,
            shell: worn.shell,
            fields: {
                let mut values = checked.values;
                if let Some(m) = &extracted {
                    for (axis_name, value) in &m.axes {
                        if let Some(axis) = cfg.axes.get(axis_name) {
                            values
                                .insert(axis.field.clone(), grackle_db::Value::Str(value.clone()));
                        }
                    }
                }
                if let Some((_, axis)) = pairing {
                    values
                        .entry(axis.field.clone())
                        .or_insert_with(|| grackle_db::Value::Str(pairing_value.clone()));
                }
                values
            },
            metadata: Default::default(),
            images: checked.images,
            logical,
            claimed,
            output: None,
            alternates: Vec::new(),
            viewed_by: Vec::new(),
        };
        // `queryable` reads an absent field as true, so only a false result
        // is written.
        if let Some(fl) = &queryable_filter {
            if !row.fields.contains_key("queryable") && !fl.eval(&row) {
                row.fields
                    .insert("queryable".to_string(), grackle_db::Value::Bool(false));
            }
        }
        rows.push(row);
    }

    for (path, view) in &claims {
        if !rows.iter().any(|p| p.claimed && p.logical == *path) {
            bail!("view {view}: content {path:?} names no row in the tree");
        }
    }
    rows.par_iter_mut().for_each(|r| {
        if !is_obj(&r.rel) {
            return;
        }
        if let Ok((w, h)) = image::image_dimensions(&r.path) {
            r.width = Some(w);
            r.height = Some(h);
        }
    });

    for s in scopes {
        warnings.extend(dead_rules(s.name, &s.rules, s.found.get()));
        warnings.extend(empty_source(s));
    }
    Ok((rows, pictures))
}

/// Reads `path` and returns its front matter with the byte length of the
/// body after the block. If the file has no block, the front matter is the
/// default and the body is the whole file.
pub(crate) fn read_front_matter(path: &Path) -> Result<(store::FrontMatter, usize)> {
    let text =
        std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
    let (fmt, block, body) = store::split_front_matter(&text);
    if fmt.is_none() && store::opens_front_matter(&text) {
        anyhow::bail!(
            "{}: front matter opens with a fence that no later line closes",
            path.display()
        );
    }
    let fm = if block.trim().is_empty() {
        store::FrontMatter::default()
    } else {
        match fmt {
            Some(store::FmFmt::Toml) => toml::from_str(block)
                .with_context(|| format!("front matter of {}", path.display()))?,
            _ => serde_yaml_ng::from_str(block)
                .with_context(|| format!("front matter of {}", path.display()))?,
        }
    };
    Ok((fm, body.len()))
}

/// Checks that every image-typed field names a loaded row by its
/// root-relative path. A value with a URL scheme or a `//` prefix passes.
pub(crate) fn resolve_image_fields(db: &SiteDb, schemas: &Schemas) -> Result<()> {
    for row in db.rows.iter() {
        // `load` registers a `.schema.toml` under its logical directory, so
        // a `[files] dirs` rename moves the scope off `row.rel`.
        let logical = Path::new(&row.logical);
        let dir = logical.parent().unwrap_or(Path::new("")).to_path_buf();
        let declared = schemas.resolve(&row.collection, &dir);
        for (name, ty) in &declared {
            if *ty != crate::schema::FieldType::Image {
                continue;
            }
            let Some(grackle_db::Value::Str(target)) = row.fields.get(*name) else {
                continue;
            };
            if target.contains("://") || target.starts_with("//") {
                continue;
            }
            if db
                .rows
                .get(&grackle_db::Key::new(target.as_str()))
                .is_none()
            {
                anyhow::bail!(
                    "{}: field `{name}` names {target:?}, which is not a file this site \
                     loads. An image field is a reference to a row — check the path, and \
                     that an objects collection claims that extension.",
                    row.rel.display()
                );
            }
        }
    }
    Ok(())
}

fn yaml_scalar_to_toml(v: &serde_yaml_ng::Value) -> Option<toml::Value> {
    use serde_yaml_ng::Value as Y;
    match v {
        Y::Bool(b) => Some(toml::Value::Boolean(*b)),
        Y::String(s) => Some(toml::Value::String(s.clone())),
        Y::Number(n) => n
            .as_i64()
            .map(toml::Value::Integer)
            .or_else(|| n.as_f64().map(toml::Value::Float)),
        _ => None,
    }
}
