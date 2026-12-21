use super::*;
use std::collections::BTreeMap;

fn base_types() -> BTreeMap<String, String> {
    BTreeMap::from([
        ("md".into(), "text/markdown".into()),
        ("xml".into(), "application/xml".into()),
        ("json".into(), "application/json".into()),
        ("txt".into(), "text/plain".into()),
        ("png".into(), "image/png".into()),
        ("jpg".into(), "image/jpeg".into()),
        ("jpeg".into(), "image/jpeg".into()),
        ("gif".into(), "image/gif".into()),
        ("webp".into(), "image/webp".into()),
        ("svg".into(), "image/svg+xml".into()),
        ("ico".into(), "image/x-icon".into()),
        ("avif".into(), "image/avif".into()),
    ])
}

#[test]
fn alt_media_type_names_only_non_html_forms() {
    let types = base_types();
    assert_eq!(
        alt_media_type("/notes/one.md", &types),
        Some("text/markdown".into())
    );
    assert_eq!(
        alt_media_type("/feed.xml", &types),
        Some("application/xml".into())
    );
    assert_eq!(
        alt_media_type("/static/cover.jpg", &types),
        Some("image/jpeg".into())
    );
    assert_eq!(
        alt_media_type("/favicon.ico", &types),
        Some("image/x-icon".into())
    );
    assert_eq!(alt_media_type("/ledger/notes/one/", &types), None);
    assert_eq!(alt_media_type("/page.html", &types), None);
}
