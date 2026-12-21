use crate::{Ask, Rendition};

pub struct ImageTag {
    pub mode: &'static str,
    pub src: String,
    pub rendition: Rendition,
}

impl ImageTag {
    pub fn ask(&self) -> Ask {
        Ask::new(self.src.clone(), self.rendition)
    }
}
