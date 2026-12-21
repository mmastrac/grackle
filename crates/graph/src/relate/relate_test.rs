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
