use super::*;

#[test]
fn the_families_do_not_overlap() {
    for m in MAP {
        assert!(!is_fold(m), "{m} is in both families");
    }
    assert!(is_map(VIEW_DEFAULT), "the view default is a map shell");
}

#[test]
fn the_document_family_is_the_non_raw_map_shells() {
    for name in DOCUMENT {
        assert!(is_map(name), "{name} is not even a map shell");
    }
    assert!(!is_document("raw"), "raw wraps nothing");
    for f in FOLD {
        assert!(!is_document(f), "{f} is a fold");
    }
}

#[test]
fn a_row_renders_iff_it_has_identity_or_a_document_shell() {
    assert!(renders(true, None));
    assert!(renders(true, Some("raw")));
    assert!(renders(false, Some("html")));
    assert!(renders(false, Some("light_html")));
    assert!(!renders(false, Some("raw")));
    assert!(!renders(false, None));
}

#[test]
fn only_an_identity_less_document_shell_is_degenerate() {
    assert_eq!(degenerate(false, Some("html")), Some("html"));
    assert_eq!(degenerate(false, Some("light_html")), Some("light_html"));
    assert_eq!(degenerate(true, Some("html")), None);
    assert_eq!(degenerate(false, Some("raw")), None);
    assert_eq!(degenerate(false, None), None);
}

#[test]
fn the_retired_spellings_are_gone() {
    for old in ["none", "light"] {
        assert!(!is_map(old) && !is_fold(old), "{old} still parses");
        assert!(check_row(old, Path::new("x.md")).is_err());
        assert!(check_view(old, "v", &[]).is_err());
    }
}
