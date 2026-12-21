use super::*;

fn locale_axis() -> BTreeMap<&'static str, &'static [String]> {
    let vals: &'static [String] = Box::leak(vec!["en".into(), "fr".into()].into_boxed_slice());
    BTreeMap::from([("locale", vals)])
}

#[test]
fn parses_standard_post_filename() {
    let axes = BTreeMap::new();
    let f = FilePattern::compile("{date.year}-{date.month}-{date.day}-{slug}", &axes).unwrap();
    let k = f.parse("2014-12-06-the-next-decade-part-2").unwrap();
    assert_eq!(k.get("date.year"), Some("2014"));
    assert_eq!(k.get("date.month"), Some("12"));
    assert_eq!(k.get("date.day"), Some("06"));
    assert_eq!(k.get("slug"), Some("the-next-decade-part-2"));
    assert_eq!(k.logical_stem, "2014-12-06-the-next-decade-part-2");
    assert_eq!(
        dates_from_captures(&k.captures)
            .unwrap()
            .get("date")
            .map(String::as_str),
        Some("2014-12-06")
    );
}

#[test]
fn an_axis_member_is_literal() {
    for m in ["c++", "a(b", "a.c", "x|y"] {
        let vals: &'static [String] =
            Box::leak(vec!["en".to_string(), m.to_string()].into_boxed_slice());
        let axes = BTreeMap::from([("k", vals)]);
        let p =
            FilePattern::compile("{stem}.{axis:k}", &axes).unwrap_or_else(|e| panic!("{m:?}: {e}"));
        assert!(p.parse(&format!("doc.{m}")).is_some(), "{m:?}");
        assert!(p.parse("a.c").is_none(), "{m:?} matched a.c");
    }
}

#[test]
fn bare_year_token_is_rejected() {
    let axes = BTreeMap::new();
    let e = FilePattern::compile("{year}-{month}-{day}-{slug}", &axes)
        .unwrap_err()
        .to_string();
    assert!(e.contains("{date.year}"), "{e}");
}

#[test]
fn legacy_format_does_not_match_standard_names() {
    let axes = BTreeMap::new();
    let legacy = FilePattern::compile("{date.month}-{date.day}-{date.year}-{slug}", &axes).unwrap();
    assert!(legacy.parse("2014-12-06-the-next-decade").is_none());
}

#[test]
fn a_format_yields_only_the_tokens_it_names() {
    let axes = BTreeMap::new();
    let slug_only = FilePattern::compile("{slug}", &axes).unwrap();
    let k = slug_only.parse("caret").unwrap();
    assert_eq!(k.get("slug"), Some("caret"));
    assert!(k.get("date.year").is_none());

    let with_lit = FilePattern::compile("notes-{slug}", &axes).unwrap();
    let k = with_lit.parse("notes-caret").unwrap();
    assert_eq!(k.get("slug"), Some("caret"));
    assert_eq!(k.logical_stem, "notes-caret");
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

#[test]
fn a_dirless_pattern_takes_the_basename() {
    let axes = BTreeMap::new();
    let patterns = [
        FilePattern::compile("{order}-{stem}", &axes).unwrap(),
        FilePattern::compile("{stem}", &axes).unwrap(),
    ];
    let m = extract(&patterns, "20-more/5-deep").expect("a match");
    assert_eq!(m.get("order"), Some("5"));
    assert_eq!(m.get("stem"), Some("deep"));
}

#[test]
fn a_pattern_naming_a_slash_spans() {
    let axes = locale_axis();
    let patterns = [
        FilePattern::compile("{axis:locale}/{stem}", &axes).unwrap(),
        FilePattern::compile("{stem}", &axes).unwrap(),
    ];
    let m = extract(&patterns, "fr/notes").expect("a match");
    assert_eq!(m.logical_stem, "notes");
}

#[test]
fn dated_axis_suffix() {
    let axes = locale_axis();
    let patterns = [
        FilePattern::compile(
            "{date.year}-{date.month}-{date.day}-{slug}.{axis:locale}",
            &axes,
        )
        .unwrap(),
        FilePattern::compile("{date.year}-{date.month}-{date.day}-{slug}", &axes).unwrap(),
    ];
    let fr = extract(&patterns, "2026-01-01-hello.fr").unwrap();
    assert_eq!(fr.logical_stem, "2026-01-01-hello");
    assert_eq!(fr.get("slug"), Some("hello"));
    assert_eq!(fr.axes.get("locale").map(String::as_str), Some("fr"));
}

#[test]
fn order_prefix_extracts_and_strips_from_identity() {
    let axes = BTreeMap::new();
    let patterns = [
        FilePattern::compile("{order}-{stem}", &axes).unwrap(),
        FilePattern::compile("{stem}", &axes).unwrap(),
    ];
    let k = extract(&patterns, "10-install").unwrap();
    assert_eq!(k.get("order"), Some("10"));
    assert_eq!(k.get("stem"), Some("install"));
    assert_eq!(k.logical_stem, "install");
    let k = extract(&patterns, "intro-install").unwrap();
    assert!(k.get("order").is_none());
    assert_eq!(k.logical_stem, "intro-install");
}

#[test]
fn order_composes_with_the_locale_suffix_in_one_pattern() {
    let axes = locale_axis();
    let patterns = [
        FilePattern::compile("{order}-{stem}.{axis:locale}", &axes).unwrap(),
        FilePattern::compile("{order}-{stem}", &axes).unwrap(),
    ];
    let k = extract(&patterns, "20-themes.fr").unwrap();
    assert_eq!(k.get("order"), Some("20"));
    assert_eq!(k.logical_stem, "themes");
    assert_eq!(k.axes.get("locale").map(String::as_str), Some("fr"));
}

#[test]
fn dirs_patterns_map_components_and_carry_the_immediate_order() {
    let e = compile_dirs(&["{date.year}-{stem}".into()])
        .unwrap_err()
        .to_string();
    assert!(e.contains("no meaning on a directory"), "{e}");

    let pats = compile_dirs(&["{order}-{stem}".into()]).unwrap();
    let (mapped, ord) = logical_dir(&pats, std::path::Path::new("guide/20-more"));
    assert_eq!(mapped, std::path::Path::new("guide/more"));
    assert_eq!(ord.as_deref(), Some("20"));

    let (mapped, ord) = logical_dir(&pats, std::path::Path::new("10-a/plain"));
    assert_eq!(mapped, std::path::Path::new("a/plain"));
    assert!(ord.is_none());
}

#[test]
fn published_field_components() {
    let axes = BTreeMap::new();
    let f = FilePattern::compile("{published.year}-{published.month}-{slug}", &axes).unwrap();
    let k = f.parse("2020-3-hello").unwrap();
    assert_eq!(
        dates_from_captures(&k.captures)
            .unwrap()
            .get("published")
            .map(String::as_str),
        Some("2020-03-01")
    );
}
