use anyhow::{Context, Result};
use grackle_model::Rendition;

pub use grackle_model::Ask;
use rayon::prelude::*;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

const JPEG_QUALITY: u8 = 85;

pub type Renditions = HashMap<Ask, Thumb>;

pub fn default_of<'a>(r: &'a Renditions, src: &str) -> Option<&'a Thumb> {
    r.get(&Ask::thumb(src))
}

pub struct Thumb {
    pub cache_path: PathBuf,
    pub address: String,
    pub url: String,
    pub dims: Option<(u32, u32)>,
    pub rendition: Rendition,
}

pub fn generate(root: &Path, cache_dir: &Path, baseurl: &str, asks: &[Ask]) -> Result<Renditions> {
    std::fs::create_dir_all(cache_dir)
        .with_context(|| format!("creating thumb cache {}", cache_dir.display()))?;

    let mut existing: HashMap<String, String> = HashMap::new();
    if let Ok(rd) = std::fs::read_dir(cache_dir) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            let (hash, _) = split_cache_name(&name);
            existing.insert(hash.to_string(), name.clone());
        }
    }

    let mut uniq: Vec<&Ask> = asks.iter().collect();
    uniq.sort();
    uniq.dedup();

    let pairs: Vec<(Ask, Thumb)> = uniq
        .par_iter()
        .map(|ask| -> Result<(Ask, Thumb)> {
            Ok((
                (*ask).clone(),
                one(root, cache_dir, baseurl, &ask.src, ask.rendition, &existing)?,
            ))
        })
        .collect::<Result<_>>()?;
    Ok(pairs.into_iter().collect())
}

fn split_cache_name(name: &str) -> (&str, &str) {
    name.split_once('.').unwrap_or((name, ""))
}

fn one(
    root: &Path,
    cache_dir: &Path,
    baseurl: &str,
    src: &str,
    rendition: Rendition,
    existing: &HashMap<String, String>,
) -> Result<Thumb> {
    let source_path = root.join(src);
    let bytes = std::fs::read(&source_path)
        .with_context(|| format!("{{% image %}} source not found: {}", source_path.display()))?;

    let variant = rendition.variant();
    let hash = grackle_source::strong::digest(&bytes, &variant);

    let make = |ext: &str, cache_path: PathBuf| {
        let address = grackle_source::strong::at(&hash, ext);
        Thumb {
            url: format!("{baseurl}{address}"),
            address,
            dims: image::image_dimensions(&cache_path).ok(),
            cache_path,
            rendition,
        }
    };

    if let Some(fname) = existing.get(&hash) {
        let (_, ext) = split_cache_name(fname);
        return Ok(make(ext, cache_dir.join(fname)));
    }

    let src_ext = source_path
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    let (out_bytes, ext) = render(&bytes, &src_ext, rendition)?;

    let fname = match ext.is_empty() {
        true => hash.clone(),
        false => format!("{hash}.{ext}"),
    };
    let cache_path = cache_dir.join(&fname);
    if !cache_path.exists() {
        std::fs::write(&cache_path, &out_bytes)
            .with_context(|| format!("writing thumb {}", cache_path.display()))?;
    }
    Ok(make(&ext, cache_path))
}

pub fn render(orig: &[u8], src_ext: &str, r: Rendition) -> Result<(Vec<u8>, String)> {
    if src_ext == "gif" {
        return Ok((orig.to_vec(), "gif".into()));
    }
    let Ok(img) = image::load_from_memory(orig) else {
        return Ok((orig.to_vec(), norm_ext(src_ext)));
    };
    let (max_w, max_h) = (r.max_w, r.max_h.unwrap_or(u32::MAX));
    let fitted = if img.width() > max_w || img.height() > max_h {
        img.resize(max_w, max_h, image::imageops::FilterType::Lanczos3)
    } else {
        img
    };

    let mut best = (orig.to_vec(), norm_ext(src_ext));
    let png = encode_png(&fitted)?;
    if png.len() < best.0.len() {
        best = (png, "png".into());
    }
    if !fitted.color().has_alpha() {
        let jpg = encode_jpg(&fitted)?;
        if jpg.len() < best.0.len() {
            best = (jpg, "jpg".into());
        }
    }
    Ok(best)
}

fn norm_ext(ext: &str) -> String {
    match ext {
        "jpeg" => "jpg".into(),
        other => other.into(),
    }
}

fn encode_png(img: &image::DynamicImage) -> Result<Vec<u8>> {
    use image::codecs::png::{CompressionType, FilterType, PngEncoder};
    use image::ImageEncoder;
    let mut buf = Vec::new();
    let enc = PngEncoder::new_with_quality(&mut buf, CompressionType::Best, FilterType::Adaptive);
    enc.write_image(
        img.as_bytes(),
        img.width(),
        img.height(),
        img.color().into(),
    )?;
    Ok(buf)
}

fn encode_jpg(img: &image::DynamicImage) -> Result<Vec<u8>> {
    let mut buf = Vec::new();
    let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, JPEG_QUALITY);
    enc.encode_image(&img.to_rgb8())?;
    Ok(buf)
}

#[cfg(test)]
mod tests {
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
}
