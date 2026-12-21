use super::*;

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
