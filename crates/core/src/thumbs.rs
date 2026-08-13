//! Renditions: the engine's one image transform, its content-addressed cache,
//! and the `/static/` addresses it publishes at.
//!
//! A rendition is another output of the same input, made to an ask. The citing
//! edge (`{% image cover.png width=256 %}`) carries the ask, this pass runs the
//! transform once per distinct ask, and an image's rendition set is the union
//! of its consumers' asks. There is no rendition config surface: the ask
//! travels on the edge and the output records what it was made with
//! ([`Rendition`], on `Route.rendition`).
//!
//! Caching and publication are separate:
//!
//!  * the gitignored build cache, `_cache/thumbs/{hash}.{ext}`, kept out of
//!    the shipped output and keyed by content, so it is self-invalidating and
//!    safe to delete.
//!  * the published location, `/static/{hash}.{ext}`, where the extension
//!    travels with the URL (no sniffing, no `.htaccess`) and the content hash
//!    makes `Cache-Control: immutable` correct by construction.
//!
//! The address hashes the input bytes plus the transform parameters, so it can
//! be named at planning time, before the transform runs. A page can therefore
//! embed a rendition's URL without waiting for its content. Digests go through
//! `strong::digest` and `strong::at`, so thumbnail addresses share the
//! arithmetic strong addresses use.
//!
//! Derived assets are exempt from URL parity, so this scheme is free to
//! diverge from `_thumbs/{md5}`. The transform: strip metadata, fit within the
//! ask's box (shrink only), ship the smallest of original, PNG and JPEG.

use anyhow::{Context, Result};
use grackle_model::Rendition;

pub use grackle_model::Ask;
use rayon::prelude::*;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

const JPEG_QUALITY: u8 = 85;

/// Every rendition one build materialized, by the demand that asked for it.
pub type Renditions = HashMap<Ask, Thumb>;

/// The engine's default rendition of one source, when this build made it.
///
/// Heroes, cards and gallery members place a picture without writing an ask,
/// so they look the default up here. An `{% image %}` tag carries its own ask
/// and keys on that instead.
pub fn default_of<'a>(r: &'a Renditions, src: &str) -> Option<&'a Thumb> {
    r.get(&Ask::thumb(src))
}

/// A generated rendition: where it is cached, how it is published, and what it
/// was made with.
pub struct Thumb {
    /// Absolute path in the build cache (`_cache/thumbs/{hash}.{ext}`).
    pub cache_path: PathBuf,
    /// The published address, `/static/{hash}.{ext}`, with no baseurl applied.
    /// `Row.url` carries none either.
    pub address: String,
    /// Published URL with the baseurl applied, what a citation writes.
    pub url: String,
    /// Pixel dimensions of the published variant, from a header read rather
    /// than a decode, so warm builds stay warm. `None` when the bytes were
    /// undecodable and passed through.
    pub dims: Option<(u32, u32)>,
    /// The parameters this output was made with, the value that lands on
    /// `Route.rendition` and lets a pull reproduce it.
    pub rendition: Rendition,
}

/// Runs, or reuses from cache, every demanded rendition, in parallel.
///
/// `asks` are as written in the citing edge, a root-relative path and the
/// rendition it asked for. The map uses that same pair as its key, so the
/// renderer can look its own ask up. Asks that agree on both halves collapse to one
/// entry, and asks whose bytes and parameters agree collapse to one cache
/// entry and one address, because the hash is over content and parameters
/// rather than over paths.
pub fn generate(
    root: &Path,
    cache_dir: &Path,
    baseurl: &str,
    asks: &[Ask],
) -> Result<HashMap<Ask, Thumb>> {
    std::fs::create_dir_all(cache_dir)
        .with_context(|| format!("creating thumb cache {}", cache_dir.display()))?;

    // Pre-list the cache once: `{hash}` -> `{hash}.{ext}`. A warm build then
    // only reads and hashes each source, skipping decode and re-encode.
    let mut existing: HashMap<String, String> = HashMap::new();
    if let Ok(rd) = std::fs::read_dir(cache_dir) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            // An extensionless cache entry is its own hash, so the whole name
            // is the key.
            let hash = name.split_once('.').map(|(h, _)| h).unwrap_or(&name);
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

    // Hash key: source bytes plus ask parameters. A different image or ask is
    // a different key, so the address is nameable before the transform runs.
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

    // Warm hit: the transform already ran for these bytes and this ask. The
    // cached filename carries the extension the size contest picked, the one
    // part of the address the hash cannot supply, so read it back.
    if let Some(fname) = existing.get(&hash) {
        let ext = fname.split_once('.').map(|(_, e)| e).unwrap_or_default();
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
        // Two threads racing on identical content write identical bytes.
        std::fs::write(&cache_path, &out_bytes)
            .with_context(|| format!("writing thumb {}", cache_path.display()))?;
    }
    Ok(make(&ext, cache_path))
}

/// The transform, a pure function of its input bytes and its parameters, so a
/// pull can reproduce a rendition from `Route.inputs` and `Route.rendition`
/// alone.
///
/// Returns the smallest of the original file, a resized PNG and a resized
/// JPEG, with the extension that describes those bytes. That extension is the
/// one part of a rendition's address the hash cannot supply.
///
/// GIFs pass through verbatim, since re-encoding risks losing animation. An
/// image with an alpha channel skips the JPEG variant, since a smaller
/// flattened JPEG would win on size and drop transparency. Bytes that fail to
/// decode pass through unchanged.
pub fn render(orig: &[u8], src_ext: &str, r: Rendition) -> Result<(Vec<u8>, String)> {
    if src_ext == "gif" {
        return Ok((orig.to_vec(), "gif".into()));
    }
    let Ok(img) = image::load_from_memory(orig) else {
        return Ok((orig.to_vec(), norm_ext(src_ext)));
    };
    // Shrink-only fit (ImageMagick `640x600>`): resize preserves aspect, and
    // the call happens only when a dimension exceeds the box. A width-only ask
    // leaves the height unconstrained, so only the width term can trip.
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

/// `jpeg` and `jpg` name one format. Publish one spelling.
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
    fn norm_ext_folds_jpeg() {
        assert_eq!(norm_ext("jpeg"), "jpg");
        assert_eq!(norm_ext("png"), "png");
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

    /// A width-only ask fits the width and leaves the height to the aspect
    /// ratio, so two asks give two outputs.
    ///
    /// Mutation check: ignore `r` in `render` and use `Rendition::THUMB`'s box,
    /// and the 256 ask produces a 640-wide image.
    #[test]
    fn a_width_ask_fits_the_width_and_leaves_the_height() {
        let (out, _) = render(&png_bytes(800, 800), "png", Rendition::width(256)).unwrap();
        let img = image::load_from_memory(&out).unwrap();
        assert_eq!(img.width(), 256, "the ask decided the width");
        assert_eq!(img.height(), 256, "aspect preserved, height unconstrained");

        // A width-only ask leaves a tall image taller than the default box's
        // 600, so the height term is absent rather than defaulted.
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
        // Accepting either extension would miss an extension that does not
        // describe the bytes it labels.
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

    /// A rendition's address hashes the input bytes plus the parameters, so it
    /// is nameable at planning time, before the transform has run.
    ///
    /// Computes the address from the input alone, then runs the transform and
    /// shows that its output did not change the digest.
    ///
    /// `one` is the caller that has to obey this, pinned one level up.
    /// Mutation check: hash the transform's output instead of `bytes` in `one`,
    /// and
    /// `io_renditions::a_rendition_address_is_computable_before_the_transform_runs`
    /// fails, from a fixture that runs no transform at all.
    #[test]
    fn the_address_is_the_input_and_the_parameters_not_the_output() {
        use grackle_source::strong;
        let input = png_bytes(800, 800);
        let ask = Rendition::THUMB;

        // Planning: the address, with no transform run.
        let planned = strong::digest(&input, &ask.variant());

        // Materialization: the transform runs and produces different bytes.
        let (out_bytes, ext) = render(&input, "png", ask).unwrap();
        assert_ne!(out_bytes, input, "the transform did something");
        assert_ne!(
            strong::digest(&out_bytes, &ask.variant()),
            planned,
            "hashing the output would have given a different address"
        );

        // The published address is the planned one, extension apart.
        assert_eq!(
            strong::at(&planned, &ext),
            format!("/static/{planned}.{ext}")
        );
        // The ask is part of the key, so a second ask cannot land on it.
        assert_ne!(
            strong::digest(&input, &Rendition::width(256).variant()),
            planned
        );
    }
}
