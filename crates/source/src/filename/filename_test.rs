use super::*;

fn locale_axis() -> BTreeMap<&'static str, &'static [String]> {
    let vals: &'static [String] = Box::leak(vec!["en".into(), "fr".into()].into_boxed_slice());
    BTreeMap::from([("locale", vals)])
}

#[test]
fn axis_suffix_strips_to_logical_stem() {
    let axes = locale_axis();
    let patterns = [
        FilePattern::compile("{stem}.{axis:locale}", &axes).unwrap(),
        FilePattern::compile("{stem}", &axes).unwrap(),
    ];
    let fr = extract(&patterns, "dal.fr").unwrap();
    assert_eq!(fr.logical_stem, "dal");
    assert_eq!(fr.axes.get("locale").map(String::as_str), Some("fr"));

    let en = extract(&patterns, "dal").unwrap();
    assert_eq!(en.logical_stem, "dal");
    assert!(en.axes.is_empty());
}
