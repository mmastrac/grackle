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
    assert_eq!(map(map(Shape::definition())).depth(), 2);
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
