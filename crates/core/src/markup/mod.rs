//! Body markup without engine policy.
//!
//! Markdown AST work and the liquid-shaped tag scan live here. Engine
//! callbacks supply what a tag means (views, thumbs, link resolution), so this
//! module never names `SiteDb`, `Config`, or a theme.

pub mod scan;

pub use grackle_model::Cite;
