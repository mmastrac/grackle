//! A mini database: tables of rows, a filter language, and the indexes over
//! them, plus a string templater.
//!
//! A row is whatever answers `filter::Row`: a field name in, a typed value
//! out. Nothing in this crate knows what a grack.com row holds. That is
//! `grackle-model`'s business, and this crate depends on nothing else in the
//! workspace.

pub mod filter;
pub mod key;
pub mod table;
pub mod template;
pub mod view;

// `Table` offers the index shapes. Only the collision report is public, since
// a caller has to render it.
mod index;

pub use filter::{
    field_schema, Block, Content, FieldExpr, Filter, Heading, OutlineNode, Row, Schema, Text, Type,
    Value,
};
pub use index::Collision;
pub use key::{Key, Keyed};
pub use table::Table;
pub use view::{Order, View};
