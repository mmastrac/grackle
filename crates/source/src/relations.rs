use anyhow::{bail, Context, Result};
use std::collections::{BTreeMap, HashMap};

use grackle_db::filter::{self, Filter, Rank};
use grackle_model::{
    two_row_schema, Pool, RelLabel, Relation, SiteDb, DERIVED_RELATIONS, WALK_RELATIONS,
};

use grackle_config::schema::Schemas;
use grackle_config::{Config, LocalizedStr, RelationCfg};

pub(crate) fn build_relations(cfg: &Config, db: &mut SiteDb, schemas: &Schemas) -> Result<()> {
    let mut out: BTreeMap<String, Vec<Relation>> = BTreeMap::new();
    for (cname, c) in &cfg.collections {
        if c.relations.is_empty() {
            continue;
        }
        let specs: &BTreeMap<String, RelationCfg> = &c.relations;

        let names: Vec<String> = specs.keys().cloned().collect();
        let base = schemas.row_filter_schema();
        let schema = two_row_schema(&base, &names);

        let mut compiled: HashMap<String, Relation> = HashMap::new();
        for (name, rc) in specs {
            let who = format!("collection {cname}: relation {name}");
            if WALK_RELATIONS.contains(&name.as_str()) {
                bail!(
                    "{who}: {name} is a derived walk name (next/prev/…, computed \
                     from the `from` set's order) — pick another name"
                );
            }
            let rel = compile_one(cfg, db, cname, name, rc, &schema).with_context(|| who)?;
            compiled.insert(name.clone(), rel);
        }

        out.insert(cname.clone(), order_by_dependency(cname, compiled, &names)?);
    }
    db.relations = out;
    Ok(())
}

fn compile_one(
    cfg: &Config,
    db: &SiteDb,
    cname: &str,
    name: &str,
    rc: &RelationCfg,
    schema: &filter::Schema,
) -> Result<Relation> {
    let pool = resolve_pool(cfg, db, cname, rc.from.as_deref())?;
    let where_src = match rc.filter.as_deref() {
        Some(f) => f.to_string(),
        None => "*".to_string(),
    };
    let filter =
        Filter::parse(&where_src, schema).with_context(|| format!("where {where_src:?}"))?;
    let rank = match rc.rank.as_deref() {
        Some(src) => Some(Rank::parse(src, schema).with_context(|| format!("rank {src:?}"))?),
        None => None,
    };
    let mut fields = filter.referenced_fields();
    if let Some(rk) = &rank {
        fields.extend(rk.referenced_fields());
    }
    let walked: Vec<&str> = WALK_RELATIONS
        .iter()
        .copied()
        .filter(|w| fields.iter().any(|f| f == w))
        .collect();
    if !walked.is_empty() && matches!(pool, Pool::Derived(_)) {
        bail!(
            "{} is adjacency in the pool's order, and a derived pool has \
             none — `from` a set (declared order) or a collection (path \
             order) instead",
            walked.join("/"),
        );
    }
    if rc.min_rank.is_some() && rank.as_ref().is_some_and(|r| !r.numeric()) {
        anyhow::bail!(
            "min_rank needs a numeric rank, but this rank is an ordering \
             (rank(...)) — drop min_rank, or rank by a score"
        );
    }
    let scope = match rc.scope.as_deref() {
        Some(g) => Some(
            globset::Glob::new(g)
                .with_context(|| format!("scope {g:?}"))?
                .compile_matcher(),
        ),
        None => None,
    };
    Ok(Relation {
        name: name.to_string(),
        pool,
        scope,
        filter,
        rank,
        min_rank: rc.min_rank,
        limit: rc.limit.unwrap_or(usize::MAX),
        label: resolve_label(rc.label.as_ref(), name),
    })
}

fn resolve_pool(cfg: &Config, db: &SiteDb, cname: &str, from: Option<&str>) -> Result<Pool> {
    let Some(name) = from else {
        return Ok(Pool::Collection(cname.to_string()));
    };
    if DERIVED_RELATIONS.contains(&name) {
        return Ok(Pool::Derived(name.to_string()));
    }
    if db.views.contains_key(name) {
        return Ok(Pool::Set(name.to_string()));
    }
    if cfg.collections.contains_key(name) {
        return Ok(Pool::Collection(name.to_string()));
    }
    let mut sets: Vec<&str> = db.views.keys().map(String::as_str).collect();
    sets.sort_unstable();
    bail!(
        "from = {name:?} on collection {cname} names nothing: expected a set \
         ({}), a collection, or a derived relation ({})",
        sets.join(", "),
        DERIVED_RELATIONS.join(", "),
    );
}

fn resolve_label(label: Option<&LocalizedStr>, name: &str) -> RelLabel {
    match label {
        None => RelLabel::Key(name.to_string()),
        Some(l) => match l.reference() {
            Some(key) => RelLabel::Key(key.to_string()),
            None => match l {
                LocalizedStr::One(s) => {
                    RelLabel::Text(s.strip_prefix('@').unwrap_or(s).to_string())
                }
                LocalizedStr::PerMember(m) => RelLabel::PerMember(m.clone()),
            },
        },
    }
}

fn order_by_dependency(
    cname: &str,
    mut compiled: HashMap<String, Relation>,
    names: &[String],
) -> Result<Vec<Relation>> {
    let name_set: std::collections::HashSet<&str> = names.iter().map(String::as_str).collect();
    let deps_of = |r: &Relation| -> Vec<String> {
        let mut fields = r.filter.referenced_fields();
        if let Some(rk) = &r.rank {
            fields.extend(rk.referenced_fields());
        }
        if let Pool::Set(p) | Pool::Collection(p) = &r.pool {
            fields.push(p.clone());
        }
        fields
            .into_iter()
            .filter(|f| f != &r.name && name_set.contains(f.as_str()))
            .collect()
    };

    let mut initial: Vec<String> = Vec::new();
    for d in ["earlier", "later", "related", "linked_from"] {
        if compiled.contains_key(d) {
            initial.push(d.to_string());
        }
    }
    for n in names {
        if !initial.contains(n) {
            initial.push(n.clone());
        }
    }

    let mut emitted: Vec<String> = Vec::new();
    while emitted.len() < initial.len() {
        let next = initial.iter().find(|n| {
            !emitted.contains(*n) && deps_of(&compiled[*n]).iter().all(|d| emitted.contains(d))
        });
        match next {
            Some(n) => emitted.push(n.clone()),
            None => {
                let stuck: Vec<&str> = initial
                    .iter()
                    .filter(|n| !emitted.contains(*n))
                    .map(String::as_str)
                    .collect();
                bail!(
                    "collection {cname}: relations reference each other in a \
                     cycle: {}",
                    stuck.join(", ")
                );
            }
        }
    }
    Ok(emitted
        .into_iter()
        .map(|n| compiled.remove(&n).unwrap())
        .collect())
}

#[cfg(test)]
mod relations_test;
