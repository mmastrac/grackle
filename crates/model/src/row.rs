use crate::{Key, RowAxis};
use chrono::NaiveDate;
use grackle_db::{filter, Keyed};
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Debug, Default, Serialize)]
pub struct Row {
    pub key: Key,
    pub collection: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rule: Option<String>,
    pub path: PathBuf,
    pub rel: PathBuf,
    #[serde(serialize_with = "hex")]
    pub version: u64,
    pub slug: String,
    pub stem: String,
    pub title: Option<String>,
    pub theme: Option<String>,
    pub shell: Option<String>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub fields: BTreeMap<String, filter::Value>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub metadata: BTreeMap<String, filter::Value>,
    #[serde(skip)]
    pub images: BTreeMap<String, String>,
    pub order: Option<i64>,
    #[serde(skip)]
    pub date: Option<NaiveDate>,
    #[serde(skip)]
    pub logical: String,
    pub url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub strong_url: Option<String>,
    pub body_bytes: usize,
    pub rendered: bool,
    pub front_mattered: bool,
    pub sidecar: bool,
    pub on_demand: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output: Option<Key>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub alternates: Vec<Key>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub viewed_by: Vec<Key>,
    pub size: u64,
    pub width: Option<u32>,
    pub height: Option<u32>,
    #[serde(skip)]
    pub claimed: bool,
    #[serde(skip)]
    pub axis: Vec<RowAxis>,
    #[serde(skip)]
    pub route_templates: Vec<String>,
}

impl Keyed for Row {
    fn key(&self) -> &Key {
        &self.key
    }
}

impl Row {
    pub fn as_date(&self, name: &str) -> Option<NaiveDate> {
        parse_date_str(self.string(name)?)
    }

    pub fn flag(&self, name: &str) -> bool {
        matches!(self.fields.get(name), Some(filter::Value::Bool(true)))
    }

    pub fn string(&self, name: &str) -> Option<&str> {
        match self.fields.get(name) {
            Some(filter::Value::Str(s)) => Some(s.as_str()),
            _ => None,
        }
    }

    pub fn list(&self, name: &str) -> Vec<String> {
        filter::Row::field(self, name).as_str_list()
    }

    fn date_part(&self, field: &str, part: impl Fn(NaiveDate) -> i64) -> filter::Value {
        self.as_date(field)
            .map_or(filter::Value::Null, |d| filter::Value::Int(part(d)))
    }
}

fn hex<S: serde::Serializer>(v: &u64, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_str(&format!("{v:016x}"))
}

pub fn parse_date_str(raw: &str) -> Option<NaiveDate> {
    let s = raw.trim();
    NaiveDate::parse_from_str(s, "%Y-%m-%d")
        .or_else(|_| NaiveDate::parse_from_str(&format!("{s}-01"), "%Y-%m-%d"))
        .ok()
}

impl filter::Row for Row {
    fn field(&self, name: &str) -> filter::Value {
        use chrono::Datelike;
        use filter::Value as V;
        let opt_str = |o: &Option<String>| match o {
            Some(s) => V::Str(s.clone()),
            None => V::Null,
        };
        match name {
            "title" => opt_str(&self.title),
            "slug" => V::Str(self.slug.clone()),
            "stem" => V::Str(self.stem.clone()),
            "url" => V::Str(self.url.clone()),
            "body_bytes" => V::Int(self.body_bytes as i64),
            "order" => self.order.map_or(V::Null, V::Int),
            "rendered" => V::Bool(self.rendered),
            "front_mattered" => V::Bool(self.front_mattered),
            "output" => V::Bool(self.output.is_some()),
            "output.url" => self
                .output
                .as_ref()
                .map_or(V::Null, |k| V::Str(k.to_string())),
            "alternates" => V::str_list(self.alternates.iter().map(|k| k.to_string())),
            "path" => V::Str(self.rel.to_string_lossy().to_string()),
            "dir" => V::Str(
                self.rel
                    .parent()
                    .map(|p| p.to_string_lossy().to_string())
                    .unwrap_or_default(),
            ),
            "collection" => V::Str(self.collection.clone()),
            "name" => self
                .rel
                .file_name()
                .map_or(V::Null, |s| V::Str(s.to_string_lossy().to_string())),
            "ext" => self.rel.extension().map_or(V::Str(String::new()), |s| {
                V::Str(s.to_string_lossy().to_lowercase())
            }),
            other => match other.split_once('.') {
                Some(("file", "size")) => V::Int(self.size as i64),
                Some(("image", "width")) => self.width.map_or(V::Null, |w| V::Int(w as i64)),
                Some(("image", "height")) => self.height.map_or(V::Null, |h| V::Int(h as i64)),
                Some((field, "year")) => self.date_part(field, |d| d.year() as i64),
                Some((field, "month")) => self.date_part(field, |d| d.month() as i64),
                Some((field, "day")) => self.date_part(field, |d| d.day() as i64),
                _ => self
                    .metadata
                    .get(other)
                    .or_else(|| self.fields.get(other))
                    .cloned()
                    .unwrap_or(V::Null),
            },
        }
    }
}
