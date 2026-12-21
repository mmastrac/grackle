use super::*;

#[test]
fn the_base_stylesheet_compiles() {
    for with_skin in [false, true] {
        let css = css(with_skin);
        assert!(!css.is_empty(), "base stylesheet compiled to nothing");
        assert!(
            css.contains("--measure"),
            "base stylesheet should bind the token vocabulary: {}",
            &css[..css.len().min(200)]
        );
        assert!(
            css.contains("text-wrap: balance"),
            "the heading ladder always ships"
        );
        assert_eq!(
            css.contains("border-left: calc(var(--border) * 3)"),
            with_skin,
            "the skins ship only when asked for (with_skin={with_skin})"
        );
    }
}

#[test]
fn the_base_fragments_load() {
    let schemas = crate::parts::Schemas::engine_only();
    let sources = base_sources();
    crate::assemble::Fragments::load(sources, &schemas).expect("base fragments load");
}
