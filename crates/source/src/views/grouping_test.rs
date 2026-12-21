use super::*;
use grackle_model::Row;

fn post(date: Option<&str>, tags: &[&str]) -> Row {
    let mut r = Row::default();
    if let Some(d) = date {
        r.fields
            .insert("date".into(), grackle_db::Value::Str(d.into()));
    }
    if !tags.is_empty() {
        r.fields.insert(
            "tags".into(),
            grackle_db::Value::str_list(tags.iter().map(|t| t.to_string())),
        );
    }
    r
}

#[test]
fn months_sort_numerically_not_lexically() {
    let month = |d| key_combos(&post(Some(d), &[]), &["date.month".to_string()]);
    let (march, december) = (month("2022-03-16"), month("2022-12-16"));
    assert!(
        march[0][0].sort < december[0][0].sort,
        "March must sort before December"
    );
    assert_eq!(march[0][0].sort.display(), "03");
    assert_eq!(
        key_combos(&post(Some("2022-03-16"), &[]), &["date.year".to_string()])[0][0]
            .sort
            .display(),
        "2022"
    );
}
