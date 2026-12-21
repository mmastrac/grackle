use super::*;

fn png_bytes(w: u32, h: u32) -> Vec<u8> {
    let mut img = image::RgbImage::new(w, h);
    for (i, px) in img.pixels_mut().enumerate() {
        *px = image::Rgb([(i % 251) as u8, ((i / 7) % 251) as u8, 0]);
    }
    let dy = image::DynamicImage::ImageRgb8(img);
    let mut buf = Vec::new();
    dy.write_to(&mut std::io::Cursor::new(&mut buf), image::ImageFormat::Png)
        .unwrap();
    buf
}

#[test]
fn gif_is_passed_through_verbatim() {
    let bytes = b"GIF89a untouched".to_vec();
    let (out, ext) = render(&bytes, "gif", Rendition::THUMB).unwrap();
    assert_eq!((out, ext.as_str()), (bytes, "gif"));
}

#[test]
fn undecodable_bytes_pass_through() {
    let bytes = b"not an image".to_vec();
    let (out, ext) = render(&bytes, "png", Rendition::THUMB).unwrap();
    assert_eq!((out, ext.as_str()), (b"not an image".to_vec(), "png"));
}

#[test]
fn a_width_ask_fits_the_width_and_leaves_the_height() {
    let (out, _) = render(&png_bytes(800, 800), "png", Rendition::width(256)).unwrap();
    let img = image::load_from_memory(&out).unwrap();
    assert_eq!(img.width(), 256, "the ask decided the width");
    assert_eq!(img.height(), 256, "aspect preserved, height unconstrained");

    let (out, _) = render(&png_bytes(400, 1600), "png", Rendition::width(256)).unwrap();
    let img = image::load_from_memory(&out).unwrap();
    assert_eq!((img.width(), img.height()), (256, 1024));
}

#[test]
fn large_image_is_shrunk_to_fit() {
    let (out, ext) = render(&png_bytes(800, 800), "png", Rendition::THUMB).unwrap();
    let img = image::load_from_memory(&out).unwrap();
    assert!(
        img.width() <= Rendition::THUMB.max_w
            && img.height() <= Rendition::THUMB.max_h.expect("the default box is closed"),
        "{}x{}",
        img.width(),
        img.height()
    );
    let want = match ext.as_str() {
        "jpg" => image::ImageFormat::Jpeg,
        "png" => image::ImageFormat::Png,
        other => panic!("unexpected variant extension {other}"),
    };
    assert_eq!(image::guess_format(&out).unwrap(), want, "ext {ext} lies");
}

#[test]
fn small_image_is_not_upscaled() {
    let (out, _) = render(&png_bytes(100, 80), "png", Rendition::THUMB).unwrap();
    let img = image::load_from_memory(&out).unwrap();
    assert_eq!((img.width(), img.height()), (100, 80));
}
