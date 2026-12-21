use super::*;

#[test]
fn resolver_rewrites_and_fails_loud() {
    let doc = render_doc_with("[a](x.md) and [b](https://e.com/)", &|_, href| {
        Ok(match href {
            "x.md" => Some("/x/".to_string()),
            _ => None,
        })
    })
    .unwrap();
    assert!(doc.whole.contains(r#"href="/x/""#), "{}", doc.whole);
    assert!(
        doc.whole.contains(r#"href="https://e.com/""#),
        "{}",
        doc.whole
    );
    let err = render_doc_with("[a](nope.md)", &|_, _| anyhow::bail!("no such source"));
    let Err(e) = err else {
        panic!("a resolver error must fail the render")
    };
    assert!(format!("{e:#}").contains("no such source"), "{e:#}");
}
