use crate::Key;
use serde::Serialize;

#[derive(Debug, Default, Serialize)]
pub struct ViewRows {
    pub layout: Option<String>,
    pub variant: Option<String>,
    pub rows: usize,
    #[serde(skip)]
    pub members: Vec<Key>,
}
