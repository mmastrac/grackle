use super::render;

#[test]
fn a_backslash_escape_does_not_close_a_string() {
    let out = render("c", r#"printf("a\"b");"#);
    assert!(out.contains(r#"<span class="s">"a\"b"</span>"#), "{out}");
}
