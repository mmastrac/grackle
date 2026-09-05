#![allow(dead_code)]

use grackle_core::model::SiteDb;
use std::path::{Path, PathBuf};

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

/// Loads the site at `dir` and returns its `SiteDb`.
/// Panics if the config or the site fails to load.
pub fn load(dir: &Path) -> SiteDb {
    let cfg =
        grackle_core::config::Config::load(&dir.join("grackle.toml")).expect("the config loads");
    grackle_source::load(&cfg).expect("the site loads")
}

/// Loads and renders the site at `dir` and returns the output map.
/// Panics if any step fails. `render_site` writes `_cache/` under `dir`, and
/// this deletes it so the next render of the same tree starts from source.
pub fn render(dir: &Path) -> grackle_core::build::SiteOutput {
    let cfg =
        grackle_core::config::Config::load(&dir.join("grackle.toml")).expect("the config loads");
    let mut db = grackle_source::load(&cfg).expect("the site loads");
    let (out, _) = grackle_core::build::render_site(&cfg, &mut db).expect("the site renders");
    let _ = std::fs::remove_dir_all(dir.join("_cache"));
    out
}

/// `render`, also returning the `SiteDb` the render wrote into.
pub fn built(dir: &Path) -> (grackle_core::build::SiteOutput, SiteDb) {
    let cfg =
        grackle_core::config::Config::load(&dir.join("grackle.toml")).expect("the config loads");
    let mut db = grackle_source::load(&cfg).expect("the site loads");
    let (out, _) = grackle_core::build::render_site(&cfg, &mut db).expect("the site renders");
    let _ = std::fs::remove_dir_all(dir.join("_cache"));
    (out, db)
}

/// `built` with the config profile `profile` applied. `None` is the plain
/// config.
pub fn render_profile(
    dir: &Path,
    profile: Option<&str>,
) -> (grackle_core::build::SiteOutput, SiteDb) {
    let cfg = grackle_core::config::Config::load_profile(&dir.join("grackle.toml"), profile)
        .expect("the config loads");
    let mut db = grackle_source::load(&cfg).expect("the site loads");
    let (out, _) = grackle_core::build::render_site(&cfg, &mut db).expect("the site renders");
    let _ = std::fs::remove_dir_all(dir.join("_cache"));
    (out, db)
}

/// Returns the load error, with its cause chain, for a site that must fail
/// to load.
/// Panics if the config fails to load or the site loads.
pub fn load_err(dir: &Path) -> String {
    let cfg =
        grackle_core::config::Config::load(&dir.join("grackle.toml")).expect("the config loads");
    format!(
        "{:#}",
        grackle_source::load(&cfg).expect_err("the site must not load")
    )
}

/// Returns the render error, with its cause chain, for a site that loads and
/// must fail to render.
/// Panics if the load fails or the render succeeds.
pub fn build_err(dir: &Path) -> String {
    let cfg =
        grackle_core::config::Config::load(&dir.join("grackle.toml")).expect("the config loads");
    let mut db = grackle_source::load(&cfg).expect("the site loads");
    let e = match grackle_core::build::render_site(&cfg, &mut db) {
        Ok(_) => panic!("the render must fail"),
        Err(e) => format!("{e:#}"),
    };
    let _ = std::fs::remove_dir_all(dir.join("_cache"));
    e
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
    let out = render(dir);
    let xml = String::from_utf8(
        out.get(route)
            .unwrap_or_else(|| panic!("no route at {route}, routes: {:?}", out.keys()))
            .clone(),
    )
    .expect("a sitemap is utf-8");
    sitemap_locs(&xml)
}
