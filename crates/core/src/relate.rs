use std::collections::HashMap;

use grackle_db::filter::{self, Ctx, Value};
use grackle_model::{Pool, RelLabel, Relation, Row, SiteDb, WALK_RELATIONS};

use crate::config::Config;
use crate::embed::Vector;
use crate::walk;

type Backlinks = HashMap<String, Vec<(String, String, Option<chrono::NaiveDate>)>>;

fn depth(url: &str) -> usize {
    url.matches('/').count()
}

fn url_parent(url: &str) -> Option<String> {
    let trimmed = url.strip_suffix('/')?;
    let cut = trimmed.rfind('/')?;
    Some(url[..=cut].to_string())
}

fn needed_derived(rels: &[Relation]) -> std::collections::HashSet<&'static str> {
    let mut needed = std::collections::HashSet::new();
    for rel in rels {
        let mut fields = rel.filter.referenced_fields();
        if let Some(rk) = &rel.rank {
            fields.extend(rk.referenced_fields());
        }
        if let Pool::Derived(n) = &rel.pool {
            fields.push(n.clone());
        }
        for f in fields {
            if let Some(d) = grackle_model::DERIVED_RELATIONS
                .iter()
                .copied()
                .find(|d| *d == f)
            {
                needed.insert(d);
            }
        }
    }
    needed
}

fn walk_pool(rel: &Relation) -> Option<(&'static str, &str)> {
    let key = match &rel.pool {
        Pool::Set(v) => ("set", v.as_str()),
        Pool::Collection(c) => ("collection", c.as_str()),
        Pool::Derived(_) => return None,
    };
    let mut fields = rel.filter.referenced_fields();
    if let Some(rk) = &rel.rank {
        fields.extend(rk.referenced_fields());
    }
    fields
        .iter()
        .any(|f| WALK_RELATIONS.contains(&f.as_str()))
        .then_some(key)
}

fn empty_family() -> &'static walk::Family {
    static EMPTY: std::sync::OnceLock<walk::Family> = std::sync::OnceLock::new();
    EMPTY.get_or_init(walk::Family::default)
}

fn render_rank(name: &str) -> (u8, &str) {
    let primary = match name {
        "earlier" => 0,
        "later" => 1,
        "related" => 2,
        "linked_from" => 3,
        _ => 4,
    };
    (primary, name)
}

#[derive(Clone, PartialEq)]
pub struct Group {
    pub name: String,
    pub label: String,
    pub items: Vec<String>,
}

pub struct Engine<'a> {
    cfg: &'a Config,
    db: &'a SiteDb,
    vec_by_url: HashMap<&'a str, &'a Vector>,
    links_to: &'a HashMap<String, Vec<String>>,
    backlinks: &'a Backlinks,
    walks: HashMap<(String, String, String), walk::Tables>,
}

impl<'a> Engine<'a> {
    pub fn new(
        cfg: &'a Config,
        db: &'a SiteDb,
        keys: &'a [grackle_model::Key],
        vectors: &'a [Option<Vector>],
        links_to: &'a HashMap<String, Vec<String>>,
        backlinks: &'a Backlinks,
    ) -> anyhow::Result<Self> {
        let mut vec_by_url = HashMap::new();
        for (i, k) in keys.iter().enumerate() {
            if let (Some(row), Some(Some(v))) = (db.rows.get(k), vectors.get(i)) {
                vec_by_url.insert(row.url.as_str(), v);
            }
        }
        let mut eng = Engine {
            cfg,
            db,
            vec_by_url,
            links_to,
            backlinks,
            walks: HashMap::new(),
        };
        let members: Vec<String> = match eng.cfg.pairing_axis() {
            Some((_, axis)) => axis.values.clone(),
            None => vec![String::new()],
        };
        let mut walks = HashMap::new();
        for rel in eng.db.relations.values().flatten() {
            let Some((kind, name)) = walk_pool(rel) else {
                continue;
            };
            for m in &members {
                let key = (kind.to_string(), name.to_string(), m.clone());
                if walks.contains_key(&key) {
                    continue;
                }
                let rows = eng.walk_sequence(kind, name, m);
                walks.insert(key, walk::tables(name, &rows)?);
            }
        }
        eng.walks = walks;
        Ok(eng)
    }

    fn walk_sequence(&self, kind: &str, name: &str, member: &str) -> Vec<&Row> {
        let base: Vec<&Row> = match kind {
            "set" => self
                .db
                .views
                .get(name)
                .map(|v| {
                    v.members
                        .iter()
                        .filter_map(|k| self.db.rows.get(k))
                        .collect()
                })
                .unwrap_or_default(),
            _ => {
                let mut rows: Vec<&Row> = self
                    .db
                    .rows
                    .iter()
                    .filter(|r| r.collection == name)
                    .collect();
                rows.sort_by(|a, b| a.rel.cmp(&b.rel));
                rows
            }
        };
        let mut seen: std::collections::HashSet<&str> = std::collections::HashSet::new();
        let mut out = Vec::new();
        for row in base {
            if !crate::model::queryable(&row.fields) {
                continue;
            }
            let Some(row) = self.twin(row, member) else {
                continue;
            };
            if seen.insert(row.url.as_str()) {
                out.push(row);
            }
        }
        out
    }

    pub fn groups_for(&self, row: &Row) -> Vec<Group> {
        let Some(rels) = self.db.relations.get(&row.collection) else {
            return Vec::new();
        };
        let ctx = RelCtx { engine: self };
        let needed = needed_derived(rels);
        let mut names: HashMap<String, Vec<String>> = self.derived_names(row, &needed);
        let mut groups = Vec::new();
        for rel in rels {
            if let Some(scope) = &rel.scope {
                if !scope.is_match(row.rel.to_string_lossy().as_ref()) {
                    continue;
                }
            }
            let members = self.evaluate(row, rel, &names, &ctx);
            names.insert(rel.name.clone(), members.clone());
            if members.is_empty() {
                continue;
            }
            let items = members
                .into_iter()
                .filter_map(|url| self.db.row_by_url(&url).map(|r| r.url.clone()))
                .collect();
            groups.push(Group {
                name: rel.name.clone(),
                label: self.label(&rel.label, &self.cfg.pairing_member(row), &rel.name),
                items,
            });
        }
        groups.sort_by(|a, b| render_rank(&a.name).cmp(&render_rank(&b.name)));
        groups
    }

    fn derived_names(
        &self,
        row: &Row,
        needed: &std::collections::HashSet<&'static str>,
    ) -> HashMap<String, Vec<String>> {
        let mut m = HashMap::new();
        if needed.contains("linked_from") {
            m.insert(
                "linked_from".to_string(),
                self.backlinks
                    .get(&row.url)
                    .map(|v| v.iter().map(|(_, u, _)| u.clone()).collect())
                    .unwrap_or_default(),
            );
        }
        if needed.contains("links_to") {
            m.insert(
                "links_to".to_string(),
                self.links_to.get(&row.url).cloned().unwrap_or_default(),
            );
        }
        if needed.contains("ancestors") || needed.contains("parent") {
            let anc: Vec<String> = crate::trails::ancestors(self.cfg, self.db, &row.url)
                .into_iter()
                .map(|(u, _)| u)
                .collect();
            if needed.contains("parent") {
                m.insert(
                    "parent".to_string(),
                    anc.last().cloned().into_iter().collect(),
                );
            }
            m.insert("ancestors".to_string(), anc);
        }
        if needed.contains("children")
            || needed.contains("siblings")
            || needed.contains("descendants")
        {
            let (children, siblings, descendants) = self.tree_family(row);
            m.insert("children".to_string(), children);
            m.insert("siblings".to_string(), siblings);
            m.insert("descendants".to_string(), descendants);
        }
        m
    }

    fn tree_family(&self, row: &Row) -> (Vec<String>, Vec<String>, Vec<String>) {
        let self_url = row.url.as_str();
        let parent = url_parent(self_url);
        let mut children = Vec::new();
        let mut siblings = Vec::new();
        let mut descendants = Vec::new();
        for r in self.db.rows.iter() {
            if !r.rendered
                || r.url == row.url
                || match self.cfg.pairing_axis() {
                    Some((n, _)) => !self.cfg.same_on(r, row, n),
                    None => false,
                }
            {
                continue;
            }
            if self_url.ends_with('/') && r.url.starts_with(self_url) {
                descendants.push(r.url.clone());
                if depth(&r.url) == depth(self_url) + 1 {
                    children.push(r.url.clone());
                }
            }
            if let Some(p) = &parent {
                if r.url.starts_with(p.as_str()) && depth(&r.url) == depth(p) + 1 {
                    siblings.push(r.url.clone());
                }
            }
        }
        (children, siblings, descendants)
    }

    fn twin<'r>(&'r self, cand: &'r Row, member: &str) -> Option<&'r Row> {
        let matches = |r: &Row| match self.cfg.pairing_axis() {
            Some((_, axis)) => r.string(&axis.field) == Some(member),
            None => member.is_empty(),
        };
        if matches(cand) {
            return Some(cand);
        }
        self.db
            .by_logical
            .get(&cand.logical)?
            .iter()
            .filter_map(|k| self.db.rows.get(k))
            .find(|r| matches(r))
    }

    fn evaluate(
        &self,
        row: &Row,
        rel: &Relation,
        names: &HashMap<String, Vec<String>>,
        ctx: &RelCtx,
    ) -> Vec<String> {
        use grackle_db::filter::Score;
        let pool = self.pool_rows(rel, names);
        type Scored = (
            String,
            Option<Score>,
            Option<chrono::NaiveDate>,
            std::path::PathBuf,
        );
        let mut scored: Vec<Scored> = Vec::new();
        let mut seen: std::collections::HashSet<&str> = std::collections::HashSet::new();
        let walk_family: Option<&walk::Family> = walk_pool(rel).map(|(kind, name)| {
            let hit = self
                .walks
                .get(&(
                    kind.to_string(),
                    name.to_string(),
                    self.cfg.pairing_member(row),
                ))
                .and_then(|t| t.get(&row.url));
            match hit {
                Some(f) => f,
                None => empty_family(),
            }
        });
        for cand in pool {
            let Some(cand) = self.twin(cand, &self.cfg.pairing_member(row)) else {
                continue;
            };
            if cand.url == row.url || !seen.insert(cand.url.as_str()) {
                continue;
            }
            let pair = Pair {
                self_row: row,
                cand_row: cand,
                names,
                walk: walk_family,
            };
            if !rel.filter.eval_ctx(&pair, ctx) {
                continue;
            }
            let score = match &rel.rank {
                Some(rk) => match rk.eval(&pair, ctx) {
                    None => continue,
                    Some(s) => {
                        if let (Some(m), Some(x)) = (rel.min_rank, s.as_f64()) {
                            if x < m {
                                continue;
                            }
                        }
                        Some(s)
                    }
                },
                None => None,
            };
            scored.push((
                cand.url.clone(),
                score,
                cand.as_date("date"),
                cand.rel.clone(),
            ));
        }
        scored.sort_by(|a, b| {
            match (&a.1, &b.1) {
                (Some(x), Some(y)) => x.best_first(y),
                _ => std::cmp::Ordering::Equal,
            }
            .then_with(|| b.2.cmp(&a.2))
            .then_with(|| a.3.cmp(&b.3))
        });
        scored.truncate(rel.limit);
        scored.into_iter().map(|(u, _, _, _)| u).collect()
    }

    fn pool_rows(&self, rel: &Relation, names: &HashMap<String, Vec<String>>) -> Vec<&Row> {
        let rows: Vec<&Row> = match &rel.pool {
            Pool::Set(name) => self
                .db
                .views
                .get(name)
                .map(|v| {
                    v.members
                        .iter()
                        .filter_map(|k| self.db.rows.get(k))
                        .collect()
                })
                .unwrap_or_default(),
            Pool::Collection(name) => self
                .db
                .rows
                .iter()
                .filter(|r| &r.collection == name)
                .collect(),
            Pool::Derived(name) => names
                .get(name)
                .map(|urls| urls.iter().filter_map(|u| self.db.row_by_url(u)).collect())
                .unwrap_or_default(),
        };
        rows.into_iter()
            .filter(|r| crate::model::queryable(&r.fields))
            .collect()
    }

    fn label(&self, label: &RelLabel, member: &str, name: &str) -> String {
        match label {
            RelLabel::Key(k) => self.cfg.i18n_string(k, member).to_string(),
            RelLabel::Text(t) => t.clone(),
            RelLabel::PerMember(m) => m
                .get(member)
                .or_else(|| self.cfg.pairing_canonical().and_then(|c| m.get(c)))
                .cloned()
                .unwrap_or_else(|| name.to_string()),
        }
    }
}

struct Pair<'a> {
    self_row: &'a Row,
    cand_row: &'a Row,
    names: &'a HashMap<String, Vec<String>>,
    walk: Option<&'a walk::Family>,
}

impl filter::Row for Pair<'_> {
    fn field(&self, name: &str) -> Value {
        match name {
            "self" => Value::Str(self.self_row.url.clone()),
            "candidate" => Value::Str(self.cand_row.url.clone()),
            _ => {
                if let Some(f) = name.strip_prefix("self.") {
                    self.self_row.field(f)
                } else if let Some(f) = name.strip_prefix("candidate.") {
                    self.cand_row.field(f)
                } else if let Some(list) = self.walk.and_then(|w| w.list(name)) {
                    Value::str_list(list.clone())
                } else if let Some(list) = self.names.get(name) {
                    Value::str_list(list.clone())
                } else {
                    Value::Null
                }
            }
        }
    }
}

struct RelCtx<'a> {
    engine: &'a Engine<'a>,
}

impl Ctx for RelCtx<'_> {
    fn similarity(&self, a: &str, b: &str) -> Option<f64> {
        let (va, vb) = (
            self.engine.vec_by_url.get(a)?,
            self.engine.vec_by_url.get(b)?,
        );
        Some(va.iter().zip(vb.iter()).map(|(x, y)| (x * y) as f64).sum())
    }

    fn year_gap(&self, a: &str, b: &str) -> Option<f64> {
        use chrono::Datelike;
        let ra = self.engine.db.row_by_url(a)?;
        let rb = self.engine.db.row_by_url(b)?;
        let (da, db) = (ra.as_date("date")?, rb.as_date("date")?);
        Some((da.year() - db.year()).abs() as f64)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use grackle_model::{Row, SiteDb};

    fn tree_row(url: &str) -> Row {
        let mut r = Row {
            rel: std::path::PathBuf::from(format!(
                "{}.md",
                url.trim_matches('/').replace('/', "-")
            )),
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
}
