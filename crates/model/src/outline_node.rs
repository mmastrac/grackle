#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutlineNode {
    pub label: String,
    pub url: Option<String>,
    pub order: Option<i64>,
    pub heading: bool,
    pub children: Vec<OutlineNode>,
}
