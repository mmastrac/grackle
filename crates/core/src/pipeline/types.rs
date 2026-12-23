use std::collections::BTreeMap;

pub type SiteOutput = BTreeMap<String, Vec<u8>>;

#[derive(Default)]
pub struct Stats {
    pub posts: usize,
    pub pages: usize,
    pub listings: usize,
    pub copied: usize,
    pub css: usize,
    pub serialized: usize,
    pub thumbs: usize,
    pub on_demand: usize,
    /// URLs whose body keeps an unknown tag.
    pub unknown_tags: Vec<String>,
    pub search_bytes: usize,
    pub css_errors: Vec<String>,
    pub css_warnings: Vec<String>,
}

pub(crate) type Backlink = (String, String, Option<chrono::NaiveDate>);
