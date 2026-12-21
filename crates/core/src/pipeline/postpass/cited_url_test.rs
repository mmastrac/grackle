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
