use super::{cited_urls, cited_urls_cited};

#[test]
fn a_spliced_view_is_not_a_citation_but_still_publishes() {
    let html = r#"<a href="/blog/real/">real</a>
            <!--grackle:view--><a href="/blog/listed/">listed</a><img src="/hero.png"><!--/grackle:view-->"#;
    let cited = cited_urls_cited(html, "/", "https://grack.com");
    assert!(cited.contains(&"/blog/real/".to_string()), "{cited:?}");
    assert!(
        !cited.contains(&"/blog/listed/".to_string()),
        "an arrangement link must not count as a citation: {cited:?}"
    );
    let all = cited_urls(html, "/", "https://grack.com");
    assert!(all.contains(&"/blog/listed/".to_string()), "{all:?}");
    assert!(all.contains(&"/hero.png".to_string()), "{all:?}");
}

#[test]
fn a_relative_citation_resolves_against_the_citing_url() {
    let refs = cited_urls(
        r#"<img src="screen1.png"><a href="../img/out.png">x</a>"#,
        "/code/legacy/romtool/",
        "https://grack.com",
    );
    assert!(
        refs.contains(&"/code/legacy/romtool/screen1.png".to_string()),
        "{refs:?}"
    );
    assert!(
        refs.contains(&"/code/legacy/img/out.png".to_string()),
        "{refs:?}"
    );
}

#[test]
fn site_absolute_is_internal_and_foreign_absolute_is_not() {
    let mut got = cited_urls(
        r##"<a href="/blog/x/">x</a> <a href='/a.png'>i</a>
                <a href="https://grack.com/blog/y/#frag">abs</a>
                <a href="https://elsewhere.com/z">ext</a>
                <a href="//cdn.example/w">rel</a> <a href="#top">frag</a>"##,
        "/page/",
        "https://grack.com",
    );
    got.sort();
    assert_eq!(got, vec!["/a.png", "/blog/x/", "/blog/y/"]);
}

#[test]
fn root_relative_and_css_url_and_externals() {
    let refs = cited_urls(
        r#"<img src="/a/b.png">@font-face{src:url('/css/f.woff2')}
               <a href="https://e.com/x.png">e</a><img src="//cdn/y.png">"#,
        "/page/",
        "https://grack.com",
    );
    assert!(refs.contains(&"/a/b.png".to_string()), "{refs:?}");
    assert!(refs.contains(&"/css/f.woff2".to_string()), "{refs:?}");
    assert!(
        !refs
            .iter()
            .any(|r| r.contains("e.com") || r.contains("cdn")),
        "external citations must not be treated as ours: {refs:?}"
    );
}
