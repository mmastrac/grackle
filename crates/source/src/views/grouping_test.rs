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
fn subdivision_chain_accumulates_params() {
    let p = post(Some("2022-03-16"), &[]);
    let chain = vec!["date.year".to_string(), "date.month".to_string()];
    let combos = key_combos(&p, &chain);
    assert_eq!(combos.len(), 1);
    let params: Vec<(String, String)> = combos[0].iter().flat_map(|k| k.params.clone()).collect();
    assert!(
        params.contains(&("year".into(), "2022".into())),
        "{params:?}"
    );
    assert!(params.contains(&("month".into(), "3".into())), "{params:?}");
    let key: Vec<String> = combos[0].iter().map(|k| k.sort.display()).collect();
    assert_eq!(key.join("-"), "2022-03");
}

#[test]
fn undated_rows_are_absent_from_date_partitions() {
    let p = post(None, &["rust"]);
    assert!(key_combos(&p, &["date.year".into()]).is_empty());
    assert_eq!(key_combos(&p, &["tags".into()]).len(), 1);
}

#[test]
fn tags_multi_key_a_row() {
    let p = post(Some("2022-03-16"), &["c", "rust"]);
    let combos = key_combos(&p, &["tags".into()]);
    assert_eq!(combos.len(), 2);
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

#[test]
fn any_typed_field_groups() {
    use grackle_model::Row;
    use std::path::PathBuf;
    let mut p = Row {
        path: PathBuf::new(),
        rel: PathBuf::from("recipes/carbonara.md"),
        version: 0,
        url: "/recipes/carbonara/".into(),
        rendered: true,
        size: 0,
        title: Some("Carbonara".into()),
        order: None,
        theme: None,
        shell: None,
        fields: Default::default(),
        images: Default::default(),
        logical: "recipes/carbonara.md".into(),
        claimed: false,
        ..Default::default()
    };
    p.fields
        .insert("locale".into(), grackle_db::Value::Str("en".into()));
    p.fields
        .insert("course".into(), filter::Value::Str("dinner".into()));
    let combos = key_combos(&p, &["course".into()]);
    assert_eq!(combos.len(), 1);
    let params = &combos[0][0].params;
    assert!(
        params.contains(&("key".into(), "dinner".into())),
        "{params:?}"
    );
    assert!(
        params.contains(&("course".into(), "dinner".into())),
        "{params:?}"
    );

    p.fields.clear();
    assert!(key_combos(&p, &["course".into()]).is_empty());

    assert!(key_combos(&p, &["date.year".into()]).is_empty());
    p.fields.insert(
        "date".into(),
        grackle_db::filter::Value::Str("2026-07-01".into()),
    );
    let combos = key_combos(&p, &["date.year".into(), "date.month".into()]);
    assert_eq!(combos.len(), 1);
    let params: Vec<_> = combos[0].iter().flat_map(|k| k.params.clone()).collect();
    assert!(
        params.contains(&("year".into(), "2026".into())),
        "{params:?}"
    );
    assert!(params.contains(&("month".into(), "7".into())), "{params:?}");
}
