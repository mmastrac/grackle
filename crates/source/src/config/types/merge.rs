use super::*;

pub(crate) fn law_of(shape: &Shape, key: &str) -> Law {
    shape
        .fields()
        .iter()
        .find(|(k, _)| *k == key)
        .map_or(Law::Atom, |(_, s)| s.law())
}

fn merge_by(
    law: Law,
    base: toml::Value,
    site: toml::Value,
    path: &mut Vec<String>,
    t: &mut Trace,
) -> toml::Value {
    match law {
        Law::Atom => {
            t.record(path, t.near_over());
            site
        }
        Law::Descend(n) => merge_to_depth(base, site, n, path, t),
        Law::Collections => merge_collection_list(base, site, path, t),
        Law::Prepend => prepend(base, site, path, t),
    }
}

fn prepend(
    base: toml::Value,
    site: toml::Value,
    path: &mut Vec<String>,
    t: &mut Trace,
) -> toml::Value {
    let (Some(b), Some(s)) = (base.as_array(), site.as_array()) else {
        t.record(path, t.near_over());
        return site;
    };
    let mut out = s.clone();
    out.extend(b.iter().cloned());
    if t.on() {
        for i in 0..out.len() {
            path.push(index_seg(i));
            match (i < s.len(), t.far()) {
                (true, _) => t.record(path, t.near()),
                (false, Some(far)) => t.record(path, far),
                (false, None) => {}
            }
            path.pop();
        }
    }
    toml::Value::Array(out)
}

pub(crate) fn engine_defaults() -> Vec<(&'static str, toml::Value)> {
    vec![
        ("extends", default_extends().into()),
        ("root", default_root().display().to_string().into()),
    ]
}

pub(crate) fn merge_base(site: toml::Value) -> Result<toml::Value> {
    merge_base_traced(site, &mut Trace::off())
}

pub(crate) fn merge_base_traced(site: toml::Value, t: &mut Trace) -> Result<toml::Value> {
    let base: toml::Value =
        toml::from_str(BASE).context("parsing the built-in base config (this is an engine bug)")?;
    Ok(merge_table(
        base,
        site,
        &Config::shape(),
        &mut Vec::new(),
        t,
    ))
}

pub(crate) fn project(
    merged: toml::Value,
    name: &str,
    t: &mut Trace,
) -> Result<(toml::Value, toml::Table, Vec<String>)> {
    let declared = merged.get("profiles").and_then(|p| p.as_table());
    let body = match declared.and_then(|p| p.get(name)) {
        Some(b) => b.clone(),
        None if name == "dev" => return Ok((merged, toml::Table::new(), Vec::new())),
        None => anyhow::bail!(
            "unknown profile {name:?} — declared: {}",
            crate::config::known_profiles(declared).join(", ")
        ),
    };
    let Some(body) = body.as_table() else {
        anyhow::bail!(
            "profile {name}: [profiles.{name}] is a partial config — a table of \
             the config's own keys — not {}",
            body.type_str()
        );
    };
    for key in body.keys() {
        fence(name, key)?;
    }
    let (overlay, force) = split_profile(name, body)?;
    let patched: Vec<String> = overlay
        .get("views")
        .and_then(|v| v.as_table())
        .map(|tbl| tbl.keys().cloned().collect())
        .unwrap_or_default();
    t.layer(Prov::Profile);
    let projected = merge_table(
        merged,
        toml::Value::Table(overlay),
        &Config::shape(),
        &mut Vec::new(),
        t,
    );
    Ok((projected, force, patched))
}

fn note_key(t: &mut Trace, path: &mut Vec<String>, law: Law, v: &toml::Value, prov: Prov) {
    if !t.on() {
        return;
    }
    match law {
        Law::Atom => t.record(path, prov),
        Law::Descend(n) => note_depth(t, path, n, v, prov),
        Law::Collections => match v.as_array() {
            Some(a) => {
                for e in a {
                    path.push(collection_seg(e));
                    note_table(t, path, &Collection::shape(), e, prov);
                    path.pop();
                }
            }
            None => t.record(path, prov),
        },
        Law::Prepend => match v.as_array() {
            Some(a) => {
                for i in 0..a.len() {
                    path.push(index_seg(i));
                    t.record(path, prov);
                    path.pop();
                }
            }
            None => t.record(path, prov),
        },
    }
}

pub(crate) fn note_table(
    t: &mut Trace,
    path: &mut Vec<String>,
    shape: &Shape,
    v: &toml::Value,
    prov: Prov,
) {
    let Some(tbl) = v.as_table().filter(|tbl| !tbl.is_empty()) else {
        t.record(path, prov);
        return;
    };
    for (k, kv) in tbl {
        path.push(k.clone());
        note_key(t, path, law_of(shape, k), kv, prov);
        path.pop();
    }
}

fn note_depth(t: &mut Trace, path: &mut Vec<String>, depth: usize, v: &toml::Value, prov: Prov) {
    match v.as_table().filter(|tbl| depth > 0 && !tbl.is_empty()) {
        None => t.record(path, prov),
        Some(tbl) => {
            for (k, kv) in tbl {
                path.push(k.clone());
                note_depth(t, path, depth - 1, kv, prov);
                path.pop();
            }
        }
    }
}

pub(crate) fn merge_table(
    base: toml::Value,
    site: toml::Value,
    shape: &Shape,
    path: &mut Vec<String>,
    t: &mut Trace,
) -> toml::Value {
    merge_keys(
        base,
        site,
        path,
        t,
        |k, bv, sv, path, t| merge_by(law_of(shape, k), bv, sv, path, t),
        |k, t, path, v, prov| note_key(t, path, law_of(shape, k), v, prov),
    )
}

pub(crate) fn merge_to_depth(
    base: toml::Value,
    site: toml::Value,
    depth: usize,
    path: &mut Vec<String>,
    t: &mut Trace,
) -> toml::Value {
    if depth == 0 {
        t.record(path, t.near_over());
        return site;
    }
    merge_keys(
        base,
        site,
        path,
        t,
        |_, bv, sv, path, t| merge_to_depth(bv, sv, depth - 1, path, t),
        |_, t, path, v, prov| note_depth(t, path, depth - 1, v, prov),
    )
}

fn merge_keys(
    base: toml::Value,
    site: toml::Value,
    path: &mut Vec<String>,
    t: &mut Trace,
    merge: impl Fn(&str, toml::Value, toml::Value, &mut Vec<String>, &mut Trace) -> toml::Value,
    note: impl Fn(&str, &mut Trace, &mut Vec<String>, &toml::Value, Prov),
) -> toml::Value {
    let (Some(bt), Some(st)) = (base.as_table(), site.as_table()) else {
        t.record(path, t.near_over());
        return site;
    };
    let mut out = bt.clone();
    for (k, sv) in st.clone() {
        path.push(k.clone());
        let merged = match out.remove(&k) {
            Some(bv) => merge(&k, bv, sv, path, t),
            None => {
                let near = t.near();
                note(&k, t, path, &sv, near);
                sv
            }
        };
        path.pop();
        out.insert(k, merged);
    }
    if let Some(far) = t.far().filter(|_| t.on()) {
        for (k, bv) in bt.iter().filter(|(k, _)| !st.contains_key(*k)) {
            path.push(k.clone());
            note(k, t, path, bv, far);
            path.pop();
        }
    }
    toml::Value::Table(out)
}

pub(crate) fn collection_key(c: &toml::Value) -> Option<String> {
    let t = c.as_table()?;
    identity(
        t.get("source").and_then(|v| v.as_str()),
        t.get("name").and_then(|v| v.as_str()),
    )
}

pub(crate) fn identity(source: Option<&str>, name: Option<&str>) -> Option<String> {
    if let Some(s) = source {
        let s = s.trim_end_matches('/');
        return Some(format!("source:{}", if s.is_empty() { "." } else { s }));
    }
    name.map(|n| format!("name:{n}"))
}

pub(crate) fn describe_collection(name: &str, c: &Collection) -> String {
    match c.source.as_deref() {
        Some(s) => format!("{name:?} at `source = {s:?}`"),
        None => match c.rules.as_slice() {
            [] => format!("{name:?} (no `source`, no rules)"),
            rules => format!(
                "{name:?} (no `source`; rules {})",
                rules
                    .iter()
                    .map(|r| format!("{:?}", r.pattern))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        },
    }
}

fn merge_collection_list(
    base: toml::Value,
    site: toml::Value,
    path: &mut Vec<String>,
    t: &mut Trace,
) -> toml::Value {
    let (Some(ba), Some(sa)) = (base.as_array(), site.as_array()) else {
        t.record(path, t.near_over());
        return site;
    };
    let mut out = ba.clone();
    let mut paired = vec![false; ba.len()];
    for sc in sa {
        path.push(collection_seg(sc));
        match collection_key(sc).and_then(|k| {
            out.iter()
                .position(|bc| collection_key(bc).as_deref() == Some(k.as_str()))
        }) {
            Some(i) => {
                if let Some(p) = paired.get_mut(i) {
                    *p = true;
                }
                out[i] = merge_table(out[i].clone(), sc.clone(), &Collection::shape(), path, t);
            }
            None => {
                note_table(t, path, &Collection::shape(), sc, t.near());
                out.push(sc.clone());
            }
        }
        path.pop();
    }
    if let Some(far) = t.far().filter(|_| t.on()) {
        for bc in ba.iter().zip(&paired).filter(|(_, m)| !**m).map(|(c, _)| c) {
            path.push(collection_seg(bc));
            note_table(t, path, &Collection::shape(), bc, far);
            path.pop();
        }
    }
    toml::Value::Array(out)
}
