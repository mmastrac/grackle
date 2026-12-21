use super::*;

fn go(body: &str, w: Option<&BTreeMap<String, WidgetDef>>) -> String {
    expand(
        body,
        "t",
        w,
        &mut BTreeSet::new(),
        |_, _| Ok(None),
        |_| None,
        |e| Ok(format!("[{e}]")),
    )
    .unwrap()
}

#[test]
fn a_degenerate_tag_stays_verbatim() {
    assert_eq!(go("a {%} b", None), "a {%} b");
    assert_eq!(go("{%}", None), "{%}");
}

#[test]
fn a_degenerate_tag_inside_a_body() {
    let w = widgets(&[("box", "<b>{body}</b>")]);
    assert_eq!(
        go("{% box %}a {%} b{% endbox %}", Some(&w)),
        "<b>a {%} b</b>"
    );
}

fn widgets(pairs: &[(&str, &str)]) -> BTreeMap<String, WidgetDef> {
    pairs
        .iter()
        .map(|(k, v)| {
            (
                k.to_string(),
                WidgetDef {
                    template: v.to_string(),
                    head: None,
                },
            )
        })
        .collect()
}

#[test]
fn unknown_stays_verbatim() {
    assert_eq!(
        go("a {% foo %} b {{ bar }} c", None),
        "a {% foo %} b {{ bar }} c"
    );
}

#[test]
fn tag_and_var_handlers_fire() {
    let out = expand(
        "{% hi there %} / {{ x }}",
        "t",
        None,
        &mut BTreeSet::new(),
        |name, arg| {
            assert_eq!(name, "hi");
            Ok(Some(format!("<{arg}>")))
        },
        |inner| {
            assert_eq!(inner, "x");
            Some("X".into())
        },
        |_| Ok(String::new()),
    )
    .unwrap();
    assert_eq!(out, "<there> / X");
}

#[test]
fn paired_widget_takes_args_and_body() {
    let w = widgets(&[(
        "figure",
        "<figure><img src=\"{src}\" alt=\"{caption}\">{body}</figure>",
    )]);
    assert_eq!(
        go(
            r#"{% figure src="cat.png" caption="A cat" %}A caption{% endfigure %}"#,
            Some(&w)
        ),
        r#"<figure><img src="cat.png" alt="A cat">A caption</figure>"#
    );
}

#[test]
fn self_closing_widget_has_no_body_and_no_end_tag() {
    let w = widgets(&[("youtube", r#"<iframe src="https://x/{id}"></iframe>"#)]);
    assert_eq!(
        go(r#"a {% youtube id="abc" %} b"#, Some(&w)),
        r#"a <iframe src="https://x/abc"></iframe> b"#
    );
}

#[test]
fn arg_values_are_html_escaped() {
    let w = widgets(&[("q", "<b>{x}</b>")]);
    assert_eq!(
        go(r#"{% q x="<script>&" %}"#, Some(&w)),
        "<b>&lt;script&gt;&amp;</b>"
    );
}

#[test]
fn used_records_the_widgets_that_fired() {
    let w = widgets(&[("a", "A{body}"), ("b", "B"), ("c", "C")]);
    let mut used = BTreeSet::new();
    expand(
        "{% a %}x{% enda %} {% b %}",
        "t",
        Some(&w),
        &mut used,
        |_, _| Ok(None),
        |_| None,
        |_| Ok(String::new()),
    )
    .unwrap();
    assert_eq!(used.iter().cloned().collect::<Vec<_>>(), ["a", "b"]);
}

#[test]
fn bare_arg_is_an_expression_quoted_is_literal() {
    let w = widgets(&[("t", "<i>{a}</i><i>{b}</i>")]);
    assert_eq!(
        go(r#"{% t a=title b="raw" %}"#, Some(&w)),
        "<i>[title]</i><i>raw</i>"
    );
}
