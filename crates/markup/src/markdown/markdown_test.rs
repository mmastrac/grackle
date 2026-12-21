use super::*;

#[test]
fn smart_punctuation_matches_kramdown_defaults() {
    assert!(render("it's").contains('\u{2019}'));
    assert!(render("a -- b").contains('\u{2013}'));
}

pub(super) fn render_doc(src: &str) -> Doc {
    render_doc_with(src, &|_, _| Ok(None)).expect("no-op resolver cannot fail")
}

pub(super) fn render(src: &str) -> String {
    render_doc(src).whole
}
