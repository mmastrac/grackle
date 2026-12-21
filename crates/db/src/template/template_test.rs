use super::*;

#[test]
fn malformed_templates_fail_the_same_way_in_both() {
    for bad in ["{unclosed", "closed}", "{}"] {
        assert!(render(bad, |_| Some("v".into())).is_err(), "render {bad:?}");
        assert!(tokens(bad).is_err(), "tokens {bad:?}");
    }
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
