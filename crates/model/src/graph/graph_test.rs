use super::*;
use crate::Key;

fn out(u: &str) -> Node {
    Node::Output(Key::new(u))
}
fn inp(p: &str) -> Node {
    Node::Input(Key::new(p))
}

#[test]
fn a_facts_cycle_is_legal_because_facts_are_complete_at_planning() {
    let g = Graph::from_edges([
        (out("/all.xml"), out("/all.xml"), Demand::Facts),
        (out("/a/"), out("/all.xml"), Demand::Facts),
        (inp("a.md"), out("/a/"), Demand::Content),
    ]);
    assert!(g.check_acyclic().is_ok());
    let order = g.pull(&out("/all.xml"));
    assert_eq!(order, vec![out("/a/"), out("/all.xml")]);
}

#[test]
fn a_content_cycle_between_outputs_is_named() {
    let g = Graph::from_edges([
        (out("/a.png"), out("/b.png"), Demand::Content),
        (out("/b.png"), out("/a.png"), Demand::Content),
        (inp("a.png"), out("/a.png"), Demand::Content),
    ]);
    let cycle = g.check_acyclic().expect_err("the cycle is found");
    assert_eq!(cycle.len(), 2, "{cycle:?}");
    let said = describe_cycle(&cycle);
    assert!(said.contains("/a.png"), "{said}");
    assert!(said.contains("/b.png"), "{said}");
    assert_eq!(said.matches("/a.png").count(), 2, "{said}");
}
