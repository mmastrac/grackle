use anyhow::Result;
use std::collections::HashMap;
use std::path::Path;

use crate::pipeline::pull;
use crate::pipeline::types::{PageBody, SiteOutput, Stats};
use grackle_config::Config;
use grackle_markup::markdown::Doc;
use grackle_markup::util::decode_url;
use grackle_model::SiteDb;

pub(crate) fn resolve_citation(db: &SiteDb, url: &str) -> Vec<grackle_db::Key> {
    if let Some(k) = db.by_url.get(url) {
        return vec![k.clone()];
    }
    db.by_strong.get(url).cloned().unwrap_or_default()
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

/// Publishes on-demand rows that outputs cite, directly or not.
fn publish_cited(db: &SiteDb, out: &mut SiteOutput, site_url: &str) -> Result<usize> {
    let cited = |url: &str, bytes: &[u8]| match std::str::from_utf8(bytes) {
        Ok(text) => cited_urls(text, url, site_url),
        Err(_) => Vec::new(),
    };
    let mut frontier: Vec<String> = out.iter().flat_map(|(u, b)| cited(u, b)).collect();
    let mut published = 0;
    while let Some(url) = frontier.pop() {
        if out.contains_key(&url) {
            continue;
        }
        let Some((_, bytes)) = pull::on_demand(db, &url)? else {
            continue;
        };
        frontier.extend(cited(&url, &bytes));
        out.insert(url, bytes);
        published += 1;
    }
    Ok(published)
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
    themes: &grackle_assemble::theme::Themes,
    root: &Path,
    theme_dir: &Path,
    out_map: &mut SiteOutput,
    stats: &mut Stats,
) -> Result<grackle_assemble::assets::CssUrls> {
    let addressing = grackle_assemble::assets::Addressing::parse(&cfg.assets.addressing)?;
    let overlay = crate::shells::css::site_overlay(root, &db.style_dirs, stats);
    let mut urls = grackle_assemble::assets::CssUrls::default();

    let mut targets: Vec<Option<&str>> = vec![None];
    targets.extend(themes.names().filter(|n| *n != "default").map(Some));
    let mut declared: Vec<&grackle_media::fonts::FontDecl> = Vec::new();
    for theme in &targets {
        for decl in themes.get(*theme)?.fonts() {
            if !declared.contains(&decl) {
                declared.push(decl);
            }
        }
    }
    let fonts = grackle_media::fonts::FontStore::sync(
        &declared,
        root,
        &root.join("_cache/fonts"),
        &grackle_media::fonts::Http,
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
        let stable = grackle_assemble::theme::css_url(&cfg.site.baseurl, theme);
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
    linkspace: &grackle_graph::links::LinkSpace,
    out_map: &mut SiteOutput,
    stats: &mut Stats,
) -> Result<()> {
    crate::shells::search::search_pass(cfg, db, bodies, page_bodies, out_map, stats)?;
    for w in linkspace.take_warnings() {
        eprintln!("grackle: {w}");
    }
    Ok(())
}

pub(crate) fn citations(
    cfg: &Config,
    db: &SiteDb,
    out_map: &mut SiteOutput,
    stats: &mut Stats,
) -> Result<()> {
    stats.on_demand = publish_cited(db, out_map, &cfg.site.url)?;
    strip_view_markers(out_map);
    Ok(())
}

#[cfg(test)]
mod cited_url_test;
