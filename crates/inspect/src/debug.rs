use anyhow::Result;
use serde::Serialize;

use grackle_config::Config;
use grackle_model::SiteDb;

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
            shell: None,
            theme: None,
            rendered: false,
            claimed: false,
            fields: Vec::new(),
            size: Some(o.size),
        })
        .collect();

    let pool_members = |name: &str| -> Vec<String> {
        let Some(v) = cfg.views.get(name) else {
            return Vec::new();
        };
        let pred = match &v.filter {
            Some(src) => {
                match grackle_db::filter::Filter::parse(
                    src,
                    &grackle_model::route_schema(&db.declared),
                ) {
                    Ok(p) => p,
                    Err(_) => return Vec::new(),
                }
            }
            None => grackle_db::filter::Filter::always(),
        };
        db.routes.matching(&pred).map(|r| r.url.clone()).collect()
    };

    let member_urls = |r: &grackle_model::Route| -> Vec<String> {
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
            posts: posts.len(),
            pages: pages.len(),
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

pub fn is_debug_path(path: &str) -> bool {
    path == "/__debug" || path.starts_with("/__debug/")
}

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

pub(crate) fn value_text(v: &grackle_db::filter::Value) -> String {
    use grackle_db::filter::Value as V;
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

pub fn row_facts(r: &grackle_model::Row) -> String {
    let identity = match (r.front_mattered, r.sidecar) {
        (false, _) => "false".to_string(),
        (true, false) => "true (block)".to_string(),
        (true, true) => "true (sidecar)".to_string(),
    };
    let output = match (&r.output, r.claimed, r.on_demand, &r.strong_url) {
        (Some(k), _, _, _) => k.to_string(),
        (None, true, _, _) => "- (claimed — the landing at that URL owns it)".to_string(),
        (None, _, true, _) => "- (on demand — it lands if something references it)".to_string(),
        (None, _, _, Some(_)) => {
            "- (embed-addressed — it lands if something embeds it)".to_string()
        }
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

pub fn join_list(name: &str, keys: &[grackle_model::Key]) -> String {
    let lines: Vec<String> = keys.iter().map(|k| k.to_string()).collect();
    capped_list(name, &lines)
}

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

pub fn row_fields(r: &grackle_model::Row) -> String {
    let mut out = format!(
        "slot        {}\ntheme       {}\n",
        r.string("slot").unwrap_or("-"),
        r.theme.as_deref().unwrap_or("-"),
    );
    for (name, value) in &r.fields {
        if grackle_config::schema::CASCADE
            .iter()
            .any(|(n, _)| n == name)
        {
            continue;
        }
        out.push_str(&format!("{name:<11} {}\n", value_text(value)));
    }
    out
}
