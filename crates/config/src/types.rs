use crate::effective::{collection_seg, index_seg, Prov, Trace};
use crate::shape::{annotated, field, Law, Shape, Shaped};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

mod head;
mod localized;
mod merge;
mod query;

pub use head::*;
pub use localized::*;
pub(crate) use merge::*;
pub use query::*;

pub type Defaults = BTreeMap<String, toml::Value>;

#[derive(Debug, Deserialize)]
#[serde(transparent)]
pub struct MarkerDef(pub Defaults);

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

pub(crate) const BASE: &str = include_str!("../assets/base.toml");

#[allow(dead_code)]
fn list_config_fields(c: Config) {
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

pub fn is_templated(s: &str) -> bool {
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
