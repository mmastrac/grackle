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

fn crumb(label: &str, url: Option<&str>) -> PartMap {
    let mut c = PartMap::new("crumb");
    c.set("label", Part::Text(label.into()));
    if let Some(u) = url {
        c.set("url", Part::Text(u.into()));
    }
    c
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
fn empty_part_deletes_element() {
    let f = frags(&[(
            "row",
            r#"<article><time data-slot="date"></time><section data-slot="content"></section></article>"#,
        )])
        .unwrap();
    let mut m = PartMap::new("row");
    m.set("content", Part::Html("x".into()));
    let out = f.render(&m);
    assert!(!out.contains("<time"), "{out}");
    let f = frags(&[
        (
            "row",
            r#"<article><div data-slot="tags" data-fragment="tag"></div></article>"#,
        ),
        ("tag", r#"<a data-slot="name"></a>"#),
    ])
    .unwrap();
    let m = PartMap::new("row");
    assert_eq!(f.render(&m), r#"<article data-kind="row"></article>"#);
}

#[test]
fn stream_maps_child_fragment_per_item() {
    let f = frags(&[
        (
            "row",
            r#"<nav data-slot="crumbs" data-fragment="crumb"></nav>"#,
        ),
        (
            "crumb",
            r#"<span><a data-slot-href="url" data-slot="label"></a></span>"#,
        ),
    ])
    .unwrap();
    let mut m = PartMap::new("row");
    m.set(
        "crumbs",
        Part::Stream(vec![crumb("Home", Some("/")), crumb("16", None)]),
    );
    let out = f.render(&m);
    assert_eq!(
        out,
        r#"<nav data-slot="crumbs" data-kind="row"><span data-kind="crumb"><a href="/" data-slot="label">Home</a></span><span data-kind="crumb"><a data-slot="label">16</a></span></nav>"#
    );
}

#[test]
fn map_part_renders_named_fragment() {
    let f = frags(&[
            (
                "row",
                r#"<div><nav data-slot="pagination" data-fragment="pagination"></nav></div>"#,
            ),
            (
                "pagination",
                r#"<div><a data-slot-href="prev">Prev</a><ol data-slot="pages" data-fragment="page_link"></ol></div>"#,
            ),
            (
                "page_link",
                r#"<li><a data-slot-href="url" data-slot="n"></a></li>"#,
            ),
        ])
        .unwrap();
    let mut m = PartMap::new("row");
    m.set(
        "pagination",
        Part::Map(
            crate::parts::pagination(
                2,
                &[
                    "/blog/".into(),
                    "/blog/page/2".into(),
                    "/blog/page/3".into(),
                ],
            )
            .unwrap(),
        ),
    );
    let out = f.render(&m);
    assert!(out.contains(r#"<a href="/blog/">Prev</a>"#), "{out}");
    assert!(
        out.contains(r#"<li data-kind="page_link"><a data-slot="n">2</a></li>"#),
        "{out}"
    );
    assert!(
        out.contains(r#"<a href="/blog/page/3" data-slot="n">3</a>"#),
        "{out}"
    );
}

#[test]
fn facts_stamp_data_attributes_on_root() {
    let f = frags(&[(
        "row",
        r#"<article><section data-slot="content"></section></article>"#,
    )])
    .unwrap();
    let mut m = PartMap::new("row");
    m.set("tree", Part::Flag(true));
    m.set("content", Part::Html("x".into()));
    let out = f.render(&m);
    assert!(
        out.starts_with(r#"<article data-kind="row" data-tree>"#),
        "{out}"
    );
}

#[test]
fn unknown_slot_is_a_load_error_naming_the_knowns() {
    let e = frags(&[("row", r#"<h2 data-slot="titel"></h2>"#)]).unwrap_err();
    let msg = format!("{e}");
    assert!(msg.contains("row.html:1"), "{msg}");
    assert!(msg.contains("unknown slot `titel`"), "{msg}");
    assert!(msg.contains("title") && msg.contains("url"), "{msg}");
}

#[test]
fn missing_child_fragment_falls_back_to_canonical() {
    let f = frags(&[("row", r#"<nav data-slot="crumbs"></nav>"#)]).unwrap();
    let mut m = PartMap::new("row");
    m.set(
        "crumbs",
        Part::Stream(vec![crumb("Home", Some("/")), crumb("16", None)]),
    );
    let out = f.render(&m);
    assert!(out.contains(r#"<section data-kind="crumb">"#), "{out}");
    assert!(
        out.contains(r#"<a data-slot="url" href="/">/</a>"#),
        "{out}"
    );
    assert!(
        out.contains(r#"<span data-slot="label">16</span>"#),
        "{out}"
    );
}

#[test]
fn missing_root_fragment_is_the_null_theme() {
    let f = frags(&[]).unwrap();
    let mut m = PartMap::new("row");
    m.set("title", Part::Text("T".into()));
    m.set("content", Part::Html("<p>x</p>".into()));
    let out = f.render(&m);
    assert!(out.starts_with(r#"<section data-kind="row">"#), "{out}");
    assert!(
        out.contains(r#"<div data-slot="content"><p>x</p></div>"#),
        "{out}"
    );
}

#[test]
fn fact_slot_and_void_content_slot_are_load_errors() {
    let e = frags(&[("row", r#"<b data-slot="tree"></b>"#)]).unwrap_err();
    assert!(format!("{e}").contains("is a fact"), "{e}");
    let e = frags(&[("row", r#"<img data-slot="title">"#)]).unwrap_err();
    assert!(format!("{e}").contains("void element <img>"), "{e}");
}

#[test]
fn attr_slot_must_name_a_text_part() {
    let e = frags(&[("row", r#"<a data-slot-href="tags">x</a>"#)]).unwrap_err();
    assert!(format!("{e}").contains("must name a text part"), "{e}");
}

#[test]
fn malformed_html_is_a_load_error() {
    for (src, want) in [
        (r#"<div><p>x</div>"#, "closes <p>"),
        (r#"<div>x"#, "never closed"),
        (r#"<div class=x>y</div>"#, "double-quoted"),
    ] {
        let e = frags(&[("raw", src)]).unwrap_err();
        assert!(format!("{e}").contains(want), "{src} -> {e}");
    }
}

#[test]
fn comments_doctype_script_pass_through() {
    let f = frags(&[(
            "raw",
            "<!doctype html>\n<!-- c -->\n<div><script>if (1 < 2) x();</script><section data-slot=\"content\"></section></div>",
        )])
        .unwrap();
    let mut m = PartMap::new("raw");
    m.set("content", Part::Html("y".into()));
    let out = f.render(&m);
    assert!(out.contains("<!doctype html>"), "{out}");
    assert!(out.contains("<!-- c -->"), "{out}");
    assert!(out.contains("if (1 < 2) x();"), "{out}");
}

#[test]
fn unknown_kind_filename_is_a_load_error() {
    let e = frags(&[("sidebar", "<div></div>")]).unwrap_err();
    assert!(format!("{e}").contains("no layout kind `sidebar`"), "{e}");
}

#[test]
fn variants_bind_their_base_kind_and_render_by_choice() {
    let f = frags(&[
        ("row", r#"<article><h2 data-slot="title"></h2></article>"#),
        (
            "row--card",
            r#"<a data-slot-href="url" data-slot="title"></a>"#,
        ),
    ])
    .unwrap();
    let mut m = PartMap::new("row");
    m.set("title", Part::Text("T".into()));
    m.set("url", Part::Text("/x/".into()));
    assert!(f
        .render_with(&m, Some("card"))
        .starts_with(r#"<a href="/x/""#));
    assert!(f.render_with(&m, None).starts_with("<article"));
    assert!(f.render_with(&m, Some("nope")).starts_with("<article"));
}

#[test]
fn data_fragment_selects_a_variant_and_must_resolve() {
    let f = frags(&[
        (
            "row",
            r#"<nav data-slot="pagination" data-fragment="pagination--compact"></nav>"#,
        ),
        (
            "pagination--compact",
            r#"<a data-slot-href="prev">prev</a>"#,
        ),
        ("pagination", r#"<div></div>"#),
    ])
    .unwrap();
    let mut m = PartMap::new("row");
    let mut p = PartMap::new("pagination");
    p.set("prev", Part::Text("/older/".into()));
    m.set("pagination", Part::Map(p));
    assert!(
        f.render(&m).contains(r#"<a href="/older/""#),
        "{}",
        f.render(&m)
    );

    let e = frags(&[(
        "row",
        r#"<nav data-slot="pagination" data-fragment="nope"></nav>"#,
    )])
    .unwrap_err();
    assert!(format!("{e}").contains("names no fragment"), "{e}");

    let e = frags(&[
        (
            "row",
            r#"<nav data-slot="pagination" data-fragment="crumb"></nav>"#,
        ),
        ("crumb", r#"<span data-slot="label"></span>"#),
        ("pagination", r#"<div></div>"#),
    ])
    .unwrap_err();
    assert!(format!("{e}").contains("binds kind"), "{e}");
}

#[test]
fn inline_fragment_defines_a_child_when_no_file() {
    let f = Fragments::parse(vec![source("row", r#"<nav data-slot="crumbs" data-fragment="crumb"><span><a data-slot-href="url" data-slot="label"></a></span></nav>"#, "row.html")])
        .unwrap();
    assert!(f.has("crumb"), "inline registered crumb");
    let mut m = PartMap::new("row");
    m.set(
        "crumbs",
        Part::Stream(vec![crumb("Home", Some("/")), crumb("Here", None)]),
    );
    let out = f.render(&m);
    assert!(out.contains(r#"href="/""#), "{out}");
    assert!(out.contains("Home"), "{out}");
    assert!(out.contains("Here"), "{out}");
}

#[test]
fn file_fragment_wins_over_inline() {
    let f = Fragments::parse(vec![
            source("row", r#"<nav data-slot="crumbs" data-fragment="crumb"><span data-slot="label">INLINE</span></nav>"#, "row.html"),
            source("crumb", r#"<span><a data-slot="label"></a></span>"#, "crumb.html"),
        ])
        .unwrap();
    let mut m = PartMap::new("row");
    m.set("crumbs", Part::Stream(vec![crumb("File", None)]));
    let out = f.render(&m);
    assert!(out.contains("File"), "{out}");
    assert!(!out.contains("INLINE"), "file must win: {out}");
}

#[test]
fn whitespace_only_hole_does_not_register_a_fragment() {
    let f = Fragments::parse(vec![source(
        "row",
        "<nav data-slot=\"crumbs\" data-fragment=\"crumb\">\n\t  \n</nav>",
        "row.html",
    )])
    .unwrap();
    assert!(!f.has("crumb"), "whitespace is not an inline body");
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

#[test]
fn overlay_inline_replaces_base_inline() {
    let mut f = Fragments::parse(vec![source("row", r#"<nav data-slot="crumbs" data-fragment="crumb"><span data-slot="label">BASE</span></nav>"#, "row.html")])
        .unwrap();
    f.overlay(vec![source("row", r#"<nav data-slot="crumbs" data-fragment="crumb"><span class="crumb" data-slot="label"></span></nav>"#, "theme/row.html")])
        .unwrap();
    let mut m = PartMap::new("row");
    m.set("crumbs", Part::Stream(vec![crumb("Here", None)]));
    let out = f.render(&m);
    assert!(
        out.contains(r#"class="crumb""#),
        "theme inline must win: {out}"
    );
    assert!(!out.contains("BASE"), "{out}");
}

#[test]
fn unknown_slot_inside_inline_fails_against_child_kind() {
    let e = frags(&[(
        "row",
        r#"<nav data-slot="crumbs" data-fragment="crumb"><span data-slot="titel"></span></nav>"#,
    )])
    .unwrap_err()
    .to_string();
    assert!(e.contains("unknown slot `titel`"), "{e}");
    assert!(e.contains("`crumb`"), "{e}");
}
