//! Small shared helpers.

use percent_encoding::{percent_decode_str, utf8_percent_encode, AsciiSet, CONTROLS};

const UNSAFE_IN_URL: &AsciiSet = &CONTROLS.add(b' ').add(b'"').add(b'<').add(b'>').add(b'`');

pub(crate) fn encode_url(url: &str) -> String {
    utf8_percent_encode(url, UNSAFE_IN_URL).to_string()
}

pub(crate) fn decode_url(url: &str) -> String {
    percent_decode_str(url).decode_utf8_lossy().into_owned()
}

/// Joins `items` with commas, or returns `"(none)"` when empty. The "known X"
/// diagnostics across the crate share this shape.
pub(crate) fn join_or_none<S: AsRef<str>>(items: &[S]) -> String {
    if items.is_empty() {
        "(none)".to_string()
    } else {
        items
            .iter()
            .map(AsRef::as_ref)
            .collect::<Vec<_>>()
            .join(", ")
    }
}

#[cfg(test)]
mod tests {
    use super::decode_url;

    #[test]
    fn an_encoded_url_decodes_to_the_route_spelling() {
        assert_eq!(
            decode_url("/tags/MD%20Simulations/"),
            "/tags/MD Simulations/"
        );
        assert_eq!(decode_url("/tags/Ci%C3%AAncia/"), "/tags/Ci\u{ea}ncia/");
    }
}
