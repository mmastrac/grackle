use super::*;

#[test]
fn a_key_is_quoted_only_when_toml_needs_it() {
    assert_eq!(key_name("draft"), "draft");
    assert_eq!(key_name("og-title_2"), "og-title_2");
    assert_eq!(key_name("og:title"), "\"og:title\"");
    assert_eq!(key_name(".draft"), "\".draft\"");
    assert_eq!(key_name("shortcut icon"), "\"shortcut icon\"");
}
