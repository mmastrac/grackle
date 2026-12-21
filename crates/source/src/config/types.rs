use crate::config::effective::{collection_seg, index_seg, Prov, Trace};
use crate::markers::MarkerDef;
use crate::shape::{annotated, field, Law, Shape, Shaped};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    #[serde(default = "default_extends")]
    pub extends: String,
    #[serde(default = "default_root")]
    pub root: PathBuf,
    #[serde(default)]
    pub files: FilesCfg,
    #[serde(default)]
    pub metadata: Vec<String>,
    pub site: Site,
    #[serde(skip)]
    pub collections: BTreeMap<String, Collection>,
    #[serde(default, rename = "collections")]
    pub(crate) declared_collections: Vec<Collection>,
    #[serde(skip)]
    pub views: BTreeMap<String, View>,
    #[serde(default, rename = "views")]
    pub(crate) declared_views: BTreeMap<String, View>,
    #[serde(default)]
    pub axes: BTreeMap<String, Axis>,
    #[serde(default)]
    pub markers: BTreeMap<String, MarkerDef>,
    #[serde(default)]
    pub html: HtmlCfg,
    #[serde(default)]
    pub media_types: BTreeMap<String, String>,
    #[serde(default)]
    pub schema: SchemaBag,
    #[serde(default)]
    pub widgets: BTreeMap<String, WidgetDef>,
    #[serde(default)]
    pub shells: BTreeMap<String, ShellDef>,
    #[serde(default)]
    pub i18n: I18nCfg,
    #[serde(default)]
    pub embeds: EmbedsCfg,
    #[serde(default)]
    pub assets: AssetsCfg,
    #[serde(default)]
    pub records: BTreeMap<String, BTreeMap<String, RecordCfg>>,
    #[serde(default)]
    pub profiles: BTreeMap<String, ProfileCfg>,
    #[serde(skip)]
    pub profile: Option<String>,
    #[serde(default)]
    pub links: LinksCfg,
    #[serde(skip)]
    pub dir: PathBuf,
    #[serde(skip)]
    pub config_file: PathBuf,
    #[serde(skip)]
    pub forced: BTreeMap<String, toml::Value>,
}

#[derive(Debug, Deserialize, Default)]
#[serde(transparent)]
pub struct ProfileCfg {
    body: toml::Table,
}

pub(crate) const FORCE: &str = "force";

impl ProfileCfg {
    pub(crate) fn body(&self) -> &toml::Table {
        &self.body
    }
}

pub(crate) fn split_profile(pname: &str, body: &toml::Table) -> Result<(toml::Table, toml::Table)> {
    let mut overlay = body.clone();
    overlay.remove("description");
    let force = match overlay.remove(FORCE) {
        None => toml::Table::new(),
        Some(toml::Value::Table(t)) => t,
        Some(other) => anyhow::bail!(
            "profile {pname}: [profiles.{pname}.{FORCE}] is a table of \
             schema-declared field names to values, not {}",
            other.type_str()
        ),
    };
    Ok((overlay, force))
}

pub(crate) fn default_extends() -> String {
    "default".to_string()
}

pub(crate) const BASE: &str = include_str!("../../assets/base.toml");

#[allow(dead_code)]
fn every_config_field_is_listed(c: Config) {
    let Config {
        extends: _,
        root: _,
        files: _,
        metadata: _,
        site: _,
        declared_collections: _,
        declared_views: _,
        axes: _,
        markers: _,
        html: _,
        media_types: _,
        schema: _,
        widgets: _,
        shells: _,
        i18n: _,
        embeds: _,
        assets: _,
        records: _,
        profiles: _,
        links: _,
        collections: _,
        views: _,
        profile: _,
        dir: _,
        config_file: _,
        forced: _,
    } = c;
}

impl Shaped for Config {
    fn shape() -> Shape {
        Shape::Struct(vec![
            field("extends", |c: &Config| &c.extends),
            field("root", |c: &Config| &c.root),
            field("files", |c: &Config| &c.files),
            field("metadata", |c: &Config| &c.metadata),
            field("site", |c: &Config| &c.site),
            annotated(
                "collections",
                |c: &Config| &c.declared_collections,
                Law::Collections,
            ),
            field("views", |c: &Config| &c.declared_views),
            field("axes", |c: &Config| &c.axes),
            field("markers", |c: &Config| &c.markers),
            field("html", |c: &Config| &c.html),
            field("media_types", |c: &Config| &c.media_types),
            field("schema", |c: &Config| &c.schema),
            field("widgets", |c: &Config| &c.widgets),
            field("shells", |c: &Config| &c.shells),
            field("i18n", |c: &Config| &c.i18n),
            field("embeds", |c: &Config| &c.embeds),
            field("assets", |c: &Config| &c.assets),
            field("records", |c: &Config| &c.records),
            field("profiles", |c: &Config| &c.profiles),
            field("links", |c: &Config| &c.links),
        ])
    }
}

pub(crate) const PROJECTABLE: &[&str] = &[
    "site",
    "html",
    "views",
    "i18n",
    "records",
    "widgets",
    "shells",
    "axes",
    "media_types",
    "assets",
];

pub(crate) const NOT_PROJECTABLE: &[&str] = &[
    "collections",
    "embeds",
    "schema",
    "markers",
    "root",
    "files",
    "metadata",
    "extends",
    "links",
    "profiles",
];

pub(crate) fn fence(pname: &str, key: &str) -> Result<()> {
    if key == FORCE || key == "description" || PROJECTABLE.contains(&key) {
        return Ok(());
    }
    let projectable = PROJECTABLE.join(", ");
    if key == "noindex" {
        anyhow::bail!(
            "profile {pname}: `noindex` is no longer a profile key — it \
             overwrote [html.head.meta] robots with a constant, which \
             silently replaced a site's own expression. Force the FIELD \
             instead, and the expression evaluates it:\n  \
             [profiles.{pname}.{FORCE}]\n  noindex = true"
        );
    }
    if key == "url" {
        anyhow::bail!(
            "profile {pname}: `url` is no longer a profile key of its own — a \
             profile is a config OVERLAY now, so it writes the site's own \
             key at the site's own path:\n  \
             [profiles.{pname}.site]\n  url = \"https://drafts.example.com\""
        );
    }
    if key == "profiles" {
        anyhow::bail!(
            "profile {pname}: [profiles.{pname}.profiles] — a profile never \
             contains profiles. A projection is one overlay over the config, \
             not a ladder of them. A profile may write: {projectable}."
        );
    }
    if NOT_PROJECTABLE.contains(&key) {
        anyhow::bail!(
            "profile {pname}: [profiles.{pname}.{key}] — a profile never changes \
             what loads; the database is identical under every profile. \
             {key:?} decides what the engine reads and how it is typed, so it is \
             site config: every projection of this site sees the same rows, and \
             a profile chooses among them.\n  \
             A profile may write: {projectable}."
        );
    }
    anyhow::bail!(
        "profile {pname}: [profiles.{pname}.{key}] names no config key — a \
         profile's body is a partial config, so its top-level keys are \
         the config's own.\n  A profile may write: {projectable}."
    )
}

impl Shaped for Collection {
    fn shape() -> Shape {
        Shape::Struct(vec![
            field("name", |c: &Collection| &c.name),
            field("source", |c: &Collection| &c.source),
            field("file", |c: &Collection| &c.file),
            field("order_by", |c: &Collection| &c.order_by),
            annotated("rules", |c: &Collection| &c.rules, Law::Prepend),
            field("trail", |c: &Collection| &c.trail),
            field("archives", |c: &Collection| &c.archives),
            field("relations", |c: &Collection| &c.relations),
            field("schema", |c: &Collection| &c.schema),
        ])
    }
}

impl Shaped for Site {
    fn shape() -> Shape {
        Shape::Struct(vec![
            field("url", |s: &Site| &s.url),
            field("baseurl", |s: &Site| &s.baseurl),
            field("title", |s: &Site| &s.title),
            field("author", |s: &Site| &s.author),
            field("email", |s: &Site| &s.email),
            field("theme", |s: &Site| &s.theme),
        ])
    }
}

impl Shaped for HtmlCfg {
    fn shape() -> Shape {
        Shape::Struct(vec![
            field("head", |h: &HtmlCfg| &h.head),
            field("html", |h: &HtmlCfg| &h.html),
            field("body", |h: &HtmlCfg| &h.body),
        ])
    }
}

impl Shaped for HeadCfg {
    fn shape() -> Shape {
        Shape::Struct(vec![
            field("meta", |h: &HeadCfg| &h.meta),
            field("property", |h: &HeadCfg| &h.property),
            field("link", |h: &HeadCfg| &h.link),
            field("jsonld", |h: &HeadCfg| &h.jsonld),
            field("include", |h: &HeadCfg| &h.include),
        ])
    }
}

impl Shaped for AttrCfg {
    fn shape() -> Shape {
        Shape::Struct(vec![field("attribute", |a: &AttrCfg| &a.attribute)])
    }
}

impl Shaped for I18nCfg {
    fn shape() -> Shape {
        Shape::Struct(vec![
            field("axis", |i: &I18nCfg| &i.axis),
            field("names", |i: &I18nCfg| &i.names),
            field("strings", |i: &I18nCfg| &i.strings),
            field("tables", |i: &I18nCfg| &i.tables),
        ])
    }
}

impl Shaped for EmbedsCfg {
    fn shape() -> Shape {
        Shape::Struct(vec![
            field("enabled", |e: &EmbedsCfg| &e.enabled),
            field("match", |e: &EmbedsCfg| &e.patterns),
        ])
    }
}

impl Shaped for FilesCfg {
    fn shape() -> Shape {
        Shape::Struct(vec![
            annotated("exclude", |f: &FilesCfg| &f.exclude, Law::Prepend),
            annotated("include", |f: &FilesCfg| &f.include, Law::Prepend),
            annotated("dirs", |f: &FilesCfg| &f.dirs, Law::Prepend),
        ])
    }
}

impl Shaped for AssetsCfg {
    fn shape() -> Shape {
        Shape::Struct(vec![field("addressing", |a: &AssetsCfg| &a.addressing)])
    }
}

impl Shaped for LinksCfg {
    fn shape() -> Shape {
        Shape::Struct(vec![field("policy", |l: &LinksCfg| &l.policy)])
    }
}

macro_rules! enums_are_atoms {
    ($($t:ty),* $(,)?) => { $(impl Shaped for $t {
        fn shape() -> Shape { Shape::Atom }
    })* };
}

enums_are_atoms![LinkPolicy];

impl Shaped for LocalizedStr {
    fn shape() -> Shape {
        Shape::TableAtom
    }
}

macro_rules! definitions {
    ($($t:ty),* $(,)?) => { $(impl Shaped for $t {
        fn shape() -> Shape { Shape::definition() }
    })* };
}

definitions![
    View,
    Axis,
    ShellDef,
    WidgetDef,
    ProfileCfg,
    RecordCfg,
    RelationCfg,
    MarkerDef,
];

pub(crate) fn law_of(shape: &Shape, key: &str) -> Law {
    shape
        .fields()
        .iter()
        .find(|(k, _)| *k == key)
        .map_or(Law::Atom, |(_, s)| s.law())
}

fn merge_by(
    law: Law,
    base: toml::Value,
    site: toml::Value,
    path: &mut Vec<String>,
    t: &mut Trace,
) -> toml::Value {
    match law {
        Law::Atom => {
            t.record(path, t.near_over());
            site
        }
        Law::Descend(n) => merge_to_depth(base, site, n, path, t),
        Law::Collections => merge_collection_list(base, site, path, t),
        Law::Prepend => prepend(base, site, path, t),
    }
}

fn prepend(
    base: toml::Value,
    site: toml::Value,
    path: &mut Vec<String>,
    t: &mut Trace,
) -> toml::Value {
    let (Some(b), Some(s)) = (base.as_array(), site.as_array()) else {
        t.record(path, t.near_over());
        return site;
    };
    let mut out = s.clone();
    out.extend(b.iter().cloned());
    if t.on() {
        for i in 0..out.len() {
            path.push(index_seg(i));
            match (i < s.len(), t.far()) {
                (true, _) => t.record(path, t.near()),
                (false, Some(far)) => t.record(path, far),
                (false, None) => {}
            }
            path.pop();
        }
    }
    toml::Value::Array(out)
}

pub(crate) fn engine_defaults() -> Vec<(&'static str, toml::Value)> {
    vec![
        ("extends", default_extends().into()),
        ("root", default_root().display().to_string().into()),
    ]
}

pub(crate) fn merge_base(site: toml::Value) -> Result<toml::Value> {
    merge_base_traced(site, &mut Trace::off())
}

pub(crate) fn merge_base_traced(site: toml::Value, t: &mut Trace) -> Result<toml::Value> {
    let base: toml::Value =
        toml::from_str(BASE).context("parsing the built-in base config (this is an engine bug)")?;
    Ok(merge_table(
        base,
        site,
        &Config::shape(),
        &mut Vec::new(),
        t,
    ))
}

pub(crate) fn project(
    merged: toml::Value,
    name: &str,
    t: &mut Trace,
) -> Result<(toml::Value, toml::Table, Vec<String>)> {
    let declared = merged.get("profiles").and_then(|p| p.as_table());
    let body = match declared.and_then(|p| p.get(name)) {
        Some(b) => b.clone(),
        None if name == "dev" => return Ok((merged, toml::Table::new(), Vec::new())),
        None => anyhow::bail!(
            "unknown profile {name:?} — declared: {}",
            crate::config::known_profiles(declared).join(", ")
        ),
    };
    let Some(body) = body.as_table() else {
        anyhow::bail!(
            "profile {name}: [profiles.{name}] is a partial config — a table of \
             the config's own keys — not {}",
            body.type_str()
        );
    };
    for key in body.keys() {
        fence(name, key)?;
    }
    let (overlay, force) = split_profile(name, body)?;
    let patched: Vec<String> = overlay
        .get("views")
        .and_then(|v| v.as_table())
        .map(|tbl| tbl.keys().cloned().collect())
        .unwrap_or_default();
    t.layer(Prov::Profile);
    let projected = merge_table(
        merged,
        toml::Value::Table(overlay),
        &Config::shape(),
        &mut Vec::new(),
        t,
    );
    Ok((projected, force, patched))
}

fn note_key(t: &mut Trace, path: &mut Vec<String>, law: Law, v: &toml::Value, prov: Prov) {
    if !t.on() {
        return;
    }
    match law {
        Law::Atom => t.record(path, prov),
        Law::Descend(n) => note_depth(t, path, n, v, prov),
        Law::Collections => match v.as_array() {
            Some(a) => {
                for e in a {
                    path.push(collection_seg(e));
                    note_table(t, path, &Collection::shape(), e, prov);
                    path.pop();
                }
            }
            None => t.record(path, prov),
        },
        Law::Prepend => match v.as_array() {
            Some(a) => {
                for i in 0..a.len() {
                    path.push(index_seg(i));
                    t.record(path, prov);
                    path.pop();
                }
            }
            None => t.record(path, prov),
        },
    }
}

pub(crate) fn note_table(
    t: &mut Trace,
    path: &mut Vec<String>,
    shape: &Shape,
    v: &toml::Value,
    prov: Prov,
) {
    let Some(tbl) = v.as_table().filter(|tbl| !tbl.is_empty()) else {
        t.record(path, prov);
        return;
    };
    for (k, kv) in tbl {
        path.push(k.clone());
        note_key(t, path, law_of(shape, k), kv, prov);
        path.pop();
    }
}

fn note_depth(t: &mut Trace, path: &mut Vec<String>, depth: usize, v: &toml::Value, prov: Prov) {
    match v.as_table().filter(|tbl| depth > 0 && !tbl.is_empty()) {
        None => t.record(path, prov),
        Some(tbl) => {
            for (k, kv) in tbl {
                path.push(k.clone());
                note_depth(t, path, depth - 1, kv, prov);
                path.pop();
            }
        }
    }
}

pub(crate) fn merge_table(
    base: toml::Value,
    site: toml::Value,
    shape: &Shape,
    path: &mut Vec<String>,
    t: &mut Trace,
) -> toml::Value {
    merge_keys(
        base,
        site,
        path,
        t,
        |k, bv, sv, path, t| merge_by(law_of(shape, k), bv, sv, path, t),
        |k, t, path, v, prov| note_key(t, path, law_of(shape, k), v, prov),
    )
}

pub(crate) fn merge_to_depth(
    base: toml::Value,
    site: toml::Value,
    depth: usize,
    path: &mut Vec<String>,
    t: &mut Trace,
) -> toml::Value {
    if depth == 0 {
        t.record(path, t.near_over());
        return site;
    }
    merge_keys(
        base,
        site,
        path,
        t,
        |_, bv, sv, path, t| merge_to_depth(bv, sv, depth - 1, path, t),
        |_, t, path, v, prov| note_depth(t, path, depth - 1, v, prov),
    )
}

fn merge_keys(
    base: toml::Value,
    site: toml::Value,
    path: &mut Vec<String>,
    t: &mut Trace,
    merge: impl Fn(&str, toml::Value, toml::Value, &mut Vec<String>, &mut Trace) -> toml::Value,
    note: impl Fn(&str, &mut Trace, &mut Vec<String>, &toml::Value, Prov),
) -> toml::Value {
    let (Some(bt), Some(st)) = (base.as_table(), site.as_table()) else {
        t.record(path, t.near_over());
        return site;
    };
    let mut out = bt.clone();
    for (k, sv) in st.clone() {
        path.push(k.clone());
        let merged = match out.remove(&k) {
            Some(bv) => merge(&k, bv, sv, path, t),
            None => {
                let near = t.near();
                note(&k, t, path, &sv, near);
                sv
            }
        };
        path.pop();
        out.insert(k, merged);
    }
    if let Some(far) = t.far().filter(|_| t.on()) {
        for (k, bv) in bt.iter().filter(|(k, _)| !st.contains_key(*k)) {
            path.push(k.clone());
            note(k, t, path, bv, far);
            path.pop();
        }
    }
    toml::Value::Table(out)
}

pub(crate) fn collection_key(c: &toml::Value) -> Option<String> {
    let t = c.as_table()?;
    identity(
        t.get("source").and_then(|v| v.as_str()),
        t.get("name").and_then(|v| v.as_str()),
    )
}

pub(crate) fn identity(source: Option<&str>, name: Option<&str>) -> Option<String> {
    if let Some(s) = source {
        let s = s.trim_end_matches('/');
        return Some(format!("source:{}", if s.is_empty() { "." } else { s }));
    }
    name.map(|n| format!("name:{n}"))
}

pub(crate) fn describe_collection(name: &str, c: &Collection) -> String {
    match c.source.as_deref() {
        Some(s) => format!("{name:?} at `source = {s:?}`"),
        None => match c.rules.as_slice() {
            [] => format!("{name:?} (no `source`, no rules)"),
            rules => format!(
                "{name:?} (no `source`; rules {})",
                rules
                    .iter()
                    .map(|r| format!("{:?}", r.pattern))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        },
    }
}

fn merge_collection_list(
    base: toml::Value,
    site: toml::Value,
    path: &mut Vec<String>,
    t: &mut Trace,
) -> toml::Value {
    let (Some(ba), Some(sa)) = (base.as_array(), site.as_array()) else {
        t.record(path, t.near_over());
        return site;
    };
    let mut out = ba.clone();
    let mut paired = vec![false; ba.len()];
    for sc in sa {
        path.push(collection_seg(sc));
        match collection_key(sc).and_then(|k| {
            out.iter()
                .position(|bc| collection_key(bc).as_deref() == Some(k.as_str()))
        }) {
            Some(i) => {
                if let Some(p) = paired.get_mut(i) {
                    *p = true;
                }
                out[i] = merge_table(out[i].clone(), sc.clone(), &Collection::shape(), path, t);
            }
            None => {
                note_table(t, path, &Collection::shape(), sc, t.near());
                out.push(sc.clone());
            }
        }
        path.pop();
    }
    if let Some(far) = t.far().filter(|_| t.on()) {
        for bc in ba.iter().zip(&paired).filter(|(_, m)| !**m).map(|(c, _)| c) {
            path.push(collection_seg(bc));
            note_table(t, path, &Collection::shape(), bc, far);
            path.pop();
        }
    }
    toml::Value::Array(out)
}

pub(crate) fn brace_alternatives(pat: &str) -> Vec<String> {
    let (Some(open), Some(close)) = (pat.find('{'), pat.find('}')) else {
        return vec![pat.to_string()];
    };
    if close < open {
        return vec![pat.to_string()];
    }
    let (head, tail) = (&pat[..open], &pat[close + 1..]);
    pat[open + 1..close]
        .split(',')
        .map(|alt| format!("{head}{}{tail}", alt.trim()))
        .collect()
}

fn default_root() -> PathBuf {
    PathBuf::from(".")
}

pub(crate) fn is_templated(s: &str) -> bool {
    grackle_db::template::tokens(s).map_or(true, |t| t.iter().any(|tok| !tok.contains(',')))
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShellDef {
    pub command: String,
}

#[derive(Debug, Clone)]
pub struct WidgetDef {
    pub template: String,
    pub head: Option<String>,
}

impl<'de> Deserialize<'de> for WidgetDef {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Raw {
            Template(String),
            Full {
                template: String,
                head: Option<String>,
            },
        }
        Ok(match Raw::deserialize(d)? {
            Raw::Template(template) => WidgetDef {
                template,
                head: None,
            },
            Raw::Full { template, head } => WidgetDef { template, head },
        })
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FilesCfg {
    #[serde(default)]
    pub exclude: Vec<String>,
    #[serde(default)]
    pub include: Vec<String>,
    #[serde(default)]
    pub dirs: Vec<String>,
}

impl FilesCfg {
    pub fn exclude_globs(&self) -> Vec<&str> {
        self.exclude
            .iter()
            .map(String::as_str)
            .filter(|e| !e.starts_with('@'))
            .collect()
    }

    pub fn gitignore(&self) -> bool {
        self.exclude.iter().any(|e| e == "@.gitignore")
    }

    pub fn check(&self) -> Result<()> {
        for e in self.exclude.iter().filter(|e| e.starts_with('@')) {
            if e != "@.gitignore" {
                anyhow::bail!(
                    "[files] exclude entry {e:?}: `@` references an exclusion \
                     authority, and the only one is \"@.gitignore\". A glob \
                     does not start with `@`."
                );
            }
        }
        if let Some(e) = self.include.iter().find(|e| e.starts_with('@')) {
            anyhow::bail!(
                "[files] include entry {e:?}: `@` authorities exclude; \
                 include takes globs only."
            );
        }
        Ok(())
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EmbedsCfg {
    #[serde(default = "default_true")]
    pub enabled: bool,
    #[serde(default, rename = "match", deserialize_with = "one_or_many_string")]
    pub patterns: Vec<String>,
}

impl Default for EmbedsCfg {
    fn default() -> Self {
        EmbedsCfg {
            enabled: true,
            patterns: Vec::new(),
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AssetsCfg {
    #[serde(default = "default_addressing")]
    pub addressing: String,
}

impl Default for AssetsCfg {
    fn default() -> Self {
        AssetsCfg {
            addressing: default_addressing(),
        }
    }
}

fn default_addressing() -> String {
    "stable".to_string()
}

impl EmbedsCfg {
    pub fn compiled(&self) -> Result<Option<globset::GlobSet>> {
        if self.patterns.is_empty() {
            return Ok(None);
        }
        let mut b = globset::GlobSetBuilder::new();
        for p in &self.patterns {
            b.add(
                globset::GlobBuilder::new(p)
                    .case_insensitive(true)
                    .build()
                    .with_context(|| format!("bad [embeds] match glob {p:?}"))?,
            );
        }
        Ok(Some(b.build()?))
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct I18nCfg {
    #[serde(default = "default_i18n_axis")]
    pub axis: Option<String>,
    #[serde(default)]
    pub names: BTreeMap<String, String>,
    #[serde(default)]
    pub strings: BTreeMap<String, LocalizedStr>,
    #[serde(default)]
    pub tables: BTreeMap<String, I18nTable>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(transparent)]
pub struct I18nTable(BTreeMap<String, LocalizedStr>);

impl I18nTable {
    pub fn get(&self, index: &str) -> Option<&LocalizedStr> {
        self.0.get(index)
    }

    pub fn iter(&self) -> impl Iterator<Item = (&String, &LocalizedStr)> {
        self.0.iter()
    }
}

impl Shaped for I18nTable {
    fn shape() -> Shape {
        Shape::TableAtom
    }
}

impl Default for I18nCfg {
    fn default() -> Self {
        Self {
            axis: default_i18n_axis(),
            names: BTreeMap::new(),
            strings: BTreeMap::new(),
            tables: BTreeMap::new(),
        }
    }
}

fn default_i18n_axis() -> Option<String> {
    Some("locale".to_string())
}

impl I18nCfg {
    pub fn name_of<'a>(&'a self, locale: &'a str) -> &'a str {
        self.names.get(locale).map(String::as_str).unwrap_or(locale)
    }

    pub fn string<'a>(&'a self, key: &str, member: &str, canonical: &str) -> &'a str {
        self.strings
            .get(key)
            .map(|s| s.get(member, canonical))
            .unwrap_or("")
    }

    pub fn table<'a>(&'a self, name: &str, index: &str, member: &str, canonical: &str) -> &'a str {
        self.tables
            .get(name)
            .and_then(|t| t.get(index))
            .map(|s| s.get(member, canonical))
            .unwrap_or("")
    }

    pub fn text<'a>(&'a self, s: &'a LocalizedStr, member: &str, canonical: &str) -> &'a str {
        match s.reference() {
            Some(key) => self.string(key, member, canonical),
            None => s.get(member, canonical),
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct SchemaBag {
    #[serde(default)]
    pub search: SearchSchema,
    #[serde(default)]
    pub fields: BTreeMap<String, Field>,
    #[serde(flatten)]
    pub decls: toml::Table,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SearchSchema {
    #[serde(default)]
    pub index: BTreeMap<String, IndexEntry>,
    #[serde(default)]
    pub store: BTreeMap<String, String>,
}

#[derive(Debug, Clone)]
pub struct IndexEntry {
    pub text: String,
    pub boost: u32,
}

impl<'de> serde::Deserialize<'de> for IndexEntry {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        use serde::de::Error;
        match toml::Value::deserialize(d)? {
            toml::Value::String(text) => Ok(IndexEntry { text, boost: 1 }),
            toml::Value::Table(t) => {
                let mut text = None;
                let mut boost = 1u32;
                for (k, v) in t {
                    match (k.as_str(), v) {
                        ("text", toml::Value::String(s)) => text = Some(s),
                        ("boost", toml::Value::Integer(n))
                            if (0..=u32::MAX as i64).contains(&n) =>
                        {
                            boost = n as u32;
                        }
                        (k, _) => {
                            return Err(D::Error::custom(format!(
                                "an index stream takes `text` and `boost`, not `{k}`"
                            )))
                        }
                    }
                }
                let text =
                    text.ok_or_else(|| D::Error::custom("an index stream needs `text = 'expr'`"))?;
                Ok(IndexEntry { text, boost })
            }
            _ => Err(D::Error::custom(
                "an index stream is `'expr'` or `{ text = 'expr', boost = N }`",
            )),
        }
    }
}

impl Shaped for SchemaBag {
    fn shape() -> Shape {
        Shape::Map(Box::new(Shape::Map(Box::new(Shape::Atom))))
    }
}

#[derive(Debug, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct HtmlCfg {
    #[serde(default)]
    pub head: HeadCfg,
    #[serde(default)]
    pub html: AttrCfg,
    #[serde(default)]
    pub body: AttrCfg,
}

#[derive(Debug, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct AttrCfg {
    #[serde(default)]
    pub attribute: BTreeMap<String, String>,
}

#[derive(Debug, Clone)]
pub enum HeadEntry {
    Expr(String),
    Expand(HeadExpand),
    Attrs(BTreeMap<String, String>),
}

impl<'de> serde::Deserialize<'de> for HeadEntry {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        use serde::de::Error;
        let v = toml::Value::deserialize(d)?;
        match v {
            toml::Value::String(s) => Ok(HeadEntry::Expr(s)),
            toml::Value::Table(t) if t.contains_key("from") || t.contains_key("where") => {
                HeadExpand::deserialize(toml::Value::Table(t))
                    .map(HeadEntry::Expand)
                    .map_err(D::Error::custom)
            }
            toml::Value::Table(t) => BTreeMap::<String, String>::deserialize(toml::Value::Table(t))
                .map(HeadEntry::Attrs)
                .map_err(D::Error::custom),
            other => Err(D::Error::custom(format!(
                "a head entry is an expression string or a table, not {}",
                other.type_str()
            ))),
        }
    }
}

impl HeadEntry {
    pub fn as_expr(&self) -> Option<&str> {
        match self {
            HeadEntry::Expr(s) => Some(s.as_str()),
            HeadEntry::Expand(_) | HeadEntry::Attrs(_) => None,
        }
    }
}

impl PartialEq<&str> for HeadEntry {
    fn eq(&self, other: &&str) -> bool {
        self.as_expr() == Some(*other)
    }
}

impl PartialEq<str> for HeadEntry {
    fn eq(&self, other: &str) -> bool {
        self.as_expr() == Some(other)
    }
}

impl PartialEq<String> for HeadEntry {
    fn eq(&self, other: &String) -> bool {
        self.as_expr() == Some(other.as_str())
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct HeadExpand {
    pub from: Option<String>,
    #[serde(rename = "where")]
    pub filter: Option<String>,
    #[serde(default)]
    pub require: bool,
    #[serde(flatten)]
    pub attrs: BTreeMap<String, String>,
}

impl Shaped for HeadEntry {
    fn shape() -> Shape {
        Shape::TableAtom
    }
}

#[derive(Debug, Clone)]
pub enum JsonLdValue {
    Expr(String),
    Object(BTreeMap<String, JsonLdValue>),
}

impl<'de> serde::Deserialize<'de> for JsonLdValue {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let v = toml::Value::deserialize(d)?;
        jsonld_from_toml(v).map_err(serde::de::Error::custom)
    }
}

fn jsonld_from_toml(v: toml::Value) -> Result<JsonLdValue, String> {
    match v {
        toml::Value::String(s) => Ok(JsonLdValue::Expr(s)),
        toml::Value::Table(t) => {
            let mut out = BTreeMap::new();
            for (k, v) in t {
                out.insert(k, jsonld_from_toml(v)?);
            }
            Ok(JsonLdValue::Object(out))
        }
        other => Err(format!(
            "jsonld value must be a string expression or a table, got {}",
            other.type_str()
        )),
    }
}

impl Shaped for JsonLdValue {
    fn shape() -> Shape {
        Shape::TableAtom
    }
}

#[derive(Debug, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct HeadCfg {
    #[serde(default)]
    pub meta: BTreeMap<String, HeadEntry>,
    #[serde(default)]
    pub property: BTreeMap<String, HeadEntry>,
    #[serde(default)]
    pub link: BTreeMap<String, HeadEntry>,
    #[serde(default)]
    pub jsonld: BTreeMap<String, JsonLdValue>,
    #[serde(default)]
    pub include: Vec<String>,
}

#[derive(Debug, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct LinksCfg {
    #[serde(default)]
    pub policy: LinkPolicy,
}

#[derive(Debug, Deserialize, Default, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum LinkPolicy {
    Loose,
    #[default]
    Strict,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecordCfg {
    pub slug: Option<String>,
    pub name: Option<LocalizedStr>,
    pub intro: Option<LocalizedStr>,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(untagged)]
pub enum LocalizedStr {
    One(String),
    PerMember(BTreeMap<String, String>),
}

impl PartialEq<&str> for LocalizedStr {
    fn eq(&self, other: &&str) -> bool {
        matches!(self, LocalizedStr::One(s) if s == *other)
    }
}

impl PartialEq<str> for LocalizedStr {
    fn eq(&self, other: &str) -> bool {
        matches!(self, LocalizedStr::One(s) if s == other)
    }
}

impl PartialEq<String> for LocalizedStr {
    fn eq(&self, other: &String) -> bool {
        matches!(self, LocalizedStr::One(s) if s == other)
    }
}

pub(crate) fn parse_table_ref(s: &str) -> Option<(&str, &str)> {
    let rest = s.strip_prefix('@').filter(|r| !r.starts_with('@'))?;
    let (name, after) = rest.split_once('[')?;
    if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        return None;
    }
    let close = after.find(']')?;
    Some((name, &after[..close]))
}

pub(crate) fn normalize_table_index(index: &str) -> String {
    if !index.is_empty() && index.bytes().all(|b| b.is_ascii_digit()) {
        let trimmed = index.trim_start_matches('0');
        if trimmed.is_empty() {
            "0".into()
        } else {
            trimmed.into()
        }
    } else {
        index.to_string()
    }
}

pub(crate) fn table_ref_names(text: &str) -> Vec<&str> {
    let mut out = Vec::new();
    scan_table_refs(text, |seg| {
        if let TableRefSeg::Ref { name, .. } = seg {
            out.push(name);
        }
    });
    out
}

pub(crate) enum TableRefSeg<'a> {
    Text(&'a str),
    Ref { name: &'a str, index: &'a str },
}

pub(crate) fn scan_table_refs<'a>(text: &'a str, mut f: impl FnMut(TableRefSeg<'a>)) {
    let mut rest = text;
    while let Some(at) = rest.find('@') {
        f(TableRefSeg::Text(&rest[..at]));
        let after = &rest[at + 1..];
        if let Some(stripped) = after.strip_prefix('@') {
            f(TableRefSeg::Text("@"));
            rest = stripped;
            continue;
        }
        if let Some((name, index)) = parse_table_ref(&rest[at..]) {
            f(TableRefSeg::Ref { name, index });
            rest = &rest[at + 1 + name.len() + 1 + index.len() + 1..];
            continue;
        }
        f(TableRefSeg::Text("@"));
        rest = after;
    }
    f(TableRefSeg::Text(rest));
}

impl LocalizedStr {
    pub fn reference(&self) -> Option<&str> {
        match self {
            LocalizedStr::One(s) => s
                .strip_prefix('@')
                .filter(|rest| !rest.starts_with('@') && !rest.contains('[')),
            LocalizedStr::PerMember(_) => None,
        }
    }

    pub fn table_ref(&self) -> Option<(&str, &str)> {
        match self {
            LocalizedStr::One(s) => {
                let (name, index) = parse_table_ref(s)?;
                let span = 1 + name.len() + 1 + index.len() + 1;
                (span == s.len()).then_some((name, index))
            }
            LocalizedStr::PerMember(_) => None,
        }
    }

    pub fn table_names(&self) -> Vec<&str> {
        match self {
            LocalizedStr::One(s) if s.starts_with("@@") => Vec::new(),
            LocalizedStr::One(s) => table_ref_names(s),
            LocalizedStr::PerMember(m) => m.values().flat_map(|v| table_ref_names(v)).collect(),
        }
    }

    pub fn get<'a>(&'a self, member: &str, canonical: &str) -> &'a str {
        match self {
            LocalizedStr::One(s) => {
                if s.starts_with("@@") {
                    s.strip_prefix('@').unwrap_or(s)
                } else if s.starts_with('@') && s.contains('[') {
                    s
                } else {
                    s.strip_prefix('@').unwrap_or(s)
                }
            }
            LocalizedStr::PerMember(m) => m
                .get(member)
                .or_else(|| m.get(canonical))
                .map(String::as_str)
                .unwrap_or(""),
        }
    }
}

#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Site {
    pub url: String,
    #[serde(default)]
    pub baseurl: String,
    pub title: LocalizedStr,
    pub author: String,
    pub email: Option<String>,
    pub theme: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Collection {
    pub name: Option<String>,
    pub source: Option<String>,
    #[serde(default)]
    pub file: Vec<String>,
    pub order_by: Option<String>,
    #[serde(default)]
    pub rules: Vec<Rule>,
    pub trail: Option<String>,
    #[serde(default)]
    pub archives: BTreeMap<String, String>,
    #[serde(default)]
    pub relations: BTreeMap<String, RelationCfg>,
    #[serde(default)]
    pub schema: toml::Table,
    #[serde(skip)]
    pub inherited: bool,
}

impl Collection {
    pub fn is_objects(&self) -> bool {
        self.source.is_none()
    }

    pub fn is_tree(&self) -> bool {
        self.source.as_deref() == Some(".")
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RelationCfg {
    pub from: Option<String>,
    #[serde(rename = "where")]
    pub filter: Option<String>,
    pub scope: Option<String>,
    pub rank: Option<String>,
    pub min_rank: Option<f64>,
    pub limit: Option<usize>,
    pub label: Option<LocalizedStr>,
}

#[derive(Debug, Deserialize)]
#[serde(try_from = "RawRule")]
pub struct Rule {
    pub pattern: String,
    pub route: Vec<String>,
    pub front_matter: Option<bool>,
    pub fields: BTreeMap<String, toml::Value>,
    pub only: Vec<String>,
    pub unless: Vec<String>,
    pub partial: bool,
    pub publish: Option<bool>,
    pub on_demand: Option<bool>,
    pub embed: Option<bool>,
    pub file: Vec<String>,
    pub defaults: BTreeMap<String, toml::Value>,
    pub inherited: bool,
}

impl Rule {
    pub fn active(&self, profile: Option<&str>) -> bool {
        let is = |names: &[String]| profile.is_some_and(|p| names.iter().any(|n| n == p));
        (self.only.is_empty() || is(&self.only)) && !is(&self.unless)
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
enum MatchDecl {
    Glob(String),
    Gates(MatchGates),
}

#[derive(Debug, Clone, Deserialize)]
struct MatchGates {
    #[serde(default)]
    pattern: Option<String>,
    #[serde(default)]
    front_matter: Option<bool>,
    #[serde(flatten)]
    fields: BTreeMap<String, toml::Value>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct RawRule {
    #[serde(rename = "match")]
    matcher: MatchDecl,
    #[serde(default, deserialize_with = "one_or_many_string")]
    route: Vec<String>,
    #[serde(default, deserialize_with = "one_or_many_string")]
    only: Vec<String>,
    #[serde(default, deserialize_with = "one_or_many_string")]
    unless: Vec<String>,
    #[serde(default)]
    partial: bool,
    #[serde(default)]
    publish: Option<bool>,
    #[serde(default)]
    on_demand: Option<bool>,
    #[serde(default)]
    embed: Option<bool>,
    #[serde(default)]
    file: Vec<String>,
    #[serde(default)]
    defaults: BTreeMap<String, toml::Value>,
}

impl std::convert::TryFrom<RawRule> for Rule {
    type Error = String;

    fn try_from(r: RawRule) -> Result<Rule, String> {
        let (pattern, front_matter, fields) = match r.matcher {
            MatchDecl::Glob(p) => (p, None, BTreeMap::new()),
            MatchDecl::Gates(g) => (
                g.pattern.unwrap_or_else(|| "**/*".to_string()),
                g.front_matter,
                g.fields,
            ),
        };
        let answers = [
            (!r.route.is_empty(), "route"),
            (r.embed == Some(true), "embed = true"),
            (r.publish == Some(false), "publish = false"),
        ];
        let given: Vec<&str> = answers
            .iter()
            .filter(|(on, _)| *on)
            .map(|(_, n)| *n)
            .collect();
        if r.partial && !given.is_empty() {
            return Err(format!(
                "rule `match = {pattern:?}`: partial = true, but {} answers the \
                 address question. A partial only contributes defaults. Drop \
                 `partial`, or drop the answer.",
                given.join(" and ")
            ));
        }
        if !r.partial && given.is_empty() {
            return Err(format!(
                "rule `match = {pattern:?}` answers no address question. Give it a \
                 `route`, `embed = true`, or `publish = false`, or mark it \
                 `partial = true` if it only contributes defaults."
            ));
        }
        if given.len() > 1 {
            return Err(format!(
                "rule `match = {pattern:?}`: {} both answer, and the address \
                 question has one answer per rule.",
                given.join(" and ")
            ));
        }
        if r.publish == Some(true) {
            return Err(format!(
                "rule `match = {pattern:?}`: publish = true is the default. Only \
                 `publish = false` is declared."
            ));
        }
        Ok(Rule {
            pattern,
            front_matter,
            fields,
            only: r.only,
            unless: r.unless,
            partial: r.partial,
            publish: r.publish,
            route: r.route,
            on_demand: r.on_demand,
            embed: r.embed,
            file: r.file,
            defaults: r.defaults,
            inherited: false,
        })
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Axis {
    pub values: Vec<String>,
    pub field: String,
}

impl Axis {
    pub fn canonical(&self) -> Option<&str> {
        self.values.first().map(String::as_str)
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum From {
    One(String),
    Union(Vec<String>),
}

impl From {
    pub fn single(&self) -> Option<&str> {
        match self {
            From::One(s) => Some(s.as_str()),
            From::Union(_) => None,
        }
    }

    pub fn names(&self) -> &[String] {
        match self {
            From::One(s) => std::slice::from_ref(s),
            From::Union(v) => v.as_slice(),
        }
    }

    pub fn display(&self) -> String {
        match self {
            From::One(s) => format!("{s:?}"),
            From::Union(v) => format!("{v:?}"),
        }
    }
}

fn one_or_many_string<'de, D>(d: D) -> std::result::Result<Vec<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum OneOrMany {
        One(String),
        Many(Vec<String>),
    }
    Ok(match OneOrMany::deserialize(d)? {
        OneOrMany::One(s) => vec![s],
        OneOrMany::Many(v) => v,
    })
}

#[derive(Debug, Deserialize)]
pub struct View {
    #[serde(default)]
    pub from: Option<From>,
    #[serde(rename = "where")]
    pub filter: Option<String>,
    pub order_by: Option<String>,
    pub group_by: Option<String>,
    pub paginate: Option<usize>,
    #[serde(rename = "path")]
    pub route: Option<String>,
    #[serde(default, rename = "paths")]
    pub routes: Vec<String>,
    pub layout: Option<String>,
    pub variant: Option<String>,
    pub first_child: Option<String>,
    pub next_sibling: Option<String>,
    pub depth: Option<usize>,
    #[serde(default, deserialize_with = "one_or_many_string")]
    pub axis: Vec<String>,
    pub theme: Option<String>,
    pub partition: Option<String>,
    pub shell: Option<String>,
    pub limit: Option<usize>,
    pub template: Option<String>,
    pub title: Option<LocalizedStr>,
    pub crumb: Option<LocalizedStr>,
    pub intro: Option<LocalizedStr>,
    pub content: Option<String>,
    pub default_content: Option<String>,
    #[serde(skip)]
    pub inherited: bool,
    #[serde(skip)]
    pub declared_query_only: bool,
    #[serde(skip)]
    pub filter_profile: Option<String>,
    #[serde(default)]
    pub fields: BTreeMap<String, Field>,
    #[serde(default, flatten)]
    pub route_fields: BTreeMap<String, toml::Value>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum Field {
    Expr(String),
    Value(toml::Value),
}

impl Field {
    pub fn as_expr(&self) -> Option<&str> {
        match self {
            Field::Expr(s) => Some(s.as_str()),
            Field::Value(_) => None,
        }
    }
}

impl View {
    pub fn is_query_only(&self) -> bool {
        self.route.is_none()
            && self.routes.is_empty()
            && self.layout.is_none()
            && self.template.is_none()
            && self.paginate.is_none()
            && self.limit.is_none()
            && self.group_by.is_none()
    }

    pub fn is_materialized(&self) -> bool {
        self.route.is_some() || !self.routes.is_empty()
    }

    pub fn route_templates(&self) -> Vec<&str> {
        if self.routes.is_empty() {
            self.route.iter().map(String::as_str).collect()
        } else {
            self.routes.iter().map(String::as_str).collect()
        }
    }

    pub fn reads_all_outputs(&self) -> bool {
        self.from.is_none()
    }
}

#[derive(Debug)]
pub struct Query {
    pub base: Vec<String>,
    pub filters: Vec<String>,
    pub order_by: Option<String>,
    pub patched: Vec<String>,
}

impl Query {
    pub fn predicate(&self) -> Option<String> {
        match self.filters.len() {
            0 => None,
            1 => Some(self.filters[0].clone()),
            _ => Some(
                self.filters
                    .iter()
                    .map(|f| format!("({f})"))
                    .collect::<Vec<_>>()
                    .join(" && "),
            ),
        }
    }
}
