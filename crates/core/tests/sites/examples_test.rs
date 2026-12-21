use std::path::Path;

use grackle_source::config::Config;

#[test]
fn examples_build() {
    let examples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../examples");
    for name in ["field-notes", "minimal", "raw", "theme-preview"] {
        let config = examples.join(name).join("grackle.toml");
        let cfg = Config::load(&config).unwrap_or_else(|e| panic!("{name}: {e:#}"));
        let mut db = grackle_source::load(&cfg).unwrap_or_else(|e| panic!("{name}: {e:#}"));
        let (out, _) = grackle_core::pipeline::render_site(&cfg, &mut db)
            .unwrap_or_else(|e| panic!("{name}: {e:#}"));
        assert!(out.contains_key("/"), "{name} has no home page");
    }
}
