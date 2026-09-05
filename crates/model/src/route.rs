use crate::{AxisMember, Key, Rendition};
use grackle_db::{filter, Keyed};
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::PathBuf;

/// One published URL: a row's output, a view's materialized page, or an
/// asset published on demand. Serialization feeds the `db` dump.
#[derive(Debug, Serialize)]
pub struct Route {
    #[serde(skip)]
    pub id: Key,
    pub url: String,
    /// The address the embed policy gave the row's bytes. Copied from the row.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub strong_url: Option<String>,
    pub front_mattered: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub collection: Option<String>,
    #[serde(skip)]
    pub row: Option<Key>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub axis: Vec<AxisMember>,
    /// The logical name of the row a view's templated `content` or
    /// `default_content` resolved to for this route. Untemplated content stays
    /// on the view config.
    #[serde(skip)]
    pub content: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<PathBuf>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub view: Option<String>,
    /// The group value. A paginated view with no grouping puts `page {n}` here.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    /// `members.len()`, recomputed after claimed rows are removed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rows: Option<usize>,
    /// 1-based.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub page: Option<usize>,
    /// `(token, value)` pairs the group value supplies to route, content and
    /// crumb templates.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub params: Vec<(String, String)>,
    /// The row's fields plus a stamped `shell`, the pairing axis field and any
    /// profile-forced fields. `shell` and `media_type` filters read from here.
    #[serde(skip)]
    pub fields: BTreeMap<String, filter::Value>,
    /// Route keys: a pool fold's members, and renditions this route cites.
    #[serde(skip)]
    pub route_members: Vec<Key>,
    /// Row keys a view route lists, in view order.
    #[serde(skip)]
    pub members: Vec<Key>,
    /// Every row key this route's bytes depend on. The io graph reads its
    /// edges from here.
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
    /// Returns a route at `url` with every other field empty.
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
        match name {
            "front_mattered" => V::Bool(self.front_mattered),
            "collection" => match &self.collection {
                Some(c) => V::Str(c.clone()),
                None => V::Null,
            },
            "view" => match &self.view {
                Some(v) => V::Str(v.clone()),
                None => V::Null,
            },
            "url" => V::Str(self.url.clone()),
            "ext" => V::Str(self.ext().to_string()),
            "dir" => V::Bool(self.is_dir()),
            "key" => match &self.key {
                Some(k) => V::Str(k.clone()),
                None => V::Null,
            },
            "page" => self.page.map_or(V::Null, |p| V::Int(p as i64)),
            "rows" => self.rows.map_or(V::Null, |r| V::Int(r as i64)),
            "stem" => self
                .source
                .as_deref()
                .and_then(|p| p.file_stem())
                .map_or(V::Null, |s| {
                    // The stem with one axis suffix removed, so `index.fr.md`
                    // filters as `index`.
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
