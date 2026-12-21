use super::*;

#[test]
fn malformed_templates_agree() {
    for bad in ["{unclosed", "closed}", "{}"] {
        assert!(render(bad, |_| Some("v".into())).is_err(), "render {bad:?}");
        assert!(tokens(bad).is_err(), "tokens {bad:?}");
    }
}

#[test]
fn numeric_colon_pads() {
    assert_eq!(render("{month:02}", |_| Some("3".into())).unwrap(), "03");
    assert_eq!(tokens("{group:month:02}").unwrap(), vec!["group:month"]);
    assert_eq!(
        render("{group:month:02}", |k| (k == "group:month")
            .then(|| "3".into()))
        .unwrap(),
        "03"
    );
}
