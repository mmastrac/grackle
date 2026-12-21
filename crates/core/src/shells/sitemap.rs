use std::fmt::Write as _;

use grackle_assemble::render::{self, Site};
use grackle_model::SiteDb;

pub(crate) fn xml(entries: &[(String, Option<String>)]) -> String {
    let mut s = String::with_capacity(64 * 1024);
    s.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    s.push_str("<urlset xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xsi:schemaLocation=\"http://www.sitemaps.org/schemas/sitemap/0.9 http://www.sitemaps.org/schemas/sitemap/0.9/sitemap.xsd\" xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\">\n");
    for (loc, lastmod) in entries {
        s.push_str("<url>\n");
        let _ = writeln!(s, "<loc>{loc}</loc>");
        if let Some(lm) = lastmod {
            let _ = writeln!(s, "<lastmod>{lm}</lastmod>");
        }
        s.push_str("</url>\n");
    }
    s.push_str("</urlset>\n");
    s
}

pub(crate) fn one(db: &SiteDb, site: &Site<'_>, fold: &grackle_model::Route) -> Vec<u8> {
    let entries: Vec<(String, Option<String>)> = fold
        .route_members
        .iter()
        .filter_map(|k| db.routes.get(k))
        .map(|r| {
            let loc = site.absolute(&r.url);
            let lastmod = db
                .row_by_url(&r.url)
                .and_then(super::modified::of)
                .map(render::xmlschema);
            (loc, lastmod)
        })
        .collect();
    xml(&entries).into_bytes()
}
