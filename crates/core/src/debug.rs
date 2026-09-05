//! Data behind the two inspection surfaces: the JSON at `/__debug/site.json`
//! that `assets/debug.js` reads in the dev server, and the text blocks
//! `grackle query explain` and `grackle query pull` print.
//!
//! `grackle export` serializes the same database with `Route::members` and
//! `Row::claimed` marked `#[serde(skip)]`. The inspector needs both, so this
//! payload carries them, with members as URLs so the page joins on URL alone.
//! Only `serve` reads `payload`. A build emits nothing from here.

use anyhow::Result;
use serde::Serialize;

use crate::config::Config;
use crate::model::SiteDb;

#[derive(Serialize)]
struct Payload<'a> {
    site: Site<'a>,
    stats: Stats,
    posts: Vec<Row>,
    pages: Vec<Row>,
    objects: Vec<Row>,
    routes: Vec<Route>,
    views: Vec<View>,
}

#[derive(Serialize)]
struct Site<'a> {
    title: &'a str,
    url: &'a str,
    locales: Vec<&'a str>,
    default_locale: &'a str,
}

#[derive(Serialize)]
struct Stats {
    posts: usize,
    pages: usize,
    objects: usize,
    routes: usize,
    load_ms: f64,
}

/// `table` is "posts" (`Config::body_held`: rendered rows outside a tree
/// collection), "pages" (rows of a collection with `source = "."`) or
/// "objects" (rows `SiteDb::by_name` indexes, the pictures).
#[derive(Serialize)]
struct Row {
    table: &'static str,
    url: String,
    path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    date: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    layout: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    shell: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    theme: Option<String>,
    rendered: bool,
    claimed: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    fields: Vec<(String, String)>,
    #[serde(skip_serializing_if = "Option::is_none")]
    size: Option<u64>,
}

#[derive(Serialize)]
struct Route {
    url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    source: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    view: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    key: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    page: Option<usize>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    params: Vec<(String, String)>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    members: Vec<String>,
}

#[derive(Serialize)]
struct View {
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    from: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    base: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    layout: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    shell: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    filter: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    group_by: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    paginate: Option<usize>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    routes: Vec<String>,
    route_count: usize,
}

/// JSON body of `/__debug/site.json`. Field names are a contract with
/// `assets/debug.js`.
pub fn payload(cfg: &Config, db: &SiteDb) -> Result<Vec<u8>> {
    let rel_to_root = |abs: &std::path::Path| {
        abs.strip_prefix(cfg.root())
            .unwrap_or(abs)
            .to_string_lossy()
            .to_string()
    };
    let posts: Vec<Row> = db
        .rows
        .iter()
        .filter(|p| cfg.body_held(p))
        .map(|p| Row {
            table: "posts",
            url: p.url.clone(),
            path: rel_to_root(&p.path),
            title: p.title.clone(),
            date: p.as_date("date").map(|d| d.to_string()),
            layout: None,
            shell: None,
            theme: None,
            rendered: true,
            claimed: false,
            fields: p
                .fields
                .iter()
                .map(|(k, v)| (k.clone(), value_text(v)))
                .collect(),
            size: None,
        })
        .collect();

    let pages: Vec<Row> = db
        .rows
        .iter()
        .filter(|p| {
            cfg.collections
                .get(&p.collection)
                .is_some_and(|c| c.is_tree())
        })
        .map(|p| Row {
            table: "pages",
            url: p.url.clone(),
            path: p.rel.to_string_lossy().to_string(),
            title: p.title.clone(),
            date: None,
            layout: None,
            shell: p.shell.clone(),
            theme: p.theme.clone(),
            rendered: p.rendered,
            claimed: p.claimed,
            fields: p
                .fields
                .iter()
                .map(|(k, v)| (k.clone(), value_text(v)))
                .collect(),
            size: Some(p.size),
        })
        .collect();

    let objects: Vec<Row> = db
        .by_name
        .values()
        .flatten()
        .filter_map(|k| db.rows.get(k))
        .map(|o| Row {
            table: "objects",
            url: o.url.clone(),
            path: o.rel.to_string_lossy().to_string(),
            title: None,
            date: None,
            layout: None,
            shell: None,
            theme: None,
            rendered: false,
            claimed: false,
            fields: Vec::new(),
            size: Some(o.size),
        })
        .collect();

    // A view with no `from` leaves `Route::members` empty. Its members are
    // routes, so the view filter is run over `db.routes`.
    let pool_members = |name: &str| -> Vec<String> {
        let Some(v) = cfg.views.get(name) else {
            return Vec::new();
        };
        let pred = match &v.filter {
            Some(src) => {
                match crate::filter::Filter::parse(src, &crate::model::route_schema(&db.declared)) {
                    Ok(p) => p,
                    Err(_) => return Vec::new(),
                }
            }
            None => crate::filter::Filter::always(),
        };
        db.routes.matching(&pred).map(|r| r.url.clone()).collect()
    };

    let member_urls = |r: &crate::model::Route| -> Vec<String> {
        let Some(view) = r.view.as_deref() else {
            return Vec::new();
        };
        if cfg.views.get(view).is_some_and(|v| v.reads_all_outputs()) {
            return pool_members(view);
        }
        r.members
            .iter()
            .filter_map(|k| db.rows.get(k).map(|p| p.url.clone()))
            .collect()
    };

    let routes: Vec<Route> = db
        .routes
        .iter()
        .map(|r| Route {
            url: r.url.clone(),
            source: r.source.as_ref().map(|p| {
                p.strip_prefix(&cfg.root)
                    .unwrap_or(p)
                    .to_string_lossy()
                    .to_string()
            }),
            view: r.view.clone(),
            key: r.key.clone(),
            page: r.page,
            params: r.params.clone(),
            members: member_urls(r),
        })
        .collect();

    let views: Vec<View> = cfg
        .views
        .iter()
        .map(|(name, v)| {
            let mine: Vec<String> = db
                .routes
                .iter()
                .filter(|r| r.view.as_deref() == Some(name.as_str()))
                .map(|r| r.url.clone())
                .collect();
            View {
                name: name.clone(),
                from: v.from.as_ref().map(|f| f.display()),
                base: cfg.query(name).ok().map(|q| q.base.join(", ")),
                layout: v.layout.clone(),
                shell: v.shell.clone(),
                filter: v.filter.clone(),
                group_by: v.group_by.clone(),
                paginate: v.paginate,
                route_count: mine.len(),
                routes: mine.into_iter().take(200).collect(),
            }
        })
        .collect();

    let p = Payload {
        site: Site {
            title: cfg.site_title(cfg.pairing_canonical().unwrap_or("")),
            url: &cfg.site.url,
            locales: match cfg.pairing_axis() {
                Some((_, a)) => a.values.iter().map(String::as_str).collect(),
                None => Vec::new(),
            },
            default_locale: cfg.pairing_canonical().unwrap_or(""),
        },
        stats: Stats {
            posts: db.rows.iter().filter(|r| cfg.body_held(r)).count(),
            pages: db
                .rows
                .iter()
                .filter(|r| {
                    cfg.collections
                        .get(&r.collection)
                        .is_some_and(|c| c.is_tree())
                })
                .count(),
            objects: db.by_name.values().map(|v| v.len()).sum(),
            routes: db.routes.len(),
            load_ms: db.stats.read_ms + db.stats.index_ms + db.stats.views_ms,
        },
        posts,
        pages,
        objects,
        routes,
        views,
    };
    Ok(serde_json::to_vec(&p)?)
}

/// True for `/__debug` and every path under it. The dev server answers
/// every such path itself, so a site page cannot publish under the prefix.
pub fn is_debug_path(path: &str) -> bool {
    path == "/__debug" || path.starts_with("/__debug/")
}

/// Content type and bytes of an inspector file compiled into the binary.
/// The dev server builds `/__debug/site.json` from `payload` instead.
pub fn asset(path: &str) -> Option<(&'static str, &'static [u8])> {
    match path {
        "/__debug" | "/__debug/" => Some((
            "text/html; charset=utf-8",
            include_bytes!("../assets/debug.html"),
        )),
        "/__debug/debug.css" => Some((
            "text/css; charset=utf-8",
            include_bytes!("../assets/debug.css"),
        )),
        "/__debug/debug.js" => Some((
            "text/javascript; charset=utf-8",
            include_bytes!("../assets/debug.js"),
        )),
        _ => None,
    }
}

/// One display string for a field value. A list keeps its string items,
/// joined by ", ", and drops `Content` blocks. `Null` gives "". Every other
/// variant gives its JSON.
pub fn value_text(v: &crate::filter::Value) -> String {
    use crate::filter::Value as V;
    match v {
        V::Str(s) => s.clone(),
        V::Int(i) => i.to_string(),
        V::Bool(b) => b.to_string(),
        V::List(items) => items
            .iter()
            .filter_map(|x| match x {
                V::Str(s) => Some(s.as_str()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join(", "),
        V::Null => String::new(),
        other => serde_json::to_string(other).unwrap_or_default(),
    }
}

/// Text block of a row's routing facts, as `grackle query explain` prints it.
/// The `output` dash names why the row has no route. `strong_url` prints only
/// on a row that has one.
pub fn row_facts(r: &crate::model::Row) -> String {
    let identity = match (r.front_mattered, r.sidecar) {
        (false, _) => "false".to_string(),
        (true, false) => "true (block)".to_string(),
        (true, true) => "true (sidecar)".to_string(),
    };
    let output = match (&r.output, r.claimed, r.on_demand, &r.strong_url) {
        (Some(k), _, _, _) => k.to_string(),
        (None, true, _, _) => "- (claimed — the landing at that URL owns it)".to_string(),
        (None, _, true, _) => "- (on demand — nothing has referenced it)".to_string(),
        (None, _, _, Some(_)) => "- (embed-addressed — nothing has embedded it)".to_string(),
        (None, _, _, _) => "-".to_string(),
    };
    let strong = match &r.strong_url {
        Some(s) => format!("strong_url  {s}\n"),
        None => String::new(),
    };
    format!(
        "collection  {}\nrule        {}\nshell       {}\nfront_mattered {identity}\nrendered    {}\noutput      {output}\n{strong}",
        r.collection,
        r.rule.as_deref().unwrap_or("-"),
        r.shell.as_deref().unwrap_or("-"),
        r.rendered,
    )
}

/// A key list as `grackle query explain` prints it: the count, the first 8
/// keys, then how many more. Keys arrive sorted from load.
pub fn join_list(name: &str, keys: &[crate::model::Key]) -> String {
    let lines: Vec<String> = keys.iter().map(|k| k.to_string()).collect();
    capped_list(name, &lines)
}

/// `join_list` over ready lines, shared with `grackle query pull`. The
/// 11-wide label column matches the lines `explain` prints around it.
pub fn capped_list(name: &str, lines: &[String]) -> String {
    const SHOWN: usize = 8;
    if lines.is_empty() {
        return format!("{name:<11} -\n");
    }
    let mut out = format!("{name:<11} {}\n", lines.len());
    for l in lines.iter().take(SHOWN) {
        out.push_str(&format!("            {l}\n"));
    }
    if lines.len() > SHOWN {
        out.push_str(&format!("            … and {} more\n", lines.len() - SHOWN));
    }
    out
}

/// The rest of `explain`'s row block: `slot`, `theme`, then every other
/// declared field. The cascade keys (`theme`, `shell`, `slot`) are columns
/// in `Row.fields` and print on their own lines, `shell` in `row_facts`, so
/// the loop skips them.
pub fn row_fields(r: &crate::model::Row) -> String {
    let slot = match r.fields.get("slot") {
        Some(grackle_db::Value::Str(s)) => s.as_str(),
        _ => "-",
    };
    let mut out = format!(
        "slot        {}\ntheme       {}\n",
        slot,
        r.theme.as_deref().unwrap_or("-"),
    );
    for (name, value) in &r.fields {
        if grackle_source::schema::CASCADE
            .iter()
            .any(|(n, _)| n == name)
        {
            continue;
        }
        out.push_str(&format!("{name:<11} {}\n", value_text(value)));
    }
    out
}
