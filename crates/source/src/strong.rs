//! Content-addressed urls: `/static/{digest}.{ext}`.
//!
//! The address is a function of the input bytes and a variant string naming
//! the transform, so a page can cite an output before the transform runs. Two
//! transforms of one input get two addresses.
//!
//! A change to the digest length, to `PREFIX`, or to any variant string moves
//! every address the site has already published.

/// Variant for bytes published unchanged. It keeps a raw file's address apart
/// from a rendition of the same bytes.
pub const IDENTITY: &str = "identity-v1";

/// Directory every content-addressed output publishes under. The digest in
/// the name makes `Cache-Control: immutable` correct for everything below it.
pub const PREFIX: &str = "/static";

/// Blake3 over the bytes then the variant, as the first 32 hex characters.
pub fn digest(bytes: &[u8], variant: &str) -> String {
    let mut hasher = blake3::Hasher::new();
    hasher.update(bytes);
    hasher.update(variant.as_bytes());
    hasher.finalize().to_hex().as_str()[..32].to_string()
}

/// The url a digest publishes at. An empty `ext` gives a bare digest, which
/// backs the `{hash}` route token.
pub fn at(digest: &str, ext: &str) -> String {
    match ext.is_empty() {
        true => format!("{PREFIX}/{digest}"),
        false => format!("{PREFIX}/{digest}.{}", ext.to_ascii_lowercase()),
    }
}

/// The url these bytes publish at under this variant.
pub fn address(bytes: &[u8], variant: &str, ext: &str) -> String {
    at(&digest(bytes, variant), ext)
}

/// Lowercase extension of a path, or "" when the path has none.
pub fn ext_of(path: &std::path::Path) -> String {
    path.extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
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
}
