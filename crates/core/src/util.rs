//! Small shared helpers.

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
