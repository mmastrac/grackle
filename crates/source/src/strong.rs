pub const IDENTITY: &str = "identity-v1";

pub(crate) const PREFIX: &str = "/static";

pub fn digest(bytes: &[u8], variant: &str) -> String {
    let mut hasher = blake3::Hasher::new();
    hasher.update(bytes);
    hasher.update(variant.as_bytes());
    hasher.finalize().to_hex().as_str()[..32].to_string()
}

pub fn at(digest: &str, ext: &str) -> String {
    match ext.is_empty() {
        true => format!("{PREFIX}/{digest}"),
        false => format!("{PREFIX}/{digest}.{}", ext.to_ascii_lowercase()),
    }
}

pub fn address(bytes: &[u8], variant: &str, ext: &str) -> String {
    at(&digest(bytes, variant), ext)
}

pub(crate) fn ext_of(path: &std::path::Path) -> String {
    path.extension()
        .map(|e| e.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default()
}

#[cfg(test)]
mod strong_test;
