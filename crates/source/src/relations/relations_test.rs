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
