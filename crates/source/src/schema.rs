use anyhow::{bail, Result};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use grackle_db::filter::{self, Schema, Value};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FieldType {
    Str,
    Int,
    Bool,
    List,
    Image,
    Date,
    Records { fields: BTreeMap<String, FieldType> },
}

impl FieldType {
    pub fn parse(s: &str) -> Option<FieldType> {
        Some(match s {
            "string" => FieldType::Str,
            "int" => FieldType::Int,
            "bool" => FieldType::Bool,
            "list" => FieldType::List,
            "image" => FieldType::Image,
            "date" => FieldType::Date,
            _ => return None,
        })
    }

    pub(crate) fn name(&self) -> &'static str {
        match self {
            FieldType::Str => "string",
            FieldType::Int => "int",
            FieldType::Bool => "bool",
            FieldType::List => "list",
            FieldType::Image => "image",
            FieldType::Date => "date",
            FieldType::Records { .. } => "records",
        }
    }

    pub fn filter_type(&self) -> filter::Type {
        match self {
            FieldType::Str | FieldType::Image | FieldType::Date => filter::Type::Str,
            FieldType::Int => filter::Type::Int,
            FieldType::Bool => filter::Type::Bool,
            FieldType::List | FieldType::Records { .. } => filter::Type::List,
        }
    }
}

pub const CASCADE: &[(&str, FieldType)] = &[
    ("theme", FieldType::Str),
    ("shell", FieldType::Str),
    ("slot", FieldType::Str),
];

pub(crate) fn cascade_type(name: &str) -> Option<FieldType> {
    CASCADE
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, t)| t.clone())
}

#[derive(Debug)]
struct Declaration {
    label: String,
    fields: BTreeMap<String, FieldType>,
    defaults: BTreeMap<String, toml::Value>,
}

#[derive(Debug)]
pub struct Schemas {
    by_dir: BTreeMap<PathBuf, Declaration>,
    by_collection: BTreeMap<String, Declaration>,
    site: BTreeMap<String, FieldType>,
    site_defaults: BTreeMap<String, toml::Value>,
    reserved: Schema,
}

fn conflict(a: &str, a_ty: FieldType, b: &str, b_ty: FieldType) -> String {
    let mut both = [(a, a_ty), (b, b_ty)];
    both.sort_by(|x, y| x.0.cmp(y.0));
    format!(
        "{} says {}, {} says {}",
        both[0].0,
        both[0].1.name(),
        both[1].0,
        both[1].1.name()
    )
}

#[derive(Debug, Default)]
pub struct Fields {
    pub values: BTreeMap<String, Value>,
    pub images: BTreeMap<String, String>,
}

impl Fields {
    fn insert(&mut self, ty: &FieldType, name: &str, value: Value) {
        if matches!(ty, FieldType::Image) {
            if let Value::Str(s) = &value {
                self.images.insert(name.to_string(), s.clone());
            }
        }
        self.values.insert(name.to_string(), value);
    }
}

impl Default for Schemas {
    fn default() -> Self {
        Schemas::new()
    }
}

impl Schemas {
    pub fn new() -> Schemas {
        Schemas {
            by_dir: BTreeMap::new(),
            by_collection: BTreeMap::new(),
            site: BTreeMap::new(),
            site_defaults: BTreeMap::new(),
            reserved: grackle_model::row_schema(),
        }
    }

    fn dir_chain<'a, 'd>(
        &'a self,
        dir: &'d Path,
    ) -> impl Iterator<Item = &'a Declaration> + use<'a, 'd> {
        std::iter::successors(Some(dir), |d| d.parent()).filter_map(move |d| self.by_dir.get(d))
    }

    pub fn add(&mut self, dir: &Path, text: &str, file: &Path) -> Result<()> {
        let table: toml::Table = text
            .parse()
            .map_err(|e| anyhow::anyhow!("{}: {e}", file.display()))?;
        let whose = file.display().to_string();
        let (fields, defaults) = parse_fields(table, &whose, &self.reserved)?;
        self.check_positional_collision(dir, &whose, &fields)?;
        self.by_dir.insert(
            dir.to_path_buf(),
            Declaration {
                label: whose,
                fields,
                defaults,
            },
        );
        Ok(())
    }

    fn check_positional_collision(
        &self,
        dir: &Path,
        whose: &str,
        fields: &BTreeMap<String, FieldType>,
    ) -> Result<()> {
        for (name, ty) in fields {
            for (other_dir, other) in &self.by_dir {
                let Some(other_ty) = other.fields.get(name) else {
                    continue;
                };
                if other_ty == ty || dir.starts_with(other_dir) || other_dir.starts_with(dir) {
                    continue;
                }
                bail!(
                    "{} — two .schema.toml files declare field {name:?} with \
                     different types and neither directory contains the other, \
                     so nothing orders them. The site's filter vocabulary \
                     (`where`, `order_by`, `group_by`) has one entry per name: \
                     give them the same type, or rename one.",
                    conflict(whose, ty.clone(), &other.label, other_ty.clone())
                );
            }
        }
        Ok(())
    }

    pub fn set_site(&mut self, table: toml::Table, whose: &str) -> Result<()> {
        let (fields, defaults) = parse_fields(table, whose, &self.reserved)?;
        self.site = fields;
        self.site_defaults = defaults;
        Ok(())
    }

    pub fn add_collection(&mut self, name: &str, table: toml::Table, whose: &str) -> Result<()> {
        let (fields, defaults) = parse_fields(table, whose, &self.reserved)?;
        for (other_name, other) in &self.by_collection {
            if other_name == name {
                continue;
            }
            for (field, ty) in &fields {
                let Some(other_ty) = other.fields.get(field) else {
                    continue;
                };
                if other_ty == ty {
                    continue;
                }
                bail!(
                    "{} — two collections declare field {field:?} with different \
                     types. The site's filter vocabulary has one entry per name, \
                     and collections have no nearness to rank them by: give them \
                     the same type, or rename one.",
                    conflict(whose, ty.clone(), &other.label, other_ty.clone())
                );
            }
        }
        self.by_collection.insert(
            name.to_string(),
            Declaration {
                label: whose.to_string(),
                fields,
                defaults,
            },
        );
        Ok(())
    }

    pub fn resolve(&self, collection: &str, dir: &Path) -> BTreeMap<&str, FieldType> {
        let mut out: BTreeMap<&str, FieldType> = BTreeMap::new();
        for fields in self
            .dir_chain(dir)
            .map(|d| &d.fields)
            .chain(self.by_collection.get(collection).map(|d| &d.fields))
            .chain(std::iter::once(&self.site))
        {
            for (k, t) in fields {
                out.entry(k.as_str()).or_insert_with(|| t.clone());
            }
        }
        out
    }

    pub fn schema_defaults(&self, collection: &str, dir: &Path) -> BTreeMap<&str, &toml::Value> {
        let mut claimed: BTreeSet<&str> = BTreeSet::new();
        let mut out: BTreeMap<&str, &toml::Value> = BTreeMap::new();
        for d in self
            .dir_chain(dir)
            .chain(self.by_collection.get(collection))
        {
            claim_defaults(&d.fields, &d.defaults, &mut claimed, &mut out);
        }
        claim_defaults(&self.site, &self.site_defaults, &mut claimed, &mut out);
        out
    }

    pub fn declared(&self) -> BTreeMap<&str, FieldType> {
        let mut out = BTreeMap::new();
        for fields in self
            .by_dir
            .values()
            .map(|d| &d.fields)
            .chain(self.by_collection.values().map(|d| &d.fields))
            .chain(std::iter::once(&self.site))
        {
            for (k, t) in fields {
                out.entry(k.as_str()).or_insert_with(|| t.clone());
            }
        }
        out
    }

    pub fn declared_schema(&self) -> Schema {
        let mut s = Schema::new();
        for (name, ty) in self.declared() {
            insert_declared(&mut s, name, ty);
        }
        s
    }

    pub fn row_filter_schema(&self) -> Schema {
        let mut s = grackle_model::row_schema();
        for (name, ty) in self.declared() {
            insert_declared(&mut s, name, ty);
        }
        s
    }
}

fn claim_defaults<'a>(
    fields: &'a BTreeMap<String, FieldType>,
    defs: &'a BTreeMap<String, toml::Value>,
    claimed: &mut BTreeSet<&'a str>,
    out: &mut BTreeMap<&'a str, &'a toml::Value>,
) {
    for name in fields.keys() {
        if claimed.insert(name.as_str()) {
            if let Some(v) = defs.get(name) {
                out.insert(name.as_str(), v);
            }
        }
    }
}

fn insert_declared(s: &mut Schema, name: &str, ty: FieldType) {
    let key = grackle_model::intern(name.to_string());
    s.insert(key, ty.filter_type());
    if matches!(ty, FieldType::Date) {
        for part in ["year", "month", "day"] {
            s.insert(
                grackle_model::intern(format!("{name}.{part}")),
                filter::Type::Int,
            );
        }
    }
}

fn needs_type_error(whose: &str, name: &str) -> anyhow::Error {
    anyhow::anyhow!(
        "{whose}: field {name:?} needs type = \"string\" | \"int\" | \
         \"bool\" | \"list\" | \"image\" | \"date\" | \"records\""
    )
}

fn parse_fields(
    table: toml::Table,
    whose: &str,
    reserved: &Schema,
) -> Result<(BTreeMap<String, FieldType>, BTreeMap<String, toml::Value>)> {
    let mut fields = BTreeMap::new();
    let mut defaults = BTreeMap::new();
    for (name, v) in table {
        let Some(t) = v.as_table() else {
            return Err(needs_type_error(whose, &name));
        };
        let Some(ty_name) = t.get("type").and_then(|x| x.as_str()) else {
            return Err(needs_type_error(whose, &name));
        };
        let ty = if ty_name == "records" {
            parse_records_fields(t, &name, whose)?
        } else {
            let Some(ty) = FieldType::parse(ty_name) else {
                return Err(needs_type_error(whose, &name));
            };
            ty
        };
        if let Some(engine) = cascade_type(&name) {
            if ty != engine {
                bail!(
                    "{whose}: field {name:?} is one of the engine's own cascade \
                     keys: it reads {name:?} off every row, so it must be \
                     declared {} or not at all",
                    engine.name()
                );
            }
        } else if reserved.contains_key(name.as_str()) {
            bail!(
                "{whose}: field {name:?} is a built-in row field, so declaring \
                 it would be silently overruled — every row already has \
                 one. Rename the declaration."
            );
        }
        let allowed = match &ty {
            FieldType::Records { .. } => ["type", "fields"].as_slice(),
            _ => ["type", "default"].as_slice(),
        };
        let extra: Vec<&str> = t
            .keys()
            .map(String::as_str)
            .filter(|k| !allowed.contains(k))
            .collect();
        if !extra.is_empty() {
            bail!(
                "{whose}: field {name:?} has unknown key(s) {} — a field \
                 declaration takes: {}",
                extra.join(", "),
                allowed.join(", ")
            );
        }
        if let Some(def) = t.get("default") {
            typed(&ty, &name, def, whose)?;
            defaults.insert(name.clone(), def.clone());
        }
        fields.insert(name, ty);
    }
    Ok((fields, defaults))
}

fn parse_records_fields(table: &toml::Table, name: &str, whose: &str) -> Result<FieldType> {
    let Some(fields_v) = table.get("fields") else {
        bail!(
            "{whose}: field {name:?} is type = \"records\" and needs \
             fields = {{ … }} naming each item key"
        );
    };
    let Some(fields_t) = fields_v.as_table() else {
        bail!("{whose}: field {name:?}: fields must be a table");
    };
    if fields_t.is_empty() {
        bail!("{whose}: field {name:?}: fields must name at least one key");
    }
    let mut fields = BTreeMap::new();
    for (k, v) in fields_t {
        let ty_name = match v {
            toml::Value::String(s) => s.as_str(),
            toml::Value::Table(t) => t.get("type").and_then(|x| x.as_str()).ok_or_else(|| {
                anyhow::anyhow!(
                    "{whose}: field {name:?}.fields.{k} needs type = \
                         \"string\" | \"int\" | \"bool\""
                )
            })?,
            other => bail!(
                "{whose}: field {name:?}.fields.{k} must be a type name or \
                 {{ type = … }}, got {other}"
            ),
        };
        let Some(ty) = FieldType::parse(ty_name)
            .filter(|t| matches!(t, FieldType::Str | FieldType::Int | FieldType::Bool))
        else {
            bail!(
                "{whose}: field {name:?}.fields.{k} must be \"string\", \
                 \"int\", or \"bool\" (got {ty_name:?})"
            );
        };
        fields.insert(k.clone(), ty);
    }
    Ok(FieldType::Records { fields })
}

pub(crate) fn site_fields(table: &toml::Table, whose: &str) -> Result<BTreeMap<String, FieldType>> {
    Ok(parse_fields(table.clone(), whose, &grackle_model::row_schema())?.0)
}

pub(crate) fn apply_defaults(
    schema: &BTreeMap<&str, FieldType>,
    defaults: &BTreeMap<&str, &toml::Value>,
    fields: &mut Fields,
    path: &Path,
) -> Result<()> {
    let whose = format!("{}: a marker or rule", path.display());
    for (name, v) in defaults {
        let Some(ty) = schema.get(name) else {
            bail!(
                "{whose} sets {name:?}, which no schema declares \
                 — nothing would read it\n  declared fields: {}",
                knowns(schema)
            );
        };
        if fields.values.contains_key(*name) {
            continue;
        }
        write_typed(ty.clone(), name, v, fields, &whose)?;
    }
    Ok(())
}

pub(crate) fn apply_schema_defaults(
    schema: &BTreeMap<&str, FieldType>,
    defaults: &BTreeMap<&str, &toml::Value>,
    fields: &mut Fields,
    path: &Path,
) -> Result<()> {
    let whose = format!("{}: a schema default", path.display());
    for (name, v) in defaults {
        if fields.values.contains_key(*name) {
            continue;
        }
        let Some(ty) = schema.get(name) else { continue };
        write_typed(ty.clone(), name, v, fields, &whose)?;
    }
    Ok(())
}

pub(crate) fn force(
    forced: &BTreeMap<String, toml::Value>,
    schema: &BTreeMap<&str, FieldType>,
    fields: &mut Fields,
    path: &Path,
) -> Result<()> {
    let whose = format!("{}: the profile", path.display());
    for (name, v) in forced {
        let Some(ty) = schema.get(name.as_str()) else {
            bail!(
                "{}: the profile forces {name:?}, which no schema governing this \
                 row declares\n  declared fields: {}",
                path.display(),
                knowns(schema)
            );
        };
        write_typed(ty.clone(), name, v, fields, &whose)?;
    }
    Ok(())
}

pub(crate) fn knowns(schema: &BTreeMap<&str, FieldType>) -> String {
    schema.keys().copied().collect::<Vec<_>>().join(", ")
}

pub(crate) fn write_typed(
    ty: FieldType,
    name: &str,
    v: &toml::Value,
    fields: &mut Fields,
    whose: &str,
) -> Result<()> {
    let value = typed(&ty, name, v, whose)?;
    fields.insert(&ty, name, value);
    Ok(())
}

pub(crate) fn list_from_words(s: &str) -> Vec<String> {
    s.split_whitespace().map(String::from).collect()
}

pub(crate) fn typed(ty: &FieldType, name: &str, v: &toml::Value, whose: &str) -> Result<Value> {
    Ok(match (ty, v) {
        (FieldType::Str | FieldType::Image, toml::Value::String(s)) => Value::Str(s.clone()),
        (FieldType::Date, toml::Value::String(s)) => Value::Str(date_str(s, name, whose)?),
        (FieldType::Int, toml::Value::Integer(i)) => Value::Int(*i),
        (FieldType::Bool, toml::Value::Boolean(b)) => Value::Bool(*b),
        (FieldType::List, toml::Value::Array(a)) => Value::str_list(
            a.iter()
                .map(|x| match x.as_str() {
                    Some(s) => Ok(s.to_string()),
                    None => bail!("{whose}: {name:?}: list items must be strings, got {x}"),
                })
                .collect::<Result<Vec<_>>>()?,
        ),
        (FieldType::List, toml::Value::String(s)) => Value::str_list(list_from_words(s)),
        (FieldType::Records { fields: shape }, toml::Value::Array(a)) => Value::List(
            a.iter()
                .enumerate()
                .map(|(i, x)| record_item_toml(shape, name, i, x, whose))
                .collect::<Result<Vec<_>>>()?,
        ),
        (ty, other) => bail!(
            "{whose} sets {name:?} to {other}, but it is declared {}",
            ty.name()
        ),
    })
}

fn record_item_toml(
    shape: &BTreeMap<String, FieldType>,
    name: &str,
    i: usize,
    v: &toml::Value,
    whose: &str,
) -> Result<Value> {
    let Some(t) = v.as_table() else {
        bail!("{whose}: {name:?}[{i}] must be a table, got {v}");
    };
    let mut entries = Vec::new();
    for (k, raw) in t {
        let Some(fty) = shape.get(k) else {
            let known: Vec<&str> = shape.keys().map(String::as_str).collect();
            bail!(
                "{whose}: {name:?}[{i}] has unknown key {k:?} (known: {})",
                known.join(", ")
            );
        };
        entries.push((Value::Str(k.clone()), typed(fty, k, raw, whose)?));
    }
    Ok(Value::Map(entries))
}

fn record_item_yaml(
    shape: &BTreeMap<String, FieldType>,
    name: &str,
    i: usize,
    v: &serde_yaml_ng::Value,
    path: &Path,
) -> Result<Value> {
    use serde_yaml_ng::Value as Y;
    let Y::Mapping(map) = v else {
        bail!(
            "{}: {name:?}[{i}] must be a mapping, got {v:?}",
            path.display()
        );
    };
    let mut entries = Vec::new();
    for (k, raw) in map {
        let Y::String(key) = k else {
            bail!(
                "{}: {name:?}[{i}] keys must be strings, got {k:?}",
                path.display()
            );
        };
        let Some(fty) = shape.get(key) else {
            let known: Vec<&str> = shape.keys().map(String::as_str).collect();
            bail!(
                "{}: {name:?}[{i}] has unknown key {key:?} (known: {})",
                path.display(),
                known.join(", ")
            );
        };
        let val = match (fty, raw) {
            (FieldType::Str, Y::String(s)) => Value::Str(s.clone()),
            (FieldType::Int, Y::Number(n)) if n.as_i64().is_some() => {
                Value::Int(n.as_i64().unwrap())
            }
            (FieldType::Bool, Y::Bool(b)) => Value::Bool(*b),
            (FieldType::Str, Y::Number(n)) => Value::Str(n.to_string()),
            (fty, other) => bail!(
                "{}: {name:?}[{i}].{key} is declared {}, got {other:?}",
                path.display(),
                fty.name()
            ),
        };
        entries.push((Value::Str(key.clone()), val));
    }
    Ok(Value::Map(entries))
}

fn date_str(raw: &str, name: &str, whose: &str) -> Result<String> {
    let Some(d) = grackle_model::parse_date_str(raw) else {
        bail!("{whose}: {name:?}: {raw:?} is not YYYY-MM-DD (or YYYY-MM)");
    };
    Ok(d.format("%Y-%m-%d").to_string())
}

pub fn validate(
    schema: &BTreeMap<&str, FieldType>,
    extra: &BTreeMap<String, serde_yaml_ng::Value>,
    path: &Path,
) -> Result<Fields> {
    use serde_yaml_ng::Value as Y;
    let mut out = Fields::default();
    for (name, v) in extra {
        let Some(ty) = schema.get(name.as_str()) else {
            bail!(
                "{}: front matter field {name:?} is not declared by any \
                 .schema.toml governing it\n  declared fields: {}",
                path.display(),
                knowns(schema)
            );
        };
        let whose = path.display().to_string();
        let value = match (ty, v) {
            (FieldType::Str | FieldType::Image, Y::String(s)) => Value::Str(s.clone()),
            (FieldType::Date, Y::String(s)) => Value::Str(date_str(s, name, &whose)?),
            (FieldType::Int, Y::Number(n)) if n.as_i64().is_some() => {
                Value::Int(n.as_i64().unwrap())
            }
            (FieldType::Bool, Y::Bool(b)) => Value::Bool(*b),
            (FieldType::List, Y::Sequence(seq)) => Value::str_list(
                seq.iter()
                    .map(|x| match x {
                        Y::String(s) => Ok(s.clone()),
                        other => bail!(
                            "{}: field {name:?}: list items must be strings, got {other:?}",
                            path.display()
                        ),
                    })
                    .collect::<Result<Vec<_>>>()?,
            ),
            (FieldType::List, Y::String(s)) => Value::str_list(list_from_words(s)),
            (FieldType::List, Y::Null) => Value::str_list(Vec::<String>::new()),
            (FieldType::Records { fields: shape }, Y::Sequence(seq)) => Value::List(
                seq.iter()
                    .enumerate()
                    .map(|(i, x)| record_item_yaml(shape, name, i, x, path))
                    .collect::<Result<Vec<_>>>()?,
            ),
            (FieldType::Records { .. }, Y::Null) => Value::List(Vec::new()),
            (ty, other) => bail!(
                "{}: field {name:?} is declared {}, but the front matter has {other:?}",
                path.display(),
                ty.name()
            ),
        };
        out.insert(ty, name, value);
    }
    Ok(out)
}

pub(crate) fn cascade_front(
    schema: &BTreeMap<&str, FieldType>,
    front: &crate::store::FrontMatter,
    fields: &mut Fields,
    path: &Path,
) -> Result<()> {
    let typed_front: [(&str, Option<Value>); 3] = [
        ("theme", front.theme.clone().map(Value::Str)),
        ("shell", front.shell.clone().map(Value::Str)),
        ("slot", front.slot.clone().map(Value::Str)),
    ];
    for (name, value) in typed_front {
        let Some(value) = value else { continue };
        if !schema.contains_key(name) {
            bail!(
                "{}: front matter field {name:?} is not declared by any \
                 schema governing it\n  declared fields: {}",
                path.display(),
                knowns(schema)
            );
        }
        fields.values.insert(name.to_string(), value);
    }
    Ok(())
}

#[cfg(test)]
mod schema_test;
