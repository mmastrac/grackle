use super::*;

#[test]
fn the_address_is_the_bytes_and_the_parameters() {
    let a = address(b"same bytes", IDENTITY, "png");
    let b = address(b"same bytes", IDENTITY, "png");
    assert_eq!(a, b);
    assert!(a.starts_with("/static/"), "{a}");
    assert_ne!(
        a,
        address(b"same bytes", "fit640x600-jpg85-pngbest-v1", "png")
    );
    assert_ne!(a, address(b"other bytes", IDENTITY, "png"));
}

#[test]
fn the_extension_travels_and_is_normalized() {
    assert!(address(b"x", IDENTITY, "PNG").ends_with(".png"));
    assert_eq!(
        address(b"x", IDENTITY, "png"),
        address(b"x", IDENTITY, "PNG")
    );
    assert_eq!(
        address(b"x", IDENTITY, "").len(),
        "/static/".len() + 32,
        "an extensionless input gets a bare hash"
    );
}
