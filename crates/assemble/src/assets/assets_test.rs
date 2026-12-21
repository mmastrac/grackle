use super::*;

#[test]
fn stable_is_the_convention_untouched() {
    let a = Addressing::parse("stable").unwrap();
    assert_eq!(a.css_url("", "/css/main.css", b"body{}"), "/css/main.css");
    assert_eq!(a.css_url("", "/css/main.css", b"other"), "/css/main.css");
}

#[test]
fn hashed_is_the_content_address_and_moves_with_the_bytes() {
    let a = Addressing::parse("hashed").unwrap();
    let one = a.css_url("", "/css/main.css", b"body{}");
    assert!(
        one.starts_with("/static/") && one.ends_with(".css"),
        "{one}"
    );
    assert_ne!(one, a.css_url("", "/css/main.css", b"body{ }"));
    assert_eq!(one, a.css_url("", "/css/other.css", b"body{}"));
}

#[test]
fn baseurl_prefixes_the_hashed_address() {
    let a = Addressing::parse("hashed").unwrap();
    assert!(a.css_url("/blog", "/x", b"z").starts_with("/blog/static/"));
}

#[test]
fn an_unknown_mode_is_a_build_error_naming_the_vocabulary() {
    let e = format!("{:#}", Addressing::parse("buster").unwrap_err());
    assert!(e.contains("stable") && e.contains("hashed"), "{e}");
}

#[test]
fn the_default_theme_is_none_or_default() {
    let mut u = CssUrls::default();
    u.insert(None, "/static/abc.css".into());
    assert_eq!(u.of("", None), "/static/abc.css");
    assert_eq!(u.of("", Some("default")), "/static/abc.css");
}
