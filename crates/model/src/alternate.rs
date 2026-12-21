#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Alternate {
    pub href: String,
    pub hreflang: Option<String>,
    pub media_type: Option<String>,
}
