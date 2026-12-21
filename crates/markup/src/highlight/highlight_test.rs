use super::render;

#[test]
fn keywords_strings_and_comments_get_their_classes() {
    let out = render("rust", "let x = \"hi\"; // done");
    assert!(out.contains(r#"<span class="k">let</span>"#), "{out}");
    assert!(out.contains(r#"<span class="n">x</span>"#), "{out}");
    assert!(out.contains(r#"<span class="s">"hi"</span>"#), "{out}");
    assert!(out.contains(r#"<span class="c1">// done</span>"#), "{out}");
}

#[test]
fn python_gets_its_keywords_strings_and_comments() {
    assert_eq!(
        render("python", "return 'hi' # done"),
        r#"<span class="k">return</span> <span class="s">'hi'</span> <span class="c1"># done</span>"#
    );
}

#[test]
fn sql_keywords_match_in_any_case() {
    assert_eq!(
        render("sql", "SELECT name from t -- done"),
        r#"<span class="k">SELECT</span> <span class="n">name</span> <span class="k">from</span> <span class="n">t</span> <span class="c1">-- done</span>"#
    );
}

#[test]
fn an_unknown_language_is_plain_but_escaped() {
    assert_eq!(render("text", "a < b && c"), "a &lt; b &amp;&amp; c");
    assert_eq!(render("brainfuck", "x>y"), "x&gt;y");
}

#[test]
fn quotes_are_not_escaped_inside_strings() {
    let out = render("c", "char* s = \"a\";");
    assert!(out.contains(r#"<span class="s">"a"</span>"#), "{out}");
    assert!(!out.contains("&quot;"), "{out}");
}

#[test]
fn a_backslash_escape_does_not_close_a_string() {
    let out = render("c", r#"printf("a\"b");"#);
    assert!(out.contains(r#"<span class="s">"a\"b"</span>"#), "{out}");
}

#[test]
fn a_block_comment_spans_lines() {
    let out = render("c", "/* one\ntwo */ x");
    assert!(
        out.contains("<span class=\"c1\">/* one\ntwo */</span>"),
        "{out}"
    );
}
