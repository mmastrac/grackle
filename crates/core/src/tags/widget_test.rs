use super::*;
use std::collections::BTreeMap;

fn widgets() -> BTreeMap<String, grackle_source::config::WidgetDef> {
    let mut w = BTreeMap::new();
    w.insert(
        "callout".to_string(),
        grackle_source::config::WidgetDef {
            template: "<callout>\n<div>\n\n{body}\n\n</div>\n</callout>\n".to_string(),
            head: None,
        },
    );
    w
}

#[test]
fn dollar_math_desugars_to_the_math_widget() {
    let out = desugar_math("see $$a+b$$ now", "t", true).unwrap();
    assert_eq!(out, "see {% math %}a+b{% endmath %} now");
}

#[test]
fn math_inside_a_code_fence_is_left_alone() {
    let src = "before\n```\n$$x$$\n```\nafter $$y$$";
    let out = desugar_math(src, "t", true).unwrap();
    assert!(out.contains("```\n$$x$$\n```"), "{out}");
    assert!(out.contains("after {% math %}y{% endmath %}"), "{out}");
}

#[test]
fn math_without_a_math_widget_is_an_error() {
    let e = desugar_math("a $$b$$ c", "post.md", false)
        .unwrap_err()
        .to_string();
    assert!(e.contains("post.md") && e.contains("widget"), "{e}");
}

#[test]
fn an_unpaired_dollar_dollar_is_left_verbatim() {
    assert_eq!(desugar_math("a $$ b", "t", true).unwrap(), "a $$ b");
}

#[test]
fn widget_splices_body_into_wrapper() {
    let db = SiteDb::default();
    let w = widgets();
    let cx = Ctx {
        widgets: Some(&w),
        ..Ctx::new(&db, "", "t")
    };
    let out = expand("a\n\n{% callout %}\n**bold**\n{% endcallout %}\n\nb", &cx).unwrap();
    assert_eq!(
        out,
        "a\n\n<callout>\n<div>\n\n**bold**\n\n</div>\n</callout>\n\n\nb"
    );
}

#[test]
fn widget_body_is_expanded_recursively() {
    let db = SiteDb::default();
    let w = widgets();
    let cx = Ctx {
        widgets: Some(&w),
        ..Ctx::new(&db, "/b", "t")
    };
    let out = expand(
        "{% callout %}\nsee {{ site.baseurl }}/x\n{% endcallout %}",
        &cx,
    )
    .unwrap();
    assert!(out.contains("see /b/x"), "{out}");
}

#[test]
fn unterminated_widget_is_an_error_naming_the_source() {
    let db = SiteDb::default();
    let w = widgets();
    let cx = Ctx {
        widgets: Some(&w),
        ..Ctx::new(&db, "", "post.md")
    };
    let e = expand("{% callout %}\nnever closed", &cx)
        .unwrap_err()
        .to_string();
    assert!(e.contains("post.md"), "{e}");
    assert!(e.contains("endcallout"), "{e}");
}

#[test]
fn unregistered_paired_tag_stays_verbatim() {
    let db = SiteDb::default();
    let cx = Ctx::new(&db, "", "t");
    let src = "{% callout %}\nx\n{% endcallout %}";
    assert_eq!(expand(src, &cx).unwrap(), src);
}
