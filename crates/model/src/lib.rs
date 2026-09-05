//! Types shared by every grackle crate: rows, routes, the dependency graph,
//! relations, and the filter schemas built over them. Enums are in this file.
//! Each struct has its own module.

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

/// The attribute a citation came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cite {
    /// An `href`: a markdown link or an `<a>`. The `[links]` policy applies
    /// to links only.
    Link,
    /// A `src`: a markdown image, or an `<img>`, `<iframe>`, `<video>`,
    /// `<audio>` or `<source>`. An embed resolves to a content address.
    Embed,
}

/// The head element a `[html.head.*]` table entry writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tag {
    /// `[html.head.meta]`: `<meta name= content=>`.
    Meta,
    /// `[html.head.property]`: `<meta property= content=>`.
    Property,
    /// `[html.head.link]`: `<link rel= href=>`.
    Link,
}

/// A dependency graph node. `Input` holds a row key and `Output` a route key.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Node {
    Input(Key),
    Output(Key),
}

impl Node {
    /// The row or route key.
    pub fn key(&self) -> &Key {
        match self {
            Node::Input(k) | Node::Output(k) => k,
        }
    }

    /// The key with its side, for cycle errors and `grackle graph` output.
    pub fn label(&self) -> String {
        match self {
            Node::Input(k) => format!("input {k}"),
            Node::Output(k) => format!("output {k}"),
        }
    }
}

/// What an edge's dependent needs from its source.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Demand {
    /// The source's bytes. Content edges order the build, carry `fanout`,
    /// and are the only edges `check_acyclic` reads.
    Content,
    /// Facts known at planning: the address and fields. `pull` collects the
    /// source without expanding it. A fold that lists its own route is a
    /// facts loop, which is legal.
    Facts,
}

/// Where a relation draws its candidates from. Resolved from the relation's
/// `from` name.
#[derive(Debug, Clone)]
pub enum Pool {
    /// The members of the named view, in view order.
    Set(String),
    /// Every row in the named collection. The default when `from` is absent.
    Collection(String),
    /// One of `DERIVED_RELATIONS`, computed for each row.
    Derived(String),
}

/// The heading over a relation's list, resolved per pairing axis member.
#[derive(Debug, Clone)]
pub enum RelLabel {
    /// A key into `[i18n.strings]`. An absent config label makes the
    /// relation name the key.
    Key(String),
    /// A literal.
    Text(String),
    /// A literal per pairing axis member. Falls back to the canonical
    /// member's literal, then to the relation name.
    PerMember(BTreeMap<String, String>),
}

/// The declared date fields, sorted by name.
///
/// A `type = "date"` declaration adds `Int` companions `{name}.year`,
/// `.month` and `.day` to the schema, which keeps no other trace of the
/// declaration. Callers take the first as the primary date field, which is
/// the alphabetically first.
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

/// Formats a date as `YYYY-MM-DD`, the key form of `SiteDb.by_date_keys`.
pub fn iso_date(d: NaiveDate) -> String {
    d.format("%Y-%m-%d").to_string()
}

/// The keys before and after `of` in `seq`. A missing `of` gives
/// `(None, None)`. Collection adjacency runs newest first, so the tuple reads
/// as (newer, older) there.
pub fn neighbors_in(seq: &[Key], of: &Key) -> (Option<Key>, Option<Key>) {
    let Some(pos) = seq.iter().position(|k| k == of) else {
        return (None, None);
    };
    (
        seq[..pos].iter().next_back().cloned(),
        seq.get(pos + 1).cloned(),
    )
}

/// Whether a row or route takes part in view pools, relation candidates and
/// backlinks. Only an explicit `queryable = false` field excludes it. The
/// value comes from front matter or from the `[schema.fields] queryable`
/// predicate, stamped at load.
pub fn queryable(fields: &std::collections::BTreeMap<String, filter::Value>) -> bool {
    fields.get("queryable") != Some(&filter::Value::Bool(false))
}

/// The filter schema for routes: the built-in route fields plus `declared`.
///
/// `shell` and `media_type` are read from `Route.fields`. `inputs` has no
/// field because pool folds select their members before inputs are joined.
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
    // Insert order decides the type of a shared name. A declared field
    // overrides the names above. The names below override a declared field.
    for (k, t) in declared {
        s.insert(k, *t);
    }
    s.insert("key", Str);
    s.insert("page", Int);
    s.insert("rows", Int);
    s.insert("stem", Str);
    s
}

/// Relation names the engine computes per row from links and URL nesting.
/// A relation's `from` may name one.
pub const DERIVED_RELATIONS: &[&str] = &[
    "links_to",
    "linked_from",
    "ancestors",
    "parent",
    "children",
    "siblings",
    "descendants",
];

/// Adjacency in the `from` view's order, each a list of zero or one URL.
/// `next` and `prev` follow the depth-first sequence and the sibling and
/// child names follow the tree. The engine rejects a site relation with one
/// of these names, and a derived pool has no order to walk.
pub const WALK_RELATIONS: &[&str] = &[
    "next",
    "prev",
    "next_sibling",
    "prev_sibling",
    "first_child",
    "last_child",
];

/// The schema for a tree view's `first_child` and `next_sibling`
/// expressions: `base` plus `self` (the row's URL) and the URL lists
/// `children`, `siblings` and `parent`. `siblings` includes the row itself,
/// so an expression can index from its own position. `parent` holds zero or
/// one URL.
pub fn walk_env_schema(base: &filter::Schema) -> filter::Schema {
    let mut s = filter::Schema::new();
    for (name, ty) in base {
        s.insert(name, *ty);
    }
    s.insert("self", filter::Type::Str);
    s.insert("children", filter::Type::List);
    s.insert("siblings", filter::Type::List);
    s.insert("parent", filter::Type::List);
    s
}

/// The schema for a relation's `where` and `rank`: each `base` field under
/// `self.` and `candidate.`, `self` and `candidate` as URLs, and every
/// derived, walk and declared relation name as a URL list. A declared name
/// reads the finished list of a relation compiled earlier in dependency
/// order.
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

/// Returns a `&'static str` equal to `s`. Schema keys are `&'static str`,
/// and generated names such as `self.title` have no static home. Each
/// distinct string leaks once for the life of the process, so a repeated
/// reload interns nothing new.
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

/// The filter schema for the built-in row fields. A schema declaration with
/// one of these names is a load error.
///
/// `path` is the row's path relative to the site root and `dir` its parent
/// directory as a string. `output` is whether the row has an output route and
/// `output.url` that route's URL.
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
    // `image.*` is `Null` off images. `git.*` holds values when the
    // collection sets `metadata = ["git"]`.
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
        // A route with no source has a `Null` stem, and `Null` compares
        // unequal to every value.
        let view_route = Route::new("/blog/".into());
        assert!(!f.eval(&index_page));
        assert!(f.eval(&content_page));
        assert!(f.eval(&view_route));
    }

    #[test]
    fn a_view_route_is_not_front_mattered() {
        let f = Filter::parse("front_mattered", &route_schema(&filter::Schema::new())).unwrap();
        let doc = Route {
            front_mattered: true,
            ..Route::new("/recipes/carbonara/".into())
        };
        assert!(f.eval(&doc));
        assert!(!f.eval(&Route::new("/blog/".into())));
        assert!(!f.eval(&Route::new("/logo.png".into())));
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

    #[test]
    fn collection_is_queryable() {
        let r = Row {
            collection: "notes".into(),
            ..Default::default()
        };
        assert_eq!(r.field("collection"), filter::Value::Str("notes".into()));
        assert!(row_schema().contains_key("collection"));
    }
}
