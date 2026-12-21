use super::*;

#[test]
fn walks_the_sequence_in_both_directions() {
    let k = |s: &str| Key::new(s);
    let seq = [k("d"), k("c"), k("b"), k("a")];
    assert_eq!(
        neighbors_in(&seq, &k("c")),
        (Some(k("d")), Some(k("b"))),
        "position in the sequence is what newer and older mean"
    );

    assert_eq!(neighbors_in(&seq, &k("d")), (None, Some(k("c"))));
    assert_eq!(neighbors_in(&seq, &k("a")), (Some(k("b")), None));

    assert_eq!(neighbors_in(&seq, &k("gone")), (None, None));
}
