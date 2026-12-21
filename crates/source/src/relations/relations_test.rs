use super::*;
use grackle_model::SiteDb;

const POSTS_DEFAULTS: &str = r#"
[collections.relations.earlier]
from = "published"
where = "candidate.date < self.date"
rank = "rank(candidate.date)"
limit = 1

[collections.relations.later]
from = "published"
where = "candidate.date > self.date"
rank = "-rank(candidate.date)"
limit = 1

[collections.relations.related]
from = "published"
where = "!(candidate in earlier) && !(candidate in later) && !(candidate in links_to)"
rank = "embedding_similarity(self, candidate)"
limit = 4

[collections.relations.linked_from]
from = "linked_from"
where = "!(candidate in ancestors)"

[views.published]
from = "posts"
where = "!draft && !hidden"
order_by = "-date"
"#;

fn compile(extra: &str) -> Result<Vec<Relation>> {
    let toml = format!(
        "root=\".\"\nextends=\"none\"\n[site]\nurl=\"u\"\ntitle=\"t\"\nauthor=\"a\"\n\
             [schema]\ndraft={{type=\"bool\"}}\nhidden={{type=\"bool\"}}\ndate={{type=\"date\"}}\n\
             [[collections]]\nname=\"posts\"\nsource=\"_posts\"\n\
             file=[\"{{date.year}}-{{date.month}}-{{date.day}}-{{slug}}\"]\n{extra}"
    );
    let cfg = Config::from_toml(&toml)?;
    let mut db = SiteDb::seed(vec![]);
    let mut schemas = Schemas::new();
    schemas.set_site(cfg.schema.decls.clone(), "[schema]")?;
    crate::views::build_views(&cfg, &mut db, &schemas)?;
    build_relations(&cfg, &mut db, &schemas)?;
    Ok(db.relations.remove("posts").unwrap_or_default())
}

fn relation<'a>(rels: &'a [Relation], name: &str) -> &'a Relation {
    rels.iter().find(|r| r.name == name).unwrap()
}

fn names(rels: &[Relation]) -> Vec<&str> {
    rels.iter().map(|r| r.name.as_str()).collect()
}

fn err(extra: &str) -> String {
    format!("{:#}", compile(extra).unwrap_err())
}

#[test]
fn extends_none_mints_no_relations() {
    let rels = compile("").unwrap();
    assert!(rels.is_empty(), "expected no relations, got {rels:?}");
}

#[test]
fn inheriting_base_ships_posts_and_tree_relations() {
    let cfg = Config::from_toml("root=\".\"\n[site]\nurl=\"u\"\ntitle=\"t\"\nauthor=\"a\"\n")
        .expect("empty site inherits base");
    let posts = &cfg.collections["posts"].relations;
    for want in ["earlier", "later", "related", "linked_from"] {
        assert!(posts.contains_key(want), "posts missing {want}: {posts:?}");
    }
    assert_eq!(
        posts["earlier"].from.as_deref(),
        None,
        "absent `from` = this collection, whatever a site names it"
    );
    let tree = &cfg.collections["pages"].relations;
    assert!(
        tree.contains_key("linked_from") && tree.len() == 1,
        "tree gets only linked_from: {tree:?}"
    );
    assert!(
        cfg.collections["images"].relations.is_empty(),
        "objects stay relation-free"
    );
}

#[test]
fn base_defaults_are_present_and_related_follows_its_neighbours() {
    let rels = compile(POSTS_DEFAULTS).unwrap();
    let ns = names(&rels);
    for want in ["earlier", "later", "related", "linked_from"] {
        assert!(ns.contains(&want), "missing default {want}: {ns:?}");
    }
    let pos = |n: &str| ns.iter().position(|x| *x == n).unwrap();
    assert!(pos("related") > pos("earlier"), "{ns:?}");
    assert!(pos("related") > pos("later"), "{ns:?}");
}

#[test]
fn walk_names_over_a_derived_pool_are_a_load_error() {
    let e = err("[collections.relations.x]\nfrom=\"linked_from\"\nwhere=\"candidate in next\"\n");
    assert!(e.contains("adjacency in the pool's order"), "{e}");
}

#[test]
fn walk_names_over_the_collection_compile() {
    let rels =
        compile("[collections.relations.x]\nwhere=\"candidate in next\"\nlimit=1\n").unwrap();
    assert!(matches!(
        &relation(&rels, "x").pool,
        Pool::Collection(n) if n == "posts"
    ));
}

#[test]
fn a_relation_may_not_take_a_walk_name() {
    let e = err("[collections.relations.next]\nfrom=\"posts\"\n");
    assert!(e.contains("derived walk name"), "{e}");
}

#[test]
fn a_reference_cycle_is_a_load_error() {
    let e = err(
        "[collections.relations.a]\nfrom=\"posts\"\nwhere=\"!(candidate in b)\"\n\
             [collections.relations.b]\nfrom=\"posts\"\nwhere=\"!(candidate in a)\"\n",
    );
    assert!(e.contains("cycle"), "{e}");
    assert!(e.contains('a') && e.contains('b'), "{e}");
}

#[test]
fn an_unknown_two_row_field_is_caught_at_load() {
    let e = err("[collections.relations.x]\nfrom=\"posts\"\nwhere=\"candidate.nope\"\n");
    assert!(
        e.contains("unknown field") && e.contains("candidate.nope"),
        "{e}"
    );
}

#[test]
fn a_non_numeric_rank_is_caught_at_load() {
    let e = err("[collections.relations.x]\nfrom=\"posts\"\nrank=\"candidate.title\"\n");
    assert!(e.contains("must be a number"), "{e}");
}

#[test]
fn min_rank_on_an_ordering_rank_is_a_load_error() {
    let e = err("[collections.relations.x]\nfrom=\"posts\"\n\
             rank=\"rank(candidate.date)\"\nmin_rank=0.5\n");
    assert!(e.contains("min_rank needs a numeric rank"), "{e}");
}

#[test]
fn the_engine_ands_nothing_onto_a_declared_predicate() {
    let refs = relation(&compile(POSTS_DEFAULTS).unwrap(), "earlier")
        .filter
        .referenced_fields();
    assert_eq!(
        refs,
        vec!["candidate.date".to_string(), "self.date".to_string()],
        "the default `earlier` compares the dates and nothing else"
    );
}

#[test]
fn a_relation_over_a_set_reads_only_what_it_declared() {
    let rels = compile(
        "[collections.relations.x]\nwhere=\"candidate.date.year == 2026\"\n\
             [views.published]\nfrom=\"posts\"\nwhere=\"!draft && !hidden\"\n",
    )
    .unwrap();
    let refs = relation(&rels, "x").filter.referenced_fields();
    assert_eq!(refs, vec!["candidate.date.year".to_string()]);
}

#[test]
fn a_published_set_needs_no_fallback_filter() {
    let refs = relation(&compile(POSTS_DEFAULTS).unwrap(), "earlier")
        .filter
        .referenced_fields();
    assert!(!refs.iter().any(|f| f == "candidate.draft"), "{refs:?}");
    assert!(matches!(
        &relation(&compile(POSTS_DEFAULTS).unwrap(), "earlier").pool,
        Pool::Set(n) if n == "published"
    ));
}
