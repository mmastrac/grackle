#![allow(dead_code)]

use grackle_core::build::SiteOutput;
use grackle_core::config::Config;
use grackle_core::model::{Key, Row, SiteDb};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// A 2 by 3 pixel RGB PNG with a real header, so `image_dimensions` reads
/// `(2, 3)` from it.
pub const PNG: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x03, 0x08, 0x02, 0x00, 0x00, 0x00, 0x36, 0x88, 0x49,
    0xd6, 0x00, 0x00, 0x00, 0x16, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0x60, 0x10, 0x91, 0x03,
    0x21, 0x2e, 0x11, 0x39, 0x2e, 0x10, 0x4b, 0x44, 0x0e, 0x88, 0x00, 0x0d, 0x49, 0x01, 0x69, 0x37,
    0x8b, 0x8f, 0x82, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
];

/// Writes `files` under a fresh temp directory named `grackle-{prefix}-{who}`
/// and returns its path.
/// Any earlier tree of that name is deleted first. Tests run in parallel, so
/// the pair `prefix`, `who` must be unique per test.
pub fn site<B: AsRef<[u8]>>(prefix: &str, who: &str, files: &[(&str, B)]) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("grackle-{prefix}-{who}"));
    let _ = std::fs::remove_dir_all(&dir);
    for (rel, body) in files {
        let p = dir.join(rel);
        std::fs::create_dir_all(p.parent().expect("a file has a directory")).unwrap();
        std::fs::write(&p, body).unwrap();
    }
    dir
}

fn open(dir: &Path, profile: Option<&str>) -> (Config, SiteDb) {
    let cfg = Config::load_profile(&dir.join("grackle.toml"), profile).expect("the config loads");
    let db = grackle_source::load(&cfg).expect("the site loads");
    (cfg, db)
}

/// Loads the site at `dir` and returns its `SiteDb`.
/// Panics if the config or the site fails to load.
pub fn load(dir: &Path) -> SiteDb {
    open(dir, None).1
}

/// Loads and renders the site at `dir` and returns the output map.
/// Panics if any step fails. `render_site` writes `_cache/` under `dir`, and
/// this deletes it so the next render of the same tree starts from source.
pub fn render(dir: &Path) -> SiteOutput {
    built(dir).0
}

/// `render`, also returning the `SiteDb` the render wrote into.
pub fn built(dir: &Path) -> (SiteOutput, SiteDb) {
    render_profile(dir, None)
}

/// `built` with the config profile `profile` applied. `None` is the plain
/// config.
pub fn render_profile(dir: &Path, profile: Option<&str>) -> (SiteOutput, SiteDb) {
    let (cfg, mut db) = open(dir, profile);
    let (out, _) = grackle_core::build::render_site(&cfg, &mut db).expect("the site renders");
    let _ = std::fs::remove_dir_all(dir.join("_cache"));
    (out, db)
}

/// Loads and renders the site at `dir`, returning the first error of config
/// load, site load or render with no context added. `_cache/` is deleted
/// whether or not the render succeeded.
pub fn try_render(dir: &Path) -> anyhow::Result<SiteOutput> {
    let cfg = Config::load(&dir.join("grackle.toml"))?;
    let mut db = grackle_source::load(&cfg)?;
    let rendered = grackle_core::build::render_site(&cfg, &mut db);
    let _ = std::fs::remove_dir_all(dir.join("_cache"));
    Ok(rendered?.0)
}

/// Returns the load error, with its cause chain, for a site that must fail
/// to load.
/// Panics if the config fails to load or the site loads.
pub fn load_err(dir: &Path) -> String {
    let cfg = Config::load(&dir.join("grackle.toml")).expect("the config loads");
    format!(
        "{:#}",
        grackle_source::load(&cfg).expect_err("the site must not load")
    )
}

/// Returns the render error, with its cause chain, for a site that loads and
/// must fail to render.
/// Panics if the load fails or the render succeeds.
pub fn build_err(dir: &Path) -> String {
    let (cfg, mut db) = open(dir, None);
    let e = match grackle_core::build::render_site(&cfg, &mut db) {
        Ok(_) => panic!("the render must fail"),
        Err(e) => format!("{e:#}"),
    };
    let _ = std::fs::remove_dir_all(dir.join("_cache"));
    e
}

/// Returns the row loaded from `rel`.
/// Panics if no row has that path.
pub fn row<'a>(db: &'a SiteDb, rel: &str) -> &'a Row {
    db.rows
        .get(&Key::new(rel))
        .unwrap_or_else(|| panic!("no row at {rel}"))
}

/// Returns the number of rows in the name index, which holds the rows an
/// objects glob matched.
pub fn picture_count(db: &SiteDb) -> usize {
    db.by_name.values().map(|v| v.len()).sum()
}

/// Returns the output at `route` as a string.
/// Panics if `route` is absent from the output or its bytes are not utf-8.
pub fn text(out: &SiteOutput, route: &str) -> String {
    String::from_utf8(
        out.get(route)
            .unwrap_or_else(|| panic!("no route at {route}, routes: {:?}", out.keys()))
            .clone(),
    )
    .expect("the output is utf-8")
}

/// Returns every output as a string, with invalid utf-8 replaced.
pub fn utf8_lossy(out: SiteOutput) -> BTreeMap<String, String> {
    out.into_iter()
        .map(|(u, b)| (u, String::from_utf8_lossy(&b).into_owned()))
        .collect()
}

/// Returns a sitemap's `<loc>` entries as site-relative paths.
/// Every io test declares `url = "https://example.com"`, and that prefix is
/// stripped. The sitemap writer puts each `<loc>` on its own line, which is
/// what the line parse depends on.
pub fn sitemap_locs(xml: &str) -> Vec<String> {
    xml.lines()
        .filter_map(|l| l.strip_prefix("<loc>")?.strip_suffix("</loc>"))
        .map(|u| u.trim_start_matches("https://example.com").to_string())
        .collect()
}

/// Renders the site at `dir` and returns `sitemap_locs` of the output at
/// `route`.
/// Panics if `route` is absent from the output.
pub fn sitemap_urls(dir: &Path, route: &str) -> Vec<String> {
    sitemap_locs(&text(&render(dir), route))
}
