use anyhow::{bail, Context, Result};

use super::Ctx;
use crate::passes::preview::{
    member_rows, pagination_parts, resolve_view_theme, route_intro, view_base_collection,
};
use crate::pipeline::bodies::{Place, Renderer};
use crate::pipeline::emit::{self, Frame, Main, Trees};
use grackle_assemble::chain;
use grackle_assemble::outline;
use grackle_assemble::parts;
use grackle_assemble::theme::Theme;
use grackle_config::View;
use grackle_model::{Route, Row};
use grackle_source::store::split_front_matter;

/// Renders a listing that no source file arranges.
pub(crate) fn render(ctx: &Ctx, r: &Route, view: &str, v: &View) -> Result<String> {
    let cfg = ctx.cfg;
    let (theme, subtheme) = resolve_view_theme(ctx.themes, r, v.theme.as_deref(), || {
        match ctx.unanimous_theme(r) {
            Some(n) => (Some(n), None),
            None => ctx.themes.site_default(),
        }
    });
    let row_thm = ctx.themes.get(theme)?;
    let lang = ctx.pairing_member(r);
    let (title, trail) = grackle_graph::trails::listing_title_and_trail(cfg, ctx.db, view, v, r)?;
    let main = row_thm.fragments.render(&parts::page_row(
        &title,
        &r.url,
        trail,
        route_intro(cfg, v, view, r, ctx.linkspace, &lang)?,
        faces(ctx, r, view, v, row_thm)?,
        pagination_parts(cfg, ctx.db, view, v, r)?,
    ));
    let frame = Frame {
        row: None,
        title,
        url: &r.url,
        lang,
        theme,
        subtheme,
        heads: &[],
    };
    emit::wrap(ctx, r, &frame, main)
}

/// Renders the members of a view.
fn faces(ctx: &Ctx, r: &Route, view: &str, v: &View, theme: &Theme) -> Result<String> {
    let layout = v
        .layout
        .as_deref()
        .with_context(|| format!("view {view}: a page needs a layout (member face)"))?;
    if layout == "tree" {
        let rows: Vec<&Row> = r
            .members
            .iter()
            .filter_map(|k| ctx.db.rows.get(k))
            .collect();
        let outline_of = |row: &Row| {
            let doc = ctx.bodies.of_row(row);
            doc.map(|d| outline::heading_tree(&d.headings(), 2, 3))
                .unwrap_or_default()
        };
        let spec = chain::TreeSpec {
            view,
            first_child: v.first_child.as_deref(),
            next_sibling: v.next_sibling.as_deref(),
            depth: v.depth,
        };
        return chain::tree_faces(spec, theme, &rows, &r.url, &outline_of)
            .with_context(|| format!("view {view}"));
    }
    let items = member_rows(
        ctx.cfg,
        theme.schemas(),
        &|src: &str| ctx.asset_of(src),
        ctx.db,
        view,
        &r.members,
        ctx.thumbs,
        ctx.bodies,
        |k| ctx.objects.contains(k),
    )?;
    chain::member_faces(theme, layout, v.variant.as_deref(), &items)
        .with_context(|| format!("view {view}"))
}

/// Renders a listing inside the source file that places it.
pub(crate) fn landing(
    ctx: &Ctx,
    r: &Route,
    view: &str,
    v: &View,
    trees: &mut Trees,
) -> Result<Option<String>> {
    let (cfg, db) = (ctx.cfg, ctx.db);
    let Some(content) = r.content.as_deref().or(v.content.as_deref()) else {
        return Ok(None);
    };
    let loc_owned = cfg.pairing_member(r);
    let loc = loc_owned.as_str();

    let sibs = db.by_logical.get(content).cloned().unwrap_or_default();
    let row = sibs
        .iter()
        .filter_map(|k| db.rows.get(k))
        .find(|p| cfg.pairing_member(*p) == loc)
        .or_else(|| {
            let canon = cfg.pairing_canonical().unwrap_or("");
            sibs.iter()
                .filter_map(|k| db.rows.get(k))
                .find(|p| cfg.pairing_member(*p) == canon)
        });
    let Some(row) = row else { return Ok(None) };
    let src = &row.path;

    if view_base_collection(cfg, view).is_none() {
        return Ok(None);
    }
    let (theme, subtheme) = resolve_view_theme(ctx.themes, r, v.theme.as_deref(), || {
        ctx.themes.resolve(row.theme.as_deref())
    });
    let row_thm = ctx.themes.get(theme)?;
    let mut embed_html = faces(ctx, r, view, v, row_thm)?;
    if let Some(p) = pagination_parts(cfg, db, view, v, r)? {
        embed_html.push_str(&row_thm.fragments.render(&p));
    }

    let text =
        std::fs::read_to_string(src).with_context(|| format!("reading {}", src.display()))?;
    let body = split_front_matter(&text).2;
    let tag = format!("{{% view {view} %}}");
    if !body.contains(&tag) {
        bail!(
            "view {view}: content {} never places {tag} — the claimed row \
             owns the arrangement, and without the embed the view's rows \
             are unreachable",
            row.rel.display()
        );
    }

    const SENTINEL: &str = "<!--grackle:landing-embed-->";
    let renderer = Renderer {
        cfg,
        db,
        site: ctx.site,
        thumbs: ctx.thumbs,
        links: ctx.linkspace,
    };
    let place = Place {
        url: &r.url,
        lang: loc,
        theme: row_thm,
        embed: Some((view, SENTINEL)),
    };
    let (doc, _) = renderer.one(row, &place)?;
    let frag = doc.whole.replace(SENTINEL, &embed_html);

    let title = match &row.title {
        Some(title) => title.clone(),
        None => grackle_graph::trails::listing_title_and_trail(cfg, db, view, v, r)?.0,
    };
    let own = outline::own_toc(row, &doc);
    let frame = Frame {
        row: Some(row),
        title,
        url: &r.url,
        lang: loc.to_string(),
        theme,
        subtheme,
        heads: &doc.heads,
    };
    let main = Main {
        row,
        body: &frag,
        blocks: None,
        tree: true,
        trail: emit::tree_trail(ctx, r, &frame),
        section: emit::section_parts(ctx, trees, &row.rel, &r.url, &own),
    };
    emit::document(ctx, r, &frame, main).map(Some)
}
