pub use grackle_db::{filter, template};
pub use grackle_model as model;
pub use grackle_source::{config, load, shell, store, views};

#[cfg(test)]
pub(crate) fn workspace_root() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

pub mod assemble;
pub mod assets;
pub mod build;
pub mod debug;
pub mod embed;
pub mod fonts;
pub mod highlight;
pub mod links;
pub mod markdown;
pub mod markup;
pub mod outline;
pub mod passes;
pub mod pipeline;
pub mod relate;
pub mod render;
pub mod rewrite;
pub mod serve;
pub mod shells;
pub mod tags;
pub mod theme_tools;

pub use assemble::{base, binder, parts, slots, theme};
pub mod thumbs;
pub mod trails;
pub mod urls;
pub mod util;
pub mod walk;
