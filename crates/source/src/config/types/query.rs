use super::*;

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

pub(crate) fn one_or_many_string<'de, D>(d: D) -> std::result::Result<Vec<String>, D::Error>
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
