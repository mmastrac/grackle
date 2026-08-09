//! One node in a section or heading tree.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutlineNode {
    pub label: String,
    /// Absent for an index-less directory (label only).
    pub url: Option<String>,
    pub order: Option<i64>,
    /// A heading inside a page, as opposed to a page (or directory
    /// label). Presentation reads it as `data-node` — collapse rules are
    /// stylesheet policy over facts, not engine configuration.
    pub heading: bool,
    pub children: Vec<OutlineNode>,
}
