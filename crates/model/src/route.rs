use crate::{AxisMember, Key, Rendition};
use grackle_db::{filter, Keyed};
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Debug, Serialize)]
pub struct Route {
    #[serde(skip)]
    pub id: Key,
    pub url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub strong_url: Option<String>,
    pub front_mattered: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub collection: Option<String>,
    #[serde(skip)]
    pub row: Option<Key>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub axis: Vec<AxisMember>,
    #[serde(skip)]
    pub content: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub view: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rows: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<usize>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub params: Vec<(String, String)>,
    #[serde(skip)]
    pub fields: BTreeMap<String, filter::Value>,
    #[serde(skip)]
    pub route_members: Vec<Key>,
    #[serde(skip)]
    pub members: Vec<Key>,
    #[serde(skip)]
    pub inputs: Vec<Key>,
    #[serde(skip)]
    pub rendition: Option<Rendition>,
}

impl Keyed for Route {
    fn key(&self) -> &Key {
        &self.id
    }
}

impl Route {
    pub fn new(url: String) -> Route {
        Route {
            id: Key::new(&url),
            url,
            strong_url: None,
            front_mattered: false,
            collection: None,
            row: None,
            axis: Vec::new(),
            content: None,
            source: None,
            view: None,
            key: None,
            rows: None,
            page: None,
            params: Vec::new(),
            fields: BTreeMap::new(),
            members: Vec::new(),
            route_members: Vec::new(),
            inputs: Vec::new(),
            rendition: None,
        }
    }

    fn is_dir(&self) -> bool {
        self.url.ends_with('/')
    }

    fn ext(&self) -> &str {
        if self.is_dir() {
            return "";
        }
        let last = self.url.rsplit('/').next().unwrap_or("");
        match last.rsplit_once('.') {
            Some((_, e)) => e,
            None => "",
        }
    }
}

impl filter::Row for Route {
    fn field(&self, name: &str) -> filter::Value {
        use filter::Value as V;
        let opt_str = |o: &Option<String>| o.as_ref().map_or(V::Null, |s| V::Str(s.clone()));
        match name {
            "front_mattered" => V::Bool(self.front_mattered),
            "collection" => opt_str(&self.collection),
            "view" => opt_str(&self.view),
            "url" => V::Str(self.url.clone()),
            "ext" => V::Str(self.ext().to_string()),
            "dir" => V::Bool(self.is_dir()),
            "key" => opt_str(&self.key),
            "page" => self.page.map_or(V::Null, |p| V::Int(p as i64)),
            "rows" => self.rows.map_or(V::Null, |r| V::Int(r as i64)),
            "stem" => self
                .source
                .as_deref()
                .and_then(|p| p.file_stem())
                .map_or(V::Null, |s| {
                    let s = s.to_string_lossy();
                    let logical = self
                        .fields
                        .iter()
                        .find_map(|(_, v)| match v {
                            filter::Value::Str(l) => s
                                .strip_suffix(l.as_str())
                                .and_then(|rest| rest.strip_suffix('.'))
                                .map(|stem| stem.to_owned()),
                            _ => None,
                        })
                        .unwrap_or_else(|| s.into_owned());
                    V::Str(logical)
                }),
            other => self.fields.get(other).cloned().unwrap_or(V::Null),
        }
    }
}
