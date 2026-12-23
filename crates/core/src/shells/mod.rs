pub mod atom;
pub mod css;
pub mod modified;
pub mod script;
pub mod search;
pub mod sitemap;

use crate::passes::Ctx;
use anyhow::{bail, Result};
use grackle_model::Route;

pub(crate) fn fold(ctx: &Ctx, r: &Route, view: &str, shell: &str) -> Result<Vec<u8>> {
    match shell {
        "atom" => Ok(atom::one(ctx.db, ctx.site, ctx.bodies, ctx.page_bodies, r)),
        "sitemap" => Ok(sitemap::one(ctx.db, ctx.site, r)),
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
            ),
            None => bail!("view {view}: unknown shell {name:?}"),
        },
    }
}
