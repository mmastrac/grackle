use percent_encoding::{percent_decode_str, utf8_percent_encode, AsciiSet, CONTROLS};

const UNSAFE_IN_URL: &AsciiSet = &CONTROLS.add(b' ').add(b'"').add(b'<').add(b'>').add(b'`');

pub(crate) fn encode_url(url: &str) -> String {
    utf8_percent_encode(url, UNSAFE_IN_URL).to_string()
}

pub(crate) fn decode_url(url: &str) -> String {
    percent_decode_str(url).decode_utf8_lossy().into_owned()
}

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
mod util_test;
