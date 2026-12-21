use super::*;

#[test]
fn body_containing_hr_is_not_a_terminator() {
    let (fmt, yaml, body) = split_front_matter("---\na: 1\n---\nx\n\n---\n\ny\n");
    assert_eq!(fmt, Some(FmFmt::Yaml));
    assert_eq!(yaml, "a: 1\n");
    assert_eq!(body, "x\n\n---\n\ny\n");
}
