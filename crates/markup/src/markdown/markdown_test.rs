use super::*;

#[test]
fn smart_punctuation_matches_kramdown_defaults() {
    assert!(render("it's").contains('\u{2019}'));
    assert!(render("a -- b").contains('\u{2013}'));
}

#[test]
fn raw_html_passes_through() {
    assert!(render("<div class=\"x\">hi</div>").contains(r#"<div class="x">"#));
}

#[test]
fn headings_extract_in_sync_with_emitted_ids() {
    let d = render_doc("## Alpha & Beta\n\ntext\n\n### Gamma \"quoted\"\n\n## Delta");
    let hs = d.headings();
    assert_eq!(hs.len(), 3);
    assert_eq!((hs[0].level, hs[0].text.as_str()), (2, "Alpha & Beta"));
    assert_eq!((hs[1].level, hs[1].text.as_str()), (3, "Gamma “quoted”"));
    assert_eq!(hs[2].level, 2);
    for h in &hs {
        let target = format!("id=\"{}\"", h.id);
        assert!(d.whole.contains(&target), "{target} not emitted");
    }
}

#[test]
fn repeated_heading_text_dedups() {
    let d = render_doc("## Notes\n\ntext\n\n## Notes\n\nmore\n");
    let ids: Vec<String> = d.headings().into_iter().map(|h| h.id).collect();
    assert_eq!(ids, ["notes", "notes-1"]);
    assert!(d.whole.contains(r#"id="notes-1""#));
}

#[test]
fn non_headings_extract_nothing() {
    let d = render_doc("plain paragraph\n\n    code block\n\n<hr>");
    assert!(d.headings().is_empty());
}

pub(super) fn render_doc(src: &str) -> Doc {
    render_doc_with(src, &|_, _| Ok(None)).expect("no-op resolver cannot fail")
}

pub(super) fn render(src: &str) -> String {
    render_doc(src).whole
}
