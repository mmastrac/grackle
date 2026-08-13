//! Built-in fold shells and related site artifacts.
//!
//! Map/fold vocabulary and the `renders` rule live in `grackle_source::shell`.
//! This module holds the serializations those names select: atom, sitemap,
//! search, CSS, and registered script shells.

pub mod atom;
pub mod css;
pub mod modified;
pub mod script;
pub mod search;
pub mod sitemap;
