use super::*;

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
