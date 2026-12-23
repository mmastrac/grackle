use super::walk::{read_front_matter, Declarations};
use super::*;
use crate::sidecar::Sidecar;
use crate::store::{FrontMatter, TreeFile};
use filename::FileMatch;
use grackle_db::filter::Filter;
use grackle_db::Value;
use schema::{FieldType, Fields};

pub(crate) struct RowBuilder<'a> {
    cfg: &'a Config,
    scopes: &'a [Scope<'a>],
    declared: Declarations<'a>,
    embeds: Option<GlobSet>,
    claims: BTreeMap<&'a str, &'a str>,
    queryable: Option<Filter>,
    rules_read_fields: bool,
    physical_by_logical_dir: HashMap<PathBuf, PathBuf>,
}

struct Claim<'a> {
    scope: &'a Scope<'a>,
    routing: Routing<'a>,
    rel: PathBuf,
}

/// Where a file sits once its name patterns are stripped.
struct Place {
    extracted: Option<FileMatch>,
    rel: PathBuf,
    root: PathBuf,
    pairing_value: String,
    dir_order: Option<String>,
}

impl Place {
    fn parent(&self) -> &Path {
        self.root.parent().unwrap_or(Path::new(""))
    }

    fn capture(&self, name: &str) -> Option<&String> {
        self.extracted.as_ref()?.captures.get(name)
    }
}

impl<'a> RowBuilder<'a> {
    pub(crate) fn new(
        cfg: &'a Config,
        scopes: &'a [Scope<'a>],
        declared: Declarations<'a>,
        embeds: Option<GlobSet>,
    ) -> Result<Self> {
        Ok(RowBuilder {
            cfg,
            scopes,
            embeds,
            claims: cfg.content_claims(),
            queryable: queryable_filter(cfg, declared.schemas)?,
            rules_read_fields: scopes
                .iter()
                .any(|s| s.rules.iter().any(|r| !r.fields.is_empty())),
            physical_by_logical_dir: HashMap::new(),
            declared,
        })
    }

    /// If no rule publishes the file, this returns None.
    pub(crate) fn build(
        &mut self,
        f: TreeFile,
        is_picture: bool,
        warnings: &mut Vec<String>,
    ) -> Result<Option<Row>> {
        let cfg = self.cfg;
        let sidecar = self.declared.sidecars.get(&f.rel);
        check_one_identity(&f, sidecar)?;
        let has_identity = f.has_front_matter || sidecar.is_some();

        let marker_defaults = self.declared.markers.defaults_for(&f.rel);
        let early = match self.rules_read_fields && f.has_front_matter {
            true => Some(read_front_matter(&f.path)?),
            false => None,
        };
        let facts = rule_facts(&marker_defaults, sidecar, early.as_ref().map(|(fm, _)| fm));
        let Some(claim) = self.claim(&f, has_identity, &facts)? else {
            return Ok(None);
        };
        let Claim {
            scope,
            mut routing,
            rel: scope_rel,
        } = claim;
        scope.found.set(scope.found.get() + 1);
        if !routing.published {
            return Ok(None);
        }

        let place = self.place(scope, &routing, scope_rel);
        self.check_shelf(&f, &place)?;
        check_on_demand_cover(&place.rel, &routing)?;

        let stem = place
            .rel
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        let slug = place
            .capture("slug")
            .cloned()
            .unwrap_or_else(|| stem.clone());

        let (fm, mut body_bytes) = match (early, f.has_front_matter, sidecar) {
            (Some(early), _, _) => early,
            (None, true, _) => read_front_matter(&f.path)?,
            (None, false, Some(sc)) => (sc.front.clone(), 0),
            (None, false, None) => Default::default(),
        };
        let defaults = merged_defaults(&marker_defaults, std::mem::take(&mut routing.defaults));
        let identity_path = sidecar.map_or(f.path.as_path(), |sc| sc.path.as_path());
        let (fields, date) =
            self.fields(scope.name, &f.path, identity_path, &place, &fm, &defaults)?;
        let worn = cascade(&fields, &f.rel)?;
        let order = row_order(&fm, &place, &stem, &f.rel)?;

        let rendered = grackle_config::shell::renders(f.has_front_matter, worn.shell.as_deref());
        if rendered && is_picture {
            bail!(picture_as_document(&f, worn.shell.as_deref(), sidecar));
        }
        if rendered && !f.has_front_matter {
            body_bytes = read_front_matter(&f.path)?.1;
        }
        if let Some(sh) = grackle_config::shell::degenerate(has_identity, worn.shell.as_deref()) {
            warnings.push(degenerate_warning(&f.rel, sh, &implied_title(&slug)));
        }

        let strong_url = match routing.embed && fm.permalink.is_none() {
            true => Some(embed_address(cfg, &self.embeds, &f, routing.pattern)?),
            false => None,
        };
        let route_templates = match &fm.permalink {
            Some(p) => vec![p.clone()],
            None if strong_url.is_some() => Vec::new(),
            None => RouteTokens {
                cfg,
                rel: &place.rel,
                path: &f.path,
                hash: Default::default(),
                date,
                extracted: place.extracted.as_ref(),
                slug: &slug,
            }
            .render_all(routing.templates, routing.pattern, &f.path)?,
        };
        let url = match route_templates.is_empty() {
            true => String::new(),
            false => canonical_url(cfg, &route_templates, &place.pairing_value, routing.formats)?,
        };

        let logical = place.root.to_string_lossy().to_string();
        let claimed_by = self.claims.get(logical.as_str());
        if let (Some(view), false) = (claimed_by, f.has_front_matter) {
            bail!(
                "view {view}: content {logical:?} has no front-matter block, so it \
                 is a static file, not a claimable row"
            );
        }
        let mut row = Row {
            axis: row_axes(cfg, &route_templates, routing.formats),
            route_templates,
            width: None,
            height: None,
            key: Default::default(),
            on_demand: routing.on_demand,
            collection: scope.name.to_string(),
            rule: routing.claimed.map(str::to_string),
            title: fm.title.or_else(|| rendered.then(|| implied_title(&slug))),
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
            date: None,
            order,
            theme: worn.theme,
            shell: worn.shell,
            fields: with_axis_fields(cfg, fields.values, &place),
            metadata: Default::default(),
            images: fields.images,
            claimed: claimed_by.is_some(),
            logical,
            output: None,
            alternates: Vec::new(),
            viewed_by: Vec::new(),
        };
        if let Some(filter) = &self.queryable {
            if !row.fields.contains_key("queryable") && !filter.eval(&row) {
                row.fields
                    .insert("queryable".to_string(), Value::Bool(false));
            }
        }
        Ok(Some(row))
    }

    /// If a source owner passes, only its co-owners remain.
    fn claim(
        &self,
        f: &TreeFile,
        has_identity: bool,
        facts: &Defaults,
    ) -> Result<Option<Claim<'a>>> {
        let mut owner_passed: Option<&Path> = None;
        for scope in self.scopes {
            if owner_passed.is_some_and(|o| scope.owned() != Some(o)) {
                break;
            }
            let Some(rel) = scope.relative(&f.rel) else {
                continue;
            };
            scope.offered.set(scope.offered.get() + 1);
            let routing = apply_rules(&scope.rules, &scope.formats, &rel, has_identity, facts);
            if routing.claimed.is_some() {
                return Ok(Some(Claim {
                    scope,
                    routing,
                    rel,
                }));
            }
            owner_passed = scope.owned().or(owner_passed);
        }
        if owner_passed.is_none() {
            bail!("no rule supplies a route for {}", f.path.display());
        }
        Ok(None)
    }

    fn place(&self, scope: &Scope, routing: &Routing, scope_rel: PathBuf) -> Place {
        let extracted = filename::extract(routing.formats, &path_key(&scope_rel));
        let pairing = self.cfg.pairing_axis();
        let pairing_value = pairing
            .and_then(|(name, _)| extracted.as_ref()?.axes.get(name).cloned())
            .or_else(|| pairing?.1.canonical().map(str::to_owned))
            .unwrap_or_default();
        let mut rel = match &extracted {
            Some(m) => with_logical(&scope_rel, &m.logical_stem),
            None => scope_rel,
        };
        let mut dir_order = None;
        if !self.declared.dirs.is_empty() {
            let parent = rel.parent().unwrap_or(Path::new(""));
            let (mapped, order) = filename::logical_dir(self.declared.dirs, parent);
            rel = match rel.file_name() {
                Some(name) => mapped.join(name),
                None => mapped,
            };
            dir_order = order;
        }
        Place {
            extracted,
            root: match scope.owned() {
                Some(src) => src.join(&rel),
                None => rel.clone(),
            },
            rel,
            pairing_value,
            dir_order,
        }
    }

    fn check_shelf(&mut self, f: &TreeFile, place: &Place) -> Result<()> {
        if self.declared.dirs.is_empty() {
            return Ok(());
        }
        let physical = f.rel.parent().unwrap_or(Path::new("")).to_path_buf();
        let logical = place.parent().to_path_buf();
        let first = self
            .physical_by_logical_dir
            .entry(logical)
            .or_insert_with(|| physical.clone());
        if *first != physical {
            bail!(
                "directories {:?} and {:?} share the logical name \
                 {:?} — two shelves, one identity; renumber one",
                first.display().to_string(),
                physical.display().to_string(),
                place.parent().display().to_string(),
            );
        }
        Ok(())
    }

    /// The row's typed fields, and the first date among them.
    fn fields(
        &self,
        collection: &str,
        path: &Path,
        identity_path: &Path,
        place: &Place,
        fm: &FrontMatter,
        defaults: &BTreeMap<&str, &toml::Value>,
    ) -> Result<(Fields, Option<NaiveDate>)> {
        let schemas = self.declared.schemas;
        let schema = schemas.resolve(collection, place.parent());
        let mut fields = schema::validate(&schema, &fm.extra, identity_path)?;
        let front = [
            ("theme", fm.theme.as_deref()),
            ("shell", fm.shell.as_deref()),
            ("slot", fm.slot.as_deref()),
        ];
        schema::cascade_front(&schema, front, &mut fields, identity_path)?;
        if let Some(m) = &place.extracted {
            fill_captured_dates(&schema, m, &mut fields, path)?;
        }
        schema::apply_defaults(&schema, defaults, &mut fields, path)?;
        let schema_defaults = schemas.schema_defaults(collection, place.parent());
        schema::apply_schema_defaults(&schema, &schema_defaults, &mut fields, path)?;
        schema::force(&self.cfg.forced, &schema, &mut fields, path)?;
        let date = schema
            .iter()
            .filter(|(_, ty)| **ty == FieldType::Date)
            .find_map(|(name, _)| match fields.values.get(*name) {
                Some(Value::Str(s)) => grackle_model::parse_date_str(s),
                _ => None,
            });
        Ok((fields, date))
    }
}

fn queryable_filter(cfg: &Config, schemas: &Schemas) -> Result<Option<Filter>> {
    let Some(src) = cfg.schema.fields.get("queryable").and_then(|f| f.as_expr()) else {
        return Ok(None);
    };
    let mut env = grackle_model::row_schema();
    env.extend(schemas.declared_schema());
    Filter::parse(src, &env)
        .with_context(|| format!("[schema.fields] queryable: {src:?}"))
        .map(Some)
}

fn check_one_identity(f: &TreeFile, sidecar: Option<&Sidecar>) -> Result<()> {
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
    Ok(())
}

fn rule_facts(
    marker_defaults: &Defaults,
    sidecar: Option<&Sidecar>,
    front: Option<&FrontMatter>,
) -> Defaults {
    let mut facts = marker_defaults.clone();
    for fm in sidecar.map(|sc| &sc.front).into_iter().chain(front) {
        for (k, v) in &fm.extra {
            if let Some(v) = yaml_to_toml(v) {
                facts.insert(k.clone(), v);
            }
        }
    }
    facts
}

fn yaml_to_toml(v: &serde_yaml_ng::Value) -> Option<toml::Value> {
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

fn fill_captured_dates(
    schema: &BTreeMap<&str, FieldType>,
    extracted: &FileMatch,
    fields: &mut Fields,
    path: &Path,
) -> Result<()> {
    for (field, iso) in filename::dates_from_captures(&extracted.captures)? {
        if fields.values.contains_key(&field) {
            continue;
        }
        let Some(ty) = schema.get(field.as_str()) else {
            bail!(
                "{}: file pattern names {{{field}.*}} but {field:?} is \
                 not declared\n  declared fields: {}",
                path.display(),
                schema::knowns(schema)
            );
        };
        if *ty != FieldType::Date {
            bail!(
                "{}: file pattern names {{{field}.*}} but {field:?} is \
                 declared {}, not date",
                path.display(),
                ty.name()
            );
        }
        schema::write_typed(
            ty.clone(),
            &field,
            &toml::Value::String(iso),
            fields,
            &format!("{}: file pattern", path.display()),
        )?;
    }
    Ok(())
}

/// An index row takes the order of its directory.
fn row_order(fm: &FrontMatter, place: &Place, stem: &str, rel: &Path) -> Result<Option<i64>> {
    if fm.order.is_some() {
        return Ok(fm.order);
    }
    let of_dir = place.dir_order.as_ref().filter(|_| stem == "index");
    let Some(raw) = place.capture("order").or(of_dir) else {
        return Ok(None);
    };
    raw.parse::<i64>().map(Some).with_context(|| {
        format!(
            "{}: {{order}} captured {raw:?}, which does not \
             fit an integer",
            rel.display()
        )
    })
}

fn picture_as_document(f: &TreeFile, shell: Option<&str>, sidecar: Option<&Sidecar>) -> String {
    format!(
        "{}: shell = {:?} would render this file as a document, and its \
         bytes are a picture. An image's own outputs are its bytes; \
         a description PAGE for one is a second output and is not \
         built yet. Route it `raw`{}.",
        f.rel.display(),
        shell.unwrap_or("-"),
        match sidecar.is_some() {
            true =>
                " — the sidecar still gives it a title, fields and a \
                 place in the link graph",
            false => "",
        }
    )
}

fn with_axis_fields(
    cfg: &Config,
    mut values: BTreeMap<String, Value>,
    place: &Place,
) -> BTreeMap<String, Value> {
    for (name, value) in place.extracted.iter().flat_map(|m| &m.axes) {
        if let Some(axis) = cfg.axes.get(name) {
            values.insert(axis.field.clone(), Value::Str(value.clone()));
        }
    }
    if let Some((_, axis)) = cfg.pairing_axis() {
        values
            .entry(axis.field.clone())
            .or_insert_with(|| Value::Str(place.pairing_value.clone()));
    }
    values
}
