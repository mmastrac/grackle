//! A `Shape` describes a config type's TOML tree. The base-over-site merge
//! in `config::types` reads a `Law` per key from it.

use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Law {
    /// The site value replaces the base value whole.
    Atom,
    /// Tables merge key by key through this many levels. Below that, the
    /// site value replaces the base value whole.
    Descend(usize),
    /// Base and site entries pair by `source`, else by `name`, and merge
    /// under `Collection`'s shape. Unpaired site entries are appended.
    Collections,
    /// The site array comes first, then the base array.
    Prepend,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Shape {
    Atom,
    /// A value spelled as a TOML table but merged whole, such as
    /// `LocalizedStr`. Hazard: in a struct beside a deeper field, the
    /// struct's `Descend(n)` has levels left when it reaches this table
    /// and merges into it. `config::tests` checks that no config type
    /// does that.
    TableAtom,
    Struct(Vec<(&'static str, Shape)>),
    Map(Box<Shape>),
    /// The law replaces the inner shape's law. The inner shape still
    /// supplies the depth, so a parent struct's depth stays correct.
    Annotated(Law, Box<Shape>),
}

impl Shape {
    /// A type under a user-chosen key, such as a view. The merge replaces
    /// it whole under that key, so the field list stays empty. Under an
    /// engine-named struct field it would get `Descend(1)` and merge key
    /// by key. `config::tests` checks that no config type does that.
    pub(crate) fn definition() -> Shape {
        Shape::Struct(Vec::new())
    }

    /// The number of table levels the merge descends into this value.
    /// A struct descends to its deepest field, so every engine-named key
    /// under it merges to one depth.
    pub(crate) fn depth(&self) -> usize {
        match self {
            Shape::Atom | Shape::TableAtom => 0,
            Shape::Struct(fields) => 1 + fields.iter().map(|(_, s)| s.depth()).max().unwrap_or(0),
            // A user-named entry replaces whole, whatever its own shape.
            // A map of maps has a user-chosen key at both levels
            // (`records.<field>.<id>`), so it descends twice.
            Shape::Map(value) => match &**value {
                Shape::Map(_) => 1 + value.depth(),
                _ => 1,
            },
            Shape::Annotated(_, inner) => inner.depth(),
        }
    }

    pub(crate) fn law(&self) -> Law {
        match self {
            Shape::Annotated(law, _) => *law,
            other => match other.depth() {
                0 => Law::Atom,
                n => Law::Descend(n),
            },
        }
    }

    #[cfg(test)]
    pub(crate) fn is_table_atom(&self) -> bool {
        match self {
            Shape::TableAtom => true,
            Shape::Annotated(_, inner) => inner.is_table_atom(),
            _ => false,
        }
    }

    pub(crate) fn fields(&self) -> &[(&'static str, Shape)] {
        match self {
            Shape::Struct(fields) => fields,
            _ => &[],
        }
    }
}

pub(crate) trait Shaped {
    fn shape() -> Shape;
}

/// `name` is the TOML key, which can differ from the Rust field name.
/// `_select` is never called. It makes the compiler check that `S` has a
/// field of type `T`, so a renamed or retyped field fails the build here.
pub(crate) fn field<S, T: Shaped>(
    name: &'static str,
    _select: fn(&S) -> &T,
) -> (&'static str, Shape) {
    (name, T::shape())
}

pub(crate) fn annotated<S, T: Shaped>(
    name: &'static str,
    _select: fn(&S) -> &T,
    law: Law,
) -> (&'static str, Shape) {
    (name, Shape::Annotated(law, Box::new(T::shape())))
}

macro_rules! atoms {
    ($($t:ty),* $(,)?) => { $(impl Shaped for $t {
        fn shape() -> Shape { Shape::Atom }
    })* };
}

atoms![String, bool, PathBuf, toml::Value];

/// An array has no key to pair entries by, so it replaces whole. A field
/// that wants `Collections` or `Prepend` says so through `annotated`.
impl<T> Shaped for Vec<T> {
    fn shape() -> Shape {
        Shape::Atom
    }
}

impl<T: Shaped> Shaped for Option<T> {
    fn shape() -> Shape {
        T::shape()
    }
}

impl<V: Shaped> Shaped for BTreeMap<String, V> {
    fn shape() -> Shape {
        Shape::Map(Box::new(V::shape()))
    }
}

impl Shaped for toml::Table {
    fn shape() -> Shape {
        Shape::Map(Box::new(Shape::Atom))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn depth_is_where_the_deepest_atom_sits() {
        let map = |v: Shape| Shape::Map(Box::new(v));
        assert_eq!(Shape::Atom.depth(), 0);
        assert_eq!(
            Shape::Struct(vec![("title", Shape::Atom)]).depth(),
            1,
            "a struct under an engine name descends per field"
        );
        assert_eq!(
            map(Shape::definition()).depth(),
            1,
            "a definition under a user-chosen name is the atom"
        );
        // `[records.<field>.<id>]`
        assert_eq!(map(map(Shape::definition())).depth(), 2);
        // `[html.head.meta.<name>]`
        assert_eq!(
            Shape::Struct(vec![(
                "head",
                Shape::Struct(vec![("meta", map(Shape::Atom))])
            )])
            .depth(),
            3
        );
    }

    #[test]
    fn the_law_falls_out_of_the_shape_unless_it_is_annotated() {
        assert_eq!(Shape::Atom.law(), Law::Atom);
        assert_eq!(Shape::TableAtom.law(), Law::Atom);
        assert_eq!(Shape::TableAtom.depth(), 0);
        assert!(Shape::TableAtom.is_table_atom());
        assert!(!Shape::Atom.is_table_atom());
        assert!(
            !Shape::definition().is_table_atom(),
            "a definition is table-spelled but never sits where a descent reaches it"
        );
        assert_eq!(
            Shape::Map(Box::new(Shape::definition())).law(),
            Law::Descend(1)
        );
        let collections = Shape::Annotated(Law::Collections, Box::new(Shape::Atom));
        assert_eq!(collections.law(), Law::Collections);
        assert_eq!(collections.depth(), 0, "the type is still an array");
    }

    #[test]
    fn a_struct_takes_the_deepest_of_its_fields() {
        let s = Shape::Struct(vec![
            ("default", Shape::Atom),
            ("strings", Shape::Map(Box::new(Shape::Atom))),
        ]);
        assert_eq!(s.depth(), 2);
    }
}
