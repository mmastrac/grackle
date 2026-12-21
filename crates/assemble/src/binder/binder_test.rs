use super::*;

fn frags(sources: &[(&str, &str)]) -> Result<Fragments> {
    let schemas = crate::parts::Schemas::engine_only();
    Fragments::load(
        sources
            .iter()
            .map(|(k, s)| source(k, s, &format!("{k}.html")))
            .collect(),
        &schemas,
    )
}

fn source(name: &str, text: &str, file: &str) -> Source {
    Source {
        name: name.into(),
        text: text.into(),
        file: file.into(),
    }
}

#[test]
fn scalar_fill_escapes_and_html_is_trusted() {
    let f = frags(&[(
        "row",
        r#"<article><h2 data-slot="title"></h2><section data-slot="content"></section></article>"#,
    )])
    .unwrap();
    let mut m = PartMap::new("row");
    m.set("title", Part::Text("A <b> & B".into()));
    m.set("content", Part::Html("<p>hi</p>".into()));
    let out = f.render(&m);
    assert_eq!(
        out,
        r#"<article data-kind="row"><h2 data-slot="title">A &lt;b&gt; &amp; B</h2><section data-slot="content"><p>hi</p></section></article>"#
    );
}

#[test]
fn overlay_keeps_base_inlines_when_parent_is_replaced() {
    let mut f = Fragments::parse(vec![source(
        "row",
        r#"<nav data-slot="crumbs" data-fragment="crumb"><span data-slot="label"></span></nav>"#,
        "row.html",
    )])
    .unwrap();
    assert!(f.has("crumb"));
    f.overlay(vec![source(
        "row",
        r#"<nav data-slot="crumbs" data-fragment="crumb"></nav>"#,
        "theme/row.html",
    )])
    .unwrap();
    assert!(f.has("crumb"), "base inline must survive parent overlay");
    let schemas = crate::parts::Schemas::engine_only();
    f.validate_against(&schemas).unwrap();
}
