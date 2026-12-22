use anyhow::{Context, Result};
use std::collections::BTreeMap;

use super::{archive_route_fill, fence, split_profile, Config, Field, View, FORCE};
use crate::schema::FieldType;

mod i18n;

type Declared = BTreeMap<String, FieldType>;

impl Config {
    pub(crate) fn check_profiles(&self) -> Result<()> {
        let declared = crate::schema::site_fields(&self.schema.decls, "grackle.toml [schema]")?;
        let field_knowns = || knowns(declared.keys(), "none");
        for (pname, p) in &self.profiles {
            for key in p.body().keys() {
                fence(pname, key)?;
            }
            let (_, force) = split_profile(pname, p.body())?;
            for (field, v) in &force {
                let Some(ty) = declared.get(field) else {
                    anyhow::bail!(
                        "profile {pname}: [profiles.{pname}.{FORCE}] {field} — a \
                         forced field is written onto every row and every route, \
                         so it must be declared in the site's own [schema]\n  \
                         declared fields: {}",
                        field_knowns()
                    );
                };
                crate::schema::typed(
                    ty,
                    field,
                    v,
                    &format!("profile {pname}: [profiles.{pname}.{FORCE}]"),
                )?;
            }
        }
        Ok(())
    }

    pub(crate) fn check_profile_filters(&self) -> Result<()> {
        for (vname, v) in &self.views {
            let (Some(p), Some(f)) = (v.filter_profile.as_deref(), v.filter.as_deref()) else {
                continue;
            };
            let schema = self.view_filter_schema(vname);
            if let Err(e) = grackle_db::filter::Filter::parse(f, &schema) {
                let msg = format!("{e:#}");
                if msg.contains("unknown field") {
                    continue;
                }
                return Err(e).with_context(|| format!("profile {p}: view {vname}: filter {f:?}"));
            }
        }
        Ok(())
    }

    fn check_computed_field(
        &self,
        fname: &str,
        f: &Field,
        whose: &str,
    ) -> Result<grackle_db::Type> {
        match f {
            Field::Expr(src) => grackle_db::FieldExpr::infer(src, &self.field_expr_schema())
                .map(|e| e.returns())
                .map_err(|e| anyhow::anyhow!("{whose}: field {fname:?}: {e}")),
            Field::Value(_) => {
                anyhow::bail!(
                    "{whose}: field {fname:?} must be an expression, not a literal value"
                );
            }
        }
    }

    /// The order decides which error a broken site reports first.
    pub(crate) fn validate(&self) -> Result<()> {
        for m in &self.metadata {
            if m != "git" {
                anyhow::bail!("metadata: unknown provider {m:?}, the providers are: git");
            }
        }
        if self.collections.is_empty() {
            anyhow::bail!(
                "no collections declared — nothing would be built. A site \
                 needs at least one `[[collections]]` saying where its \
                 content lives, e.g.\n\n  \
                 [[collections]]\n    name = \"posts\"\n    source = \"_posts\"\n\n  \
                   [[collections.rules]]\n  match = \"**\"\n  \
                 route = \"/blog/{{year}}/{{month:02}}/{{slug}}/\""
            );
        }
        let declared = crate::schema::site_fields(&self.schema.decls, "grackle.toml [schema]")?;
        self.check_search()?;
        for (name, v) in &self.views {
            self.check_view_fields(name, v, &declared)?;
        }
        self.check_schema_fields()?;
        self.check_archives(&declared)?;
        for (cname, c) in &self.collections {
            if let Some(trail) = c.trail.as_deref() {
                self.check_trail(cname, trail)?;
            }
        }
        self.check_i18n()?;
        self.check_landings()?;
        self.check_shells()?;
        self.check_profiles()?;
        self.check_profile_filters()
    }

    fn check_search(&self) -> Result<()> {
        let schema = self.field_expr_schema();
        for (name, e) in &self.schema.search.index {
            if e.boost == 0 {
                anyhow::bail!(
                    "[schema.search.index] {name}: boost = 0 indexes \
                     nothing — delete the stream or raise the boost"
                );
            }
            grackle_db::Text::parse(&e.text, &schema)
                .map_err(|err| anyhow::anyhow!("[schema.search.index] {name}: {err}"))?;
        }
        for (name, src) in &self.schema.search.store {
            grackle_db::Text::parse(src, &schema)
                .map_err(|err| anyhow::anyhow!("[schema.search.store] {name}: {err}"))?;
        }
        Ok(())
    }

    fn check_view_fields(&self, vname: &str, v: &View, declared: &Declared) -> Result<()> {
        for (field, val) in &v.route_fields {
            let Some(ty) = declared.get(field.as_str()) else {
                anyhow::bail!(
                    "unknown field `{field}`, expected a view key or a \
                     [schema] field\n  schema fields: {}",
                    knowns(declared.keys(), "none")
                );
            };
            crate::schema::typed(ty, field, val, &format!("view {vname}"))?;
        }
        if v.declared_query_only && v.theme.is_some() {
            anyhow::bail!(
                "[views.{vname}] declares a theme but no `path`, so \
                 nothing could ever wear it. A view without a path never \
                 lands; embedded with {{% view {vname} %}} it wears the \
                 embedding page's theme. Give the view a `path`, or drop \
                 the theme."
            );
        }
        if v.declared_query_only {
            if let Some(s) = v
                .shell
                .as_deref()
                .filter(|s| crate::shell::is_fold(s) || self.shells.contains_key(*s))
            {
                anyhow::bail!(
                    "[views.{vname}] wears shell = {s:?} but declares no \
                     `path`. A fold shell serializes its query into ONE \
                     artifact, and an artifact needs an address to be \
                     written at — give the view a `path`, or drop the \
                     shell and let it stay a query."
                );
            }
        }
        for (fname, f) in &v.fields {
            let ty = self.check_computed_field(fname, f, &format!("view {vname}"))?;
            if ty == grackle_db::Type::Embedding {
                anyhow::bail!(
                    "view {vname}: field {fname:?} is an embedding, and an \
                     embedding is site-wide — declare it in [schema.fields]"
                );
            }
            if ty == grackle_db::Type::Rank {
                anyhow::bail!(
                    "view {vname}: field {fname:?} is an ordering, which \
                     only a relation's `rank` reads — nothing would ever \
                     consume this column"
                );
            }
        }
        Ok(())
    }

    fn check_schema_fields(&self) -> Result<()> {
        let mut embeddings: Vec<&str> = Vec::new();
        for (fname, f) in &self.schema.fields {
            if fname == "queryable" {
                let src = f.as_expr().with_context(|| {
                    "[schema.fields]: queryable must be a predicate expression".to_string()
                })?;
                grackle_db::filter::Filter::parse(src, &self.field_expr_schema())
                    .map_err(|e| anyhow::anyhow!("[schema.fields]: queryable: {e}"))?;
                continue;
            }
            match self.check_computed_field(fname, f, "[schema.fields]")? {
                grackle_db::Type::Embedding => embeddings.push(fname),
                grackle_db::Type::Rank => anyhow::bail!(
                    "[schema.fields]: field {fname:?} is an ordering, which \
                     only a relation's `rank` reads — nothing would ever \
                     consume this column"
                ),
                _ => {}
            }
        }
        if embeddings.len() > 1 {
            anyhow::bail!(
                "[schema.fields]: {} embedding fields ({}) — a site embeds \
                 each row once, keep one",
                embeddings.len(),
                embeddings.join(", ")
            );
        }
        Ok(())
    }

    fn check_archives(&self, schema: &Declared) -> Result<()> {
        let mut owners: BTreeMap<&str, Vec<(&str, &str)>> = BTreeMap::new();
        for (cname, c) in &self.collections {
            for (field, view) in &c.archives {
                owners
                    .entry(field.as_str())
                    .or_default()
                    .push((cname.as_str(), view.as_str()));
            }
        }
        for (field, owners) in &owners {
            for (cname, vname) in owners {
                self.check_archive_owner(cname, field, vname)?;
            }
        }
        let list_fields: Vec<&str> = schema
            .iter()
            .filter(|(_, ty)| **ty == FieldType::List)
            .map(|(n, _)| n.as_str())
            .collect();
        for field in &list_fields {
            let views: Vec<&str> = self
                .views
                .iter()
                .filter(|(_, v)| v.group_by.as_deref() == Some(field))
                .map(|(n, _)| n.as_str())
                .collect();
            if !owners.contains_key(field) && views.len() > 1 {
                anyhow::bail!(
                    "multiple views group by {field} ({}) — declare which \
                     owns archive routes: [collections.<name>] archives = \
                     {{ {field} = \"<view>\" }}",
                    views.join(", ")
                );
            }
        }
        let mut probe: BTreeMap<&str, (&str, &View)> = BTreeMap::new();
        for field in owners.keys().chain(&list_fields).copied() {
            if let Some(owner) = self.archive_view(field) {
                probe.entry(field).or_insert(owner);
            }
        }
        for (field, (name, v)) in probe {
            for tmpl in v.route_templates() {
                archive_route_fill(
                    tmpl,
                    field,
                    "probe",
                    self.pairing_axis().map(|(n, _)| n).unwrap_or(""),
                )
                .with_context(|| {
                    format!(
                        "view {name}: archive route for {field} needs more \
                             than {{key}}"
                    )
                })?;
            }
        }
        Ok(())
    }

    fn check_archive_owner(&self, cname: &str, field: &str, vname: &str) -> Result<()> {
        let Some(v) = self.views.get(vname) else {
            anyhow::bail!(
                "collection {cname}: archives.{field} = {vname:?} \
                 is not a declared view"
            );
        };
        if v.group_by.as_deref() != Some(field) {
            anyhow::bail!(
                "collection {cname}: archives.{field} view {vname:?} \
                 is not grouped by {field}"
            );
        }
        if v.route.is_none() && v.routes.is_empty() {
            anyhow::bail!(
                "collection {cname}: archives.{field} view {vname:?} \
                 has no route"
            );
        }
        Ok(())
    }

    fn check_trail(&self, cname: &str, name: &str) -> Result<()> {
        let knowns = || self.views.keys().cloned().collect::<Vec<_>>().join(", ");
        if !self.views.contains_key(name) {
            anyhow::bail!(
                "collection {cname}: trail {name:?} is not a declared view \
                 — views: {}",
                knowns()
            );
        }
        if let Some(at) = self.from_cycle(name) {
            anyhow::bail!(
                "collection {cname}: trail {name:?} composes a cyclic \
                 `from` chain at {at:?}"
            );
        }
        let chain = self.grouped_chain(name);
        if chain.is_empty() {
            anyhow::bail!(
                "collection {cname}: trail {name:?} declares no `group_by`, \
                 and neither does anything it composes `from` — a trail is a \
                 subdivision chain (a year archive, then a month archive), \
                 rendered from a row's own group keys. Grouped views: {}",
                self.views
                    .iter()
                    .filter(|(_, v)| v.group_by.is_some())
                    .map(|(n, _)| n.clone())
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }
        for level in &chain {
            let v = &self.views[level];
            if v.route.is_none() {
                anyhow::bail!(
                    "collection {cname}: trail {name:?} — its subdivision \
                     chain ({}) passes through view {level:?}, which lands \
                     at no single `path`, so that crumb has no URL and the \
                     level would be dropped from every trail.",
                    chain.join(" > ")
                );
            }
            if v.crumb.is_none() && v.title.is_none() {
                anyhow::bail!(
                    "collection {cname}: trail {name:?} — its subdivision \
                     chain ({}) passes through view {level:?}, which declares \
                     neither `crumb` nor `title`, so that crumb has no label \
                     and the level would be dropped from every trail.",
                    chain.join(" > ")
                );
            }
        }
        Ok(())
    }

    fn check_landings(&self) -> Result<()> {
        let mut claimed: BTreeMap<&str, &str> = BTreeMap::new();
        for (vname, v) in &self.views {
            if v.intro.is_some() && v.content.is_some() {
                anyhow::bail!(
                    "view {vname}: declares both intro and content — the \
                     slot text and a claimed row are exclusive: the \
                     theme owns the arrangement, or the row does"
                );
            }
            if (v.intro.is_some() || v.content.is_some()) && !v.is_materialized() {
                anyhow::bail!(
                    "view {vname}: intro/content on a view with no route — \
                     a landing materializes somewhere"
                );
            }
            if (v.intro.is_some() || v.content.is_some()) && v.reads_all_outputs() {
                anyhow::bail!(
                    "view {vname}: a fold over every output serializes the \
                     route set and has no landing to give prose to"
                );
            }
            if let Some(c) = v.content.as_deref() {
                if let Some(other) = claimed.insert(c, vname) {
                    anyhow::bail!(
                        "row {c:?} is claimed as content by two views \
                         ({other} and {vname}) — a row serves one landing"
                    );
                }
            }
        }
        Ok(())
    }

    fn check_shells(&self) -> Result<()> {
        let registered: Vec<&str> = self.shells.keys().map(String::as_str).collect();
        for (vname, v) in &self.views {
            if let Some(l) = v.partition.as_deref() {
                if !matches!(l, "*" | "default") {
                    anyhow::bail!(
                        "view {vname}: partition must be \"*\" (every declared \
                         pairing-axis member — the default) or \"default\" (opt \
                         out of pairing-parallel materialization)"
                    );
                }
                if v.reads_all_outputs() {
                    anyhow::bail!(
                        "view {vname}: a fold over every output serializes the \
                         whole route set and never materializes per pairing-axis \
                         member — filter on the axis field instead"
                    );
                }
            }
            if let Some(s) = v.shell.as_deref() {
                crate::shell::check_view(s, vname, &registered)?;
            }
            if v.reads_all_outputs() {
                crate::shell::check_absent_from(v.shell.as_deref(), vname, &registered)?;
            }
        }
        for (aname, a) in self.axes.iter().filter(|(_, a)| a.field == "shell") {
            for value in &a.values {
                crate::shell::check_axis_value(value, aname)?;
            }
        }
        for name in self.shells.keys() {
            crate::shell::check_registered_name(name)?;
        }
        Ok(())
    }
}

fn knowns<'a>(names: impl Iterator<Item = &'a String>, empty: &str) -> String {
    let mut names: Vec<&str> = names.map(String::as_str).collect();
    names.sort_unstable();
    if names.is_empty() {
        empty.to_string()
    } else {
        names.join(", ")
    }
}
