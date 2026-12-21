use super::*;

struct Fixture(&'static str, Option<&'static str>, Key);

impl Fixture {
    fn new(name: &'static str, group: Option<&'static str>) -> Fixture {
        Fixture(name, group, Key::new(name))
    }
}

impl Keyed for Fixture {
    fn key(&self) -> &Key {
        &self.2
    }
}

fn rows() -> Vec<Fixture> {
    vec![
        Fixture::new("a", Some("x")),
        Fixture::new("b", None),
        Fixture::new("c", Some("x")),
    ]
}

#[test]
fn unique_reports_both_claimants_by_key() {
    let dupes = vec![Fixture::new("a", Some("g")), Fixture::new("b", Some("g"))];
    let e = unique(&dupes, |r| r.1).unwrap_err();
    assert_eq!(e.key, "g");
    assert_eq!(e.first, Key::new("a"));
    assert_eq!(e.second, Key::new("b"));
}

#[test]
fn a_keyless_row_joins_no_index() {
    let rows = rows();
    let u = unique(&rows, |r| r.1.filter(|_| r.0 == "a")).unwrap();
    assert_eq!(u.get("x"), Some(&Key::new("a")));

    let m = multi(&rows, |r| r.1);
    assert_eq!(m.len(), 1, "the keyless row makes no group of its own");
    assert_eq!(
        m[&"x"],
        vec![Key::new("a"), Key::new("c")],
        "the groupless row is absent"
    );
}
