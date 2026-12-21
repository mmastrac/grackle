use anyhow::Context;
use grackle_model::Row;
use std::path::Path;

#[derive(Debug)]
pub enum Part {
    Text(String),
    Html(String),
    Stream(Vec<PartMap>),
    Map(PartMap),
    Flag(bool),
}

#[derive(Debug)]
pub struct PartMap {
    pub kind: &'static str,
    parts: Vec<(&'static str, Part)>,
    face: Option<String>,
    scope: String,
}

impl PartMap {
    pub fn new(kind: &'static str) -> Self {
        debug_assert!(schema(kind).is_some(), "unknown part-map kind `{kind}`");
        PartMap::new_unchecked(kind)
    }

    pub fn set_face(&mut self, name: String) {
        self.face = Some(name);
    }

    pub fn face(&self) -> Option<&str> {
        self.face.as_deref()
    }

    pub fn set_scope(&mut self, chain: String) {
        self.scope = chain;
    }

    pub fn scope(&self) -> &str {
        &self.scope
    }

    pub fn set(&mut self, name: &'static str, part: Part) {
        let ty = part_type(self.kind, name);
        debug_assert!(
            ty.is_some(),
            "part `{name}` is not in the `{}` schema",
            self.kind
        );
        debug_assert!(
            match (&part, ty) {
                (_, None) => true,
                (Part::Text(_), Some(PartType::Text | PartType::Url)) => true,
                (Part::Html(_), Some(PartType::Html)) => true,
                (Part::Stream(v), Some(PartType::Stream(k))) => v.iter().all(|m| m.kind == k),
                (Part::Map(m), Some(PartType::Map(k))) => m.kind == k,
                (Part::Flag(_), Some(PartType::Flag)) => true,
                _ => false,
            },
            "part `{name}` on `{}` does not match its declared type",
            self.kind
        );
        debug_assert!(
            self.parts.iter().all(|(n, _)| *n != name),
            "part `{name}` set twice on `{}`",
            self.kind
        );
        self.parts.push((name, part));
        if let Some(sch) = schema(self.kind) {
            self.parts
                .sort_by_key(|(n, _)| sch.iter().position(|(sn, _)| sn == n).unwrap_or(usize::MAX));
        }
    }

    fn new_unchecked(kind: &'static str) -> Self {
        PartMap {
            kind,
            parts: Vec::new(),
            face: None,
            scope: String::new(),
        }
    }

    fn push_unchecked(&mut self, name: &'static str, part: Part) {
        debug_assert!(
            self.parts.iter().all(|(n, _)| *n != name),
            "part `{name}` set twice on `{}`",
            self.kind
        );
        self.parts.push((name, part));
    }

    pub fn is_empty(&self) -> bool {
        self.parts.is_empty()
    }

    pub fn get(&self, name: &str) -> Option<&Part> {
        self.parts.iter().find(|(n, _)| *n == name).map(|(_, p)| p)
    }

    pub fn text(&self, name: &str) -> Option<&str> {
        match self.get(name) {
            Some(Part::Text(s)) => Some(s),
            _ => None,
        }
    }

    pub fn html(&self, name: &str) -> Option<&str> {
        match self.get(name) {
            Some(Part::Html(s)) => Some(s),
            _ => None,
        }
    }

    pub fn stream(&self, name: &str) -> &[PartMap] {
        match self.get(name) {
            Some(Part::Stream(v)) => v,
            _ => &[],
        }
    }

    pub fn map(&self, name: &str) -> Option<&PartMap> {
        match self.get(name) {
            Some(Part::Map(m)) => Some(m),
            _ => None,
        }
    }

    pub fn flag(&self, name: &str) -> bool {
        matches!(self.get(name), Some(Part::Flag(true)))
    }

    pub fn iter(&self) -> impl Iterator<Item = (&'static str, &Part)> {
        self.parts.iter().map(|(n, p)| (*n, p))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PartType {
    Text,
    Url,
    Html,
    Stream(&'static str),
    Map(&'static str),
    Flag,
}

impl PartType {
    pub fn spelling(&self) -> String {
        match self {
            PartType::Text => "text".into(),
            PartType::Url => "url".into(),
            PartType::Html => "html".into(),
            PartType::Flag => "flag".into(),
            PartType::Stream(k) => format!("stream:{k}"),
            PartType::Map(k) => format!("map:{k}"),
        }
    }
}

type KindSchemas = Vec<(String, Vec<(&'static str, PartType)>)>;
static SCHEMAS: std::sync::OnceLock<KindSchemas> = std::sync::OnceLock::new();

#[derive(Debug, Clone)]
pub struct Schemas {
    kinds: KindSchemas,
}

impl Schemas {
    pub fn engine_only() -> Schemas {
        Schemas {
            kinds: schemas().to_vec(),
        }
    }

    pub fn derive(
        fragments: &crate::binder::Fragments,
        fields: &[(String, grackle_source::schema::FieldType)],
    ) -> Schemas {
        let mut kinds: KindSchemas = Vec::new();

        for (kind, uses) in fragments.slot_uses() {
            let mut parts = Vec::new();
            for u in &uses {
                let ty = infer_part_type(u);
                let name: &'static str = Box::leak(u.part.clone().into_boxed_str());
                if parts.iter().any(|(n, _)| *n == name) {
                    continue;
                }
                parts.push((name, ty));
            }
            kinds.push((kind, parts));
        }

        for k in fragments.kinds() {
            if !kinds.iter().any(|(n, _)| n == k) {
                kinds.push((k.to_string(), Vec::new()));
            }
        }

        seed_furniture(&mut kinds);
        overlay_fields(&mut kinds, fields);
        Schemas { kinds }
    }

    pub fn extend_theme_dir(&self, theme_dir: &Path) -> anyhow::Result<Schemas> {
        let path = theme_dir.join(".schema.toml");
        if !path.is_file() {
            return Ok(self.clone());
        }
        let text = std::fs::read_to_string(&path)
            .with_context(|| format!("reading {}", path.display()))?;
        let table: toml::Table = text
            .parse()
            .with_context(|| format!("parsing {}", path.display()))?;
        let mut kinds = self.kinds.clone();
        let Some((_, parts)) = kinds.iter_mut().find(|(k, _)| k == "row") else {
            return Ok(Schemas { kinds });
        };
        for (name, val) in &table {
            let Some(part_ty) = field_value_as_part(val) else {
                continue;
            };
            match parts.iter().find(|(n, _)| n == name) {
                Some((_, prev)) if *prev != part_ty => anyhow::bail!(
                    "{}: part `row.{name}` is {:?}; a theme may not retype an engine part",
                    path.display(),
                    prev
                ),
                Some(_) => {}
                None => parts.push((Box::leak(name.clone().into_boxed_str()), part_ty)),
            }
        }
        Ok(Schemas { kinds })
    }

    pub fn get(&self, kind: &str) -> Option<&[(&'static str, PartType)]> {
        self.kinds
            .iter()
            .find(|(k, _)| k == kind)
            .map(|(_, p)| p.as_slice())
    }

    pub fn kind_names(&self) -> Vec<&str> {
        self.kinds.iter().map(|(k, _)| k.as_str()).collect()
    }
}

fn field_value_as_part(val: &toml::Value) -> Option<PartType> {
    let ty = val.get("type")?.as_str()?;
    field_type_as_part(ty)
}

fn field_type_as_part(ty: &str) -> Option<PartType> {
    Some(match ty {
        "string" | "int" | "date" => PartType::Text,
        "bool" => PartType::Flag,
        "image" => PartType::Url,
        "list" | "records" => PartType::Stream("item"),
        _ => return None,
    })
}

fn field_type_enum_as_part(ty: &grackle_source::schema::FieldType) -> PartType {
    use grackle_source::schema::FieldType as F;
    match ty {
        F::Str | F::Int | F::Date => PartType::Text,
        F::Bool => PartType::Flag,
        F::Image => PartType::Url,
        F::List | F::Records { .. } => PartType::Stream("item"),
    }
}

const HTML_SLOTS: &[&str] = &["content", "intro", "nav", "copyright"];
const MAP_SLOTS: &[&str] = &["pagination", "search", "scheme", "feed", "chrome"];

fn infer_part_type(u: &crate::binder::SlotUse) -> PartType {
    if let Some(target) = u.fragment.as_deref() {
        let child = target.split_once("--").map(|(k, _)| k).unwrap_or(target);
        let child: &'static str = Box::leak(child.to_string().into_boxed_str());
        if MAP_SLOTS.contains(&u.part.as_str()) {
            return PartType::Map(child);
        }
        return PartType::Stream(child);
    }
    if u.as_url_attr {
        return PartType::Url;
    }
    if HTML_SLOTS.contains(&u.part.as_str()) {
        return PartType::Html;
    }
    PartType::Text
}

fn seed_furniture(kinds: &mut KindSchemas) {
    ensure_kind(kinds, "item", &[("label", PartType::Text)]);
    ensure_kind(kinds, "raw", &[("content", PartType::Html)]);
    if let Some((_, parts)) = kinds.iter_mut().find(|(k, _)| k == "row") {
        for (name, ty) in [("tree", PartType::Flag), ("truncated", PartType::Flag)] {
            if !parts.iter().any(|(n, _)| *n == name) {
                parts.push((name, ty));
            }
        }
    }
    let widgets: &[(&'static str, PartType)] = &[
        ("axes", PartType::Stream("axis")),
        ("search", PartType::Map("search_button")),
        ("scheme", PartType::Map("scheme_button")),
        ("feed", PartType::Map("feed_link")),
    ];
    for kind in ["root", "chrome"] {
        if let Some((_, parts)) = kinds.iter_mut().find(|(k, _)| k == kind) {
            for (name, ty) in widgets {
                if !parts.iter().any(|(n, _)| n == name) {
                    parts.push((name, *ty));
                }
            }
        }
    }
}

fn ensure_kind(kinds: &mut KindSchemas, kind: &str, parts: &[(&'static str, PartType)]) {
    if kinds.iter().any(|(k, _)| k == kind) {
        return;
    }
    kinds.push((kind.to_string(), parts.to_vec()));
}

fn overlay_fields(kinds: &mut KindSchemas, fields: &[(String, grackle_source::schema::FieldType)]) {
    let Some((_, parts)) = kinds.iter_mut().find(|(k, _)| k == "row") else {
        return;
    };
    for (name, ty) in fields {
        let part_ty = field_type_enum_as_part(ty);
        let leaked: &'static str = Box::leak(name.clone().into_boxed_str());
        if parts.iter().any(|(n, _)| *n == leaked) {
            continue;
        }
        parts.push((leaked, part_ty));
    }
}

fn schemas() -> &'static KindSchemas {
    SCHEMAS.get_or_init(|| {
        let sources = crate::base::base_sources();
        let frags = crate::binder::Fragments::parse(sources).expect("base fragments must parse");
        Schemas::derive(&frags, &[]).kinds
    })
}

pub fn schema(kind: &str) -> Option<&'static [(&'static str, PartType)]> {
    schemas()
        .iter()
        .find(|(k, _)| k == kind)
        .map(|(_, parts)| parts.as_slice())
}

pub(crate) fn part_type(kind: &str, name: &str) -> Option<PartType> {
    schema(kind)?
        .iter()
        .find(|(n, _)| *n == name)
        .map(|(_, t)| *t)
}

pub fn scope_chain(rel: &std::path::Path) -> String {
    let mut out = String::new();
    let mut prefix = String::new();
    for c in rel.parent().into_iter().flat_map(|p| p.components()) {
        if !prefix.is_empty() {
            prefix.push('/');
        }
        prefix.push_str(&c.as_os_str().to_string_lossy());
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(&prefix);
    }
    out
}

pub fn canonical(m: &PartMap) -> String {
    let mut out = String::new();
    canonical_into(m, &mut out);
    out
}

fn canonical_into(m: &PartMap, out: &mut String) {
    use std::fmt::Write as _;
    let _ = write!(out, "<section data-kind=\"{}\"", m.kind);
    if !m.scope.is_empty() {
        let _ = write!(out, " data-scope=\"{}\"", crate::render::esc(&m.scope));
    }
    for (n, p) in m.iter() {
        if matches!(p, Part::Flag(true)) {
            let _ = write!(out, " data-{n}");
        }
    }
    out.push_str(">\n");
    for (n, p) in m.iter() {
        match p {
            Part::Text(v) => {
                if part_type(m.kind, n) == Some(PartType::Url) {
                    let href = crate::render::esc(&grackle_markup::util::encode_url(v));
                    let text = crate::render::esc(v);
                    let _ = writeln!(out, "<a data-slot=\"{n}\" href=\"{href}\">{text}</a>");
                } else {
                    let _ = writeln!(
                        out,
                        "<span data-slot=\"{n}\">{}</span>",
                        crate::render::esc(v)
                    );
                }
            }
            Part::Html(v) => {
                let _ = writeln!(out, "<div data-slot=\"{n}\">{v}</div>");
            }
            Part::Stream(items) => {
                let _ = writeln!(out, "<div data-slot=\"{n}\">");
                for item in items {
                    canonical_into(item, out);
                }
                out.push_str("</div>\n");
            }
            Part::Map(sub) => {
                let _ = writeln!(out, "<div data-slot=\"{n}\">");
                canonical_into(sub, out);
                out.push_str("</div>\n");
            }
            Part::Flag(_) => {}
        }
    }
    out.push_str("</section>\n");
}

fn crumb(label: String, url: Option<String>) -> PartMap {
    let mut c = PartMap::new("crumb");
    c.set("label", Part::Text(label));
    if let Some(u) = url {
        c.set("url", Part::Text(u));
    }
    c
}

pub(crate) fn crumb_stream(trail: Vec<(String, Option<String>)>) -> Part {
    Part::Stream(trail.into_iter().map(|(l, u)| crumb(l, u)).collect())
}

fn pill_stream(
    cfg: &grackle_source::config::Config,
    p: &Row,
    field: &str,
    child: &'static str,
    name_key: &'static str,
    url_key: &'static str,
) -> Part {
    let ids = grackle_db::filter::Row::field(p, field).as_str_list();
    let member = cfg.pairing_member(p);
    let v = ids
        .iter()
        .map(|id| {
            let mut m = PartMap::new_unchecked(child);
            m.push_unchecked(
                name_key,
                Part::Text(cfg.record_name(field, id, &member).to_string()),
            );
            if let Some(url) = cfg.archive_url(field, id, &member) {
                m.push_unchecked(url_key, Part::Text(url));
            }
            m
        })
        .collect();
    Part::Stream(v)
}

fn pill_keys(shape: &[(&'static str, PartType)]) -> Option<(&'static str, &'static str)> {
    if shape.len() != 2 {
        return None;
    }
    let (a, ta) = shape[0];
    let (b, tb) = shape[1];
    match (ta, tb) {
        (PartType::Text, PartType::Url) => Some((a, b)),
        (PartType::Url, PartType::Text) => Some((b, a)),
        _ => None,
    }
}

fn neighbor_from_row(
    cfg: &grackle_source::config::Config,
    schemas: &Schemas,
    resolve_asset: &dyn Fn(&str) -> String,
    row: &Row,
) -> anyhow::Result<PartMap> {
    from_row(
        cfg,
        schemas,
        resolve_asset,
        row,
        Presentation::default(),
        FillOpts::default(),
    )
}

fn relation_group(name: &str, label: &str, items: Vec<PartMap>) -> Option<PartMap> {
    if items.is_empty() {
        return None;
    }
    let mut g = PartMap::new("relation");
    g.set("relation", Part::Text(name.to_string()));
    g.set("label", Part::Text(label.to_string()));
    g.set("items", Part::Stream(items));
    Some(g)
}

pub fn relation_groups(
    cfg: &grackle_source::config::Config,
    db: &grackle_model::SiteDb,
    schemas: &Schemas,
    resolve_asset: &dyn Fn(&str) -> String,
    groups: Vec<grackle_graph::relate::Group>,
) -> anyhow::Result<Vec<PartMap>> {
    let mut out = Vec::new();
    for g in groups {
        let mut items = Vec::new();
        for url in &g.items {
            let Some(r) = db.row_by_url(url) else {
                continue;
            };
            items.push(neighbor_from_row(cfg, schemas, resolve_asset, r)?);
        }
        if let Some(group) = relation_group(&g.name, &g.label, items) {
            out.push(group);
        }
    }
    Ok(out)
}

pub fn axis_group(
    name: &str,
    label: &str,
    members: Vec<(String, String, bool)>,
) -> Option<PartMap> {
    if members.len() < 2 {
        return None;
    }
    let current_label = members
        .iter()
        .find(|(_, _, c)| *c)
        .map(|(l, _, _)| l.clone())
        .unwrap_or_else(|| label.to_string());
    let items = members
        .into_iter()
        .map(|(label, url, current)| {
            let mut m = PartMap::new("axis_member");
            m.set("label", Part::Text(label));
            m.set("url", Part::Text(url));
            if current {
                m.set("current", Part::Text("true".to_string()));
            }
            m
        })
        .collect();
    let mut g = PartMap::new("axis");
    g.set("axis", Part::Text(name.to_string()));
    g.set("label", Part::Text(label.to_string()));
    g.set("current", Part::Text(current_label));
    g.set("items", Part::Stream(items));
    Some(g)
}

#[allow(clippy::too_many_arguments)]
pub fn row(
    title: String,
    url: String,
    tree: bool,
    crumbs: Vec<(String, Option<String>)>,
    section: Vec<PartMap>,
    content: &str,
    relations: Vec<PartMap>,
) -> PartMap {
    let mut m = PartMap::new("row");
    m.set("title", Part::Text(title));
    m.set("url", Part::Text(url));
    if tree {
        m.set("tree", Part::Flag(true));
    }
    m.set("crumbs", crumb_stream(crumbs));
    if !section.is_empty() {
        m.set("section", Part::Stream(section));
    }
    m.set("content", Part::Html(content.to_string()));
    if !relations.is_empty() {
        m.set("relations", Part::Stream(relations));
    }
    m
}

pub fn document(
    p: &Row,
    content: &str,
    trail: Vec<(String, Option<String>)>,
    relation_groups: Vec<PartMap>,
) -> PartMap {
    let mut m = row(
        p.title.clone().unwrap_or_default(),
        p.url.clone(),
        false,
        trail,
        Vec::new(),
        content,
        relation_groups,
    );
    m.set_scope(scope_chain(&p.rel));
    m
}

pub(crate) fn tree_trail(
    cfg: &grackle_source::config::Config,
    locale: &str,
    home: &str,
    title: &str,
    ancestors: &[(String, String)],
) -> Vec<(String, Option<String>)> {
    let mut v = vec![(
        cfg.i18n_string("home", locale).to_string(),
        Some(home.to_string()),
    )];
    for (u, t) in ancestors {
        v.push((t.clone(), Some(u.clone())));
    }
    v.push((title.to_string(), None));
    v
}

#[allow(clippy::too_many_arguments)]
pub fn document_tree(
    cfg: &grackle_source::config::Config,
    locale: &str,
    home: &str,
    title: &str,
    url: &str,
    ancestors: &[(String, String)],
    section: Vec<PartMap>,
    relation_groups: Vec<PartMap>,
    content: &str,
) -> PartMap {
    row(
        title.to_string(),
        url.to_string(),
        true,
        tree_trail(cfg, locale, home, title, ancestors),
        section,
        content,
        relation_groups,
    )
}

#[derive(Default)]
pub struct Presentation {
    pub content: Option<String>,
    pub truncated: bool,
    pub hero: Option<String>,
    pub dims: Option<(u32, u32)>,
    pub title: Option<String>,
    pub url: Option<String>,
}

#[derive(Default)]
pub struct FillOpts<'a> {
    pub view: Option<&'a str>,
    pub blocks: Option<&'a [String]>,
    pub thumbs: Option<&'a grackle_media::thumbs::Renditions>,
}

fn apply_presentation(m: &mut PartMap, p: Presentation) {
    if let Some(t) = p.title {
        m.set("title", Part::Text(t));
    }
    if let Some(u) = p.url {
        m.set("url", Part::Text(u));
    }
    if let Some(s) = p.hero {
        m.set("hero", Part::Text(s));
    }
    if let Some((w, h)) = p.dims {
        m.set("width", Part::Text(w.to_string()));
        m.set("height", Part::Text(h.to_string()));
    }
    if p.truncated {
        m.set("truncated", Part::Flag(true));
    }
    if let Some(c) = p.content {
        m.set("content", Part::Html(c));
    }
}

pub(crate) fn present(p: Presentation) -> PartMap {
    let mut m = PartMap::new("row");
    apply_presentation(&mut m, p);
    m
}

fn record_part_map(
    child: &'static str,
    shape: &[(&'static str, PartType)],
    entries: &[(grackle_db::Value, grackle_db::Value)],
) -> PartMap {
    use grackle_db::Value as V;
    let mut item = PartMap::new_unchecked(child);
    for (part, ty) in shape {
        let val = entries.iter().find_map(|(k, v)| match k {
            V::Str(s) if s == *part => Some(v),
            _ => None,
        });
        match (val, ty) {
            (Some(V::Str(s)), PartType::Text) => {
                item.push_unchecked(part, Part::Text(s.clone()));
            }
            (Some(V::Int(n)), PartType::Text) => {
                item.push_unchecked(part, Part::Text(n.to_string()));
            }
            (Some(V::Bool(true)), PartType::Flag) => {
                item.push_unchecked(part, Part::Flag(true));
            }
            _ => {}
        }
    }
    item
}

pub fn from_row(
    cfg: &grackle_source::config::Config,
    schemas: &Schemas,
    resolve_asset: &dyn Fn(&str) -> String,
    row: &Row,
    p: Presentation,
    opts: FillOpts<'_>,
) -> anyhow::Result<PartMap> {
    let mut m = present(p);
    m.set_scope(scope_chain(&row.rel));
    fill_from_fields(cfg, &mut m, row, schemas, resolve_asset, opts)?;
    Ok(m)
}

pub(crate) fn fill_from_fields(
    cfg: &grackle_source::config::Config,
    m: &mut PartMap,
    row: &Row,
    schemas: &Schemas,
    resolve_asset: &dyn Fn(&str) -> String,
    opts: FillOpts<'_>,
) -> anyhow::Result<()> {
    use grackle_db::filter::Row as FilterRow;
    use grackle_db::Value as V;
    let Some(decl) = schemas.get(m.kind) else {
        return Ok(());
    };
    for (name, ty) in decl {
        if m.get(name).is_some() {
            continue;
        }
        if *name == "date_pretty" {
            let Some(d) = row.as_date("date") else {
                continue;
            };
            let member = cfg.pairing_member(row);
            m.push_unchecked(name, Part::Text(cfg.format_date(d, "medium_date", &member)));
            continue;
        }
        let v = FilterRow::field(row, name);
        let part = match (&v, ty) {
            (V::Null, _) => continue,
            (V::Str(s), PartType::Text) => Part::Text(s.clone()),
            (V::Str(s), PartType::Url) => {
                set_url_with_dims(m, name, s, resolve_asset, opts.thumbs);
                continue;
            }
            (V::Int(n), PartType::Text) => Part::Text(n.to_string()),
            (V::Bool(b), PartType::Flag) => {
                if !*b {
                    continue;
                }
                Part::Flag(true)
            }
            (V::List(items), PartType::Stream(child)) => {
                if items.is_empty() {
                    continue;
                }
                let shape = schemas.get(child).unwrap_or(&[]);
                if let Some((name_key, url_key)) = pill_keys(shape) {
                    pill_stream(cfg, row, name, child, name_key, url_key)
                } else if items.iter().all(|v| matches!(v, V::Map(_))) {
                    Part::Stream(
                        items
                            .iter()
                            .filter_map(|v| match v {
                                V::Map(entries) => Some(record_part_map(child, shape, entries)),
                                _ => None,
                            })
                            .collect(),
                    )
                } else {
                    let label = match shape {
                        [(label, PartType::Text)] => *label,
                        _ => continue,
                    };
                    Part::Stream(
                        items
                            .iter()
                            .filter_map(|v| match v {
                                V::Str(s) => Some(s),
                                _ => None,
                            })
                            .map(|s| {
                                let mut item = PartMap::new_unchecked(child);
                                item.push_unchecked(label, Part::Text(s.clone()));
                                item
                            })
                            .collect(),
                    )
                }
            }
            (v, ty) => anyhow::bail!(
                "{}: field `{name}` is {}, which cannot fill a `{}` part of kind `{}`",
                row.rel.display(),
                v.type_name(),
                ty.spelling(),
                m.kind
            ),
        };
        m.push_unchecked(name, part);
    }
    fill_computed(
        cfg,
        m,
        row,
        decl,
        &opts,
        grackle_db::Type::Str,
        |ty| matches!(ty, PartType::Url | PartType::Text),
        |m, name, ty, v| {
            let V::Str(s) = v else { return };
            if s.is_empty() {
                return;
            }
            match ty {
                PartType::Url => set_url_with_dims(m, name, &s, resolve_asset, opts.thumbs),
                _ => m.push_unchecked(name, Part::Text(s)),
            }
        },
    );
    fill_computed(
        cfg,
        m,
        row,
        decl,
        &opts,
        grackle_db::Type::Content,
        |ty| ty == PartType::Html,
        |m, name, _, v| {
            let V::Content(c) = v else { return };
            let html = c.html_string();
            if html.is_empty() {
                return;
            }
            m.push_unchecked(name, Part::Html(html));
            if c.truncated && m.get("truncated").is_none() {
                m.set("truncated", Part::Flag(true));
            }
        },
    );
    fill_computed(
        cfg,
        m,
        row,
        decl,
        &opts,
        grackle_db::Type::Outline,
        |ty| matches!(ty, PartType::Stream(_)),
        |m, name, _, v| {
            let V::Outline(nodes) = v else { return };
            let tree: Vec<crate::outline::Node> =
                nodes.into_iter().map(db_outline_to_node).collect();
            let parts = crate::outline::to_parts(&tree, &row.url);
            if parts.is_empty() {
                return;
            }
            m.push_unchecked(name, Part::Stream(parts));
        },
    );
    Ok(())
}

fn set_url_with_dims(
    m: &mut PartMap,
    name: &'static str,
    path: &str,
    resolve_asset: &dyn Fn(&str) -> String,
    thumbs: Option<&grackle_media::thumbs::Renditions>,
) {
    m.push_unchecked(name, Part::Text(resolve_asset(path)));
    if m.get("width").is_some() {
        return;
    }
    let Some(thumbs) = thumbs else {
        return;
    };
    let Some(t) = grackle_media::thumbs::default_of(thumbs, path) else {
        return;
    };
    if let Some((w, h)) = t.dims {
        m.set("width", Part::Text(w.to_string()));
        m.set("height", Part::Text(h.to_string()));
    }
}

#[allow(clippy::too_many_arguments)]
fn fill_computed(
    cfg: &grackle_source::config::Config,
    m: &mut PartMap,
    row: &Row,
    decl: &[(&'static str, PartType)],
    opts: &FillOpts<'_>,
    ty: grackle_db::Type,
    wants: impl Fn(PartType) -> bool,
    mut fill: impl FnMut(&mut PartMap, &'static str, PartType, grackle_db::Value),
) {
    let content = grackle_db::Content::new(opts.blocks.map(|b| b.to_vec()).unwrap_or_default());
    let bind = crate::parts::FieldBind { row, content };
    for (name, expr) in computed_field_exprs(cfg, opts.view, ty) {
        if m.get(name).is_some() {
            continue;
        }
        let Some(&(static_name, part_ty)) = decl.iter().find(|(n, _)| *n == name) else {
            continue;
        };
        if !wants(part_ty) {
            continue;
        }
        fill(m, static_name, part_ty, expr.eval(&bind));
    }
}

fn db_outline_to_node(n: grackle_db::OutlineNode) -> crate::outline::Node {
    crate::outline::Node {
        label: n.label,
        url: n.url,
        order: None,
        heading: true,
        children: n.children.into_iter().map(db_outline_to_node).collect(),
    }
}

fn computed_field_exprs<'a>(
    cfg: &'a grackle_source::config::Config,
    view: Option<&str>,
    ty: grackle_db::Type,
) -> Vec<(&'a str, grackle_db::FieldExpr)> {
    let named: Vec<(&str, &grackle_source::config::Field)> = match view {
        Some(v) => cfg.fields_for(v).into_iter().collect(),
        None => cfg
            .schema_fields()
            .iter()
            .map(|(n, f)| (n.as_str(), f))
            .collect(),
    };
    let schema = cfg.field_expr_schema();
    named
        .into_iter()
        .filter(|(n, _)| *n != "queryable")
        .filter_map(|(n, f)| Some((n, f.as_expr()?)))
        .filter_map(|(n, src)| {
            let expr = grackle_db::FieldExpr::infer(src, &schema)
                .expect("computed field validated at load");
            (expr.returns() == ty).then_some((n, expr))
        })
        .collect()
}

pub fn page_row(
    title: &str,
    url: &str,
    trail: Vec<(String, Option<String>)>,
    intro: Option<String>,
    content: String,
    pagination: Option<PartMap>,
) -> PartMap {
    let mut m = PartMap::new("row");
    m.set("title", Part::Text(title.to_string()));
    m.set("url", Part::Text(url.to_string()));
    m.set("crumbs", crumb_stream(trail));
    if let Some(i) = intro {
        m.set("intro", Part::Html(i));
    }
    m.set("content", Part::Html(content));
    if let Some(p) = pagination {
        m.set("pagination", Part::Map(p));
    }
    m
}

pub(crate) fn member_face<'a>(
    fragments: &crate::binder::Fragments,
    layout: &'a str,
    variant: Option<&'a str>,
) -> anyhow::Result<&'a str> {
    if let Some(v) = variant {
        if fragments.has_face(v) {
            return Ok(v);
        }
    }
    require_face(fragments, layout)
}

pub(crate) fn require_face<'a>(
    fragments: &crate::binder::Fragments,
    face: &'a str,
) -> anyhow::Result<&'a str> {
    if fragments.has_face(face) {
        return Ok(face);
    }
    let known = fragments.faces();
    anyhow::bail!(
        "no row face {face:?} — theme has: {}",
        grackle_markup::util::join_or_none(&known)
    )
}

pub fn pagination(current: usize, urls: &[String]) -> Option<PartMap> {
    let total = urls.len();
    if total <= 1 {
        return None;
    }
    let path = |n: usize| urls[n - 1].clone();
    let mut m = PartMap::new("pagination");
    if current > 1 {
        m.set("prev", Part::Text(path(current - 1)));
    }
    if current < total {
        m.set("next", Part::Text(path(current + 1)));
    }
    let pages = (1..=total)
        .map(|n| {
            let mut pm = PartMap::new("page_link");
            pm.set("n", Part::Text(n.to_string()));
            if n != current {
                pm.set("url", Part::Text(path(n)));
            } else {
                pm.set("current", Part::Text("page".into()));
            }
            pm
        })
        .collect();
    m.set("pages", Part::Stream(pages));
    Some(m)
}

pub fn raw(content: &str) -> PartMap {
    let mut m = PartMap::new("raw");
    m.set("content", Part::Html(content.to_string()));
    m
}

pub struct FieldBind<'a> {
    pub row: &'a grackle_model::Row,
    pub content: grackle_db::Content,
}

impl grackle_db::Row for FieldBind<'_> {
    fn field(&self, name: &str) -> grackle_db::Value {
        match name {
            "content" => grackle_db::Value::Content(self.content.clone()),
            other => grackle_db::Row::field(self.row, other),
        }
    }
}

#[cfg(test)]
pub(crate) mod parts_test;

#[cfg(test)]
mod schema_asset_test;
