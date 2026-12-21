use super::*;

#[test]
fn rewrites_a_resolved_href_and_leaves_the_rest() {
    let html = r#"<p><a href="foo.md">x</a> <a href="https://e.com/">y</a></p>"#;
    let out = resolve_links(html, &|_, h| {
        Ok((h == "foo.md").then(|| "/blog/foo/".to_string()))
    })
    .unwrap();
    assert!(out.contains(r#"href="/blog/foo/""#), "{out}");
    assert!(out.contains(r#"href="https://e.com/""#), "{out}");
}

#[test]
fn a_resolver_error_fails_the_build() {
    let html = r#"<a href="gone.md">x</a>"#;
    let e = resolve_links(html, &|_, _| anyhow::bail!("dangling")).unwrap_err();
    assert!(e.to_string().contains("dangling"), "{e}");
}

#[test]
fn leaves_a_bare_fragment_otherwise_untouched() {
    let html = r#"<div class="x"><img src='/static/a.png' alt=''><br></div>"#;
    let out = resolve_links(html, &|_, _| Ok(None)).unwrap();
    assert_eq!(out, html);
}
