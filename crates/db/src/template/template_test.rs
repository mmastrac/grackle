use super::*;

fn pairs(kv: &[(&str, &str)]) -> Vec<(String, String)> {
    kv.iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

#[test]
fn renders_with_padding() {
    let p = pairs(&[
        ("year", "2014"),
        ("month", "12"),
        ("day", "6"),
        ("slug", "foo"),
    ]);
    let url = render("/blog/{year}/{month:02}/{day:02}/{slug}/", |k| param(&p, k)).unwrap();
    assert_eq!(url, "/blog/2014/12/06/foo/");
}

#[test]
fn padding_is_a_minimum_not_a_width() {
    let p = pairs(&[("n", "12345")]);
    assert_eq!(render("{n:02}", |k| param(&p, k)).unwrap(), "12345");
}

#[test]
fn unknown_token_is_an_error() {
    let e = render("/x/{nope}/", |_| None).unwrap_err().to_string();
    assert!(e.contains("unknown token {nope}"), "{e}");
}

#[test]
fn reports_tokens_in_order_with_duplicates() {
    assert_eq!(
        tokens("/{a}/{b:02}/{a}").unwrap(),
        vec!["a", "b", "a"],
        "a caller checking what it can supply needs every mention"
    );
}

#[test]
fn doubled_braces_are_literal() {
    assert_eq!(render("{{{x}}}", |_| Some("v".into())).unwrap(), "{v}");
    assert_eq!(render("{{}}", |_| None).unwrap(), "{}");
    assert!(
        tokens("{{x}}").unwrap().is_empty(),
        "an escaped brace names no token"
    );
}

#[test]
fn malformed_templates_fail_the_same_way_in_both() {
    for bad in ["{unclosed", "closed}", "{}"] {
        assert!(render(bad, |_| Some("v".into())).is_err(), "render {bad:?}");
        assert!(tokens(bad).is_err(), "tokens {bad:?}");
    }
}

#[test]
fn a_non_numeric_colon_is_a_namespace_not_a_pad() {
    assert_eq!(tokens("{axis:theme}").unwrap(), vec!["axis:theme"]);
    assert_eq!(
        render("/{axis:theme}/", |k| (k == "axis:theme")
            .then(|| "ledger".into()))
        .unwrap(),
        "/ledger/"
    );
}

#[test]
fn a_trailing_numeric_colon_is_still_the_pad() {
    assert_eq!(render("{month:02}", |_| Some("3".into())).unwrap(), "03");
    assert_eq!(tokens("{group:month:02}").unwrap(), vec!["group:month"]);
    assert_eq!(
        render("{group:month:02}", |k| (k == "group:month")
            .then(|| "3".into()))
        .unwrap(),
        "03"
    );
}

#[test]
fn classify_splits_on_the_first_colon() {
    assert_eq!(classify("year"), (None, "year"));
    assert_eq!(classify("axis:theme"), (Some("axis"), "theme"));
    assert_eq!(classify("group:month"), (Some("group"), "month"));
}
