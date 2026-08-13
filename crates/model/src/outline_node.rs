//! One node in a section or heading tree.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutlineNode {
    pub label: String,
    /// Absent for an index-less directory (label only).
    pub url: Option<String>,
    pub order: Option<i64>,
    /// True for a heading inside a page, false for a page or directory
    /// label. Presentation reads it as `data-node`, so collapse rules are
    /// stylesheet policy over the facts here.
    pub heading: bool,
    pub children: Vec<OutlineNode>,
}
