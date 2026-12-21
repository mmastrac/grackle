use super::*;

#[test]
fn cdata_escape_splits_terminator() {
    assert_eq!(cdata_escape("a]]>b"), "a]]]]><![CDATA[>b");
}
