//! Authored config types, their merge shapes, and the base and profile merge.

use crate::config::effective::{collection_seg, index_seg, Prov, Trace};
use crate::markers::MarkerDef;
use crate::shape::{annotated, field, Law, Shape, Shaped};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// A site's config after the base merge and profile projection.
///
/// A test in crates/core/tests/base_config.rs reads this struct's source
/// text. Every `#[serde(default = "f")]` field here needs an
/// `engine_defaults()` entry and may not carry a serde rename.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Config {
    /// "default" merges the base config under this file. "none" is the only other value.
    #[serde(default = "default_extends")]
    pub extends: String,
    /// Content root, relative to the config file's directory.
    #[serde(default = "default_root")]
    pub root: PathBuf,
    /// What every walk skips.
    #[serde(default)]
    pub files: FilesCfg,
    /// Metadata providers. "git" is the only one.
    #[serde(default)]
    pub metadata: Vec<String>,
    pub site: Site,
    /// Keyed by name. Empty until the loader moves `declared_collections` here.
    #[serde(skip)]
    pub collections: BTreeMap<String, Collection>,
    #[serde(default, rename = "collections")]
    pub(crate) declared_collections: Vec<Collection>,
    /// Keyed by name. Empty until the loader moves `declared_views` here.
    #[serde(skip)]
    pub views: BTreeMap<String, View>,
    #[serde(default, rename = "views")]
    pub(crate) declared_views: BTreeMap<String, View>,
    /// Keyed by axis name. An axis is the alternative forms of a row.
    #[serde(default)]
    pub axes: BTreeMap<String, Axis>,
    /// Marker filename to the defaults it sets for its directory and below.
    #[serde(default)]
    pub markers: BTreeMap<String, MarkerDef>,
    #[serde(default)]
    pub html: HtmlCfg,
    /// File extension to media type. Rows and alternates read it by URL extension.
    #[serde(default)]
    pub media_types: BTreeMap<String, String>,
    #[serde(default)]
    pub schema: SchemaBag,
    #[serde(default)]
    pub widgets: BTreeMap<String, WidgetDef>,
    /// Script shells, keyed by the name a view's `shell` uses.
    #[serde(default)]
    pub shells: BTreeMap<String, ShellDef>,
    #[serde(default)]
    pub i18n: I18nCfg,
    #[serde(default)]
    pub embeds: EmbedsCfg,
    #[serde(default)]
    pub assets: AssetsCfg,
    /// `[records.<field>.<id>]`: display facts for one value of a grouped field.
    #[serde(default)]
    pub records: BTreeMap<String, BTreeMap<String, RecordCfg>>,
    /// `[profiles.<name>]`, each a partial config.
    #[serde(default)]
    pub profiles: BTreeMap<String, ProfileCfg>,
    /// The profile this config was projected through.
    #[serde(skip)]
    pub profile: Option<String>,
    #[serde(default)]
    pub links: LinksCfg,
    /// Directory of the config file.
    #[serde(skip)]
    pub dir: PathBuf,
    /// Canonical path of the config file. The walk skips it by identity.
    #[serde(skip)]
    pub config_file: PathBuf,
    /// The selected profile's `force` table, written onto every row and route at load.
    #[serde(skip)]
    pub forced: BTreeMap<String, toml::Value>,
}

/// One `[profiles.<name>]` body: a partial config plus `description` and
/// `force`. It stays a TOML table so `project` can merge it through
/// `Config::shape`.
#[derive(Debug, Deserialize, Default)]
#[serde(transparent)]
pub struct ProfileCfg {
    body: toml::Table,
}

/// `[profiles.<name>.force]`: field values written onto every row and route.
/// `split_profile` lifts it out before the overlay merges, so it is never a
/// config key.
pub(crate) const FORCE: &str = "force";

impl ProfileCfg {
    pub(crate) fn body(&self) -> &toml::Table {
        &self.body
    }
}

/// Splits a profile body into the config overlay and the `force` table.
/// `description` is dropped.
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

/// The base config compiled into the binary. It merges under every site
/// config unless the site writes `extends = "none"`.
pub(crate) const BASE: &str = include_str!("../../assets/base.toml");

/// Adding a field to `Config` fails to compile here. Add it to `shape()` and
/// to `PROJECTABLE` or `NOT_PROJECTABLE` as well. Nothing checks those at
/// compile time. The tests `the_shape_covers_the_config_surface` and
/// `the_fence_classifies_every_top_level_key` do.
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
        // Serde-skipped fields. No TOML key, so no law.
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

/// Config keys a profile may write. Every `Config` key is on exactly one of
/// this list and `NOT_PROJECTABLE`.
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
    // Read at build only, so a profile can pick the addressing mode.
    "assets",
];

/// Config keys a profile may not write, because they decide what loads. The
/// database is the same under every profile.
pub(crate) const NOT_PROJECTABLE: &[&str] = &[
    "collections",
    // Embed addresses are computed at load.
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

/// Refuses a profile body key that is no config key or names a
/// `NOT_PROJECTABLE` one. `noindex` and `url` get errors that say where the
/// key moved.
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
            // Site rules first: `apply_rules` takes the first matching rule.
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
            // Order matters for `dirs` only. The site's patterns are tried first.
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

/// A per-member map merges whole. Merging per member would build a string
/// neither file wrote.
impl Shaped for LocalizedStr {
    fn shape() -> Shape {
        Shape::TableAtom
    }
}

/// Types under a user-chosen name. The merge stops above them.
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

/// A key the shape does not name merges as an atom.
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

/// Values for the keys neither file wrote, printed by `--effective` with
/// `Prov::Default`. The base_config.rs test requires an entry for every
/// `#[serde(default = "f")]` field of `Config`.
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

/// Merges the profile's overlay over `merged` as the nearer writer.
/// Returns the projected table, the `force` table, and the names of the
/// views the overlay wrote. `from_toml_profile` marks those views with
/// `filter_profile`, so an error in a profile-written `where` names the
/// profile. An undeclared `dev` is the empty profile.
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

/// Records `prov` for a subtree that had no counterpart on the other side,
/// at the depth its law would stop.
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

/// Pairs base and site collections: by `source` when present, else by
/// `name`. Every spelling of the root source ("", ".", "./") is `source:.`.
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
        // Two sourceless collections differ only by their rules.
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
                // `i` past `paired` is an entry an earlier site element pushed.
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

/// Expands one `{a,b}` group, from the first `{` to the first `}`. A second
/// or nested group stays literal.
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

/// True when `s` names a template token. A brace group like `{md,html}`
/// scans as one token whose name holds a comma, so it counts as filename
/// alternation. A string that fails to scan returns true, and the render at
/// load reports the error.
pub(crate) fn is_templated(s: &str) -> bool {
    grackle_db::template::tokens(s).map_or(true, |t| t.iter().any(|tok| !tok.contains(',')))
}

fn default_true() -> bool {
    true
}

/// A script shell. `command` runs under `sh -c` in the site root with a
/// JSON payload on stdin, and its stdout is the artifact.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShellDef {
    pub command: String,
}

/// A widget tag. TOML is a bare template string or `{ template, head }`.
/// `template` is HTML with `{name}` holes filled from the tag's arguments.
/// A `{body}` hole makes the tag paired. `head` is emitted once per page that
/// uses the widget.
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

/// `[files]`: what the walk skips. The content walk, the declaration walk,
/// theme loading and the serve watcher all prune through it.
#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FilesCfg {
    /// Globs. An entry starting with `@` names an authority, and `@.gitignore` is the only one.
    #[serde(default)]
    pub exclude: Vec<String>,
    /// Globs that re-admit paths `exclude` removed.
    #[serde(default)]
    pub include: Vec<String>,
    /// Directory name patterns such as `{order}-{stem}`. Routes and schema scopes see the logical name.
    #[serde(default)]
    pub dirs: Vec<String>,
}

impl FilesCfg {
    /// The `exclude` globs, with `@` authorities left out.
    pub fn exclude_globs(&self) -> Vec<&str> {
        self.exclude
            .iter()
            .map(String::as_str)
            .filter(|e| !e.starts_with('@'))
            .collect()
    }

    /// True when `exclude` names `@.gitignore`.
    pub fn gitignore(&self) -> bool {
        self.exclude.iter().any(|e| e == "@.gitignore")
    }

    /// Refuses an unknown `@` authority, and any `@` entry in `include`.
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

/// `[embeds]`: the `/static/` addressing policy for rows no rule routes.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EmbedsCfg {
    /// With `false`, an embed-only row is a load error.
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// Globs that narrow the policy. Empty admits every embed-only row.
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

/// `[assets]`: how compiled stylesheets are addressed.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AssetsCfg {
    /// "stable" or "hashed". grackle-core parses it at build. An unknown mode is a build error.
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
    /// Compiles `match`. Returns `None` when no pattern is declared, which admits
    /// every file. Globs are case-insensitive, like rule globs.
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

/// `[i18n]`: display strings keyed by pairing axis member.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct I18nCfg {
    /// Pairing axis name. Default "locale". Pairing is off until `[axes.<name>]` declares it.
    #[serde(default = "default_i18n_axis")]
    pub axis: Option<String>,
    /// Member to display name.
    #[serde(default)]
    pub names: BTreeMap<String, String>,
    /// Referenced as `@key`. A value may not itself be a reference.
    #[serde(default)]
    pub strings: BTreeMap<String, LocalizedStr>,
    /// Referenced as `@name[index]`. A site table replaces the inherited one whole.
    #[serde(default)]
    pub tables: BTreeMap<String, I18nTable>,
}

/// One `[i18n.tables.<name>]`, index to string.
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
    /// Display name of a member, or the member itself.
    pub fn name_of<'a>(&'a self, locale: &'a str) -> &'a str {
        self.names.get(locale).map(String::as_str).unwrap_or(locale)
    }

    /// The string for `key` in `member`, or "" when the key is missing.
    pub fn string<'a>(&'a self, key: &str, member: &str, canonical: &str) -> &'a str {
        self.strings
            .get(key)
            .map(|s| s.get(member, canonical))
            .unwrap_or("")
    }

    /// The entry for `index` in table `name`, or "" when either is missing.
    pub fn table<'a>(&'a self, name: &str, index: &str, member: &str, canonical: &str) -> &'a str {
        self.tables
            .get(name)
            .and_then(|t| t.get(index))
            .map(|s| s.get(member, canonical))
            .unwrap_or("")
    }

    /// Resolves one level of `@key`. Any other value comes back from `get`.
    pub fn text<'a>(&'a self, s: &'a LocalizedStr, member: &str, canonical: &str) -> &'a str {
        match s.reference() {
            Some(key) => self.string(key, member, canonical),
            None => s.get(member, canonical),
        }
    }
}

/// `[schema]`: field declarations, computed fields, and the search doc.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct SchemaBag {
    #[serde(default)]
    pub search: SearchSchema,
    /// `[schema.fields]`: computed columns every row carries. A view's `fields` add to them for its own rows.
    #[serde(default)]
    pub fields: BTreeMap<String, Field>,
    /// Every other `[schema]` key: `name = { type = "..." }`.
    #[serde(flatten)]
    pub decls: toml::Table,
}

/// `[schema.search]`. Each value is a text expression over the row. An
/// empty result indexes or stores nothing for that row. Index keys are
/// config identity only. Store keys reach the hit display.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SearchSchema {
    #[serde(default)]
    pub index: BTreeMap<String, IndexEntry>,
    #[serde(default)]
    pub store: BTreeMap<String, String>,
}

/// One indexed stream: `'expr'` or `{ text = 'expr', boost = N }`. The bare
/// form is boost 1. Validation refuses boost 0.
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

/// `[schema]` is two levels of table: `fields.<name>`, `search.<part>`, and
/// a declaration's own `<name>.type`. Merging one level in lets a site add a
/// computed field without dropping the base's.
impl Shaped for SchemaBag {
    fn shape() -> Shape {
        Shape::Map(Box::new(Shape::Map(Box::new(Shape::Atom))))
    }
}

/// `[html]`: head tables and root element attributes.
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

/// Attribute name to expression. An empty result omits the attribute.
#[derive(Debug, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct AttrCfg {
    #[serde(default)]
    pub attribute: BTreeMap<String, String>,
}

/// One head table entry. A string is an expression. A table with `from` or
/// `where` is an expand. Any other table is attribute expressions.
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

/// One tag per member of a pool.
#[derive(Debug, Clone, Deserialize)]
pub struct HeadExpand {
    /// `axis.<name>`. Exactly one of `from` and `where`.
    pub from: Option<String>,
    /// A predicate over materialized routes.
    #[serde(rename = "where")]
    pub filter: Option<String>,
    /// With `true`, an undeclared axis is a load error. With `false`, the pool
    /// is empty and the entry emits nothing, which lets the base entry inherit
    /// into axis-less sites.
    #[serde(default)]
    pub require: bool,
    /// Attribute expressions. `href` is required.
    #[serde(flatten)]
    pub attrs: BTreeMap<String, String>,
}

impl Shaped for HeadEntry {
    fn shape() -> Shape {
        Shape::TableAtom
    }
}

/// A JSON-LD leaf expression or nested object. An empty `@type` after evaluation omits the script.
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

/// `[html.head]`: the declared head tags.
#[derive(Debug, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct HeadCfg {
    /// `<meta name>`.
    #[serde(default)]
    pub meta: BTreeMap<String, HeadEntry>,
    /// `<meta property>`.
    #[serde(default)]
    pub property: BTreeMap<String, HeadEntry>,
    /// `<link rel>`.
    #[serde(default)]
    pub link: BTreeMap<String, HeadEntry>,
    /// `<script type="application/ld+json">`, nested tables as objects.
    #[serde(default)]
    pub jsonld: BTreeMap<String, JsonLdValue>,
    /// Verbatim HTML fragments written into the head on every page.
    #[serde(default)]
    pub include: Vec<String>,
}

/// `[links]`.
#[derive(Debug, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct LinksCfg {
    #[serde(default)]
    pub policy: LinkPolicy,
}

/// `strict` (default): a raw URL to routable content is a load error. `loose`: it passes.
#[derive(Debug, Deserialize, Default, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum LinkPolicy {
    Loose,
    #[default]
    Strict,
}

/// One `[records.<field>.<id>]`. `slug` is the archive URL segment and
/// `name` the display name. Both default to the id.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecordCfg {
    pub slug: Option<String>,
    pub name: Option<LocalizedStr>,
    pub intro: Option<LocalizedStr>,
}

/// A display string: bare, a per-member map, `@key` into `[i18n.strings]`,
/// or `@name[index]` into `[i18n.tables]`. `@@` is a literal `@`.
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

/// Parses `@name[index]` at the start of `s`. Text after `]` is ignored. `name` is `[A-Za-z0-9_]`.
pub fn parse_table_ref(s: &str) -> Option<(&str, &str)> {
    let rest = s.strip_prefix('@').filter(|r| !r.starts_with('@'))?;
    let (name, after) = rest.split_once('[')?;
    if name.is_empty() || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        return None;
    }
    let close = after.find(']')?;
    Some((name, &after[..close]))
}

/// Drops leading zeros from an all-digit index, so `{month:02}` finds table key `7`.
pub fn normalize_table_index(index: &str) -> String {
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

/// Every `@name[...]` table name in `text`. `@@` is skipped.
pub fn table_ref_names(text: &str) -> Vec<&str> {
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

/// Splits `text` into literal runs and `@name[index]` references. `@@` and
/// a `@` that opens no reference are literal `@`.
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
    /// The key of a `@key` reference.
    pub fn reference(&self) -> Option<&str> {
        match self {
            LocalizedStr::One(s) => s
                .strip_prefix('@')
                .filter(|rest| !rest.starts_with('@') && !rest.contains('[')),
            LocalizedStr::PerMember(_) => None,
        }
    }

    /// The `(name, index)` of a value that is exactly one `@name[index]`.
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

    /// Table names referenced anywhere in the value.
    pub fn table_names(&self) -> Vec<&str> {
        match self {
            LocalizedStr::One(s) if s.starts_with("@@") => Vec::new(),
            LocalizedStr::One(s) => table_ref_names(s),
            LocalizedStr::PerMember(m) => m.values().flat_map(|v| table_ref_names(v)).collect(),
        }
    }

    /// The text for `member`, else for `canonical`. A table reference comes
    /// back verbatim for the renderer. A `@key` reference comes back as the bare
    /// key. `I18nCfg::text` resolves it.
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

/// `[site]`.
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Site {
    /// Origin.
    pub url: String,
    /// Path prefix under the origin.
    #[serde(default)]
    pub baseurl: String,
    pub title: LocalizedStr,
    pub author: String,
    /// Feed author email. Omitted from the feed when absent.
    pub email: Option<String>,
    /// Default theme for every route.
    pub theme: Option<String>,
}

/// One `[[collections]]`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Collection {
    /// Required after the merge. A site entry that pairs with a base entry by `source` inherits the base's name.
    pub name: Option<String>,
    /// Absent: the extension picks rows anywhere in the tree. "." is the site root. Otherwise an owned subtree.
    pub source: Option<String>,
    /// Filename patterns for every rule that declares none.
    #[serde(default)]
    pub file: Vec<String>,
    /// Order for every view over this collection. A view's own `order_by` is nearer and wins.
    pub order_by: Option<String>,
    #[serde(default)]
    pub rules: Vec<Rule>,
    /// View whose grouped chain gives every row's breadcrumbs.
    pub trail: Option<String>,
    /// List field to the view that owns its archive routes.
    #[serde(default)]
    pub archives: BTreeMap<String, String>,
    #[serde(default)]
    pub relations: BTreeMap<String, RelationCfg>,
    /// Field declarations for this collection's rows, like `[schema]`.
    #[serde(default)]
    pub schema: toml::Table,
    /// True when no site entry has this collection's identity.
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

/// One `[collections.relations.<name>]`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RelationCfg {
    /// The pool. Absent means this collection.
    pub from: Option<String>,
    /// Predicate over `self` and `candidate`. Absent admits every candidate.
    #[serde(rename = "where")]
    pub filter: Option<String>,
    /// Glob over the row's path. Rows outside it carry no such relation.
    pub scope: Option<String>,
    /// Score or ordering expression.
    pub rank: Option<String>,
    /// Floor on the score. Needs a numeric `rank`.
    pub min_rank: Option<f64>,
    pub limit: Option<usize>,
    /// Heading. Defaults to the relation name.
    pub label: Option<LocalizedStr>,
}

/// One `[[collections.rules]]`, after the `match` checks in `TryFrom<RawRule>`.
#[derive(Debug, Deserialize)]
#[serde(try_from = "RawRule")]
pub struct Rule {
    /// The `match` glob. "**/*" when `match` gave selectors only.
    pub pattern: String,
    /// Route templates. A list lets the canonical axis member take the template that consumes fewer axes.
    pub route: Vec<String>,
    /// Gate on a front matter block being present.
    pub front_matter: Option<bool>,
    /// Equality selectors over authored facts. Rule defaults never feed a selector.
    pub fields: BTreeMap<String, toml::Value>,
    /// Profiles the rule is active under. Empty means all.
    pub only: Vec<String>,
    /// Profiles the rule is inert under.
    pub unless: Vec<String>,
    /// Contributes defaults and `file` without claiming the row.
    pub partial: bool,
    /// `Some(false)` claims the row and publishes it nowhere.
    pub publish: Option<bool>,
    /// The route is published only when something references the row.
    pub on_demand: Option<bool>,
    /// No route. The embed policy addresses the row under `/static/`.
    pub embed: Option<bool>,
    /// Filename patterns. Empty falls back to `Collection::file`.
    pub file: Vec<String>,
    /// Field defaults. Across matching rules, the first writer of a key wins.
    pub defaults: BTreeMap<String, toml::Value>,
    /// True when the rule comes from the base. Only site rules warn when dead.
    pub inherited: bool,
}

impl Rule {
    /// True under `profile`. With `None`, a rule with a non-empty `only` is inactive.
    pub fn active(&self, profile: Option<&str>) -> bool {
        let is = |names: &[String]| profile.is_some_and(|p| names.iter().any(|n| n == p));
        (self.only.is_empty() || is(&self.only)) && !is(&self.unless)
    }
}

/// `match`: a bare glob, or a table of `pattern`, `front_matter`, and field selectors.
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

/// One `[axes.<name>]`.
#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Axis {
    /// Members in order. The first is canonical.
    pub values: Vec<String>,
    /// The row field that holds the member.
    pub field: String,
}

impl Axis {
    /// The first value.
    pub fn canonical(&self) -> Option<&str> {
        self.values.first().map(String::as_str)
    }
}

/// A view's `from`: one name or a union of collection names.
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum From {
    One(String),
    Union(Vec<String>),
}

impl From {
    /// The name, or `None` for a union.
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

/// One `[views.<name>]`. Keys the struct does not name land in `route_fields`.
#[derive(Debug, Deserialize)]
pub struct View {
    /// Absent on a fold means every output.
    #[serde(default)]
    pub from: Option<From>,
    #[serde(rename = "where")]
    pub filter: Option<String>,
    pub order_by: Option<String>,
    pub group_by: Option<String>,
    pub paginate: Option<usize>,
    /// `path`.
    #[serde(rename = "path")]
    pub route: Option<String>,
    /// `paths`.
    #[serde(default, rename = "paths")]
    pub routes: Vec<String>,
    /// Theme layout name.
    pub layout: Option<String>,
    /// Theme fragment variant for the member face.
    pub variant: Option<String>,
    /// `layout = "tree"` only: edge expressions over `self`, `children`,
    /// `siblings` and `parent`. Absent uses URL containment.
    pub first_child: Option<String>,
    pub next_sibling: Option<String>,
    /// `layout = "tree"` only: levels emitted. 1 keeps the roots alone.
    pub depth: Option<usize>,
    /// Axes the view materializes across. Each must be consumed by a path.
    #[serde(default, deserialize_with = "one_or_many_string")]
    pub axis: Vec<String>,
    /// Theme spec for the view's routes. A route's own `theme` axis value wins over it.
    pub theme: Option<String>,
    /// "*" (default) materializes every pairing axis member. "default" materializes the canonical one.
    pub partition: Option<String>,
    /// Absent means "html".
    pub shell: Option<String>,
    pub limit: Option<usize>,
    /// Source path the view owns. The walk drops it.
    pub template: Option<String>,
    pub title: Option<LocalizedStr>,
    /// Breadcrumb label. Defaults to `title`.
    pub crumb: Option<LocalizedStr>,
    /// Landing text the theme arranges.
    pub intro: Option<LocalizedStr>,
    /// Source path of the row that is the landing body.
    pub content: Option<String>,
    /// Like `content` when the file exists and holds `{% view <name> %}`. A file
    /// that exists without the tag keeps the URL for itself, and the view's
    /// route is dropped. A missing file leaves a plain landing.
    pub default_content: Option<String>,
    /// True when the base declared the view. An inherited empty route does not materialize.
    #[serde(skip)]
    pub inherited: bool,
    /// True when the declaration had no path. Recorded before `default_content` can drop one.
    #[serde(skip)]
    pub declared_query_only: bool,
    /// Profile that wrote this view's `where`.
    #[serde(skip)]
    pub filter_profile: Option<String>,
    /// Computed columns. They flow along `from`.
    #[serde(default)]
    pub fields: BTreeMap<String, Field>,
    /// `[schema]` fields stamped on the view's routes, checked at validate.
    #[serde(default, flatten)]
    pub route_fields: BTreeMap<String, toml::Value>,
}

/// A computed field expression. Validation refuses a literal.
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
    /// True for a view `Config::query` can compose over without subdividing. A
    /// view with `layout` but no path is neither query-only nor materialized.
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

    /// `paths` when declared, else `path`. Empty for a view with neither.
    pub fn route_templates(&self) -> Vec<&str> {
        if self.routes.is_empty() {
            self.route.iter().map(String::as_str).collect()
        } else {
            self.routes.iter().map(String::as_str).collect()
        }
    }

    /// True for a fold with no `from`.
    pub fn reads_all_outputs(&self) -> bool {
        self.from.is_none()
    }
}

/// A flattened `from` chain.
#[derive(Debug)]
pub struct Query {
    /// Collections ranged over. Empty means every output.
    pub base: Vec<String>,
    /// Every `where` along the chain, farthest first. All must hold.
    pub filters: Vec<String>,
    /// Nearest `order_by` along the chain, else the base collection's.
    pub order_by: Option<String>,
    /// Notes naming the profile that replaced a `where`, for error text.
    pub patched: Vec<String>,
}

impl Query {
    /// The filters joined with `&&`, or `None` when there are none.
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
