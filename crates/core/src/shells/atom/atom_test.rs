use super::*;

#[test]
fn expand_urls_makes_root_relative_absolute() {
    let out = expand_urls(
        r#"<a href="/blog/x/"><img src="/a.png"></a>"#,
        "https://grack.com",
    );
    assert_eq!(
        out,
        r#"<a href="https://grack.com/blog/x/"><img src="https://grack.com/a.png"></a>"#
    );
}

#[test]
fn expand_urls_leaves_absolute_and_protocol_relative_alone() {
    let src = r##"<a href="https://x.com/y"><img src="//cdn/z.png"><a href="#top">"##;
    assert_eq!(expand_urls(src, "https://grack.com"), src);
}

#[test]
fn feed_images_injects_align_and_width() {
    let src = "<a class='image floatright' href='https://grack.com/a.jpg'><img src='https://grack.com/a.jpg' alt=''></a>";
    let out = feed_images(src);
    assert!(
        out.contains(r#"alt='' align="right" width="200">"#),
        "{out}"
    );
}

#[test]
fn feed_images_ignores_non_float_images() {
    let src = "<a class='image standard' href='x'><img src='x' alt=''></a>";
    assert_eq!(feed_images(src), src);
}

#[test]
fn cdata_escape_splits_terminator() {
    assert_eq!(cdata_escape("a]]>b"), "a]]]]><![CDATA[>b");
}
