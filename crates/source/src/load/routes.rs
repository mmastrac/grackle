use super::*;

/// Routes each published row once per axis member.
pub(crate) fn route_rows(cfg: &Config, db: &mut SiteDb) -> Result<()> {
    let mut routes: Vec<Route> = Vec::new();
    for row in db
        .rows
        .iter()
        .filter(|p| !p.claimed && !p.on_demand && p.strong_url.is_none())
    {
        if !row.rendered || row.axis.is_empty() {
            routes.push(row_route(cfg, row, row.url.clone(), Vec::new()));
            continue;
        }
        let pairing_value = cfg
            .pairing_axis()
            .and_then(|(n, _)| cfg.axis_on(row, n))
            .unwrap_or_default();
        for tuple in member_tuples(cfg, &row.axis) {
            let mut coords: Vec<Coord> = tuple
                .iter()
                .map(|m| Coord {
                    axis: &m.axis,
                    value: &m.value,
                    canonical: m.canonical,
                })
                .collect();
            coords.extend(pairing_coord(cfg, &row.route_templates, &pairing_value));
            let url = select_path(&row.route_templates, &coords)?;
            routes.push(row_route(cfg, row, url, tuple));
        }
    }
    db.routes.extend(routes);
    Ok(())
}

fn row_route(cfg: &Config, row: &Row, url: String, axis: Vec<AxisMember>) -> Route {
    let mut fields = row.fields.clone();
    let of_axis = axis.iter().filter(|m| m.field == "shell").map(|m| &m.value);
    if let Some(shell) = row.shell.iter().chain(of_axis).last() {
        fields.insert("shell".to_string(), grackle_db::Value::Str(shell.clone()));
    }
    if let Some((name, _)) = cfg.pairing_axis() {
        if let Some(value) = cfg.axis_on(row, name) {
            cfg.stamp_axis_field(&mut fields, name, &value);
        }
    }
    Route {
        row: Some(row.key.clone()),
        source: Some(row.path.clone()),
        fields,
        axis,
        front_mattered: row.front_mattered,
        collection: Some(row.collection.clone()),
        ..Route::new(url)
    }
}

fn member_tuples(cfg: &Config, axes: &[grackle_model::RowAxis]) -> Vec<Vec<AxisMember>> {
    let mut tuples: Vec<Vec<AxisMember>> = vec![Vec::new()];
    for ra in axes {
        let axis = &cfg.axes[&ra.name];
        tuples = tuples
            .into_iter()
            .flat_map(|tuple| {
                axis.values.iter().map(move |value| {
                    let mut longer = tuple.clone();
                    longer.push(AxisMember {
                        axis: ra.name.clone(),
                        value: value.clone(),
                        field: axis.field.clone(),
                        canonical: axis.canonical() == Some(value.as_str()),
                    });
                    longer
                })
            })
            .collect();
    }
    tuples
}

fn origin(r: &Route) -> String {
    match &r.source {
        Some(p) => p.display().to_string(),
        None => format!("view {:?}", r.view),
    }
}

pub(crate) fn check_urls_unique(db: &SiteDb) -> Result<()> {
    let mut seen: HashMap<&str, &Route> = HashMap::new();
    let mut collisions = Vec::new();
    for r in &db.routes {
        if let Some(prev) = seen.insert(&r.url, r) {
            collisions.push(format!(
                "  {}\n    {}\n    {}",
                r.url,
                origin(prev),
                origin(r)
            ));
        }
    }
    if !collisions.is_empty() {
        bail!("route collisions:\n{}", collisions.join("\n"));
    }
    Ok(())
}

pub(crate) fn check_rows_unique(db: &SiteDb) -> Result<()> {
    let mut by_row: HashMap<(&grackle_db::Key, String), &Route> = HashMap::new();
    for r in &db.routes {
        let Some(k) = &r.row else { continue };
        let mut members: Vec<(&str, &str)> = r
            .axis
            .iter()
            .map(|a| (a.axis.as_str(), a.value.as_str()))
            .collect();
        members.sort_unstable();
        let member_desc = members
            .iter()
            .map(|(a, v)| format!("{a}={v:?}"))
            .collect::<Vec<_>>()
            .join(", ");
        if let Some(prev) = by_row.insert((k, member_desc.clone()), r) {
            bail!(
                "one row, two routes:\n  {}\n    {}\n    {}\n\
                 A row renders at one URL. Publishing it at several is an AXIS \
                 , which is the only thing allowed to break this{}.",
                r.source
                    .as_ref()
                    .map(|p| p.display().to_string())
                    .unwrap_or_default(),
                prev.url,
                r.url,
                if member_desc.is_empty() {
                    String::new()
                } else {
                    format!(" — and these are both its ({member_desc}) member")
                }
            );
        }
    }
    Ok(())
}
