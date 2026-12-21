use super::*;

#[test]
fn multibyte_whitespace_separates() {
    let (n, _) = block_shape("<p>a</p>\u{a0}<p>b</p>");
    assert_eq!(n, 2);
}
