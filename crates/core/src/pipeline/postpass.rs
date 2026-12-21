//! Post-emit: citations, on-demand publish, search and CSS shells.

use anyhow::{Context, Result};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;

use crate::config::Config;
use crate::markdown::Doc;
use crate::model::{Route, SiteDb};
use crate::pipeline::types::{PageBody, SiteOutput, Stats};
use crate::util::decode_url;

/// The profile's forced fields, applied wherever a route is minted. Minting an
/// output is the graph event, so both minting seams here call this pair rather
/// than each restating it.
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

/// The citation half of `Route.inputs`, added once the bytes exist.
///
/// `load::join_arrangement` filled every edge planning knows: the row a route
/// renders, a landing's claimed body, a view's members, the rows behind a
/// fold's selected routes. The rest of the row-level closure is cited rows, and
/// a citation is a fact about finished output, since `{% image %}` expands to
/// markup no body contains.
///
/// Reads the unfenced scan (`cited_urls`), the one on-demand publishing uses.
/// A spliced arrangement's links do not count as citations for the backlink
/// graph, but an image a listing arranged is still an input to the bytes.
///
/// Cited URLs that name no row are skipped rather than recorded: an
/// output->output edge is `route_members`, and an external link is not an edge
/// at all.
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

/// The inputs one cited URL names. Both halves of the citation seam read this,
/// so the pull and the join cannot disagree about what an address means.
///
/// `by_url` answers a canonical address uniquely. `by_strong` answers a hash
/// address with a list, because the address is a pure function of the bytes and
/// inputs holding one byte string share it. Over-approximating costs a rebuild
/// one extra output to reconsider, while dropping an edge ships a stale page.
///
/// Returns an empty vec for a URL in neither index: an external link, or an
/// output, whose edge is `route_members`.
pub(crate) fn resolve_citation(db: &SiteDb, url: &str) -> Vec<grackle_db::Key> {
    if let Some(k) = db.by_url.get(url) {
        return vec![k.clone()];
    }
    db.by_strong.get(url).cloned().unwrap_or_default()
}

/// Every internal citation of every finished output, by the URL it was
/// published at.
///
/// Each document is scanned against its own URL, because a citation is usually
/// relative: `code/legacy/romtool/index.html` says `<img src="screen1.png">`.
/// Binary entries fail the UTF-8 gate and cite nothing.
///
/// One scan serves both consumers, on-demand publishing and the join's
/// citation edges, so the join's closure costs no second pass over the site.
pub(crate) fn citation_map(out: &SiteOutput, site_url: &str) -> Vec<(String, Vec<String>)> {
    out.iter()
        .filter_map(|(u, b)| std::str::from_utf8(b).ok().map(|t| (u, t)))
        .filter_map(|(u, t)| {
            let c = cited_urls(t, u, site_url);
            (!c.is_empty()).then(|| (u.clone(), c))
        })
        .collect()
}

/// Remove the `{% view %}` fence comments from the finished output. Only
/// touches the few pages that carry them. Binary entries fail the UTF-8 gate
/// and are skipped.
pub(crate) fn strip_view_markers(out: &mut SiteOutput) {
    for bytes in out.values_mut() {
        strip_markers(bytes);
    }
}

/// The per-page half of [`strip_view_markers`], so `pull` can finish one
/// materialized output the way the build pass finishes the whole map.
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

/// Enter the artifacts `thumbs_pass` published into the outputs database, with
/// the edges and the parameters that say what they are.
///
/// A rendition is an output of its input: one `Route` per distinct address,
/// carrying `inputs` (the rows whose bytes fed the transform) and `rendition`
/// (the parameters it was made with). That pair is the reproduction recipe.
/// The edge runs input -> output, because the transform reads the input's bytes
/// rather than the original output's. See `graph.rs`.
///
/// An output whose finished bytes embed a rendition address gains a facts edge
/// to it (`route_members`), since it read the rendition's URL, which planning
/// already knows. It also gains content edges to the rows behind the rendition,
/// whose bytes its address is a function of. Those content edges matter where
/// an affordance shows a rendition and links nothing else: a listing with a
/// hero picture cites only `/static/{hash}`, so without them editing that image
/// would ship a stale listing.
///
/// Runs at build, like `materialize_referenced`: a rendition exists because a
/// citation asked for it, and citations live in finished bytes. The CLI's
/// load-only surfaces (`explain`, `query pull`) therefore do not see these
/// outputs.
pub(crate) fn join_renditions(
    db: &mut SiteDb,
    thumbs: &crate::thumbs::Renditions,
    cited: &[(String, Vec<String>)],
) {
    if thumbs.is_empty() {
        return;
    }
    let forced = forced_fields(db);

    // One output per address, its inputs every source whose bytes landed there.
    // The union is over rows, so a source no rule admitted contributes an
    // artifact with no edge rather than a dangling key.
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
            // A rendition's canonical address is its strong address: the
            // content store minted it rather than a rule.
            strong_url: Some(address.clone()),
            inputs: inputs.clone(),
            rendition: Some(*rendition),
            ..Route::new(address.clone())
        };
        apply_forced(&mut route, &forced);
        db.routes.push(route);
    }

    // The citing edges. A citation writes the baseurl-bearing URL while an
    // output's key carries none, so both spellings are indexed.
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

/// Publish a row on demand because something referenced it.
///
/// Runs after the write pass, because the references live in finished output.
/// A body alone is not enough: `{% image %}` expands to `<a href='/assets/...'>`
/// so markup that does not exist at load time cites the original, and the
/// shell's chrome cites favicons and a stylesheet that no body contains.
///
/// A fixpoint. Materializing a static HTML file or a stylesheet can introduce
/// references of its own. Each round only ever adds rows from a finite set and
/// a row materializes once, so the loop is monotone and needs no iteration
/// bound. `cited` is both seed and output: the caller scanned every finished
/// document once (`citation_map`), this pass reads that as its frontier and
/// appends an entry for each file it materializes, and `join_citations` then
/// reads the whole of it.
///
/// A citation is a URL and `db.by_url` is the inputs database's address index,
/// so resolving one walks a content edge to the input at its far end. The test
/// for "have I materialized this already" is the join's own `output` column,
/// which is `None` for an on-demand row until this pass sets it.
pub(crate) fn materialize_referenced(
    db: &mut SiteDb,
    out_map: &mut SiteOutput,
    site_url: &str,
    cited: &mut Vec<(String, Vec<String>)>,
) -> Result<usize> {
    // Nothing to pull: no input publishes lazily, so no edge this pass walks
    // can end at an unminted output. Two shapes qualify: an `on_demand` row,
    // whose rule deferred its route, and an embed-addressed row, which has no
    // route to defer and publishes at its strong address.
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
                // An input that already lands is not the pull's to mint.
                if row.output.is_some() {
                    continue;
                }
                // Where this input publishes, and whether it publishes lazily
                // at all: its strong address if the policy gave it one, else
                // its own URL, and then only if its rule deferred the route.
                let at = match &row.strong_url {
                    Some(s) => s.clone(),
                    None if row.on_demand => row.url.clone(),
                    None => continue, // lands eagerly, or never
                };
                // Another input with the same bytes already published at this
                // address, so there is one artifact and this row is its second
                // input. The edge joins the existing output rather than minting
                // a second one over it.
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
                // A materialized text file can cite more, and those citations
                // are edges like any other, so they join the map rather than
                // only the frontier.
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
                    // The second address slot on the output side. For
                    // an output the policy minted this equals `url`: the hash
                    // address is where the artifact landed, because no rule
                    // gave it another one.
                    strong_url: strong,
                    // The content edge, minted with the output it points at.
                    inputs: vec![key.clone()],
                    ..Route::new(at.clone())
                };
                apply_forced(&mut route, &forced);
                // A lazily-published row's `output` is `None` for the whole of
                // the build's queryable life and becomes `Some` here, the
                // moment a reference materialized it. A filter runs upstream of
                // this pass, so it always sees the unreferenced answer.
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

/// Internal URLs a document cites, excluding a listing's spliced `{% view %}`
/// arrangement, resolved against the URL the document was published at.
///
/// The relation consumers (backlinks and `links_to`) read this. On-demand
/// publishing reads `cited_urls` directly, because an image referenced only by
/// an arrangement still has to be published.
pub(crate) fn cited_urls_cited(text: &str, base_url: &str, site_url: &str) -> Vec<String> {
    cited_urls(&strip_spliced_views(text), base_url, site_url)
}

/// Blank out the innards of every spliced `{% view %}` region so a listing's
/// arrangement links do not read as citations. The view splicer emits HTML
/// comment markers around each region, and everything between a matched pair
/// becomes spaces, so offsets are preserved.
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
                // Keep the markers (harmless), drop what they wrap.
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

/// Internal URLs a document cites, via `href`, `src` or CSS `url(...)`,
/// resolved against the URL the document was published at.
pub(crate) fn cited_urls(text: &str, base_url: &str, site_url: &str) -> Vec<String> {
    let dir = match base_url.rfind('/') {
        Some(i) => &base_url[..=i],
        None => "/",
    };
    let mut out = Vec::new();
    let mut push = |u: &str| {
        let u = u.split('#').next().unwrap_or(u);
        let u = u.split('?').next().unwrap_or(u);
        // Our own absolute form is internal. Anyone else's is external.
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
        // Collapse `.` and `..` so `../img/a.png` names the same URL the
        // route map does. The trailing slash survives: a route URL carries
        // one and the backlink graph matches on the whole string.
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
/// Compile every theme's stylesheet and resolve the URL each is linked at, per
/// `[assets] addressing`. Runs ahead of `emit`: in `hashed` mode a sheet's URL
/// is a function of its compiled bytes, so the pages that link it must render
/// knowing the resolved URL. The bytes land in `out_map` at that URL, and the
/// returned [`CssUrls`] carries the theme-to-URL map for the render passes.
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
        // The base theme's chain is empty: one synthesized member.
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

/// The search index shell and the link warnings drained after render.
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

/// Citations, on-demand publish, rendition joins, strip splice markers.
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

    /// An arrangement's links are not citations. The backlink view skips a
    /// spliced `{% view %}` region while on-demand publishing keeps it, so an
    /// image only an arrangement references still gets published.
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
        // Publishing still sees everything inside the splice.
        let all = cited_urls(html, "/", "https://grack.com");
        assert!(all.contains(&"/blog/listed/".to_string()), "{all:?}");
        assert!(all.contains(&"/hero.png".to_string()), "{all:?}");
    }

    /// A scanner that only accepts root-relative hrefs misses most of a corpus
    /// organised as page bundles: 572 of 838 assets went unpublished.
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

    /// Our own absolute form is internal, anyone else's is external, and a
    /// fragment or query is dropped from the target.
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
