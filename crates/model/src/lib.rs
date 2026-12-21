use grackle_db::filter;

pub mod alternate;
pub mod ask;
pub mod axis_member;
pub mod edge;
pub mod graph;
pub mod heading;
pub mod image_tag;
pub mod load_stats;
pub mod outline_node;
pub mod relation;
pub mod rendition;
pub mod route;
pub mod row;
pub mod row_axis;
pub mod site_db;
pub mod view_rows;

pub use alternate::Alternate;
pub use ask::Ask;
pub use axis_member::AxisMember;
pub use edge::Edge;
pub use grackle_db::Key;
pub use heading::Heading;
pub use image_tag::ImageTag;
pub use load_stats::LoadStats;
pub use outline_node::OutlineNode;
pub use relation::Relation;
pub use rendition::Rendition;
pub use route::Route;
pub use row::{parse_date_str, Row};
pub use row_axis::RowAxis;
pub use site_db::SiteDb;
pub use view_rows::ViewRows;

use chrono::NaiveDate;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cite {
    Link,
    Embed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tag {
    Meta,
    Property,
    Link,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Node {
    Input(Key),
    Output(Key),
}

impl Node {
    pub fn key(&self) -> &Key {
        match self {
            Node::Input(k) | Node::Output(k) => k,
        }
    }

    pub fn label(&self) -> String {
        match self {
            Node::Input(k) => format!("input {k}"),
            Node::Output(k) => format!("output {k}"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Demand {
    Content,
    Facts,
}

#[derive(Debug, Clone)]
pub enum Pool {
    Set(String),
    Collection(String),
    Derived(String),
}

#[derive(Debug, Clone)]
pub enum RelLabel {
    Key(String),
    Text(String),
    PerMember(BTreeMap<String, String>),
}

pub fn date_fields(declared: &filter::Schema) -> Vec<&'static str> {
    let years: std::collections::HashSet<&str> = declared
        .keys()
        .copied()
        .filter_map(|k| k.strip_suffix(".year"))
        .collect();
    let mut out: Vec<_> = declared
        .keys()
        .copied()
        .filter(|n| !n.contains('.') && years.contains(*n))
        .collect();
    out.sort_unstable();
    out
}

pub fn iso_date(d: NaiveDate) -> String {
    d.format("%Y-%m-%d").to_string()
}

pub fn neighbors_in(seq: &[Key], of: &Key) -> (Option<Key>, Option<Key>) {
    let Some(pos) = seq.iter().position(|k| k == of) else {
        return (None, None);
    };
    (
        seq[..pos].iter().next_back().cloned(),
        seq.get(pos + 1).cloned(),
    )
}

pub fn queryable(fields: &std::collections::BTreeMap<String, filter::Value>) -> bool {
    fields.get("queryable") != Some(&filter::Value::Bool(false))
}

pub fn route_schema(declared: &filter::Schema) -> filter::Schema {
    use filter::Type::*;
    let mut s = filter::Schema::new();
    s.insert("front_mattered", Bool);
    s.insert("collection", Str);
    s.insert("view", Str);
    s.insert("url", Str);
    s.insert("ext", Str);
    s.insert("dir", Bool);
    s.insert("shell", Str);
    s.insert("media_type", Str);
    for (k, t) in declared {
        s.insert(k, *t);
    }
    s.insert("key", Str);
    s.insert("page", Int);
    s.insert("rows", Int);
    s.insert("stem", Str);
    s
}

pub const DERIVED_RELATIONS: &[&str] = &[
    "links_to",
    "linked_from",
    "ancestors",
    "parent",
    "children",
    "siblings",
    "descendants",
];

pub const WALK_RELATIONS: &[&str] = &[
    "next",
    "prev",
    "next_sibling",
    "prev_sibling",
    "first_child",
    "last_child",
];

pub fn walk_env_schema(base: &filter::Schema) -> filter::Schema {
    let mut s = base.clone();
    s.insert("self", filter::Type::Str);
    s.insert("children", filter::Type::List);
    s.insert("siblings", filter::Type::List);
    s.insert("parent", filter::Type::List);
    s
}

pub fn two_row_schema(base: &filter::Schema, relation_names: &[String]) -> filter::Schema {
    let mut s = filter::Schema::new();
    for (name, ty) in base {
        s.insert(intern(format!("self.{name}")), *ty);
        s.insert(intern(format!("candidate.{name}")), *ty);
    }
    s.insert("self", filter::Type::Str);
    s.insert("candidate", filter::Type::Str);
    for n in DERIVED_RELATIONS {
        s.insert(n, filter::Type::List);
    }
    for n in WALK_RELATIONS {
        s.insert(n, filter::Type::List);
    }
    for n in relation_names {
        s.insert(intern(n.clone()), filter::Type::List);
    }
    s
}

pub fn intern(s: String) -> &'static str {
    use std::collections::HashSet;
    use std::sync::{Mutex, OnceLock};
    static POOL: OnceLock<Mutex<HashSet<&'static str>>> = OnceLock::new();
    let pool = POOL.get_or_init(|| Mutex::new(HashSet::new()));
    let mut set = pool.lock().unwrap();
    if let Some(existing) = set.get(s.as_str()) {
        return existing;
    }
    let leaked: &'static str = Box::leak(s.into_boxed_str());
    set.insert(leaked);
    leaked
}

pub fn row_schema() -> filter::Schema {
    use filter::Type::*;
    let mut s = filter::Schema::new();
    s.insert("title", Str);
    s.insert("slug", Str);
    s.insert("stem", Str);
    s.insert("url", Str);
    s.insert("body_bytes", Int);
    s.insert("order", Int);
    s.insert("rendered", Bool);
    s.insert("front_mattered", Bool);
    s.insert("output", Bool);
    s.insert("output.url", Str);
    s.insert("alternates", List);
    s.insert("path", Str);
    s.insert("dir", Str);
    s.insert("collection", Str);
    s.insert("name", Str);
    s.insert("ext", Str);
    s.insert("file.size", Int);
    s.insert("image.width", Int);
    s.insert("image.height", Int);
    s.insert("git.commit", Str);
    s.insert("git.lastmod", Str);
    s.insert("git.author", Str);
    s.insert("git.comment", Str);
    s
}

#[cfg(test)]
mod adjacency_tests {
    use super::*;

    #[test]
    fn walks_the_sequence_in_both_directions() {
        let k = |s: &str| Key::new(s);
        let seq = [k("d"), k("c"), k("b"), k("a")];
        assert_eq!(
            neighbors_in(&seq, &k("c")),
            (Some(k("d")), Some(k("b"))),
            "position in the sequence is what newer and older mean"
        );

        assert_eq!(neighbors_in(&seq, &k("d")), (None, Some(k("c"))));
        assert_eq!(neighbors_in(&seq, &k("a")), (Some(k("b")), None));

        assert_eq!(neighbors_in(&seq, &k("gone")), (None, None));
    }
}

#[cfg(test)]
mod route_stem_tests {
    use super::*;
    use crate::filter::Filter;
    use std::path::PathBuf;

    #[test]
    fn stem_filters_index_pages_only() {
        let f = Filter::parse("stem != \"index\"", &route_schema(&filter::Schema::new())).unwrap();
        let index_page = Route {
            source: Some(PathBuf::from("recipes/index.md")),
            ..Route::new("/recipes/".into())
        };
        let content_page = Route {
            source: Some(PathBuf::from("recipes/carbonara.md")),
            ..Route::new("/recipes/carbonara/".into())
        };
        let view_route = Route::new("/blog/".into());
        assert!(!f.eval(&index_page));
        assert!(f.eval(&content_page));
        assert!(f.eval(&view_route));
    }
}

#[cfg(test)]
mod row_column_tests {
    use super::*;
    use filter::Row as _;
    use std::path::PathBuf;

    fn row(rel: &str) -> Row {
        Row {
            rel: PathBuf::from(rel),
            size: 42,
            width: Some(800),
            height: Some(600),
            ..Default::default()
        }
    }

    #[test]
    fn the_file_columns_derive_from_the_path() {
        let r = row("photos/holiday/beach.JPG");
        assert_eq!(r.field("name"), filter::Value::Str("beach.JPG".into()));
        assert_eq!(r.field("dir"), filter::Value::Str("photos/holiday".into()));
    }

    #[test]
    fn file_and_image_metadata_are_namespaced() {
        use filter::Value as V;
        let img = row("photos/beach.jpg");
        assert_eq!(img.field("file.size"), V::Int(42));
        assert_eq!(img.field("image.width"), V::Int(800));
        assert_eq!(img.field("image.height"), V::Int(600));
        assert_eq!(img.field("size"), V::Null);
        assert_eq!(img.field("width"), V::Null);
        assert_eq!(img.field("height"), V::Null);
        let doc = Row {
            size: 10,
            ..Default::default()
        };
        assert_eq!(doc.field("image.width"), V::Null);
        assert_eq!(doc.field("file.size"), V::Int(10));
    }

    #[test]
    fn ext_is_lowercased_and_empty_when_absent() {
        assert_eq!(
            row("a/b.JPG").field("ext"),
            filter::Value::Str("jpg".into())
        );
        assert_eq!(
            row("a/README").field("ext"),
            filter::Value::Str(String::new())
        );
    }

    #[test]
    fn tags_is_not_a_built_in_row_field() {
        assert!(!row_schema().contains_key("tags"));
        let mut r = Row::default();
        r.fields
            .insert("tags".into(), filter::Value::str_list(vec!["x".into()]));
        assert_eq!(r.field("tags"), filter::Value::str_list(vec!["x".into()]));
        assert_eq!(r.list("tags"), vec!["x".to_string()]);
    }
}
