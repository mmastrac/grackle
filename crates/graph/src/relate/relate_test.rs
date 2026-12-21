use super::*;
use grackle_model::{Row, SiteDb};

fn tree_row(url: &str) -> Row {
    let mut r = Row {
        rel: std::path::PathBuf::from(format!("{}.md", url.trim_matches('/').replace('/', "-"))),
        url: url.to_string(),
        rendered: true,
        collection: "pages".into(),
        ..Row::default()
    };
    r.fields
        .insert("locale".into(), grackle_db::Value::Str("en".into()));
    r
}

fn cfg() -> Config {
    Config::from_toml(
        "root=\".\"\n[site]\nurl=\"u\"\ntitle=\"t\"\nauthor=\"a\"\n\
             [[collections]]\nsource=\".\"\n\
             [axes.locale]\nvalues = [\"en\", \"fr\"]\nfield = \"locale\"\n",
    )
    .unwrap()
}

#[test]
fn url_parent_and_depth_agree() {
    assert_eq!(url_parent("/a/b/"), Some("/a/".to_string()));
    assert_eq!(url_parent("/a/"), Some("/".to_string()));
    assert_eq!(url_parent("/"), None);
    assert_eq!(depth("/a/b/"), 3);
    assert_eq!(depth("/a/"), 2);
}

#[test]
fn tree_family_is_children_siblings_descendants_not_the_parent() {
    let db = SiteDb::seed(vec![
        tree_row("/guide/"),
        tree_row("/guide/a/"),
        tree_row("/guide/b/"),
        tree_row("/guide/a/x/"),
    ]);
    let (cfg, links, backlinks) = (cfg(), HashMap::new(), HashMap::new());
    let eng = Engine::new(&cfg, &db, &[], &[], &links, &backlinks).unwrap();
    let me = db.row_by_url("/guide/a/").unwrap();
    let (children, siblings, descendants) = eng.tree_family(me);
    assert_eq!(children, ["/guide/a/x/"]);
    assert_eq!(siblings, ["/guide/b/"]);
    assert_eq!(descendants, ["/guide/a/x/"]);
}

fn adjacency_relations() -> Vec<Relation> {
    let base = grackle_model::row_schema();
    let names = vec!["earlier".to_string(), "later".to_string()];
    let schema = grackle_model::two_row_schema(&base, &names);
    let mk = |name: &str, filter: &str| Relation {
        name: name.to_string(),
        pool: Pool::Collection("posts".to_string()),
        scope: None,
        filter: filter::Filter::parse(filter, &schema).unwrap(),
        rank: None,
        min_rank: None,
        limit: 1,
        label: RelLabel::Text(name.to_string()),
    };
    vec![
        mk("earlier", "candidate in prev"),
        mk("later", "candidate in next"),
    ]
}

fn post(rel: &str, url: &str) -> Row {
    let mut r = tree_row(url);
    r.rel = std::path::PathBuf::from(rel);
    r.collection = "posts".into();
    r
}

#[test]
fn same_day_posts_are_each_others_neighbours() {
    let mut db = SiteDb::seed(vec![
        post("_posts/2026-01-05-beta.md", "/blog/2026/01/05/beta/"),
        post("_posts/2026-01-01-alpha.md", "/blog/2026/01/01/alpha/"),
        post("_posts/2026-01-05-gamma.md", "/blog/2026/01/05/gamma/"),
    ]);
    db.relations
        .insert("posts".to_string(), adjacency_relations());
    let (cfg, links, backlinks) = (cfg(), HashMap::new(), HashMap::new());
    let eng = Engine::new(&cfg, &db, &[], &[], &links, &backlinks).unwrap();

    let beta = db.row_by_url("/blog/2026/01/05/beta/").unwrap();
    let groups = eng.groups_for(beta);
    let get = |n: &str| {
        groups
            .iter()
            .find(|g| g.name == n)
            .map(|g| g.items.clone())
            .unwrap_or_default()
    };
    assert_eq!(get("earlier"), ["/blog/2026/01/01/alpha/"]);
    assert_eq!(get("later"), ["/blog/2026/01/05/gamma/"]);

    let alpha = db.row_by_url("/blog/2026/01/01/alpha/").unwrap();
    let g = eng.groups_for(alpha);
    assert!(!g.iter().any(|x| x.name == "earlier"), "{:?}", g.len());
    assert!(g.iter().any(|x| x.name == "later"));
}

#[test]
fn an_unqueryable_row_has_no_position_and_the_sequence_skips_it() {
    let mut quiet = post("_posts/2026-01-03-quiet.md", "/blog/2026/01/03/quiet/");
    quiet
        .fields
        .insert("queryable".into(), grackle_db::Value::Bool(false));
    let mut db = SiteDb::seed(vec![
        post("_posts/2026-01-01-alpha.md", "/blog/2026/01/01/alpha/"),
        quiet,
        post("_posts/2026-01-05-gamma.md", "/blog/2026/01/05/gamma/"),
    ]);
    db.relations
        .insert("posts".to_string(), adjacency_relations());
    let (cfg, links, backlinks) = (cfg(), HashMap::new(), HashMap::new());
    let eng = Engine::new(&cfg, &db, &[], &[], &links, &backlinks).unwrap();

    let gamma = db.row_by_url("/blog/2026/01/05/gamma/").unwrap();
    let groups = eng.groups_for(gamma);
    let earlier = groups.iter().find(|g| g.name == "earlier").unwrap();
    assert_eq!(earlier.items, ["/blog/2026/01/01/alpha/"]);
    let quiet = db.row_by_url("/blog/2026/01/03/quiet/").unwrap();
    assert!(eng.groups_for(quiet).is_empty());
}

#[test]
fn a_set_pool_walks_in_view_order() {
    let mut db = SiteDb::seed(vec![
        post("_posts/2026-01-01-alpha.md", "/blog/2026/01/01/alpha/"),
        post("_posts/2026-01-02-beta.md", "/blog/2026/01/02/beta/"),
    ]);
    let mut members: Vec<_> = db
        .rows
        .iter()
        .map(|r| (r.rel.clone(), r.key.clone()))
        .collect();
    members.sort_by(|a, b| b.0.cmp(&a.0));
    db.views.insert(
        "published".to_string(),
        grackle_model::ViewRows {
            layout: None,
            variant: None,
            rows: members.len(),
            members: members.into_iter().map(|(_, k)| k).collect(),
        },
    );
    let base = grackle_model::row_schema();
    let names = vec!["earlier".to_string()];
    let schema = grackle_model::two_row_schema(&base, &names);
    db.relations.insert(
        "posts".to_string(),
        vec![Relation {
            name: "earlier".to_string(),
            pool: Pool::Set("published".to_string()),
            scope: None,
            filter: filter::Filter::parse("candidate in next", &schema).unwrap(),
            rank: None,
            min_rank: None,
            limit: 1,
            label: RelLabel::Text("Earlier".to_string()),
        }],
    );
    let (cfg, links, backlinks) = (cfg(), HashMap::new(), HashMap::new());
    let eng = Engine::new(&cfg, &db, &[], &[], &links, &backlinks).unwrap();
    let beta = db.row_by_url("/blog/2026/01/02/beta/").unwrap();
    let groups = eng.groups_for(beta);
    assert_eq!(groups[0].items, ["/blog/2026/01/01/alpha/"]);
}

#[test]
fn a_walk_cycle_fails_engine_construction() {
    let mut a = post("guide/index.md", "/guide/");
    a.fields
        .insert("parent".into(), grackle_db::Value::Str("guide/x.md".into()));
    let mut db = SiteDb::seed(vec![a, post("guide/x.md", "/guide/x/")]);
    db.relations
        .insert("posts".to_string(), adjacency_relations());
    let (cfg, links, backlinks) = (cfg(), HashMap::new(), HashMap::new());
    let e = match Engine::new(&cfg, &db, &[], &[], &links, &backlinks) {
        Err(e) => e,
        Ok(_) => panic!("a cycle must fail construction"),
    };
    assert!(format!("{e:#}").contains("never reach a root"), "{e:#}");
}

#[test]
fn twin_pivots_a_candidate_into_selfs_member() {
    let mut en = tree_row("/post/");
    en.logical = "post.md".into();
    let mut fr = tree_row("/fr/post/");
    fr.fields
        .insert("locale".into(), grackle_db::Value::Str("fr".into()));
    fr.logical = "post.md".into();
    let mut lone = tree_row("/lone/");
    lone.logical = "lone.md".into();
    let mut db = SiteDb::seed(vec![en, fr, lone]);
    let paired: Vec<_> = db
        .rows
        .iter()
        .filter(|r| r.logical == "post.md")
        .map(|r| r.key.clone())
        .collect();
    db.by_logical.insert("post.md".into(), paired);
    let (cfg, links, backlinks) = (cfg(), HashMap::new(), HashMap::new());
    let eng = Engine::new(&cfg, &db, &[], &[], &links, &backlinks).unwrap();

    let en_post = db.row_by_url("/post/").unwrap();
    assert_eq!(eng.twin(en_post, "fr").unwrap().url, "/fr/post/");
    assert_eq!(eng.twin(en_post, "en").unwrap().url, "/post/");
    let lone = db.row_by_url("/lone/").unwrap();
    assert!(eng.twin(lone, "fr").is_none());
}
