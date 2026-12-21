use anyhow::{Context, Result};

use grackle_markup::util::encode_url;
use grackle_model::Row;
use grackle_source::config::Config;
use std::fmt::Write as _;

use grackle_model::{Alternate, Tag};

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

#[derive(Debug, Default)]
pub struct Head {
    pub title: String,
    pub meta: Vec<MetaItem>,
    pub jsonld: Option<String>,
    pub alternates: Vec<Alternate>,
    pub injected: Vec<String>,
}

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

#[derive(Clone, Copy)]
pub struct Site<'a> {
    pub url: &'a str,
    pub baseurl: &'a str,
    pub title: &'a str,
    pub author: &'a str,
    pub email: Option<&'a str>,
    pub icon: &'a str,
}

impl<'a> Site<'a> {
    pub fn with_title(self, title: &'a str) -> Self {
        Self { title, ..self }
    }

    pub fn base(&self) -> String {
        format!("{}{}", self.url.trim_end_matches('/'), self.baseurl)
    }

    pub fn absolute(&self, path: &str) -> String {
        if path.contains("://") {
            return path.to_string();
        }
        let base = self.base();
        format!("{base}/{}", encode_url(path.trim_start_matches('/')))
    }
}

#[derive(Debug, Default)]
pub struct Metas {
    pub tags: Vec<Decl>,
    pub jsonld: std::collections::BTreeMap<String, JsonLdNode>,
}

#[derive(Debug)]
#[allow(clippy::large_enum_variant)]
pub enum JsonLdNode {
    Expr(grackle_db::filter::Text),
    Object(std::collections::BTreeMap<String, JsonLdNode>),
}

#[derive(Debug, Default)]
pub struct HtmlAttrs {
    pub html: Vec<(String, grackle_db::filter::Text)>,
    pub body: Vec<(String, grackle_db::filter::Text)>,
}

#[derive(Debug)]
#[allow(clippy::large_enum_variant)]
pub enum Decl {
    Single {
        tag: Tag,
        key: String,
        expr: grackle_db::filter::Text,
    },
    Attrs {
        tag: Tag,
        key: String,
        attrs: Vec<(String, grackle_db::filter::Text)>,
    },
    Expand {
        tag: Tag,
        key: String,
        pool: ExpandPool,
        require: bool,
        attrs: Vec<(String, grackle_db::filter::Text)>,
    },
}

#[derive(Debug)]
#[allow(clippy::large_enum_variant)]
pub enum ExpandPool {
    Axis(String),
    Where(grackle_db::filter::Filter),
}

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

struct HeadRow<'a, R: grackle_db::filter::Row + ?Sized> {
    row: &'a R,
    site: &'a Site<'a>,
    title: &'a str,
    url: &'a str,
}

impl<R: grackle_db::filter::Row + ?Sized> HeadRow<'_, R> {
    fn own_field(&self, name: &str) -> Option<grackle_db::filter::Value> {
        use grackle_db::filter::Value as V;
        Some(match name {
            "site.url" => V::Str(self.site.base()),
            "site.title" => V::Str(self.site.title.to_string()),
            "site.author" => V::Str(self.site.author.to_string()),
            "site.icon" => V::Str(self.site.icon.to_string()),
            "title" => V::Str(self.title.to_string()),
            "url" => V::Str(self.site.absolute(self.url)),
            _ => return None,
        })
    }
}

impl<R: grackle_db::filter::Row + ?Sized> grackle_db::filter::Row for HeadRow<'_, R> {
    fn field(&self, name: &str) -> grackle_db::filter::Value {
        self.own_field(name).unwrap_or_else(|| self.row.field(name))
    }
}

struct AttrRow<'a, R: grackle_db::filter::Row + ?Sized> {
    head: HeadRow<'a, R>,
    cfg: &'a Config,
}

impl<R: grackle_db::filter::Row + ?Sized> grackle_db::filter::Row for AttrRow<'_, R> {
    fn field(&self, name: &str) -> grackle_db::filter::Value {
        use grackle_db::filter::Value as V;
        if let Some(v) = self.head.own_field(name) {
            return v;
        }
        let v = self.head.row.field(name);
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
            if pairing_field == Some(name) {
                return V::Str(self.cfg.pairing_member(self.head.row));
            }
        }
        v
    }
}

fn head_env(declared: &grackle_db::filter::Schema) -> grackle_db::filter::Schema {
    let mut s = grackle_model::row_schema();
    for (k, t) in declared {
        s.insert(k, *t);
    }
    for n in ["site.url", "site.title", "site.author", "site.icon"] {
        s.insert(n, grackle_db::filter::Type::Str);
    }
    s
}

pub fn compile_metas(cfg: &Config, declared: &grackle_db::filter::Schema) -> Result<Metas> {
    use grackle_source::config::HeadEntry;
    let env = head_env(declared);
    let route_env = grackle_model::route_schema(declared);
    let mut tags = Vec::new();
    let h = &cfg.html.head;
    let tables = [
        (Tag::Meta, &h.meta),
        (Tag::Property, &h.property),
        (Tag::Link, &h.link),
    ];
    for (tag, table) in tables {
        let whose = table_name(tag);
        for (key, entry) in table {
            match entry {
                HeadEntry::Expr(src) => {
                    let expr = grackle_db::filter::Text::parse(src, &env)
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
                            anyhow::ensure!(
                                !exp.require || cfg.axes.contains_key(axis),
                                "{whose} {key}: require = true but no [axes.{axis}] \
                                 is declared — declare the axis or drop require"
                            );
                            ExpandPool::Axis(axis.to_string())
                        }
                        (None, Some(src)) => ExpandPool::Where(
                            grackle_db::filter::Filter::parse(src, &route_env)
                                .with_context(|| format!("{whose} {key}.where"))?,
                        ),
                    };
                    let mut attrs = Vec::new();
                    for (attr, src) in &exp.attrs {
                        let expr = grackle_db::filter::Text::parse(src, &env)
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
                    let mut attrs = Vec::new();
                    for (attr, src) in map {
                        let expr = grackle_db::filter::Text::parse(src, &env)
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
    map: &std::collections::BTreeMap<String, grackle_source::config::JsonLdValue>,
    env: &grackle_db::filter::Schema,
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
    val: &grackle_source::config::JsonLdValue,
    env: &grackle_db::filter::Schema,
    whose: &str,
) -> Result<JsonLdNode> {
    use grackle_source::config::JsonLdValue;
    match val {
        JsonLdValue::Expr(src) => {
            let expr =
                grackle_db::filter::Text::parse(src, env).with_context(|| whose.to_string())?;
            Ok(JsonLdNode::Expr(expr))
        }
        JsonLdValue::Object(map) => Ok(JsonLdNode::Object(compile_jsonld_map(map, env, whose)?)),
    }
}

pub fn compile_attrs(cfg: &Config, declared: &grackle_db::filter::Schema) -> Result<HtmlAttrs> {
    let env = head_env(declared);
    let compile = |whose: &str, table: &std::collections::BTreeMap<String, String>| {
        table
            .iter()
            .map(|(key, src)| {
                let expr = grackle_db::filter::Text::parse(src, &env)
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

pub fn eval_attrs(
    attrs: &[(String, grackle_db::filter::Text)],
    cfg: &Config,
    row: &(impl grackle_db::filter::Row + ?Sized),
    site: &Site,
    title: &str,
    url: &str,
) -> Vec<(String, String)> {
    let env = AttrRow {
        head: HeadRow {
            row,
            site,
            title,
            url,
        },
        cfg,
    };
    attrs
        .iter()
        .filter_map(|(key, expr)| {
            let v = expr.eval(&env);
            (!v.is_empty()).then(|| (key.clone(), v))
        })
        .collect()
}

pub fn eval_metas(
    metas: &Metas,
    row: &impl grackle_db::filter::Row,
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

pub(crate) fn eval_jsonld(
    metas: &Metas,
    row: &impl grackle_db::filter::Row,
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
    env: &impl grackle_db::filter::Row,
) -> Option<serde_json::Map<String, serde_json::Value>> {
    let mut out = serde_json::Map::new();
    for (key, node) in map {
        if let Some(v) = eval_jsonld_node(node, env) {
            out.insert(key.clone(), v);
        }
    }
    (!out.is_empty()).then_some(out)
}

fn eval_jsonld_node(
    node: &JsonLdNode,
    env: &impl grackle_db::filter::Row,
) -> Option<serde_json::Value> {
    match node {
        JsonLdNode::Expr(expr) => {
            let s = expr.eval(env);
            (!s.is_empty()).then_some(serde_json::Value::String(s))
        }
        JsonLdNode::Object(map) => eval_jsonld_object(map, env).map(serde_json::Value::Object),
    }
}

pub fn eval_expands<'a>(
    metas: &Metas,
    site: &Site,
    title: &str,
    cfg: &grackle_source::config::Config,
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

pub fn eval_fold_expands<'a>(
    metas: &Metas,
    site: &Site,
    title: &str,
    mut pool_for: impl FnMut(
        &grackle_db::filter::Filter,
    ) -> Vec<(&'a dyn grackle_db::filter::Row, &'a str)>,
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

pub struct ExpandMember<'a> {
    pub row: &'a dyn grackle_db::filter::Row,
    pub url: &'a str,
    pub member: String,
}

struct MemberRow<'a> {
    inner: &'a dyn grackle_db::filter::Row,
    field: &'a str,
    member: &'a str,
}

impl grackle_db::filter::Row for MemberRow<'_> {
    fn field(&self, name: &str) -> grackle_db::filter::Value {
        if name == self.field {
            return grackle_db::filter::Value::Str(self.member.to_owned());
        }
        self.inner.field(name)
    }
}

pub fn head_for(
    title: &str,
    url: &str,
    site: &Site,
    metas: &Metas,
    row: &impl grackle_db::filter::Row,
) -> Head {
    Head {
        title: title.to_string(),
        meta: eval_metas(metas, row, site, title, url),
        jsonld: eval_jsonld(metas, row, site, title, url),
        ..Default::default()
    }
}

pub fn head_for_post(p: &Row, site: &Site, metas: &Metas) -> Head {
    head_for(
        p.title.as_deref().unwrap_or_default(),
        &p.url,
        site,
        metas,
        p,
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Theme {
    Default,
    Light,
}

pub(crate) fn root_shell(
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
    let html_a = attr_pairs(html_attrs);
    let body_a = attr_pairs(body_attrs);
    format!(
        "<!doctype html>\n<html data-kind=\"root\"{html_a}{sub}{prof}{ax}>\n<head>{head}</head>\n<body{body_a}>\n{}\n</body>\n</html>\n",
        body.trim_end()
    )
}

pub(crate) fn light_head(head: &Head) -> String {
    format!(
        "\n\t<title>{}</title>{}\n\t<meta charset=\"utf-8\">\n",
        esc(&head.title),
        meta_tags(head.meta.iter().filter(|m| m.tag == Tag::Meta))
    )
}

fn attr_pairs(attrs: &[(String, String)]) -> String {
    attrs
        .iter()
        .map(|(k, v)| format!(" {}=\"{}\"", esc(k), esc(v)))
        .collect()
}

fn meta_tags<'a>(items: impl IntoIterator<Item = &'a MetaItem>) -> String {
    let mut out = String::new();
    for m in items {
        let extras = attr_pairs(&m.attrs);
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

pub fn head_html(head: &Head, css: &str, include: &[String]) -> String {
    let mut h = String::with_capacity(2048);
    let _ = write!(h, "\n\t<title>{}</title>", esc(&head.title));
    h.push_str(&meta_tags(&head.meta));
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

pub fn xmlschema(d: chrono::NaiveDate) -> String {
    format!("{}T00:00:00+00:00", d.format("%Y-%m-%d"))
}

#[cfg(test)]
mod meta_test;
