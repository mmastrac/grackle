use super::*;

#[test]
fn the_default_variant_is_frozen() {
    assert_eq!(Rendition::THUMB.variant(), "fit640x600-jpg85-pngbest-v1");
}

#[test]
fn different_asks_are_different_parameter_sets() {
    assert_ne!(
        Rendition::width(256).variant(),
        Rendition::width(512).variant()
    );
    assert_ne!(Rendition::width(640).variant(), Rendition::THUMB.variant());
}
