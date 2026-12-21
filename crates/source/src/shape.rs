use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Law {
    Atom,
    Descend(usize),
    Collections,
    Prepend,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Shape {
    Atom,
    TableAtom,
    Struct(Vec<(&'static str, Shape)>),
    Map(Box<Shape>),
    Annotated(Law, Box<Shape>),
}

impl Shape {
    pub(crate) fn definition() -> Shape {
        Shape::Struct(Vec::new())
    }

    pub(crate) fn depth(&self) -> usize {
        match self {
            Shape::Atom | Shape::TableAtom => 0,
            Shape::Struct(fields) => 1 + fields.iter().map(|(_, s)| s.depth()).max().unwrap_or(0),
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
mod shape_test;
