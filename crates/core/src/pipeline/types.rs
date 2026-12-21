use std::collections::BTreeMap;

use grackle_markup::markdown::Doc;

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
    pub skipped: Vec<String>,
    pub embed_pending: Vec<grackle_graph::embed::Pending>,
    pub search_bytes: usize,
    pub css_errors: Vec<String>,
    pub css_warnings: Vec<String>,
}

pub struct PageBody {
    pub(crate) frag: String,
    pub(crate) doc: Option<Doc>,
    pub(crate) skipped: bool,
}

pub(crate) type Backlink = (String, String, Option<chrono::NaiveDate>);
