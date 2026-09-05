//! Built-in fold shells and related site artifacts.
//!
//! Map/fold vocabulary and the `renders` rule live in `grackle_source::shell`.
//! This module holds the serializations those names select: atom, sitemap,
//! search, CSS, and registered script shells.

pub mod atom;
pub mod css;
pub mod modified;
pub mod script;
pub mod search;
pub mod sitemap;

use crate::model::Route;
use crate::passes::Ctx;
use anyhow::Result;

/// One fold shell's bytes for a route. Returns `None` for routes that are
/// not folds this module serializes. Search stays out: it is a multi-output
/// pass (`search_pass`) whose extra artifacts share one index build.
pub(crate) fn fold(ctx: &Ctx, r: &Route) -> Result<Option<Vec<u8>>> {
    let Some(view) = &r.view else { return Ok(None) };
    let Some(v) = ctx.cfg.views.get(view) else {
        return Ok(None);
    };
    let Some(shell) = v.shell.as_deref() else {
        return Ok(None);
    };
    match shell {
        "atom" => Ok(Some(atom::one(
            ctx.db,
            ctx.site,
            ctx.bodies,
            ctx.page_bodies,
            r,
        ))),
        "sitemap" => Ok(Some(sitemap::one(ctx.db, ctx.site, r))),
        name => match ctx.cfg.shells.get(name) {
            Some(def) => script::one(
                ctx.db,
                ctx.site,
                ctx.bodies,
                ctx.page_bodies,
                ctx.root_path(),
                r,
                view,
                name,
                &def.command,
            )
            .map(Some),
            None => Ok(None),
        },
    }
}
