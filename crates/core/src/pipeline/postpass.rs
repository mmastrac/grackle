use anyhow::{Context, Result};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use crate::config::Config;
use crate::markdown::Doc;
use crate::model::{Route, SiteDb};
use crate::pipeline::types::{PageBody, SiteOutput, Stats};
use crate::util::decode_url;

fn forced_fields(db: &SiteDb) -> Vec<(String, grackle_db::filter::Value)> {
    db.forced_fields
        .iter()
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect()
}

fn apply_forced(route: &mut Route, forced: &[(String, grackle_db::filter::Value)]) {
    for (name, value) in forced {
        route.fields.insert(name.clone(), value.clone());
    }
}

pub(crate) fn join_citations(db: &mut SiteDb, cited: &[(String, Vec<String>)]) {
    let mut found: Vec<(grackle_db::Key, Vec<grackle_db::Key>)> = Vec::new();
    for (url, urls) in cited {
        let rows: Vec<grackle_db::Key> =
            urls.iter().flat_map(|u| resolve_citation(db, u)).collect();
        if rows.is_empty() {
            continue;
        }
        found.push((grackle_db::Key::new(url), rows));
    }
    for (route, rows) in found {
        let Some(r) = db.routes.get_mut(&route) else {
            continue;
        };
        r.inputs.extend(rows);
        r.inputs.sort();
        r.inputs.dedup();
    }
}

pub(crate) fn resolve_citation(db: &SiteDb, url: &str) -> Vec<grackle_db::Key> {
    if let Some(k) = db.by_url.get(url) {
        return vec![k.clone()];
    }
    db.by_strong.get(url).cloned().unwrap_or_default()
}

pub(crate) fn citation_map(out: &SiteOutput, site_url: &str) -> Vec<(String, Vec<String>)> {
    out.iter()
        .filter_map(|(u, b)| std::str::from_utf8(b).ok().map(|t| (u, t)))
        .filter_map(|(u, t)| {
            let c = cited_urls(t, u, site_url);
            (!c.is_empty()).then(|| (u.clone(), c))
        })
        .collect()
}

pub(crate) fn strip_view_markers(out: &mut SiteOutput) {
    for bytes in out.values_mut() {
        strip_markers(bytes);
    }
}

pub(crate) fn strip_markers(bytes: &mut Vec<u8>) {
    let Ok(s) = std::str::from_utf8(bytes) else {
        return;
    };
    if !s.contains("<!--grackle:view-->") {
        return;
    }
    *bytes = s
        .replace("<!--grackle:view-->", "")
        .replace("<!--/grackle:view-->", "")
        .into_bytes();
}

pub(crate) fn join_renditions(
    db: &mut SiteDb,
    thumbs: &crate::thumbs::Renditions,
    cited: &[(String, Vec<String>)],
) {
    if thumbs.is_empty() {
        return;
    }
    let forced = forced_fields(db);

    let mut by_address: BTreeMap<String, (grackle_model::Rendition, Vec<grackle_db::Key>)> =
        BTreeMap::new();
    for (ask, t) in thumbs {
        let e = by_address
            .entry(t.address.clone())
            .or_insert_with(|| (ask.rendition, Vec::new()));
        let key = grackle_db::Key::new(&ask.src);
        if db.rows.get(&key).is_some() {
            e.1.push(key);
        }
    }
    for (address, (rendition, inputs)) in &mut by_address {
        inputs.sort();
        inputs.dedup();
        if db.routes.get(&grackle_db::Key::new(address)).is_some() {
            continue;
        }
        let mut route = Route {
            strong_url: Some(address.clone()),
            inputs: inputs.clone(),
            rendition: Some(*rendition),
            ..Route::new(address.clone())
        };
        apply_forced(&mut route, &forced);
        db.routes.push(route);
    }

    let mut addr_of: HashMap<&str, &String> = HashMap::new();
    for t in thumbs.values() {
        addr_of.insert(t.address.as_str(), &t.address);
        addr_of.insert(t.url.as_str(), &t.address);
    }
    let mut found: Vec<(grackle_db::Key, Vec<grackle_db::Key>, Vec<grackle_db::Key>)> = Vec::new();
    for (url, urls) in cited {
        let mut facts: Vec<grackle_db::Key> = Vec::new();
        let mut content: Vec<grackle_db::Key> = Vec::new();
        for u in urls {
            let Some(address) = addr_of.get(u.as_str()) else {
                continue;
            };
            let key = grackle_db::Key::new(address);
            if let Some((_, inputs)) = by_address.get(*address) {
                content.extend(inputs.iter().cloned());
            }
            facts.push(key);
        }
        if facts.is_empty() {
            continue;
        }
        found.push((grackle_db::Key::new(url), facts, content));
    }
    for (route, facts, content) in found {
        let Some(r) = db.routes.get_mut(&route) else {
            continue;
        };
        r.route_members.extend(facts);
        r.route_members.sort();
        r.route_members.dedup();
        r.inputs.extend(content);
        r.inputs.sort();
        r.inputs.dedup();
    }
}

pub(crate) fn materialize_referenced(
    db: &mut SiteDb,
    out_map: &mut SiteOutput,
    site_url: &str,
    cited: &mut Vec<(String, Vec<String>)>,
) -> Result<usize> {
    if !db.rows.iter().any(|p| {
        p.output.is_none() && (p.strong_url.is_some() || (p.on_demand && !p.url.is_empty()))
    }) {
        return Ok(0);
    }
    let forced = forced_fields(db);

    let mut frontier: Vec<String> = cited.iter().flat_map(|(_, c)| c.iter().cloned()).collect();

    let mut made = 0usize;
    while !frontier.is_empty() {
        let mut next: Vec<String> = Vec::new();
        for url in std::mem::take(&mut frontier) {
            for key in resolve_citation(db, &url) {
                let Some(row) = db.rows.get(&key) else {
                    continue;
                };
                if row.output.is_some() {
                    continue;
                }
                let at = match &row.strong_url {
                    Some(s) => s.clone(),
                    None if row.on_demand => row.url.clone(),
                    None => continue,
                };
                let at_key = grackle_db::Key::new(&at);
                if let Some(existing) = db.routes.get_mut(&at_key) {
                    existing.inputs.push(key.clone());
                    existing.inputs.sort();
                    existing.inputs.dedup();
                    if let Some(row) = db.rows.get_mut(&key) {
                        row.output = Some(at_key);
                    }
                    continue;
                }
                let path = row.path.clone();
                let strong = row.strong_url.clone();
                let front_mattered = row.front_mattered;
                let bytes = std::fs::read(&path)
                    .with_context(|| format!("on-demand publish: reading {}", path.display()))?;
                if let Ok(text) = std::str::from_utf8(&bytes) {
                    let mine = cited_urls(text, &at, site_url);
                    next.extend(mine.iter().cloned());
                    if !mine.is_empty() {
                        cited.push((at.clone(), mine));
                    }
                }
                let mut route = Route {
                    row: Some(key.clone()),
                    source: Some(path),
                    front_mattered,
                    strong_url: strong,
                    inputs: vec![key.clone()],
                    ..Route::new(at.clone())
                };
                apply_forced(&mut route, &forced);
                if let Some(row) = db.rows.get_mut(&key) {
                    row.output = Some(route.id.clone());
                }
                db.routes.push(route);
                out_map.insert(at, bytes);
                made += 1;
            }
        }
        frontier = next;
    }
    Ok(made)
}

pub(crate) fn cited_urls_cited(text: &str, base_url: &str, site_url: &str) -> Vec<String> {
    cited_urls(&strip_spliced_views(text), base_url, site_url)
}

pub(crate) fn strip_spliced_views(text: &str) -> String {
    const OPEN: &str = "<!--grackle:view-->";
    const CLOSE: &str = "<!--/grackle:view-->";
    if !text.contains(OPEN) {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(o) = rest.find(OPEN) {
        out.push_str(&rest[..o]);
        let after = &rest[o..];
        match after.find(CLOSE) {
            Some(c) => {
                out.push_str(OPEN);
                for _ in 0..(c - OPEN.len()) {
                    out.push(' ');
                }
                out.push_str(CLOSE);
                rest = &after[c + CLOSE.len()..];
            }
            None => {
                out.push_str(after);
                return out;
            }
        }
    }
    out.push_str(rest);
    out
}

pub(crate) fn cited_urls(text: &str, base_url: &str, site_url: &str) -> Vec<String> {
    let dir = match base_url.rfind('/') {
        Some(i) => &base_url[..=i],
        None => "/",
    };
    let mut out = Vec::new();
    let mut push = |u: &str| {
        let u = u.split('#').next().unwrap_or(u);
        let u = u.split('?').next().unwrap_or(u);
        let u = u.strip_prefix(site_url).unwrap_or(u);
        if u.is_empty() || u.starts_with("//") || u.contains("://") || u.starts_with("data:") {
            return;
        }
        let u = decode_url(u);
        let abs = if u.starts_with('/') {
            u
        } else {
            format!("{dir}{u}")
        };
        let trailing = abs.ends_with('/');
        let mut segs: Vec<&str> = Vec::new();
        for seg in abs.split('/') {
            match seg {
                "" | "." => {}
                ".." => {
                    segs.pop();
                }
                s => segs.push(s),
            }
        }
        let joined = segs.join("/");
        out.push(match (joined.is_empty(), trailing) {
            (true, _) => "/".to_string(),
            (false, true) => format!("/{joined}/"),
            (false, false) => format!("/{joined}"),
        });
    };
    for pat in ["href=\"", "href='", "src=\"", "src='"] {
        let quote = pat.chars().last().unwrap();
        let mut rest = text;
        while let Some(i) = rest.find(pat) {
            let after = &rest[i + pat.len()..];
            let Some(end) = after.find(quote) else { break };
            push(&after[..end]);
            rest = &after[end..];
        }
    }
    let mut rest = text;
    while let Some(i) = rest.find("url(") {
        let after = &rest[i + 4..];
        let Some(end) = after.find(')') else { break };
        push(after[..end].trim().trim_matches(['"', '\'']));
        rest = &after[end..];
    }
    out
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn stylesheets(
    cfg: &Config,
    db: &SiteDb,
    themes: &crate::theme::Themes,
    root: &Path,
    theme_dir: &Path,
    out_map: &mut SiteOutput,
    stats: &mut Stats,
) -> Result<crate::assets::CssUrls> {
    let addressing = crate::assets::Addressing::parse(&cfg.assets.addressing)?;
    let overlay = crate::shells::css::site_overlay(root, &db.style_dirs, stats);
    let mut urls = crate::assets::CssUrls::default();

    let mut targets: Vec<Option<&str>> = vec![None];
    targets.extend(themes.names().filter(|n| *n != "default").map(Some));
    let mut declared: Vec<&crate::fonts::FontDecl> = Vec::new();
    for theme in &targets {
        for decl in themes.get(*theme)?.fonts() {
            if !declared.contains(&decl) {
                declared.push(decl);
            }
        }
    }
    let fonts = crate::fonts::FontStore::sync(
        &declared,
        root,
        &root.join("_cache/fonts"),
        &crate::fonts::Http,
    )?;
    for theme in targets {
        let thm = themes.get(theme)?;
        let theme_fonts = fonts.theme_fonts(thm.fonts(), &cfg.site.baseurl);
        for (url, bytes) in theme_fonts.files {
            if out_map.get(&url).is_some_and(|old| *old != bytes) {
                anyhow::bail!("two themes publish different font files at {url}");
            }
            out_map.insert(url, bytes);
        }
        let chain = thm.css_members();
        let members: Vec<crate::shells::css::CssMember> = match chain.is_empty() {
            true => vec![crate::shells::css::CssMember {
                name: "default",
                dir: theme_dir,
                head_style: "",
            }],
            false => chain
                .iter()
                .map(|m| crate::shells::css::CssMember {
                    name: &m.name,
                    dir: &m.dir,
                    head_style: &m.style,
                })
                .collect(),
        };
        let bytes =
            crate::shells::css::css_pass(&members, &theme_fonts.css, overlay.as_deref(), stats)?;
        let stable = crate::theme::css_url(&cfg.site.baseurl, theme);
        let url = addressing.css_url(&cfg.site.baseurl, &stable, &bytes);
        out_map.insert(url.clone(), bytes);
        urls.insert(theme, url);
    }
    Ok(urls)
}

pub(crate) fn search(
    cfg: &Config,
    db: &SiteDb,
    bodies: &HashMap<grackle_db::Key, Doc>,
    page_bodies: &HashMap<String, PageBody>,
    linkspace: &crate::links::LinkSpace,
    out_map: &mut SiteOutput,
    stats: &mut Stats,
) -> Result<Vec<String>> {
    crate::shells::search::search_pass(cfg, db, bodies, page_bodies, out_map, stats)?;
    let mut warnings = Vec::new();
    for w in linkspace.take_warnings() {
        eprintln!("grackle: {w}");
        warnings.push(w);
    }
    Ok(warnings)
}

pub(crate) fn citations(
    cfg: &Config,
    db: &mut SiteDb,
    thumbs: &crate::thumbs::Renditions,
    out_map: &mut SiteOutput,
    stats: &mut Stats,
) -> Result<()> {
    let mut cited = citation_map(out_map, &cfg.site.url);
    stats.on_demand = materialize_referenced(db, out_map, &cfg.site.url, &mut cited)?;
    join_citations(db, &cited);
    join_renditions(db, thumbs, &cited);
    strip_view_markers(out_map);
    Ok(())
}

#[cfg(test)]
mod cited_url_tests {
    use super::{cited_urls, cited_urls_cited};

    #[test]
    fn a_spliced_view_is_not_a_citation_but_still_publishes() {
        let html = r#"<a href="/blog/real/">real</a>
            <!--grackle:view--><a href="/blog/listed/">listed</a><img src="/hero.png"><!--/grackle:view-->"#;
        let cited = cited_urls_cited(html, "/", "https://grack.com");
        assert!(cited.contains(&"/blog/real/".to_string()), "{cited:?}");
        assert!(
            !cited.contains(&"/blog/listed/".to_string()),
            "an arrangement link must not count as a citation: {cited:?}"
        );
        let all = cited_urls(html, "/", "https://grack.com");
        assert!(all.contains(&"/blog/listed/".to_string()), "{all:?}");
        assert!(all.contains(&"/hero.png".to_string()), "{all:?}");
    }

    #[test]
    fn a_relative_citation_resolves_against_the_citing_url() {
        let refs = cited_urls(
            r#"<img src="screen1.png"><a href="../img/out.png">x</a>"#,
            "/code/legacy/romtool/",
            "https://grack.com",
        );
        assert!(
            refs.contains(&"/code/legacy/romtool/screen1.png".to_string()),
            "{refs:?}"
        );
        assert!(
            refs.contains(&"/code/legacy/img/out.png".to_string()),
            "{refs:?}"
        );
    }

    #[test]
    fn site_absolute_is_internal_and_foreign_absolute_is_not() {
        let mut got = cited_urls(
            r##"<a href="/blog/x/">x</a> <a href='/a.png'>i</a>
                <a href="https://grack.com/blog/y/#frag">abs</a>
                <a href="https://elsewhere.com/z">ext</a>
                <a href="//cdn.example/w">rel</a> <a href="#top">frag</a>"##,
            "/page/",
            "https://grack.com",
        );
        got.sort();
        assert_eq!(got, vec!["/a.png", "/blog/x/", "/blog/y/"]);
    }

    #[test]
    fn root_relative_and_css_url_and_externals() {
        let refs = cited_urls(
            r#"<img src="/a/b.png">@font-face{src:url('/css/f.woff2')}
               <a href="https://e.com/x.png">e</a><img src="//cdn/y.png">"#,
            "/page/",
            "https://grack.com",
        );
        assert!(refs.contains(&"/a/b.png".to_string()), "{refs:?}");
        assert!(refs.contains(&"/css/f.woff2".to_string()), "{refs:?}");
        assert!(
            !refs
                .iter()
                .any(|r| r.contains("e.com") || r.contains("cdn")),
            "external citations must not be treated as ours: {refs:?}"
        );
    }
}
