//! The computed `<head>` and the outer document shell.
//!
//! `compile_metas` and `compile_attrs` parse `[html.head.*]` and
//! `[html.html|body.attribute]` once per build. The `eval_*` functions run
//! them per page into a [`Head`] and attribute lists. `head_html`,
//! `light_head` and `root_shell` serialize the result. Fold serializations
//! (atom, sitemap, search) are in [`crate::shells`].

use anyhow::{Context, Result};

use crate::config::Config;
use crate::model::Row;
use std::fmt::Write as _;

pub use grackle_model::{Alternate, Tag};

/// Escapes `&`, `<`, `>` and `"` for HTML text and double-quoted attributes.
///
/// `'` passes through unchanged. Only put the result in double-quoted
/// attributes.
pub fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            _ => o.push(c),
        }
    }
    o
}

/// One page's evaluated `<head>`. `head_for` fills `meta` and `jsonld`. The
/// caller fills `alternates` and `injected`.
#[derive(Debug, Default)]
pub struct Head {
    pub title: String,
    /// Evaluated tags. Empty values were dropped at evaluation.
    pub meta: Vec<MetaItem>,
    /// The JSON-LD object as one line of JSON.
    pub jsonld: Option<String>,
    /// Other forms of this page: locale twins from the axis expands, and the
    /// row's other axis members.
    pub alternates: Vec<Alternate>,
    /// Head fragments of the widgets the body used, written verbatim.
    pub injected: Vec<String>,
}

/// One evaluated head tag. `key` is the `name`, `property` or `rel` by `tag`.
/// `value` is `content`, or `href` for a link. `attrs` are the extra
/// attributes of a table entry.
#[derive(Debug, Clone)]
pub struct MetaItem {
    pub tag: Tag,
    pub key: String,
    pub value: String,
    pub attrs: Vec<(String, String)>,
}

impl MetaItem {
    fn simple(tag: Tag, key: String, value: String) -> Self {
        Self {
            tag,
            key,
            value,
            attrs: Vec::new(),
        }
    }
}

/// The site-wide values head expressions read as `site.*`.
#[derive(Clone, Copy)]
pub struct Site<'a> {
    /// `[site] url`.
    pub url: &'a str,
    /// `[site] baseurl`. Must be empty or start with `/`, since `base` joins
    /// it with no separator.
    pub baseurl: &'a str,
    /// The display title, already resolved for the page's pairing member.
    pub title: &'a str,
    /// `[site] author`.
    pub author: &'a str,
    /// `[site] email`. Only the Atom feed reads it.
    pub email: Option<&'a str>,
    /// The favicon URL with `baseurl`, or empty when the site has none. An
    /// empty value drops every tag that reads it.
    pub icon: &'a str,
}

impl<'a> Site<'a> {
    /// This site with `title` replaced.
    pub fn with_title(self, title: &'a str) -> Self {
        Self { title, ..self }
    }

    /// `url` without its trailing slash, then `baseurl`. The prefix `absolute`
    /// puts before a route path.
    pub fn base(&self) -> String {
        format!("{}{}", self.url.trim_end_matches('/'), self.baseurl)
    }

    /// The absolute URL of a route path: `base()` and `path` joined by a single
    /// slash.
    ///
    /// A `path` that already carries a scheme is returned unchanged, so a
    /// second application cannot double the prefix. Pass route paths only.
    /// Asset URLs (`site.icon`, thumbnails) already carry `baseurl`.
    pub fn absolute(&self, path: &str) -> String {
        if path.contains("://") {
            return path.to_string();
        }
        let base = self.base();
        format!("{base}/{}", path.trim_start_matches('/'))
    }
}

/// The compiled `[html.head.*]` tables.
#[derive(Debug, Default)]
pub struct Metas {
    /// In table order meta, property, link, and key order within a table.
    pub tags: Vec<Decl>,
    /// Compiled `[html.head.jsonld]`. Empty emits no script.
    pub jsonld: std::collections::BTreeMap<String, JsonLdNode>,
}

/// One node of the compiled JSON-LD tree.
#[derive(Debug)]
#[allow(clippy::large_enum_variant)] // `Text` is the CEL payload. Boxing costs a hop on every node.
pub enum JsonLdNode {
    Expr(crate::filter::Text),
    Object(std::collections::BTreeMap<String, JsonLdNode>),
}

/// Compiled `[html.html.attribute]` and `[html.body.attribute]`.
#[derive(Debug, Default)]
pub struct HtmlAttrs {
    pub html: Vec<(String, crate::filter::Text)>,
    pub body: Vec<(String, crate::filter::Text)>,
}

/// One declared head tag.
#[derive(Debug)]
#[allow(clippy::large_enum_variant)] // `Text` is the CEL payload. Boxing costs a hop on every tag.
pub enum Decl {
    /// `key = 'expr'`.
    Single {
        tag: Tag,
        key: String,
        expr: crate::filter::Text,
    },
    /// `key = { href = 'expr', sizes = 'expr' }`.
    Attrs {
        tag: Tag,
        key: String,
        attrs: Vec<(String, crate::filter::Text)>,
    },
    /// `key = { from | where, attr = 'expr' }`: one tag per pool member.
    /// `eval_metas` skips these. Axis pools go through `eval_expands`, `where`
    /// pools through `eval_fold_expands`.
    Expand {
        tag: Tag,
        key: String,
        pool: ExpandPool,
        /// If true, an axis pool must name a declared axis at compile, and a
        /// `where` pool must match a route once routes exist (checked in
        /// prepass).
        require: bool,
        attrs: Vec<(String, crate::filter::Text)>,
    },
}

/// Where an expand draws its members from.
#[derive(Debug)]
#[allow(clippy::large_enum_variant)] // `Filter` is the compiled payload. Boxing costs a hop per expand.
pub enum ExpandPool {
    /// `from = "axis.<name>"`, the name without the prefix. An undeclared axis
    /// is an empty pool, so the base config's hreflang entry inherits into a
    /// site with no locale axis.
    Axis(String),
    /// `where = "<predicate>"` over the route schema. Members are the matching
    /// routes in route order.
    Where(crate::filter::Filter),
}

/// The TOML heading of a tag's table, for error messages.
pub fn table_name(tag: Tag) -> &'static str {
    match tag {
        Tag::Meta => "[html.head.meta]",
        Tag::Property => "[html.head.property]",
        Tag::Link => "[html.head.link]",
    }
}

fn primary_attr(tag: Tag) -> &'static str {
    match tag {
        Tag::Link => "href",
        Tag::Meta | Tag::Property => "content",
    }
}

/// The row a head expression evaluates against: the row's own fields plus
/// `site.*`, `title` and `url`.
///
/// `url` is absolute, since canonical, og:url and hreflang need it. The row's
/// own `url` field is site-relative, and `relative(url)` recovers it. `title`
/// and `url` come from the caller because a listing has no title column.
struct HeadRow<'a, R: crate::filter::Row + ?Sized> {
    row: &'a R,
    site: &'a Site<'a>,
    title: &'a str,
    url: &'a str,
}

impl<R: crate::filter::Row + ?Sized> crate::filter::Row for HeadRow<'_, R> {
    fn field(&self, name: &str) -> crate::filter::Value {
        use crate::filter::Value as V;
        match name {
            "site.url" => V::Str(self.site.base()),
            "site.title" => V::Str(self.site.title.to_string()),
            "site.author" => V::Str(self.site.author.to_string()),
            "site.icon" => V::Str(self.site.icon.to_string()),
            "title" => V::Str(self.title.to_string()),
            "url" => V::Str(self.site.absolute(self.url)),
            other => self.row.field(other),
        }
    }
}

/// [`HeadRow`]'s bindings for `[html.*.attribute]`, plus one fill: if the
/// row's pairing-axis field is empty, it reads as `cfg.pairing_member(row)`.
/// The base config's `lang = 'locale'` then names the canonical member on a
/// row that never stamped one.
struct AttrRow<'a, R: crate::filter::Row + ?Sized> {
    row: &'a R,
    cfg: &'a Config,
    site: &'a Site<'a>,
    title: &'a str,
    url: &'a str,
}

impl<R: crate::filter::Row + ?Sized> crate::filter::Row for AttrRow<'_, R> {
    fn field(&self, name: &str) -> crate::filter::Value {
        use crate::filter::Value as V;
        match name {
            "site.url" => V::Str(self.site.base()),
            "site.title" => V::Str(self.site.title.to_string()),
            "site.author" => V::Str(self.site.author.to_string()),
            "site.icon" => V::Str(self.site.icon.to_string()),
            "title" => V::Str(self.title.to_string()),
            "url" => V::Str(self.site.absolute(self.url)),
            other => {
                let v = self.row.field(other);
                let empty = match &v {
                    V::Null => true,
                    V::Str(s) if s.is_empty() => true,
                    _ => false,
                };
                if empty {
                    let pairing_field = self
                        .cfg
                        .pairing_axis()
                        .map(|(_, a)| a.field.as_str())
                        .or(self.cfg.i18n.axis.as_deref());
                    if pairing_field == Some(other) {
                        return V::Str(self.cfg.pairing_member(self.row));
                    }
                }
                v
            }
        }
    }
}

/// The `site.*` names, so head expressions type-check.
fn with_site(mut s: crate::filter::Schema) -> crate::filter::Schema {
    for n in ["site.url", "site.title", "site.author", "site.icon"] {
        s.insert(n, crate::filter::Type::Str);
    }
    s
}

/// Parses `[html.head.meta|property|link|jsonld]` against the row schema,
/// `declared` and `site.*`. Errors name the table and key.
///
/// An expand needs an `href` expression and exactly one of `from` or `where`.
/// A table entry needs its primary attribute. `where` predicates are typed
/// against the route schema, since the pool is routes.
pub fn compile_metas(cfg: &Config, declared: &crate::filter::Schema) -> Result<Metas> {
    use crate::config::HeadEntry;
    let mut env = grackle_model::row_schema();
    for (k, t) in declared {
        env.insert(k, *t);
    }
    let env = with_site(env);
    let route_env = grackle_model::route_schema(declared);
    let mut tags = Vec::new();
    let h = &cfg.html.head;
    let tables = [
        (Tag::Meta, "[html.head.meta]", &h.meta),
        (Tag::Property, "[html.head.property]", &h.property),
        (Tag::Link, "[html.head.link]", &h.link),
    ];
    for (tag, whose, table) in tables {
        for (key, entry) in table {
            match entry {
                HeadEntry::Expr(src) => {
                    let expr = crate::filter::Text::parse(src, &env)
                        .with_context(|| format!("{whose} {key}"))?;
                    tags.push(Decl::Single {
                        tag,
                        key: key.clone(),
                        expr,
                    });
                }
                HeadEntry::Expand(exp) => {
                    anyhow::ensure!(
                        !exp.attrs.is_empty(),
                        "{whose} {key}: an expand needs at least one attribute \
                         expression (e.g. href)"
                    );
                    anyhow::ensure!(
                        exp.attrs.contains_key("href"),
                        "{whose} {key}: an expand needs an href expression"
                    );
                    let pool = match (&exp.from, &exp.filter) {
                        (Some(_), Some(_)) => anyhow::bail!(
                            "{whose} {key}: an expand pools by `from` or by \
                             `where`, not both — `from` is relational to the \
                             page, `where` selects materialized routes."
                        ),
                        (None, None) => anyhow::bail!(
                            "{whose} {key}: an expand needs a pool — \
                             `from = \"axis.<name>\"` or `where = \"<predicate>\"`."
                        ),
                        (Some(from), None) => {
                            let Some(axis) = from.strip_prefix("axis.") else {
                                anyhow::bail!(
                                    "{whose} {key}: from = {from:?} — a named \
                                     pool is spelled `axis.<name>`; a pool of \
                                     routes is a `where = \"<predicate>\"` \
                                     (e.g. `shell == 'atom'`)."
                                );
                            };
                            // An undeclared axis is an empty pool at eval. `require` makes
                            // it a refusal here.
                            anyhow::ensure!(
                                !exp.require || cfg.axes.contains_key(axis),
                                "{whose} {key}: require = true but no [axes.{axis}] \
                                 is declared — declare the axis or drop require"
                            );
                            ExpandPool::Axis(axis.to_string())
                        }
                        (None, Some(src)) => ExpandPool::Where(
                            crate::filter::Filter::parse(src, &route_env)
                                .with_context(|| format!("{whose} {key}.where"))?,
                        ),
                    };
                    let mut attrs = Vec::new();
                    for (attr, src) in &exp.attrs {
                        let expr = crate::filter::Text::parse(src, &env)
                            .with_context(|| format!("{whose} {key}.{attr}"))?;
                        attrs.push((attr.clone(), expr));
                    }
                    tags.push(Decl::Expand {
                        tag,
                        key: key.clone(),
                        pool,
                        require: exp.require,
                        attrs,
                    });
                }
                HeadEntry::Attrs(map) => {
                    let primary = primary_attr(tag);
                    anyhow::ensure!(
                        map.contains_key(primary),
                        "{whose} {key}: a table entry needs a {primary} expression"
                    );
                    anyhow::ensure!(
                        !map.is_empty(),
                        "{whose} {key}: a table entry needs at least one attribute"
                    );
                    let mut attrs = Vec::new();
                    for (attr, src) in map {
                        let expr = crate::filter::Text::parse(src, &env)
                            .with_context(|| format!("{whose} {key}.{attr}"))?;
                        attrs.push((attr.clone(), expr));
                    }
                    tags.push(Decl::Attrs {
                        tag,
                        key: key.clone(),
                        attrs,
                    });
                }
            }
        }
    }
    let jsonld = compile_jsonld_map(&h.jsonld, &env, "[html.head.jsonld]")?;
    Ok(Metas { tags, jsonld })
}

fn compile_jsonld_map(
    map: &std::collections::BTreeMap<String, crate::config::JsonLdValue>,
    env: &crate::filter::Schema,
    whose: &str,
) -> Result<std::collections::BTreeMap<String, JsonLdNode>> {
    let mut out = std::collections::BTreeMap::new();
    for (key, val) in map {
        let path = format!("{whose}.{key}");
        out.insert(key.clone(), compile_jsonld_value(val, env, &path)?);
    }
    Ok(out)
}

fn compile_jsonld_value(
    val: &crate::config::JsonLdValue,
    env: &crate::filter::Schema,
    whose: &str,
) -> Result<JsonLdNode> {
    use crate::config::JsonLdValue;
    match val {
        JsonLdValue::Expr(src) => {
            let expr = crate::filter::Text::parse(src, env).with_context(|| whose.to_string())?;
            Ok(JsonLdNode::Expr(expr))
        }
        JsonLdValue::Object(map) => Ok(JsonLdNode::Object(compile_jsonld_map(map, env, whose)?)),
    }
}

/// Parses `[html.html.attribute]` and `[html.body.attribute]` against the
/// same schema as `compile_metas`.
pub fn compile_attrs(cfg: &Config, declared: &crate::filter::Schema) -> Result<HtmlAttrs> {
    let mut env = grackle_model::row_schema();
    for (k, t) in declared {
        env.insert(k, *t);
    }
    let env = with_site(env);
    let compile = |whose: &str, table: &std::collections::BTreeMap<String, String>| {
        table
            .iter()
            .map(|(key, src)| {
                let expr = crate::filter::Text::parse(src, &env)
                    .with_context(|| format!("{whose} {key}"))?;
                Ok((key.clone(), expr))
            })
            .collect::<Result<Vec<_>>>()
    };
    Ok(HtmlAttrs {
        html: compile("[html.html.attribute]", &cfg.html.html.attribute)?,
        body: compile("[html.body.attribute]", &cfg.html.body.attribute)?,
    })
}

/// Evaluates `attrs` for one page. An attribute whose expression is empty is
/// omitted.
pub fn eval_attrs(
    attrs: &[(String, crate::filter::Text)],
    cfg: &Config,
    row: &(impl crate::filter::Row + ?Sized),
    site: &Site,
    title: &str,
    url: &str,
) -> Vec<(String, String)> {
    let env = AttrRow {
        row,
        cfg,
        site,
        title,
        url,
    };
    attrs
        .iter()
        .filter_map(|(key, expr)| {
            let v = expr.eval(&env);
            (!v.is_empty()).then(|| (key.clone(), v))
        })
        .collect()
}

/// Evaluates the single and table entries for one page. An empty value, or an
/// empty primary attribute, omits the tag. Expand entries are skipped here.
pub fn eval_metas(
    metas: &Metas,
    row: &impl crate::filter::Row,
    site: &Site,
    title: &str,
    url: &str,
) -> Vec<MetaItem> {
    let env = HeadRow {
        row,
        site,
        title,
        url,
    };
    metas
        .tags
        .iter()
        .filter_map(|d| match d {
            Decl::Single { tag, key, expr } => {
                let v = expr.eval(&env);
                (!v.is_empty()).then(|| MetaItem::simple(*tag, key.clone(), v))
            }
            Decl::Attrs { tag, key, attrs } => {
                let primary = primary_attr(*tag);
                let mut value = String::new();
                let mut extra = Vec::new();
                for (attr, expr) in attrs {
                    let v = expr.eval(&env);
                    if v.is_empty() {
                        continue;
                    }
                    if attr == primary {
                        value = v;
                    } else {
                        extra.push((attr.clone(), v));
                    }
                }
                (!value.is_empty()).then(|| MetaItem {
                    tag: *tag,
                    key: key.clone(),
                    value,
                    attrs: extra,
                })
            }
            Decl::Expand { .. } => None,
        })
        .collect()
}

/// Evaluates `[html.head.jsonld]` for one page into one line of JSON.
///
/// If the top-level `@type` evaluates empty, this returns `None`, which is how
/// the base config switches the block off for undated rows. Empty leaves and
/// objects left empty are omitted.
pub fn eval_jsonld(
    metas: &Metas,
    row: &impl crate::filter::Row,
    site: &Site,
    title: &str,
    url: &str,
) -> Option<String> {
    if metas.jsonld.is_empty() {
        return None;
    }
    let env = HeadRow {
        row,
        site,
        title,
        url,
    };
    let obj = eval_jsonld_object(&metas.jsonld, &env)?;
    let ty = obj.get("@type").and_then(|v| v.as_str()).unwrap_or("");
    if ty.is_empty() {
        return None;
    }
    Some(serde_json::Value::Object(obj).to_string())
}

fn eval_jsonld_object(
    map: &std::collections::BTreeMap<String, JsonLdNode>,
    env: &impl crate::filter::Row,
) -> Option<serde_json::Map<String, serde_json::Value>> {
    let mut out = serde_json::Map::new();
    for (key, node) in map {
        if let Some(v) = eval_jsonld_node(node, env) {
            out.insert(key.clone(), v);
        }
    }
    (!out.is_empty()).then_some(out)
}

fn eval_jsonld_node(node: &JsonLdNode, env: &impl crate::filter::Row) -> Option<serde_json::Value> {
    match node {
        JsonLdNode::Expr(expr) => {
            let s = expr.eval(env);
            (!s.is_empty()).then_some(serde_json::Value::String(s))
        }
        JsonLdNode::Object(map) => eval_jsonld_object(map, env).map(serde_json::Value::Object),
    }
}

/// Evaluates the axis-pool expands into one [`Alternate`] per member.
/// `pool_for` receives the axis name.
///
/// Only `href`, `hreflang` and `type` are read, since [`Alternate`] has no
/// other fields. A pool of fewer than two members yields nothing, because the
/// one member is the page itself. An undeclared axis yields nothing.
pub fn eval_expands<'a>(
    metas: &Metas,
    site: &Site,
    title: &str,
    cfg: &crate::config::Config,
    mut pool_for: impl FnMut(&str) -> Vec<ExpandMember<'a>>,
) -> Vec<Alternate> {
    let mut out = Vec::new();
    for d in &metas.tags {
        let Decl::Expand { pool, attrs, .. } = d else {
            continue;
        };
        let ExpandPool::Axis(axis_name) = pool else {
            continue;
        };
        let Some(axis) = cfg.axes.get(axis_name.as_str()) else {
            continue;
        };
        let field = axis.field.as_str();
        let members = pool_for(axis_name);
        if members.len() < 2 {
            continue;
        }
        for m in &members {
            let row = MemberRow {
                inner: m.row,
                field,
                member: m.member.as_str(),
            };
            let env = HeadRow {
                row: &row,
                site,
                title,
                url: m.url,
            };
            let mut href = String::new();
            let mut hreflang = None;
            let mut media_type = None;
            for (attr, expr) in attrs {
                let v = expr.eval(&env);
                if v.is_empty() {
                    continue;
                }
                match attr.as_str() {
                    "href" => href = v,
                    "hreflang" => hreflang = Some(v),
                    "type" => media_type = Some(v),
                    _ => {}
                }
            }
            if href.is_empty() {
                continue;
            }
            out.push(Alternate {
                href,
                hreflang,
                media_type,
            });
        }
    }
    out
}

/// Evaluates the `where`-pool expands into one [`MetaItem`] per route
/// `pool_for` returns.
///
/// On a link entry a `rel` expression replaces the declared key. A `rel` that
/// evaluates empty drops the tag, unlike other empty attributes, which are
/// omitted. `require` is checked in prepass once routes exist.
pub fn eval_fold_expands<'a>(
    metas: &Metas,
    site: &Site,
    title: &str,
    mut pool_for: impl FnMut(&crate::filter::Filter) -> Vec<(&'a dyn crate::filter::Row, &'a str)>,
) -> Vec<MetaItem> {
    let mut out = Vec::new();
    for d in &metas.tags {
        let Decl::Expand {
            tag,
            key,
            pool,
            attrs,
            ..
        } = d
        else {
            continue;
        };
        let ExpandPool::Where(filter) = pool else {
            continue;
        };
        let primary = primary_attr(*tag);
        for (row, url) in pool_for(filter) {
            let env = HeadRow {
                row,
                site,
                title,
                url,
            };
            let mut rel = None;
            let mut value = String::new();
            let mut extra = Vec::new();
            for (attr, expr) in attrs {
                let v = expr.eval(&env);
                if *tag == Tag::Link && attr == "rel" {
                    rel = Some(v);
                } else if v.is_empty() {
                    continue;
                } else if attr == primary {
                    value = v;
                } else {
                    extra.push((attr.clone(), v));
                }
            }
            if value.is_empty() {
                continue;
            }
            let key = match rel {
                Some(r) if r.is_empty() => continue,
                Some(r) => r,
                None => key.clone(),
            };
            out.push(MetaItem {
                tag: *tag,
                key,
                value,
                attrs: extra,
            });
        }
    }
    out
}

/// One axis pool member: its row, the URL to link, and the member value.
pub struct ExpandMember<'a> {
    pub row: &'a dyn crate::filter::Row,
    pub url: &'a str,
    /// The axis member value. The row's field may be empty on the canonical
    /// member, so the pool carries it.
    pub member: String,
}

/// `inner` with the axis field answering `member`, so `hreflang = 'locale'`
/// reads the member value on a row that left the field empty.
struct MemberRow<'a> {
    inner: &'a dyn crate::filter::Row,
    field: &'a str,
    member: &'a str,
}

impl crate::filter::Row for MemberRow<'_> {
    fn field(&self, name: &str) -> crate::filter::Value {
        if name == self.field {
            return crate::filter::Value::Str(self.member.to_owned());
        }
        self.inner.field(name)
    }
}

impl Head {
    fn empty(title: String) -> Head {
        Head {
            title,
            meta: Vec::new(),
            jsonld: None,
            alternates: Vec::new(),
            injected: Vec::new(),
        }
    }
}

/// A head holding only `title`.
pub fn head_simple(title: &str, _url: &str, _site: &Site) -> Head {
    Head::empty(title.to_string())
}

/// A head with `meta` and `jsonld` evaluated for `row`. `alternates` and
/// `injected` are left for the caller.
pub fn head_for(
    title: &str,
    url: &str,
    site: &Site,
    metas: &Metas,
    row: &impl crate::filter::Row,
) -> Head {
    let mut head = head_simple(title, url, site);
    head.meta = eval_metas(metas, row, site, title, url);
    head.jsonld = eval_jsonld(metas, row, site, title, url);
    head
}

/// [`head_for`] with the post's own title and URL. A post without a title
/// gets an empty one.
pub fn head_for_post(p: &Row, site: &Site, metas: &Metas) -> Head {
    head_for(
        p.title.as_deref().unwrap_or_default(),
        &p.url,
        site,
        metas,
        p,
    )
}

/// The document shell a route renders through. `Light` is
/// `shell = "light_html"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Theme {
    Default,
    Light,
}

/// The outer document: doctype, `<html data-kind="root">` with its
/// attributes, `head`, and `body` inside `<body>`. Themes supply chrome inside
/// the body. The skeleton is the engine's.
pub fn root_shell(
    head: &str,
    html_attrs: &[(String, String)],
    body_attrs: &[(String, String)],
    subtheme: Option<&str>,
    profile: Option<&str>,
    axis: &[grackle_model::AxisMember],
    body: &str,
) -> String {
    let sub = subtheme
        .map(|s| format!(" data-subtheme=\"{}\"", esc(s)))
        .unwrap_or_default();
    let prof = profile
        .map(|p| format!(" data-profile=\"{}\"", esc(p)))
        .unwrap_or_default();
    // Each axis member becomes a `data-axis-<name>` attribute, for selectors,
    // and a `--axis-<name>` custom property, which inherits. The property
    // value is a CSS string, written with `&quot;` because it sits inside a
    // double-quoted `style` attribute. The engine and the bundled themes read
    // neither.
    let ax = {
        let mut attrs = String::new();
        let mut styles = String::new();
        for a in axis {
            let name = esc(&a
                .axis
                .replace(|c: char| !c.is_alphanumeric() && c != '-', "-"));
            let value = esc(&a.value);
            let _ = write!(attrs, " data-axis-{name}=\"{value}\"");
            if !styles.is_empty() {
                styles.push(';');
            }
            let _ = write!(styles, "--axis-{name}:&quot;{value}&quot;");
        }
        if styles.is_empty() {
            attrs
        } else {
            format!("{attrs} style=\"{styles}\"")
        }
    };
    let declared = |attrs: &[(String, String)]| -> String {
        attrs
            .iter()
            .map(|(k, v)| format!(" {}=\"{}\"", esc(k), esc(v)))
            .collect()
    };
    let html_a = declared(html_attrs);
    let body_a = declared(body_attrs);
    format!(
        "<!doctype html>\n<html data-kind=\"root\"{html_a}{sub}{prof}{ax}>\n<head>{head}</head>\n<body{body_a}>\n{}\n</body>\n</html>\n",
        body.trim_end()
    )
}

/// The head for `light_html` routes: the title, the `Tag::Meta` items, and
/// the charset. Property and link items, JSON-LD, alternates, widget heads,
/// `[html.head.include]` and the stylesheet are all absent.
pub fn light_head(head: &Head) -> String {
    let kept = Head {
        meta: head
            .meta
            .iter()
            .filter(|m| m.tag == Tag::Meta)
            .cloned()
            .collect(),
        ..Head::empty(head.title.clone())
    };
    format!(
        "\n\t<title>{}</title>{}\n\t<meta charset=\"utf-8\">\n",
        esc(&head.title),
        meta_tags(&kept)
    )
}

fn meta_tags(head: &Head) -> String {
    let mut out = String::new();
    for m in &head.meta {
        let extras = m
            .attrs
            .iter()
            .map(|(k, v)| format!(" {}=\"{}\"", esc(k), esc(v)))
            .collect::<String>();
        let _ = match m.tag {
            Tag::Meta => write!(
                out,
                "\n\t<meta name=\"{}\" content=\"{}\"{extras}>",
                esc(&m.key),
                esc(&m.value),
            ),
            Tag::Property => write!(
                out,
                "\n\t<meta property=\"{}\" content=\"{}\"{extras}>",
                esc(&m.key),
                esc(&m.value),
            ),
            Tag::Link => write!(
                out,
                "\n\t<link rel=\"{}\" href=\"{}\"{extras}>",
                esc(&m.key),
                esc(&m.value),
            ),
        };
    }
    out
}

/// Serializes `head` in this order: title, meta tags, `include`
/// (`[html.head.include]`), alternates, JSON-LD, `injected`, charset, the
/// `css` stylesheet link. Fragments and `css` are written as given.
pub fn head_html(head: &Head, css: &str, include: &[String]) -> String {
    let mut h = String::with_capacity(2048);
    let _ = write!(h, "\n\t<title>{}</title>", esc(&head.title));
    h.push_str(&meta_tags(head));
    for frag in include {
        let _ = write!(h, "\n\t{frag}");
    }
    for a in &head.alternates {
        h.push_str("\n\t<link rel=\"alternate\"");
        if let Some(lang) = &a.hreflang {
            let _ = write!(h, " hreflang=\"{}\"", esc(lang));
        }
        if let Some(t) = &a.media_type {
            let _ = write!(h, " type=\"{}\"", esc(t));
        }
        let _ = write!(h, " href=\"{}\">", esc(&a.href));
    }
    if let Some(j) = &head.jsonld {
        let _ = write!(
            h,
            "\n\t<script type=\"application/ld+json\">\n\t{j}\n\t</script>"
        );
    }
    for frag in &head.injected {
        let _ = write!(h, "\n\t{frag}");
    }
    h.push_str("\n\t<meta charset=\"utf-8\">");
    let _ = write!(
        h,
        "\n\t<link href='{css}' rel='stylesheet' type='text/css'>"
    );
    h.push('\n');
    h
}

/// `d` at midnight UTC in the form Atom and sitemap timestamps take:
/// `2026-06-25T00:00:00+00:00`.
pub fn xmlschema(d: chrono::NaiveDate) -> String {
    format!("{}T00:00:00+00:00", d.format("%Y-%m-%d"))
}

#[cfg(test)]
mod meta_tests {
    use super::*;
    use crate::config::Config;

    fn cfg(meta: &str) -> Config {
        Config::from_toml(&format!(
            "extends = \"none\"\n[site]\nurl = \"u\"\ntitle = \"t\"\nauthor = \"a\"\n\
             [html.head.meta]\n{meta}"
        ))
        .expect("config parses")
    }

    fn declared() -> crate::filter::Schema {
        let mut s = crate::filter::Schema::new();
        s.insert("noindex", crate::filter::Type::Bool);
        s.insert("shell", crate::filter::Type::Str);
        s
    }

    fn row(noindex: bool) -> grackle_model::Row {
        let mut r = grackle_model::Row::default();
        if noindex {
            r.fields
                .insert("noindex".into(), crate::filter::Value::Bool(true));
        }
        r
    }

    fn site() -> Site<'static> {
        Site {
            url: "https://e.com",
            baseurl: "",
            title: "T",
            author: "Ada",
            email: None,
            icon: "",
        }
    }

    fn eval(m: &Metas, r: &grackle_model::Row) -> Vec<MetaItem> {
        eval_metas(m, r, &site(), "Hello", "/u/")
    }

    fn pairs(items: &[MetaItem]) -> Vec<(Tag, String, String)> {
        items
            .iter()
            .map(|m| (m.tag, m.key.clone(), m.value.clone()))
            .collect()
    }

    #[test]
    fn absolute_joins_once_and_passes_absolutes_through() {
        let s = Site {
            url: "https://e.com/",
            baseurl: "/sub",
            ..site()
        };
        assert_eq!(s.absolute("/a/"), "https://e.com/sub/a/");
        assert_eq!(s.absolute("/"), "https://e.com/sub/");
        assert_eq!(s.absolute(&s.absolute("/a/")), "https://e.com/sub/a/");
        assert_eq!(site().absolute("/a/"), "https://e.com/a/");
        assert_eq!(site().base(), "https://e.com");
    }

    #[test]
    fn a_declared_meta_is_emitted_only_when_its_expression_says_so() {
        let c = cfg("robots = 'noindex ? \"noindex,follow\" : \"\"'\n");
        let m = compile_metas(&c, &declared()).unwrap();

        assert_eq!(
            pairs(&eval(&m, &row(true))),
            vec![(
                Tag::Meta,
                "robots".to_string(),
                "noindex,follow".to_string()
            )]
        );
        assert!(eval(&m, &row(false)).is_empty());
    }

    #[test]
    fn the_environment_carries_the_head_and_the_site() {
        let c = Config::from_toml(
            "extends = \"none\"\n[site]\nurl = \"u\"\ntitle = \"t\"\nauthor = \"a\"\n\
             [html.head.property]\n\"og:title\" = 'title'\n\"og:url\" = 'url'\n\
             [html.head.meta]\nauthor = 'site.author'\npath = 'relative(url)'\n",
        )
        .unwrap();
        let m = compile_metas(&c, &declared()).unwrap();
        let got: Vec<(String, String)> = eval(&m, &row(false))
            .into_iter()
            .map(|m| (m.key, m.value))
            .collect();
        assert!(
            got.contains(&("og:title".into(), "Hello".into())),
            "{got:?}"
        );
        assert!(
            got.contains(&("og:url".into(), "https://e.com/u/".into())),
            "`url` binds absolute: {got:?}"
        );
        assert!(
            got.contains(&("path".into(), "/u/".into())),
            "`relative(url)` recovers the path: {got:?}"
        );
        assert!(got.contains(&("author".into(), "Ada".into())), "{got:?}");
    }

    #[test]
    fn baseurl_rides_absolute_urls_exactly_once() {
        let c = Config::from_toml(
            "extends = \"none\"\n[site]\nurl = \"u\"\ntitle = \"t\"\nauthor = \"a\"\n\
             [html.head.link]\ncanonical = 'url'\n\
             [html.head.property]\n\"og:site\" = 'site.url + \"/\"'\n",
        )
        .unwrap();
        let m = compile_metas(&c, &declared()).unwrap();
        let site = Site {
            baseurl: "/sub",
            ..site()
        };
        let got: Vec<(String, String)> = eval_metas(&m, &row(false), &site, "Hello", "/u/")
            .into_iter()
            .map(|m| (m.key, m.value))
            .collect();
        assert!(
            got.contains(&("canonical".into(), "https://e.com/sub/u/".into())),
            "{got:?}"
        );
        assert!(
            got.contains(&("og:site".into(), "https://e.com/sub/".into())),
            "{got:?}"
        );
    }

    #[test]
    fn a_name_the_row_cannot_answer_emits_nothing() {
        let c = Config::from_toml(
            "extends = \"none\"\n[site]\nurl = \"u\"\ntitle = \"t\"\nauthor = \"a\"\n\
             [schema]\ndescription = { type = \"string\" }\n\
             [html.head.meta]\ndescription = 'description'\n",
        )
        .expect("config parses");
        let mut decl = declared();
        decl.insert("description", crate::filter::Type::Str);
        let m = compile_metas(&c, &decl).unwrap();
        assert!(eval(&m, &row(false)).is_empty());
    }

    #[test]
    fn an_undeclared_name_is_a_load_error_naming_its_table() {
        let c = cfg("x = 'nope'\n");
        let e = format!("{:#}", compile_metas(&c, &declared()).unwrap_err());
        assert!(e.contains("[html.head.meta] x"), "{e}");
        assert!(e.contains("unknown field `nope`"), "{e}");
    }

    #[test]
    fn an_expand_emits_one_alternate_per_pool_member() {
        let c = Config::from_toml(
            "extends = \"none\"\n[site]\nurl = \"u\"\ntitle = \"t\"\nauthor = \"a\"\n\
             [schema]\nlocale = { type = \"string\" }\n\
             [axes.locale]\nvalues = [\"en\", \"fr\"]\nfield = \"locale\"\n\
             [html.head.link]\nalternate = { from = \"axis.locale\", hreflang = 'locale', href = 'url' }\n",
        )
        .unwrap();
        let mut decl = declared();
        decl.insert("locale", crate::filter::Type::Str);
        let m = compile_metas(&c, &decl).unwrap();
        let mut en = grackle_model::Row::default();
        en.fields
            .insert("locale".into(), crate::filter::Value::Str("en".into()));
        en.url = "/a/".into();
        let mut fr = grackle_model::Row::default();
        fr.fields
            .insert("locale".into(), crate::filter::Value::Str("fr".into()));
        fr.url = "/fr/a/".into();
        let alts = eval_expands(&m, &site(), "T", &c, |_| {
            vec![
                ExpandMember {
                    row: &en,
                    url: "/a/",
                    member: "en".into(),
                },
                ExpandMember {
                    row: &fr,
                    url: "/fr/a/",
                    member: "fr".into(),
                },
            ]
        });
        let got: Vec<_> = alts
            .iter()
            .map(|a| (a.hreflang.clone(), a.href.clone()))
            .collect();
        assert_eq!(
            got,
            vec![
                (Some("en".into()), "https://e.com/a/".into()),
                (Some("fr".into()), "https://e.com/fr/a/".into()),
            ]
        );
        assert!(eval_expands(&m, &site(), "T", &c, |_| {
            vec![ExpandMember {
                row: &en,
                url: "/a/",
                member: "en".into(),
            }]
        })
        .is_empty());
    }

    #[test]
    fn a_fold_expand_emits_per_route_and_rel_frees_the_key() {
        let c = Config::from_toml(
            "extends = \"none\"\n[site]\nurl = \"u\"\ntitle = \"t\"\nauthor = \"a\"\n\
             [html.head.link]\n\
             feed = { where = \"shell == 'atom'\", rel = '\"alternate\"', type = '\"application/atom+xml\"', title = 'site.title', href = 'url' }\n",
        )
        .unwrap();
        let m = compile_metas(&c, &declared()).unwrap();
        let r = grackle_model::Row::default();
        let items = eval_fold_expands(&m, &site(), "Hello", |_filter| {
            vec![(&r as &dyn crate::filter::Row, "/atom.xml")]
        });
        assert_eq!(items.len(), 1, "{items:?}");
        assert_eq!(items[0].tag, Tag::Link);
        assert_eq!(items[0].key, "alternate", "rel beats the key");
        assert_eq!(items[0].value, "https://e.com/atom.xml");
        let attrs: std::collections::BTreeMap<_, _> = items[0].attrs.iter().cloned().collect();
        assert_eq!(attrs.get("title").map(String::as_str), Some("T"));
        assert_eq!(
            attrs.get("type").map(String::as_str),
            Some("application/atom+xml")
        );
        let both = eval_fold_expands(&m, &site(), "Hello", |_| {
            vec![
                (&r as &dyn crate::filter::Row, "/atom.xml"),
                (&r as &dyn crate::filter::Row, "/notes/atom.xml"),
            ]
        });
        assert_eq!(both.len(), 2, "{both:?}");
        assert!(eval_fold_expands(&m, &site(), "Hello", |_| vec![]).is_empty());
    }

    #[test]
    fn an_expand_pool_is_axis_or_where() {
        for (entry, expect) in [
            ("from = \"shell.atom\", ", "`where = \"<predicate>\"`"),
            (
                "from = \"posts\", ",
                "a named pool is spelled `axis.<name>`",
            ),
            ("from = \"axis.locale\", where = \"!noindex\", ", "not both"),
        ] {
            let c = Config::from_toml(&format!(
                "extends = \"none\"\n[site]\nurl = \"u\"\ntitle = \"t\"\nauthor = \"a\"\n\
                 [axes.locale]\nvalues = [\"en\"]\nfield = \"locale\"\n\
                 [html.head.link]\nfeed = {{ {entry}href = 'url' }}\n"
            ))
            .unwrap();
            let e = format!("{:#}", compile_metas(&c, &declared()).unwrap_err());
            assert!(e.contains("[html.head.link] feed"), "{e}");
            assert!(e.contains(expect), "{entry} -> {e}");
        }
    }

    #[test]
    fn require_on_an_undeclared_axis_refuses_at_load() {
        let head = "[html.head.link]\n\
             alternate = { from = \"axis.locale\", require = true, href = 'url' }\n";
        let c = Config::from_toml(&format!(
            "extends = \"none\"\n[site]\nurl = \"u\"\ntitle = \"t\"\nauthor = \"a\"\n{head}"
        ))
        .unwrap();
        let e = format!("{:#}", compile_metas(&c, &declared()).unwrap_err());
        assert!(e.contains("require = true"), "{e}");
        assert!(e.contains("[axes.locale]"), "{e}");

        let head = "[html.head.link]\n\
             alternate = { from = \"axis.locale\", href = 'url' }\n";
        let c = Config::from_toml(&format!(
            "extends = \"none\"\n[site]\nurl = \"u\"\ntitle = \"t\"\nauthor = \"a\"\n{head}"
        ))
        .unwrap();
        assert!(compile_metas(&c, &declared()).is_ok());
    }

    #[test]
    fn the_tags_escape_and_render_in_declaration_order() {
        let mut head = head_simple(
            "T",
            "/u/",
            &Site {
                url: "https://e.com",
                baseurl: "",
                title: "t",
                author: "a",
                email: None,
                icon: "",
            },
        );
        head.meta = vec![
            MetaItem::simple(Tag::Meta, "a".into(), "one".into()),
            MetaItem::simple(Tag::Property, "b".into(), "a \"quoted\" & escaped".into()),
            MetaItem::simple(Tag::Link, "canonical".into(), "https://e.com/".into()),
        ];
        let out = meta_tags(&head);
        assert!(out.contains("<meta name=\"a\" content=\"one\">"), "{out}");
        assert!(out.contains("<meta property=\"b\""), "{out}");
        assert!(out.contains("<link rel=\"canonical\" href="), "{out}");
        assert!(out.find("name=\"a\"") < out.find("property=\"b\""));
        assert!(out.contains("&quot;quoted&quot;"), "{out}");
        assert!(out.contains("&amp;"), "{out}");
    }

    #[test]
    fn a_link_table_carries_sizes_and_type() {
        let c = Config::from_toml(
            "extends = \"none\"\n[site]\nurl = \"u\"\ntitle = \"t\"\nauthor = \"a\"\n\
             [html.head.link]\n\
             \"apple-touch-icon\" = { href = 'site.icon', sizes = '\"180x180\"', type = '\"image/png\"' }\n",
        )
        .unwrap();
        let m = compile_metas(&c, &declared()).unwrap();
        let site = Site {
            url: "https://e.com",
            baseurl: "",
            title: "T",
            author: "Ada",
            email: None,
            icon: "/icon.png",
        };
        let items = eval_metas(&m, &row(false), &site, "Hello", "/u/");
        assert_eq!(items.len(), 1, "{items:?}");
        let item = &items[0];
        assert_eq!(item.tag, Tag::Link);
        assert_eq!(item.key, "apple-touch-icon");
        assert_eq!(item.value, "/icon.png");
        let attrs: std::collections::BTreeMap<_, _> = item.attrs.iter().cloned().collect();
        assert_eq!(attrs.get("sizes").map(String::as_str), Some("180x180"));
        assert_eq!(attrs.get("type").map(String::as_str), Some("image/png"));
        let out = meta_tags(&Head {
            meta: items,
            ..Head::empty("T".into())
        });
        assert!(
            out.contains("rel=\"apple-touch-icon\"")
                && out.contains("href=\"/icon.png\"")
                && out.contains("sizes=\"180x180\"")
                && out.contains("type=\"image/png\""),
            "{out}"
        );
    }

    #[test]
    fn head_include_is_emitted_verbatim_and_empty_adds_nothing() {
        let head = Head::empty("T".into());
        let frag = "<script async src=\"https://x/g.js?id=G-1\"></script>";
        let with = head_html(&head, "/c.css", std::slice::from_ref(&frag.to_string()));
        assert!(with.contains(frag), "{with}");
        assert!(!with.contains("&lt;script"), "{with}");
        let without = head_html(&head, "/c.css", &[]);
        assert_eq!(without, with.replace(&format!("\n\t{frag}"), ""));
    }

    #[test]
    fn jsonld_emits_only_when_type_is_non_empty() {
        let c = Config::from_toml(
            r#"extends = "none"
               [site]
               url = "https://e.com"
               title = "t"
               author = "a"
               [schema]
               date = { type = "date" }
               [html.head.jsonld]
               "@context" = '"https://schema.org"'
               "@type" = 'date ? "BlogPosting" : ""'
               headline = 'title'
               [html.head.jsonld.author]
               "@type" = '"Person"'
               name = 'site.author'
            "#,
        )
        .unwrap();
        let mut decl = crate::filter::Schema::new();
        decl.insert("date", crate::filter::Type::Str);
        let m = compile_metas(&c, &decl).unwrap();
        let mut dated = grackle_model::Row::default();
        dated.fields.insert(
            "date".into(),
            crate::filter::Value::Str("2026-01-02".into()),
        );
        let j = eval_jsonld(&m, &dated, &site(), "Hello", "/p/").unwrap();
        let v: serde_json::Value = serde_json::from_str(&j).unwrap();
        assert_eq!(v["@type"], "BlogPosting");
        assert_eq!(v["headline"], "Hello");
        assert_eq!(v["author"]["name"], "Ada");
        assert!(eval_jsonld(&m, &row(false), &site(), "Hello", "/p/").is_none());
    }
}
