use grackle_core::pipeline::SiteOutput;
use grackle_model::{Key, Row, SiteDb};
use grackle_source::config::Config;
use std::collections::BTreeMap;
use std::path::Path;

pub use grackle_testkit::{site, PNG};

fn open(dir: &Path, profile: Option<&str>) -> (Config, SiteDb) {
    let cfg = Config::load_profile(&dir.join("grackle.toml"), profile).expect("the config loads");
    let db = grackle_source::load(&cfg).expect("the site loads");
    (cfg, db)
}

pub fn load(dir: &Path) -> SiteDb {
    open(dir, None).1
}

pub fn render(dir: &Path) -> SiteOutput {
    built(dir).0
}

pub fn built(dir: &Path) -> (SiteOutput, SiteDb) {
    render_profile(dir, None)
}

pub fn render_profile(dir: &Path, profile: Option<&str>) -> (SiteOutput, SiteDb) {
    let (cfg, mut db) = open(dir, profile);
    let (out, _) = grackle_core::pipeline::render_site(&cfg, &mut db).expect("the site renders");
    let _ = std::fs::remove_dir_all(dir.join("_cache"));
    (out, db)
}

pub fn try_render(dir: &Path) -> anyhow::Result<SiteOutput> {
    let cfg = Config::load(&dir.join("grackle.toml"))?;
    let mut db = grackle_source::load(&cfg)?;
    let rendered = grackle_core::pipeline::render_site(&cfg, &mut db);
    let _ = std::fs::remove_dir_all(dir.join("_cache"));
    Ok(rendered?.0)
}

pub fn load_err(dir: &Path) -> String {
    let cfg = Config::load(&dir.join("grackle.toml")).expect("the config loads");
    format!(
        "{:#}",
        grackle_source::load(&cfg).expect_err("the site must not load")
    )
}

pub fn build_err(dir: &Path) -> String {
    let (cfg, mut db) = open(dir, None);
    let e = match grackle_core::pipeline::render_site(&cfg, &mut db) {
        Ok(_) => panic!("the render must fail"),
        Err(e) => format!("{e:#}"),
    };
    let _ = std::fs::remove_dir_all(dir.join("_cache"));
    e
}

pub fn row<'a>(db: &'a SiteDb, rel: &str) -> &'a Row {
    db.rows
        .get(&Key::new(rel))
        .unwrap_or_else(|| panic!("no row at {rel}"))
}

pub fn picture_count(db: &SiteDb) -> usize {
    db.by_name.values().map(|v| v.len()).sum()
}

pub fn text(out: &SiteOutput, route: &str) -> String {
    String::from_utf8(
        out.get(route)
            .unwrap_or_else(|| panic!("no route at {route}, routes: {:?}", out.keys()))
            .clone(),
    )
    .expect("the output is utf-8")
}

pub fn utf8_lossy(out: SiteOutput) -> BTreeMap<String, String> {
    out.into_iter()
        .map(|(u, b)| (u, String::from_utf8_lossy(&b).into_owned()))
        .collect()
}

pub fn sitemap_locs(xml: &str) -> Vec<String> {
    xml.lines()
        .filter_map(|l| l.strip_prefix("<loc>")?.strip_suffix("</loc>"))
        .map(|u| u.trim_start_matches("https://example.com").to_string())
        .collect()
}

pub fn sitemap_urls(dir: &Path, route: &str) -> Vec<String> {
    sitemap_locs(&text(&render(dir), route))
}

pub const COLLECTIONS: &str = r#"[[collections]]
name = "objects"

  [[collections.rules]]
  match = "pics/**/*.png"
  route = "/{path}"
  on_demand = true
  defaults = { shell = "raw" }

[[collections]]
name = "entries"
source = "."

  [[collections.rules]]
  match = { pattern = "**/*.md", front_matter = true }
  route = "/{stem}/"
  defaults = { shell = "html" }

  [[collections.rules]]
  match = "**/*"
  route = "/{path}"
  defaults = { shell = "raw" }
"#;
