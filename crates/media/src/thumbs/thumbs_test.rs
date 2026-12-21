use super::*;

#[test]
fn gif_is_passed_through_verbatim() {
    let bytes = b"GIF89a untouched".to_vec();
    let (out, ext) = render(&bytes, "gif", Rendition::THUMB).unwrap();
    assert_eq!((out, ext.as_str()), (bytes, "gif"));
}
