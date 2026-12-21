use anyhow::{bail, Context, Result};
use std::collections::BTreeMap;

use crate::config::{Config, Query, View};
use crate::schema::Schemas;
use grackle_db::filter;
use grackle_db::template;
use grackle_model::{route_schema, row_schema, AxisMember, Route, SiteDb, ViewRows};

#[derive(Clone, Debug)]
pub struct GroupKey {
    sort: SortKey,
    pub params: Vec<(String, String)>,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum SortKey {
    Int(i64),
    Str(String),
}

impl SortKey {
    fn display(&self) -> String {
        match self {
            SortKey::Int(n) if *n < 10 => format!("0{n}"),
            SortKey::Int(n) => n.to_string(),
            SortKey::Str(s) => s.clone(),
        }
    }
}

pub fn group_params(spec: &str, display: &str) -> Vec<(String, String)> {
    let mut params = vec![("key".to_string(), display.to_string())];
    if spec != "key" {
        params.push((spec.to_string(), display.to_string()));
    }
    if let Some((_, part)) = spec.rsplit_once('.') {
        if matches!(part, "year" | "month" | "day") {
            params.push((part.to_string(), display.to_string()));
        }
    }
    params
}

fn group_keys(row: &dyn filter::Row, spec: &str) -> Vec<GroupKey> {
    let mk = |sort: SortKey, display: String| GroupKey {
        sort,
        params: group_params(spec, &display),
    };
    match row.field(spec) {
        filter::Value::List(items) => items
            .into_iter()
            .filter_map(|v| match v {
                filter::Value::Str(t) => Some(mk(SortKey::Str(t.clone()), t)),
                _ => None,
            })
            .collect(),
        filter::Value::Str(s) => vec![mk(SortKey::Str(s.clone()), s)],
        filter::Value::Int(i) => vec![mk(SortKey::Int(i), i.to_string())],
        filter::Value::Double(d) => vec![mk(SortKey::Str(d.to_string()), d.to_string())],
        filter::Value::Bool(b) => vec![mk(SortKey::Str(b.to_string()), b.to_string())],
        filter::Value::Content(_)
        | filter::Value::Outline(_)
        | filter::Value::Embedding(_)
        | filter::Value::Rank { .. }
        | filter::Value::Map(_)
        | filter::Value::Null => Vec::new(),
    }
}

fn check_group_chain(name: &str, chain: &[String], schema: &filter::Schema) -> Result<()> {
    let mut known: Vec<&str> = schema.keys().copied().collect();
    known.sort_unstable();
    known.dedup();
    for spec in chain {
        if !known.contains(&spec.as_str()) {
            bail!(
                "view {name}: group_by names unknown field {spec:?}\n  known fields: {}",
                known.join(", ")
            );
        }
    }
    Ok(())
}

pub fn key_combos(row: &dyn filter::Row, chain: &[String]) -> Vec<Vec<GroupKey>> {
    let mut combos: Vec<Vec<GroupKey>> = vec![Vec::new()];
    for spec in chain {
        let keys = group_keys(row, spec);
        if keys.is_empty() {
            return Vec::new();
        }
        combos = combos
            .into_iter()
            .flat_map(|c| {
                keys.iter().map(move |k| {
                    let mut c2 = c.clone();
                    c2.push(k.clone());
                    c2
                })
            })
            .collect();
    }
    combos
}

struct Cell {
    key: Option<String>,
    params: Vec<(String, String)>,
    rows: Vec<grackle_db::Key>,
}

fn partition(chain: &[String], rows: &[(grackle_db::Key, &dyn filter::Row)]) -> Vec<Cell> {
    #[allow(clippy::type_complexity)]
    let mut groups: BTreeMap<Vec<SortKey>, (Vec<(String, String)>, Vec<grackle_db::Key>)> =
        BTreeMap::new();
    for (i, row) in rows {
        for combo in key_combos(*row, chain) {
            let sort: Vec<SortKey> = combo.iter().map(|k| k.sort.clone()).collect();
            groups
                .entry(sort)
                .or_insert_with(|| {
                    (
                        combo.iter().flat_map(|k| k.params.clone()).collect(),
                        Vec::new(),
                    )
                })
                .1
                .push(i.clone());
        }
    }
    groups
        .into_iter()
        .map(|(sort, (params, rows))| Cell {
            key: Some(
                sort.iter()
                    .map(SortKey::display)
                    .collect::<Vec<_>>()
                    .join("-"),
            ),
            params,
            rows,
        })
        .collect()
}

fn partition_values<'a>(cfg: &'a Config, v: &View) -> Vec<&'a str> {
    match (v.partition.as_deref(), cfg.pairing_axis()) {
        (_, None) => vec![""],
        (Some("default"), Some((_, axis))) => {
            vec![axis.canonical().unwrap_or("")]
        }
        (_, Some((_, axis))) => axis.values.iter().map(String::as_str).collect(),
    }
}

fn view_fields_at(
    v: &View,
    route_schema: &BTreeMap<String, crate::schema::FieldType>,
    cfg: &Config,
    axis_value: &str,
) -> anyhow::Result<BTreeMap<String, filter::Value>> {
    let mut fields = view_fields(v, route_schema)?;
    if let Some((name, _)) = cfg.pairing_axis() {
        cfg.stamp_axis_field(&mut fields, name, axis_value);
    }
    Ok(fields)
}

fn insert_routeless(db: &mut SiteDb, name: &str, v: &View, members: Vec<grackle_db::Key>) {
    db.views.insert(
        name.to_string(),
        ViewRows {
            layout: v.layout.clone(),
            variant: v.variant.clone(),
            rows: members.len(),
            members,
        },
    );
}

pub fn chronological(
    declared: &grackle_db::filter::Schema,
    rows: &[grackle_model::Row],
    a: usize,
    b: usize,
) -> std::cmp::Ordering {
    let field = grackle_model::date_fields(declared).into_iter().next();
    let (x, y) = (&rows[a], &rows[b]);
    let xd = field.and_then(|f| x.as_date(f));
    let yd = field.and_then(|f| y.as_date(f));
    match (xd, yd) {
        (Some(p), Some(q)) => q.cmp(&p),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => std::cmp::Ordering::Equal,
    }
    .then_with(|| x.slug.cmp(&y.slug))
}

fn newest_first(declared: &grackle_db::filter::Schema) -> Vec<grackle_db::Order> {
    let mut orders = Vec::new();
    if let Some(f) = grackle_model::date_fields(declared).into_iter().next() {
        orders.push(grackle_db::Order::desc(f));
    }
    orders.push(grackle_db::Order::asc("path"));
    orders
}

fn declared_order(known: &[&str], who: &str, spec: Option<&str>) -> Result<Vec<grackle_db::Order>> {
    let mut out = Vec::new();
    if let Some(spec) = spec {
        let (key, desc) = match spec.strip_prefix('-') {
            Some(k) => (k, true),
            None => (spec, false),
        };
        if !known.contains(&key) {
            let mut known: Vec<&str> = known.to_vec();
            known.sort_unstable();
            known.dedup();
            bail!(
                "{who}: order_by names unknown field {key:?}\n  known fields: {}",
                known.join(", ")
            );
        }
        out.push(grackle_db::Order {
            column: key.to_string(),
            desc,
        });
    }
    out.push(grackle_db::Order::asc("path"));
    Ok(out)
}

pub(crate) fn build_adjacency(cfg: &Config, db: &mut SiteDb, schemas: &Schemas) -> Result<()> {
    let mut out: BTreeMap<String, Vec<grackle_db::Key>> = BTreeMap::new();
    let order = newest_first(&schemas.declared_schema());
    for cname in cfg.collections.keys() {
        let ix: Vec<grackle_db::Key> = db
            .rows
            .iter()
            .filter(|p| p.collection == *cname)
            .filter(|p| match cfg.pairing_axis() {
                Some((name, _)) => cfg.on_canonical(*p, name),
                None => true,
            })
            .map(|p| p.key.clone())
            .collect();
        let seq = grackle_db::View::all().order(order.clone());
        out.insert(cname.clone(), db.rows.view_within(&ix, &seq));
    }
    db.adjacency = out;
    Ok(())
}

fn view_fields(
    v: &View,
    schema: &BTreeMap<String, crate::schema::FieldType>,
) -> anyhow::Result<BTreeMap<String, filter::Value>> {
    let mut f = BTreeMap::new();
    for (name, raw) in &v.route_fields {
        let ty = schema.get(name.as_str()).cloned().with_context(|| {
            format!("view route field {name:?} was not validated against [schema]")
        })?;
        f.insert(name.clone(), crate::schema::typed(&ty, name, raw, "view")?);
    }
    f.insert(
        "shell".to_string(),
        filter::Value::Str(
            v.shell
                .clone()
                .unwrap_or_else(|| crate::shell::VIEW_DEFAULT.to_string()),
        ),
    );
    Ok(f)
}

pub(crate) fn build_views(cfg: &Config, db: &mut SiteDb, schemas: &Schemas) -> Result<()> {
    let route_schema = crate::schema::site_fields(&cfg.schema.decls, "grackle.toml [schema]")?;
    for (name, v) in &cfg.views {
        if v.reads_all_outputs() {
            continue;
        }
        let q = cfg.query(name)?;
        let base_is_objects = q
            .base
            .first()
            .and_then(|n| cfg.collections.get(n))
            .is_some_and(|c| c.is_objects());
        let base = Base::resolve(schemas, name, &q, base_is_objects)?;
        for members in axis_member_combos(cfg, name, v)? {
            build_view(cfg, db, name, v, &q, base.clone(), members, &route_schema)?;
        }
    }
    db.routes.retain(|r| {
        let Some(v) = r.view.as_deref().and_then(|n| cfg.views.get(n)) else {
            return true;
        };
        !v.inherited || v.reads_all_outputs() || r.rows.is_none_or(|n| n > 0)
    });
    Ok(())
}

#[derive(Clone)]
struct Base {
    schema: filter::Schema,
    membership: filter::Filter,
    parsed: bool,
}

impl Base {
    fn resolve(schemas: &Schemas, name: &str, q: &Query, is_objects: bool) -> Result<Base> {
        let membership = filter::Filter::parse(&members_clause(&q.base), &row_schema())
            .with_context(|| format!("view {name}: base {:?}", q.base))?;
        Ok(Base {
            schema: schemas.row_filter_schema(),
            membership,
            parsed: !is_objects,
        })
    }
}

fn members_clause(names: &[String]) -> String {
    if names.is_empty() {
        return "false".to_string();
    }
    names
        .iter()
        .map(|n| format!("collection == {n:?}"))
        .collect::<Vec<_>>()
        .join(" || ")
}

fn axis_member_combos(cfg: &Config, name: &str, v: &View) -> Result<Vec<Vec<AxisMember>>> {
    let mut combos: Vec<Vec<AxisMember>> = vec![Vec::new()];
    for axis_name in &v.axis {
        let Some(axis) = cfg.axes.get(axis_name) else {
            let known: Vec<&str> = cfg.axes.keys().map(String::as_str).collect();
            bail!(
                "view {name}: axis = {axis_name:?} names no axis\n  declared axes: {}",
                if known.is_empty() {
                    "(none)".into()
                } else {
                    known.join(", ")
                }
            );
        };
        if !v
            .route
            .iter()
            .chain(v.routes.iter())
            .any(|t| crate::load::spends(t, axis_name))
        {
            bail!(
                "view {name}: axis = {axis_name:?} but no path spends it — give the \
                 path a {{{axis_name}}} (or {{axis:{axis_name}}}) segment, or the \
                 members would collide on one URL"
            );
        }
        combos = combos
            .into_iter()
            .flat_map(|c| {
                axis.values.iter().map(move |value| {
                    let mut c2 = c.clone();
                    c2.push(AxisMember {
                        axis: axis_name.to_string(),
                        value: value.clone(),
                        field: axis.field.clone(),
                        canonical: axis.canonical() == Some(value.as_str()),
                    });
                    c2
                })
            })
            .collect();
    }
    Ok(combos)
}

#[allow(clippy::too_many_arguments)]
fn build_view(
    cfg: &Config,
    db: &mut SiteDb,
    name: &str,
    v: &View,
    q: &Query,
    base: Base,
    axis_members: Vec<AxisMember>,
    route_schema: &BTreeMap<String, crate::schema::FieldType>,
) -> Result<()> {
    let Base {
        schema,
        membership,
        parsed,
    } = base;
    if !parsed && v.partition.is_some() {
        bail!("view {name}: objects have no pairing axis; object views cannot declare partition");
    }
    if v.layout.as_deref() == Some("tree") {
        if v.paginate.is_some() || v.group_by.is_some() {
            bail!(
                "view {name}: layout = \"tree\" renders the whole walk — it \
                 cannot paginate or group"
            );
        }
        let env = grackle_model::walk_env_schema(&schema);
        for (key, src) in [
            ("first_child", &v.first_child),
            ("next_sibling", &v.next_sibling),
        ] {
            if let Some(src) = src {
                grackle_db::FieldExpr::parse(src, &env, grackle_db::Type::Str)
                    .with_context(|| format!("view {name}: {key} = {src:?}"))?;
            }
        }
    } else if v.first_child.is_some() || v.next_sibling.is_some() || v.depth.is_some() {
        bail!(
            "view {name}: first_child/next_sibling/depth belong to the tree \
             listing — they mean nothing without layout = \"tree\""
        );
    }
    let view = grackle_db::View::all()
        .filter(membership.and(declared_filter(name, q, &schema)?))
        .order({
            let known: Vec<&str> = schema.keys().copied().collect();
            declared_order(&known, &format!("view {name}"), q.order_by.as_deref())?
        });
    let rows = &db.rows;

    let pairing = cfg.pairing_axis();
    let rows_for = |axis_value: &str| -> Vec<grackle_db::Key> {
        let eligible: Vec<grackle_db::Key> = rows
            .iter()
            .filter(|p| grackle_model::queryable(&p.fields))
            .filter(|p| {
                !parsed
                    || (p.rendered
                        && !p.claimed
                        && match pairing {
                            Some((_, axis)) => p.string(&axis.field) == Some(axis_value),
                            None => true,
                        })
            })
            .map(|p| p.key.clone())
            .collect();
        rows.view_within(&eligible, &view)
    };

    if !v.is_materialized() {
        let canon = pairing.and_then(|(_, a)| a.canonical()).unwrap_or("");
        let members: Vec<grackle_db::Key> = rows_for(canon)
            .into_iter()
            .take(v.limit.unwrap_or(usize::MAX))
            .collect();
        insert_routeless(db, name, v, members);
        return Ok(());
    }

    let axis_values = if parsed {
        partition_values(cfg, v)
    } else {
        vec![""]
    };

    let tmpls = v.route_templates();
    if tmpls.is_empty() {
        bail!("view {name} needs a route");
    }
    let page1: Vec<&str> = tmpls
        .iter()
        .copied()
        .filter(|t| !t.contains("{n}"))
        .collect();
    let paged: Vec<&str> = tmpls
        .iter()
        .copied()
        .filter(|t| t.contains("{n}"))
        .collect();
    if v.paginate.is_some() && paged.is_empty() {
        bail!(
            "view {name} paginates but no path spends {{n}}, so page 2 would reuse \
             page 1's URL. Give it one: `paths = [\"/x/\", \"/x/page/{{n}}/\"]`."
        );
    }
    if page1.is_empty() {
        bail!("view {name} needs a path with no {{n}} for page one");
    }

    let chain = cfg.group_specs(name);
    if !chain.is_empty() {
        check_group_chain(name, &chain, &schema)?;
    }
    let leaf = chain.last().cloned();
    let route_value = |k: &str, val: &str| -> String {
        let field = if k == "key" { leaf.as_deref() } else { Some(k) };
        match field {
            Some(f) => cfg.record_slug(f, val).to_string(),
            None => val.to_string(),
        }
    };

    let pairing_canon = pairing.and_then(|(_, a)| a.canonical()).unwrap_or("");
    for axis_value in &axis_values {
        let row_ix = rows_for(axis_value);
        let cells = if chain.is_empty() {
            if row_ix.is_empty() && *axis_value != pairing_canon {
                continue;
            }
            vec![Cell {
                key: None,
                params: Vec::new(),
                rows: row_ix,
            }]
        } else {
            let rows_ref: Vec<(grackle_db::Key, &dyn filter::Row)> = row_ix
                .iter()
                .filter_map(|k| rows.get(k).map(|r| (k.clone(), r as &dyn filter::Row)))
                .collect();
            partition(&chain, &rows_ref)
        };

        for cell in cells {
            let render = |tmpl: &str, n: Option<usize>| -> Result<String> {
                template::render(tmpl, |tok| {
                    let (ns, k) = template::classify(tok);
                    match ns {
                        None if k == "n" => n.map(|n| n.to_string()),
                        Some("axis") => Some(format!("{{{tok}}}")),
                        None if cfg.axes.contains_key(k) => Some(format!("{{{k}}}")),
                        None | Some("group") => {
                            template::param(&cell.params, k).map(|val| route_value(k, &val))
                        }
                        _ => None,
                    }
                })
            };
            let mut coords: Vec<crate::load::Coord> = axis_members
                .iter()
                .map(|m| crate::load::Coord {
                    axis: &m.axis,
                    value: &m.value,
                    canonical: m.canonical,
                })
                .collect();
            coords.extend(crate::load::pairing_coord(cfg, &tmpls, axis_value));
            let pick = |cands: &[&str], n: Option<usize>| -> Result<String> {
                let rendered: Vec<String> =
                    cands.iter().map(|t| render(t, n)).collect::<Result<_>>()?;
                crate::load::select_path(&rendered, &coords)
            };
            match v.paginate.map(|p| p.max(1)) {
                Some(per) => {
                    for n in 1..=cell.rows.len().div_ceil(per).max(1) {
                        let url = if n == 1 {
                            pick(&page1, None)?
                        } else {
                            pick(&paged, Some(n))?
                        };
                        let page: Vec<grackle_db::Key> = cell
                            .rows
                            .iter()
                            .skip(per * (n - 1))
                            .take(per)
                            .cloned()
                            .collect();
                        db.routes.push(Route {
                            fields: view_fields_at(v, route_schema, cfg, axis_value)?,
                            axis: axis_members.clone(),
                            view: Some(name.to_string()),
                            key: cell.key.clone().or_else(|| Some(format!("page {n}"))),
                            rows: Some(page.len()),
                            page: Some(n),
                            params: cell.params.clone(),
                            members: page,
                            ..Route::new(url)
                        });
                    }
                }
                None => {
                    let members: Vec<grackle_db::Key> = match chain.is_empty() {
                        true => cell
                            .rows
                            .iter()
                            .take(v.limit.unwrap_or(cell.rows.len()))
                            .cloned()
                            .collect(),
                        false => cell.rows.clone(),
                    };
                    db.routes.push(Route {
                        fields: view_fields_at(v, route_schema, cfg, axis_value)?,
                        axis: axis_members.clone(),
                        view: Some(name.to_string()),
                        key: cell.key.clone(),
                        rows: Some(members.len()),
                        params: cell.params.clone(),
                        members,
                        ..Route::new(pick(&page1, None)?)
                    });
                }
            }
        }
    }
    Ok(())
}

fn declared_filter(name: &str, q: &Query, schema: &filter::Schema) -> Result<filter::Filter> {
    Ok(match q.predicate() {
        Some(src) => filter::Filter::parse(&src, schema).with_context(|| {
            let note = match q.patched.is_empty() {
                true => String::new(),
                false => format!(" ({})", q.patched.join("; ")),
            };
            format!("view {name}: filter {src:?}{note}")
        })?,
        None => filter::Filter::always(),
    })
}

pub(crate) fn build_pool_folds(cfg: &Config, db: &mut SiteDb) -> Result<()> {
    let route_schema = crate::schema::site_fields(&cfg.schema.decls, "grackle.toml [schema]")?;
    for (name, v) in &cfg.views {
        if !v.reads_all_outputs() {
            continue;
        }
        let tmpl = v
            .route
            .as_deref()
            .ok_or_else(|| anyhow::anyhow!("view {name} needs a route"))?;
        db.routes.push(Route {
            view: Some(name.clone()),
            fields: view_fields(v, &route_schema)?,
            ..Route::new(tmpl.to_string())
        });
    }
    Ok(())
}

pub(crate) fn resolve_pool_folds(cfg: &Config, db: &mut SiteDb, schemas: &Schemas) -> Result<()> {
    for (name, v) in &cfg.views {
        if !v.reads_all_outputs() {
            continue;
        }
        let pred = match &v.filter {
            Some(src) => filter::Filter::parse(src, &route_schema(&schemas.declared_schema()))
                .with_context(|| match &v.filter_profile {
                    Some(p) => {
                        format!("view {name}: filter {src:?} (profile {p} replaced its `where`)")
                    }
                    None => format!("view {name}: filter {src:?}"),
                })?,
            None => filter::Filter::always(),
        };
        let members = db.routes.select(&pred);
        let members: Vec<grackle_db::Key> = members
            .into_iter()
            .filter(|k| {
                db.routes.get(k).is_none_or(|r| {
                    r.axis.iter().all(|a| a.canonical) && grackle_model::queryable(&r.fields)
                })
            })
            .collect();
        let Some(at) = db
            .routes
            .iter()
            .find(|r| r.view.as_deref() == Some(name.as_str()))
            .map(|r| r.id.clone())
        else {
            continue;
        };
        if let Some(r) = db.routes.get_mut(&at) {
            r.rows = Some(members.len());
            r.route_members = members;
        }
    }
    Ok(())
}

#[cfg(test)]
mod object_view_test;

#[cfg(test)]
mod posts_order_test;

#[cfg(test)]
mod grouping_test;

#[cfg(test)]
mod adjacency_test;
