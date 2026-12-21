use crate::Rendition;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Ask {
    pub src: String,
    pub rendition: Rendition,
}

impl Ask {
    pub fn new(src: impl Into<String>, rendition: Rendition) -> Self {
        Self {
            src: src.into(),
            rendition,
        }
    }

    pub fn thumb(src: impl Into<String>) -> Self {
        Self::new(src, Rendition::THUMB)
    }
}
