mod effective;
pub mod filename;
mod not_content;
mod paths;
pub mod schema;
mod shape;
pub mod shell;
mod types;
mod validate;

pub use not_content::*;
pub use paths::*;
pub use types::*;

use crate::effective::{Prov, Trace};
use crate::shape::Shaped;
use anyhow::{Context, Result};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

fn expand_table_refs(cfg: &Config, text: &str, member: &str) -> String {
    let mut out = String::with_capacity(text.len());
    scan_table_refs(text, |seg| match seg {
        TableRefSeg::Text(t) => out.push_str(t),
        TableRefSeg::Ref { name, index } => {
            out.push_str(cfg.i18n_table(name, &normalize_table_index(index), member))
        }
    });
    out
}

pub(crate) fn known_profiles(declared: Option<&toml::Table>) -> Vec<&str> {
    let mut known: Vec<&str> = declared
        .map(|t| t.keys().map(String::as_str).collect())
        .unwrap_or_default();
    known.push("dev");
    known.sort_unstable();
    known
}

impl Config {
    pub fn load(path: &Path) -> Result<Self> {
        Config::load_profile(path, None)
    }

    pub fn load_profile(path: &Path, profile: Option<&str>) -> Result<Self> {
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("reading config {}", path.display()))?;
        let mut cfg = Config::from_toml_profile(&text, profile)
            .with_context(|| format!("parsing config {}", path.display()))?;
        cfg.dir = path.parent().unwrap_or(Path::new(".")).to_path_buf();
        cfg.config_file = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        cfg.resolve_default_content();
        cfg.validate()?;
        Ok(cfg)
    }

    fn extends_of(value: &toml::Value) -> Result<bool> {
        match value
            .get("extends")
            .and_then(|v| v.as_str())
            .unwrap_or("default")
        {
            "default" => Ok(true),
            "none" => Ok(false),
            other => anyhow::bail!(
                "extends = {other:?} — the only values are \"default\" (inherit \
                 the engine's base config) and \"none\" (declare \
                 everything yourself)."
            ),
        }
    }

    pub fn effective(path: &Path, profile: Option<&str>) -> Result<String> {
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("reading config {}", path.display()))?;
        Config::effective_toml(&text, &path.display().to_string(), profile)
            .with_context(|| format!("reading config {}", path.display()))
    }

    pub fn effective_toml(text: &str, label: &str, profile: Option<&str>) -> Result<String> {
        let value: toml::Value = toml::from_str(text)?;
        let mut trace = Trace::recording();
        let inherits_base = Config::extends_of(&value)?;
        let mut merged = if inherits_base {
            merge_base_traced(value, &mut trace)?
        } else {
            note_table(
                &mut trace,
                &mut Vec::new(),
                &Config::shape(),
                &value,
                Prov::Site,
            );
            value
        };
        if let Some(t) = merged.as_table_mut() {
            for (k, v) in engine_defaults() {
                if !t.contains_key(k) {
                    trace.record(&[k.to_string()], Prov::Default);
                    t.insert(k.to_string(), v);
                }
            }
        }
        let mut preamble = format!("# The effective config for {label}.\n#\n");
        preamble.push_str(if inherits_base {
            "# This site's grackle.toml merged over the base config compiled into\n\
             # the engine. It is the table the\n\
             # deserializer is handed — not a diff of the two files: the merge\n\
             # itself recorded where every line below came from.\n"
        } else {
            "# `extends = \"none\"`, so no base was merged: this site declares its\n\
             # whole config, and every key below is its own.\n"
        });
        if let Some(name) = profile {
            let declared = merged.get("profiles").and_then(|p| p.as_table());
            let known = known_profiles(declared);
            let real = declared.is_some_and(|t| t.contains_key(name));
            preamble.push_str(&match (known.contains(&name), real) {
                (_, true) => format!(
                    "#\n# Projected through profile {name:?}: the profile's own body,\n\
                     # minus `force`, merged over the table above as the NEAREST writer.\n\
                     # Every `# profile {name}` line below is a key it wrote.\n\
                     #\n\
                     # [profiles.{name}.force] is NOT part of that overlay: it is rung 0\n\
                     #, applied per row and per route at load rather than to the\n\
                     # config, and it is printed below under [profiles] like any other\n\
                     # config value.\n"
                ),
                (true, false) => format!(
                    "#\n# NOTE: profile {name:?} is implicit — this config declares no\n\
                     # [profiles.{name}], and an undeclared profile projects nothing. The\n\
                     # table below is what it would build.\n"
                ),
                (false, _) => format!(
                    "#\n# NOTE: {name:?} names no profile (knowns: {}), so nothing\n\
                     # would be projected — `build --profile {name}` is a load error.\n\
                     # The merged config below is unaffected and is printed anyway.\n",
                    known.join(", ")
                ),
            });
            if real {
                (merged, _, _) = project(merged, name, &mut trace)?;
            }
        }
        Ok(crate::effective::render(
            &merged,
            &trace,
            &preamble,
            profile.unwrap_or_default(),
        ))
    }

    pub fn from_toml(text: &str) -> Result<Config> {
        Config::from_toml_profile(text, None)
    }

    pub fn from_toml_profile(text: &str, profile: Option<&str>) -> Result<Config> {
        let value: toml::Value = toml::from_str(text)?;
        let inherits_base = Config::extends_of(&value)?;
        let mut declared: Vec<String> = value
            .get("views")
            .and_then(|v| v.as_table())
            .map(|t| t.keys().cloned().collect())
            .unwrap_or_default();
        let site_rules: BTreeMap<String, usize> = value
            .get("collections")
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|e| {
                        let n = e
                            .get("rules")
                            .and_then(|r| r.as_array())
                            .map_or(0, |r| r.len());
                        Some((collection_key(e)?, n))
                    })
                    .collect()
            })
            .unwrap_or_default();
        let value = match inherits_base {
            false => value,
            true => merge_base(value)?,
        };
        let (value, forced, patched) = match profile {
            None => (value, toml::Table::new(), Vec::new()),
            Some(name) => project(value, name, &mut Trace::off())?,
        };
        declared.extend(patched.iter().cloned());
        let mut cfg: Config = match value.try_into() {
            Ok(c) => c,
            Err(e) => {
                return match toml::from_str::<Config>(text) {
                    Err(spanned) if spanned.message() == e.message() => {
                        Err(anyhow::Error::new(spanned))
                    }
                    _ => Err(anyhow::Error::new(e)),
                };
            }
        };
        cfg.merge_collections()?;
        cfg.merge_queries()?;
        for (name, v) in cfg.views.iter_mut() {
            v.inherited = !declared.contains(name);
        }
        for c in cfg.collections.values_mut() {
            let mine = identity(c.source.as_deref(), c.name.as_deref())
                .and_then(|k| site_rules.get(&k).copied());
            c.inherited = mine.is_none();
            let mine = mine.unwrap_or(0);
            for (i, r) in c.rules.iter_mut().enumerate() {
                r.inherited = i >= mine;
            }
        }
        cfg.check_objects_rule_gate()?;
        cfg.check_rule_address()?;
        if let Some(name) = profile {
            cfg.forced = forced.into_iter().collect();
            for vname in &patched {
                if let Some(v) = cfg.views.get_mut(vname) {
                    v.filter_profile = Some(name.to_string());
                }
            }
            cfg.profile = Some(name.to_string());
        } else {
            for name in cfg.profiles.keys() {
                Config::from_toml_profile(text, Some(name))
                    .and_then(|p| p.validate())
                    .with_context(|| {
                        format!(
                            "profile {name} (checked at every load — a projection \
                             is part of this config)"
                        )
                    })?;
            }
        }
        cfg.check_pairing_axis()?;
        Ok(cfg)
    }

    fn check_objects_rule_gate(&self) -> Result<()> {
        for (name, c) in &self.collections {
            if !c.is_objects() {
                continue;
            }
            for r in &c.rules {
                let Some(want) = r.front_matter else { continue };
                anyhow::bail!(
                    "collection {}: rule `match = {:?}` declares \
                     `front_matter = {want}`. An objects rule selects by SHAPE — \
                     what makes a row a picture is its extension, read off the \
                     path alone, and the objects index answers that way whichever \
                     scope claims the row — while the identity gate belongs to \
                     the scopes that PARSE. Gating here splits one directory of \
                     images between two scopes by whether someone wrote a sidecar \
                     beside them, and calls all of them pictures either way. \
                     Delete the line.",
                    describe_collection(name, c),
                    r.pattern,
                );
            }
        }
        Ok(())
    }

    fn check_rule_address(&self) -> Result<()> {
        for (name, c) in &self.collections {
            for r in &c.rules {
                if r.embed != Some(true) {
                    continue;
                }
                if !r.route.is_empty() {
                    anyhow::bail!(
                        "collection {}: rule `match = {:?}` declares both `route` \
                         and `embed = true`. A rule decides an address once: \
                         `route` mints a canonical URL and a routed output WINS, \
                         so the embed policy beneath it could never be reached. \
                         Keep the route, or delete it and let `/static/` address \
                         these rows.",
                        describe_collection(name, c),
                        r.pattern,
                    );
                }
                if r.on_demand == Some(true) {
                    anyhow::bail!(
                        "collection {}: rule `match = {:?}` declares `on_demand` \
                         beside `embed = true`, and `on_demand` defers a ROUTE \
                         this rule does not mint — so it configures nothing. An \
                         embed-addressed row publishes when something embeds it, \
                         which is the whole of the policy. Delete the \
                         line.",
                        describe_collection(name, c),
                        r.pattern,
                    );
                }
            }
        }
        Ok(())
    }

    pub fn check_pairing_axis(&self) -> Result<()> {
        let Some(name) = self.i18n.axis.as_deref() else {
            return Ok(());
        };
        let Some(a) = self.axes.get(name) else {
            return Ok(());
        };
        anyhow::ensure!(
            !a.values.is_empty(),
            "[axes.{name}]: values must list at least the canonical member"
        );
        Ok(())
    }

    pub fn pairing_axis(&self) -> Option<(&str, &Axis)> {
        let name = self.i18n.axis.as_deref()?;
        self.axes.get(name).map(|a| (name, a))
    }

    pub fn pairing_canonical(&self) -> Option<&str> {
        self.pairing_axis().and_then(|(_, a)| a.canonical())
    }

    pub fn is_file_axis(&self, name: &str) -> bool {
        self.collections
            .values()
            .any(|c| c.file.iter().any(|f| crate::spends(f, name)))
    }

    pub fn axis_on(
        &self,
        row: &(impl grackle_db::filter::Row + ?Sized),
        axis_name: &str,
    ) -> Option<String> {
        let axis = self.axes.get(axis_name)?;
        Some(match row.field(&axis.field) {
            grackle_db::Value::Str(s) if !s.is_empty() => s,
            _ => axis.canonical()?.to_owned(),
        })
    }

    pub fn on_canonical(&self, row: &impl grackle_db::filter::Row, axis_name: &str) -> bool {
        let Some(axis) = self.axes.get(axis_name) else {
            return true;
        };
        let Some(canon) = axis.canonical() else {
            return true;
        };
        match row.field(&axis.field) {
            grackle_db::Value::Str(s) if !s.is_empty() => s == canon,
            _ => true,
        }
    }

    pub fn stamp_axis_field(
        &self,
        fields: &mut std::collections::BTreeMap<String, grackle_db::Value>,
        axis_name: &str,
        value: &str,
    ) {
        let Some(axis) = self.axes.get(axis_name) else {
            return;
        };
        if axis.canonical() == Some(value) {
            fields.remove(&axis.field);
        } else {
            fields.insert(
                axis.field.clone(),
                grackle_db::Value::Str(value.to_string()),
            );
        }
    }

    pub fn same_on(
        &self,
        a: &impl grackle_db::filter::Row,
        b: &impl grackle_db::filter::Row,
        axis: &str,
    ) -> bool {
        self.axis_on(a, axis) == self.axis_on(b, axis)
    }

    pub fn pairing_member(&self, row: &(impl grackle_db::filter::Row + ?Sized)) -> String {
        match self.pairing_axis() {
            Some((n, _)) => self.axis_on(row, n).unwrap_or_default(),
            None => String::new(),
        }
    }

    pub fn body_held(&self, p: &grackle_model::Row) -> bool {
        p.rendered
            && !self
                .collections
                .get(&p.collection)
                .is_some_and(|c| c.is_tree())
    }

    pub fn i18n_string<'a>(&'a self, key: &str, member: &str) -> &'a str {
        let canon = self.pairing_canonical().unwrap_or(member);
        self.i18n.string(key, member, canon)
    }

    pub fn i18n_table<'a>(&'a self, name: &str, index: &str, member: &str) -> &'a str {
        let canon = self.pairing_canonical().unwrap_or(member);
        self.i18n.table(name, index, member, canon)
    }

    pub fn i18n_text<'a>(&'a self, s: &'a LocalizedStr, member: &str) -> &'a str {
        let canon = self.pairing_canonical().unwrap_or(member);
        self.i18n.text(s, member, canon)
    }

    pub fn site_title<'a>(&'a self, member: &str) -> &'a str {
        self.i18n_text(&self.site.title, member)
    }

    pub fn render_localized<F>(&self, s: &LocalizedStr, member: &str, get: &F) -> Result<String>
    where
        F: Fn(&str) -> Option<String>,
    {
        match s {
            LocalizedStr::One(raw) => {
                if let Some(rest) = raw.strip_prefix("@@") {
                    let rendered = grackle_db::template::render(rest, get)?;
                    return Ok(format!("@{rendered}"));
                }
                if let Some((table, index_tmpl)) = parse_table_ref(raw) {
                    let index = grackle_db::template::render(index_tmpl, get)?;
                    let index = normalize_table_index(&index);
                    return Ok(self.i18n_table(table, &index, member).to_string());
                }
                if let Some(key) = raw
                    .strip_prefix('@')
                    .filter(|r| !r.starts_with('@') && !r.contains('['))
                {
                    let tmpl = self.i18n_string(key, member);
                    if tmpl.is_empty() {
                        return Ok(String::new());
                    }
                    let rendered = grackle_db::template::render(tmpl, get)?;
                    return Ok(expand_table_refs(self, &rendered, member));
                }
                let rendered = grackle_db::template::render(raw, get)?;
                Ok(expand_table_refs(self, &rendered, member))
            }
            LocalizedStr::PerMember(_) => {
                let text = self.i18n_text(s, member);
                let rendered = grackle_db::template::render(text, get)?;
                Ok(expand_table_refs(self, &rendered, member))
            }
        }
    }

    pub fn format_date(&self, d: chrono::NaiveDate, style: &str, member: &str) -> String {
        use chrono::Datelike;
        let get = |tok: &str| -> Option<String> {
            match tok {
                "year" => Some(d.year().to_string()),
                "month" => Some(d.month().to_string()),
                "day" => Some(d.day().to_string()),
                _ => None,
            }
        };
        let s = LocalizedStr::One(format!("@{style}"));
        self.render_localized(&s, member, &get).unwrap_or_default()
    }

    pub fn axis_values_for_file(&self) -> crate::filename::AxisValues<'_> {
        self.axes
            .iter()
            .map(|(n, a)| (n.as_str(), a.values.as_slice()))
            .collect()
    }

    fn resolve_default_content(&mut self) {
        let root = self.root();
        for (name, v) in self.views.iter_mut() {
            let Some(pat) = v.default_content.as_deref() else {
                continue;
            };
            if is_templated(pat) {
                continue;
            }
            let Some(found) = brace_alternatives(pat)
                .into_iter()
                .find(|c| root.join(c).exists())
            else {
                continue;
            };
            let tag = format!("{{% view {name} %}}");
            let accepted = std::fs::read_to_string(root.join(&found))
                .map(|t| t.contains(&tag))
                .unwrap_or(false);
            if accepted {
                v.content = Some(found);
            } else {
                v.route = None;
                v.routes.clear();
            }
        }
    }

    fn table_name(c: &Collection) -> Result<String> {
        if let Some(n) = &c.name {
            return Ok(n.clone());
        }
        match c.source.as_deref() {
            Some(src) => anyhow::bail!(
                "collection `source = {src:?}` declares no `name`. The name \
                 is the collection's identity in the query namespace — what \
                 `from` resolves — and the source directory is only its \
                 storage. Add `name = \"...\"`."
            ),
            None => anyhow::bail!(
                "a collection with no `source` (objects are matched by \
                 extension, not by directory) declares no `name` — add one."
            ),
        }
    }

    fn merge_collections(&mut self) -> Result<()> {
        for c in std::mem::take(&mut self.declared_collections) {
            let name = Config::table_name(&c)?;
            let src = c.source.clone().unwrap_or_default();
            if let Some(prev) = self.collections.insert(name.clone(), c) {
                anyhow::bail!(
                    "two collections resolve to the name {name:?} (sources \
                     {:?} and {src:?}) — `from` needs one name per thing, so \
                     give one of them an explicit `name`.",
                    prev.source.unwrap_or_default(),
                );
            }
        }
        Ok(())
    }

    fn merge_queries(&mut self) -> Result<()> {
        let declared = std::mem::take(&mut self.declared_views);
        for (name, v) in &declared {
            if v.content.is_some() && v.default_content.is_some() {
                anyhow::bail!(
                    "view {name}: declares both content and default_content — \
                     one claims a row unconditionally, the other only if it \
                     exists. Pick which."
                );
            }
        }
        for (name, mut v) in declared {
            v.declared_query_only = !v.is_materialized();
            if self.collections.contains_key(&name) {
                anyhow::bail!(
                    "{name:?} names both a collection and a view. `from` \
                     resolves against one namespace, so the name must be unique."
                );
            }
            self.views.insert(name.clone(), v);
        }
        Ok(())
    }

    fn config_declared_schema(&self) -> grackle_db::filter::Schema {
        let mut s = grackle_db::filter::Schema::new();
        let tables =
            std::iter::once(&self.schema.decls).chain(self.collections.values().map(|c| &c.schema));
        for t in tables {
            for (name, v) in t {
                let ty = v
                    .as_table()
                    .and_then(|t| t.get("type"))
                    .and_then(|t| t.as_str())
                    .and_then(crate::schema::FieldType::parse);
                if let Some(ty) = ty {
                    s.insert(grackle_model::intern(name.clone()), ty.filter_type());
                }
            }
        }
        s
    }

    pub fn field_expr_schema(&self) -> grackle_db::filter::Schema {
        let mut s = grackle_model::row_schema();
        for (k, t) in grackle_db::field_schema() {
            s.insert(k, t);
        }
        for (k, t) in self.config_declared_schema() {
            s.insert(k, t);
        }
        s
    }

    pub fn row_expr_schema(&self) -> grackle_db::filter::Schema {
        let mut s = grackle_model::row_schema();
        for (k, t) in self.config_declared_schema() {
            s.insert(k, t);
        }
        s
    }

    fn view_filter_schema(&self, name: &str) -> grackle_db::filter::Schema {
        let declared = self.config_declared_schema();
        let Some(v) = self.views.get(name) else {
            return grackle_model::row_schema();
        };
        if v.reads_all_outputs() {
            return grackle_model::route_schema(&declared);
        }
        let mut s = grackle_model::row_schema();
        for (k, t) in &declared {
            s.insert(k, *t);
        }
        s
    }

    pub fn query(&self, name: &str) -> Result<Query> {
        let mut filters = Vec::new();
        let mut patched = Vec::new();
        let mut order_by: Option<String> = None;
        let mut seen: Vec<&str> = Vec::new();
        let mut cur = name;
        loop {
            let v = self
                .views
                .get(cur)
                .with_context(|| format!("view {name}: `from` names unknown view {cur:?}"))?;
            if seen.contains(&cur) {
                anyhow::bail!("view {name}: `from` chain is cyclic at {cur:?}");
            }
            seen.push(cur);
            if let Some(f) = &v.filter {
                if let Some(p) = &v.filter_profile {
                    patched.push(format!("profile {p} replaced view {cur}'s `where`"));
                }
                filters.push(f.clone());
            }
            if order_by.is_none() {
                order_by.clone_from(&v.order_by);
            }
            let Some(from) = &v.from else {
                filters.reverse();
                patched.reverse();
                return Ok(Query {
                    base: Vec::new(),
                    filters,
                    order_by,
                    patched,
                });
            };
            let next = from.single().and_then(|s| self.views.get(s));
            let Some(next) = next else {
                self.check_base(cur, name, from)?;
                filters.reverse();
                patched.reverse();
                let order_by = order_by.or_else(|| {
                    from.names()
                        .iter()
                        .filter_map(|n| self.collections.get(n).and_then(|c| c.order_by.clone()))
                        .next()
                });
                return Ok(Query {
                    base: from.names().to_vec(),
                    filters,
                    order_by,
                    patched,
                });
            };
            if !next.is_query_only() {
                let subdividable = next.group_by.is_some()
                    && next.paginate.is_none()
                    && next.limit.is_none()
                    && next.template.is_none();
                if !subdividable {
                    anyhow::bail!(
                        "{cur}: `from = {}` names something that is neither a set nor a \
                         grouped route. Only sets and grouped, unpaginated routes may be \
                         composed over. Composing a paginated route with a \
                         subdivided one is unimplemented.{}",
                        from.display(),
                        self.whose_from(cur, name)
                    );
                }
                if v.group_by.is_none() {
                    anyhow::bail!(
                        "{cur}: `from = {}` names a grouped route, but {cur} has no \
                         `group_by`. Composing over a grouped route means subdividing its \
                         partition, so the composer must be grouped too.{}",
                        from.display(),
                        self.whose_from(cur, name)
                    );
                }
            }
            cur = from.single().expect("a union terminates the chain above");
        }
    }

    fn check_base(&self, carrier: &str, asked: &str, from: &From) -> Result<()> {
        if matches!(from, From::One(s) if s == "*") {
            anyhow::bail!(
                "{carrier}: `from = \"*\"` names nothing — the star spelling is \
                 gone. A fold shell reads every output by having no \
                 `from` at all, so delete the line: the `shell` ({}) is what \
                 says this folds the pool.{}",
                crate::shell::FOLD.join(", "),
                self.whose_from(carrier, asked)
            );
        }
        for member in from.names() {
            if self.collections.contains_key(member) {
                continue;
            }
            if matches!(from, From::Union(_)) {
                anyhow::bail!(
                    "{carrier}: `from` unions {member:?}, which is not a collection. A union \
                     ranges over collections; to narrow a set, compose over it with `from = \
                     {member:?}` and a `where`.{}",
                    self.whose_from(carrier, asked)
                );
            }
            anyhow::bail!(
                "{carrier}: `from = {}` is neither a collection nor a view \
                 (collections: {}; views: {}){}",
                from.display(),
                self.collections
                    .keys()
                    .cloned()
                    .collect::<Vec<_>>()
                    .join(", "),
                self.views.keys().cloned().collect::<Vec<_>>().join(", "),
                self.whose_from(carrier, asked)
            );
        }
        if from.names().is_empty() {
            anyhow::bail!(
                "{carrier}: `from = []` names nothing to range over.{}",
                self.whose_from(carrier, asked)
            );
        }
        Ok(())
    }

    fn whose_from(&self, carrier: &str, asked: &str) -> String {
        let mut note = String::new();
        if carrier != asked {
            note.push_str(&format!(
                "\n  (reached from {asked:?}, which composes over it.)"
            ));
        }
        let Some(v) = self.views.get(carrier) else {
            return note;
        };
        if v.inherited {
            note.push_str(&format!(
                "\n {carrier:?} is inherited from the base config — it is not in your \
                 grackle.toml, and its `from` names a collection the BASE declares. A site \
                 that renames or drops that collection has to say what {carrier:?} means to \
                 it: declare your own [views.{carrier}] over the inherited one, or keep a \
                 collection under the name it asks for."
            ));
        }
        note
    }

    pub fn chain<'a: 'b, 'b>(&'a self, name: &'b str) -> Vec<(&'b str, &'a View)> {
        let mut out = Vec::new();
        let mut cur = name;
        while let Some(v) = self.views.get(cur) {
            if out.iter().any(|(n, _)| *n == cur) {
                break;
            }
            out.push((cur, v));
            let Some(n) = v.from.as_ref().and_then(From::single) else {
                break;
            };
            cur = n;
        }
        out
    }

    pub fn from_cycle(&self, name: &str) -> Option<&str> {
        let chain = self.chain(name);
        let (_, last) = chain.last()?;
        let next = last.from.as_ref().and_then(From::single)?;
        chain.iter().any(|(n, _)| *n == next).then_some(next)
    }

    pub fn group_specs(&self, name: &str) -> Vec<String> {
        let mut v: Vec<String> = self
            .chain(name)
            .iter()
            .filter_map(|(_, v)| v.group_by.clone())
            .collect();
        v.reverse();
        v
    }

    pub fn grouped_chain(&self, name: &str) -> Vec<String> {
        let mut v: Vec<String> = self
            .chain(name)
            .iter()
            .filter(|(_, v)| v.group_by.is_some())
            .map(|(n, _)| n.to_string())
            .collect();
        v.reverse();
        v
    }

    pub fn fields_for(&self, view: &str) -> BTreeMap<&str, &Field> {
        let mut out: BTreeMap<&str, &Field> = BTreeMap::new();
        for (_, v) in self.chain(view) {
            for (name, f) in &v.fields {
                out.entry(name.as_str()).or_insert(f);
            }
        }
        for (name, f) in &self.schema.fields {
            out.entry(name.as_str()).or_insert(f);
        }
        out
    }

    pub fn schema_fields(&self) -> &BTreeMap<String, Field> {
        &self.schema.fields
    }

    pub fn root(&self) -> PathBuf {
        let joined = self.dir.join(&self.root);
        std::fs::canonicalize(&joined).unwrap_or(joined)
    }

    pub fn record(&self, field: &str, id: &str) -> Option<&RecordCfg> {
        self.records.get(field)?.get(id)
    }

    pub fn record_name<'a>(&'a self, field: &str, id: &'a str, member: &str) -> &'a str {
        match self.record(field, id).and_then(|r| r.name.as_ref()) {
            Some(n) => self.i18n_text(n, member),
            None => id,
        }
    }

    pub fn record_slug<'a>(&'a self, field: &str, id: &'a str) -> &'a str {
        self.record(field, id)
            .and_then(|t| t.slug.as_deref())
            .unwrap_or(id)
    }

    pub fn content_claims(&self) -> BTreeMap<&str, &str> {
        self.views
            .iter()
            .filter_map(|(n, v)| v.content.as_deref().map(|c| (c, n.as_str())))
            .filter(|(c, _)| !is_templated(c))
            .collect()
    }

    pub fn archive_view(&self, field: &str) -> Option<(&str, &View)> {
        if let Some(name) = self
            .collections
            .values()
            .find_map(|c| c.archives.get(field))
            .map(|s| s.as_str())
        {
            return self.views.get(name).map(|v| (name, v));
        }
        let mut found = None;
        for (name, v) in &self.views {
            if v.group_by.as_deref() == Some(field) {
                if found.is_some() {
                    return None;
                }
                found = Some((name.as_str(), v));
            }
        }
        found
    }

    pub fn archive_url(&self, field: &str, id: &str, axis_value: &str) -> Option<String> {
        let (_, v) = self.archive_view(field)?;
        let tmpls = v.route_templates();
        if tmpls.is_empty() {
            return None;
        }
        let slug = self.record_slug(field, id).to_string();
        let pairing = self.pairing_axis().map(|(n, _)| n).unwrap_or("");
        let rendered: Result<Vec<String>, _> = tmpls
            .iter()
            .map(|tmpl| archive_route_fill(tmpl, field, &slug, pairing))
            .collect();
        let rendered = rendered.ok()?;
        let coords: Vec<_> = crate::pairing_coord(self, &rendered, axis_value)
            .into_iter()
            .collect();
        crate::select_path(&rendered, &coords).ok()
    }

    pub fn embedding_field(&self) -> Option<(String, grackle_db::FieldExpr)> {
        let schema = self.field_expr_schema();
        self.schema.fields.iter().find_map(|(name, f)| {
            let expr = grackle_db::FieldExpr::infer(f.as_expr()?, &schema).ok()?;
            (expr.returns() == grackle_db::Type::Embedding).then(|| (name.clone(), expr))
        })
    }

    pub fn embedding_text(&self, p: &grackle_model::Row, body: &str) -> Result<String> {
        let Some((_, expr)) = self.embedding_field() else {
            return Ok(String::new());
        };
        struct Bind<'a> {
            row: &'a grackle_model::Row,
            content: grackle_db::Content,
        }
        impl grackle_db::Row for Bind<'_> {
            fn field(&self, name: &str) -> grackle_db::Value {
                match name {
                    "content" => grackle_db::Value::Content(self.content.clone()),
                    other => grackle_db::Row::field(self.row, other),
                }
            }
        }
        let bind = Bind {
            row: p,
            content: grackle_db::Content::markdown(body.trim()),
        };
        match expr.eval(&bind) {
            grackle_db::Value::Embedding(text) => Ok(text),
            _ => Ok(String::new()),
        }
    }

    pub fn search_exprs(&self) -> SearchExprs {
        let schema = self.field_expr_schema();
        SearchExprs {
            index: self
                .schema
                .search
                .index
                .values()
                .map(|e| {
                    let expr = grackle_db::Text::parse(&e.text, &schema)
                        .expect("search index validated at load");
                    (e.boost, expr)
                })
                .collect(),
            store: self
                .schema
                .search
                .store
                .iter()
                .map(|(k, src)| {
                    let expr = grackle_db::Text::parse(src, &schema)
                        .expect("search store validated at load");
                    (k.clone(), expr)
                })
                .collect(),
        }
    }
}

pub struct SearchExprs {
    pub index: Vec<(u32, grackle_db::Text)>,
    pub store: Vec<(String, grackle_db::Text)>,
}

pub(crate) fn archive_route_fill(
    tmpl: &str,
    field: &str,
    key: &str,
    pairing_axis: &str,
) -> anyhow::Result<String> {
    grackle_db::template::render(tmpl, |tok| {
        let (ns, k) = grackle_db::template::classify(tok);
        match ns {
            Some("axis") => Some(format!("{{{tok}}}")),
            None if !pairing_axis.is_empty() && k == pairing_axis => {
                Some(format!("{{{pairing_axis}}}"))
            }
            None | Some("group") if k == "key" || k == field => Some(key.to_string()),
            _ => None,
        }
    })
}

#[cfg(test)]
mod config_test;
#[cfg(test)]
mod profile_test;
