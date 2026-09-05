use crate::{Key, RowAxis};
use chrono::NaiveDate;
use grackle_db::{filter, Keyed};
use serde::Serialize;
use std::collections::BTreeMap;
use std::path::PathBuf;

/// One content file in the site database.
#[derive(Debug, Default, Serialize)]
pub struct Row {
    /// `rel` as a string. `SiteDb::insert_rows` sets it.
    pub key: Key,
    pub collection: String,
    /// The `match` glob of the rule that claimed the file.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rule: Option<String>,
    /// Path on disk.
    pub path: PathBuf,
    /// Path relative to the site root. The filter field `path` reads this.
    pub rel: PathBuf,
    /// File mtime xor the rotated length. Equal means unchanged. Nothing
    /// orders two versions.
    #[serde(serialize_with = "hex")]
    pub version: u64,
    /// The `{slug}` capture of the file pattern, else `stem`.
    pub slug: String,
    /// File stem of the logical path.
    pub stem: String,
    /// Front matter `title`. A rendered row with none gets a title implied
    /// from `slug`.
    pub title: Option<String>,
    pub theme: Option<String>,
    pub shell: Option<String>,
    /// Schema-checked front matter, plus axis fields stamped from the file
    /// pattern and the pairing axis, plus `queryable = false` when the
    /// schema predicate fails.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub fields: BTreeMap<String, filter::Value>,
    /// `git.*` values. Present only when the site config sets
    /// `metadata = ["git"]`.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub metadata: BTreeMap<String, filter::Value>,
    /// Image-typed fields by name. A value is the root-relative path of a
    /// loaded row, or a URL with a scheme or a `//` prefix.
    #[serde(skip)]
    pub images: BTreeMap<String, String>,
    /// Front matter `order`, else the `{order}` capture. An `index` row
    /// with neither takes its directory's capture.
    pub order: Option<i64>,
    /// Root-relative path with the file-axis stem removed and the
    /// extension kept, so `post.en.md` and `post.fr.md` share `post.md`.
    /// A view's `content` path is matched against it.
    #[serde(skip)]
    pub logical: String,
    /// Canonical URL. Empty when `strong_url` is set.
    pub url: String,
    /// `/static/{digest}.{ext}` for a row the embed policy addresses and
    /// that declares no permalink.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub strong_url: Option<String>,
    /// Byte length after the front matter block. Zero when identity comes
    /// from a sidecar.
    pub body_bytes: usize,
    /// True when the file has a front-matter block or a document shell.
    pub rendered: bool,
    /// True when the file has a front-matter block or a sidecar.
    pub front_mattered: bool,
    /// Identity came from a `.toml` sidecar beside the file.
    pub sidecar: bool,
    /// The rule deferred the route. A route appears when another output
    /// references the row.
    pub on_demand: bool,
    /// The route whose axis members are all canonical. The route join
    /// sets it. An on-demand or embed-addressed row gets one when a
    /// reference materializes it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output: Option<Key>,
    /// The other axis routes in sorted order.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub alternates: Vec<Key>,
    /// Routes listing this row as a member, sorted and deduped.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub viewed_by: Vec<Key>,
    /// File length on disk.
    pub size: u64,
    /// Pixel width. `None` off images.
    pub width: Option<u32>,
    /// Pixel height. `None` off images.
    pub height: Option<u32>,
    /// A view's `content` names this row. The landing route at that URL
    /// owns it and the row gets no output of its own.
    #[serde(skip)]
    pub claimed: bool,
    /// Axes the route templates consume. An axis the file pattern fixes is
    /// left out. Read only when `rendered`.
    #[serde(skip)]
    pub axis: Vec<RowAxis>,
    /// The permalink alone, or the rule's templates with every token but
    /// the axis tokens filled. Empty when `strong_url` is set.
    #[serde(skip)]
    pub route_templates: Vec<String>,
}

impl Keyed for Row {
    fn key(&self) -> &Key {
        &self.key
    }
}

impl Row {
    /// Parses the string field `name` with `parse_date_str`. Returns
    /// `None` when the field is absent or holds no date string.
    pub fn as_date(&self, name: &str) -> Option<NaiveDate> {
        parse_date_str(self.string(name)?)
    }

    /// Returns true only when the field `name` is `Bool(true)`.
    pub fn flag(&self, name: &str) -> bool {
        matches!(self.fields.get(name), Some(filter::Value::Bool(true)))
    }

    /// Returns the field `name` when it is a string.
    pub fn string(&self, name: &str) -> Option<&str> {
        match self.fields.get(name) {
            Some(filter::Value::Str(s)) => Some(s.as_str()),
            _ => None,
        }
    }

    /// Returns the string items of the list field `name`. This reads
    /// through `filter::Row::field`, so built-in names such as
    /// `alternates` answer too. `string` and `flag` read `fields` alone.
    pub fn list(&self, name: &str) -> Vec<String> {
        filter::Row::field(self, name).as_str_list()
    }

    fn date_part(&self, field: &str, part: impl Fn(NaiveDate) -> i64) -> filter::Value {
        self.as_date(field)
            .map_or(filter::Value::Null, |d| filter::Value::Int(part(d)))
    }
}

// `grackle explain` prints `version` as 16 hex digits, and the export
// matches it.
fn hex<S: serde::Serializer>(v: &u64, s: S) -> Result<S::Ok, S::Error> {
    s.serialize_str(&format!("{v:016x}"))
}

/// Parses `YYYY-MM-DD`, or `YYYY-MM` as the first of that month.
/// Surrounding whitespace is ignored.
pub fn parse_date_str(raw: &str) -> Option<NaiveDate> {
    let s = raw.trim();
    NaiveDate::parse_from_str(s, "%Y-%m-%d")
        .or_else(|_| NaiveDate::parse_from_str(&format!("{s}-01"), "%Y-%m-%d"))
        .ok()
}

impl filter::Row for Row {
    // The built-in names are reserved at schema load, so no declared field
    // reaches the `metadata` and `fields` fallback under one of them.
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
                // Any field `as_date` can read, declared date-typed or not.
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
