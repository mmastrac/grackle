//! Dependency graph over a site's rows and routes. Content edges run from a
//! row to the route that reads its bytes. Facts edges run from a route to the
//! route that lists its address and fields.

pub use crate::{Demand, Edge, Node};

use crate::SiteDb;
use std::collections::{HashMap, HashSet};

/// Dependency graph of one site. Every edge runs from the dependency to the
/// dependent.
#[derive(Debug, Default)]
pub struct Graph {
    edges: Vec<Edge>,
    into: HashMap<Node, Vec<usize>>,
    from: HashMap<Node, Vec<usize>>,
    nodes: HashSet<Node>,
}

impl Graph {
    /// Builds the graph from `Route::inputs` (content) and
    /// `Route::route_members` (facts). Every row is a node even when no route
    /// reads it. Every edge ends at an output.
    pub fn of(db: &SiteDb) -> Graph {
        let mut g = Graph::default();
        for row in db.rows.iter() {
            g.nodes.insert(Node::Input(row.key.clone()));
        }
        for r in db.routes.iter() {
            let to = Node::Output(r.id.clone());
            g.nodes.insert(to.clone());
            for k in &r.inputs {
                g.add(Node::Input(k.clone()), to.clone(), Demand::Content);
            }
            for k in &r.route_members {
                g.add(Node::Output(k.clone()), to.clone(), Demand::Facts);
            }
        }
        g
    }

    /// Builds a graph from `(dependency, dependent, demand)` triples, for
    /// tests. `check_acyclic` assumes every edge ends at an output, as `of`
    /// guarantees.
    pub fn from_edges(edges: impl IntoIterator<Item = (Node, Node, Demand)>) -> Graph {
        let mut g = Graph::default();
        for (from, to, demand) in edges {
            g.add(from, to, demand);
        }
        g
    }

    fn add(&mut self, from: Node, to: Node, demand: Demand) {
        let i = self.edges.len();
        self.nodes.insert(from.clone());
        self.nodes.insert(to.clone());
        self.into.entry(to.clone()).or_default().push(i);
        self.from.entry(from.clone()).or_default().push(i);
        self.edges.push(Edge { from, to, demand });
    }

    /// Number of nodes, including rows no route reads.
    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    /// Number of edges.
    pub fn edge_count(&self) -> usize {
        self.edges.len()
    }

    /// Whether `n` is a node of this graph.
    pub fn has(&self, n: &Node) -> bool {
        self.nodes.contains(n)
    }

    /// Edges ending at `n`, in insertion order. Each `from` is something `n`
    /// depends on.
    pub fn needs(&self, n: &Node) -> impl Iterator<Item = &Edge> {
        self.edges_at(&self.into, n)
    }

    /// Edges starting at `n`, in insertion order. Each `to` depends on `n`.
    pub fn needed_by(&self, n: &Node) -> impl Iterator<Item = &Edge> {
        self.edges_at(&self.from, n)
    }

    fn edges_at<'a>(
        &'a self,
        map: &'a HashMap<Node, Vec<usize>>,
        n: &Node,
    ) -> impl Iterator<Item = &'a Edge> {
        map.get(n)
            .map(Vec::as_slice)
            .unwrap_or(&[])
            .iter()
            .map(|i| &self.edges[*i])
    }

    /// Every node whose bytes can change when `n` changes: the transitive
    /// dependents over content edges, sorted, without `n` itself. Facts
    /// edges are skipped because a facts dependent reads only the address
    /// and fields fixed before the build.
    pub fn fanout(&self, n: &Node) -> Vec<Node> {
        let mut seen: HashSet<Node> = HashSet::new();
        let mut stack = vec![n.clone()];
        while let Some(cur) = stack.pop() {
            for e in self.needed_by(&cur) {
                if e.demand != Demand::Content {
                    continue;
                }
                if seen.insert(e.to.clone()) {
                    stack.push(e.to.clone());
                }
            }
        }
        let mut out: Vec<Node> = seen.into_iter().collect();
        out.sort();
        out
    }

    /// Build order for `target`: each node after everything it depends on,
    /// `target` last. A facts dependency is listed without its own
    /// dependencies, and a facts edge back onto the current path is skipped.
    /// A content cycle makes this loop forever, so the caller runs
    /// `check_acyclic` first.
    pub fn pull(&self, target: &Node) -> Vec<Node> {
        if !self.has(target) {
            return Vec::new();
        }
        let mut out: Vec<Node> = Vec::new();
        let mut done: HashSet<Node> = HashSet::new();
        let mut open: HashSet<Node> = HashSet::new();
        let mut stack: Vec<(Node, bool)> = vec![(target.clone(), false)];
        while let Some((n, expanded)) = stack.pop() {
            if done.contains(&n) {
                continue;
            }
            if expanded {
                done.insert(n.clone());
                out.push(n);
                continue;
            }
            open.insert(n.clone());
            stack.push((n.clone(), true));
            for e in self.needs(&n) {
                if e.from == n || done.contains(&e.from) {
                    continue;
                }
                match e.demand {
                    Demand::Facts => {
                        if !done.contains(&e.from) && !open.contains(&e.from) {
                            done.insert(e.from.clone());
                            out.push(e.from.clone());
                        }
                    }
                    Demand::Content => stack.push((e.from.clone(), false)),
                }
            }
        }
        out
    }

    /// Checks the content edges for a cycle and returns one as an error.
    /// Facts cycles are legal and are ignored.
    pub fn check_acyclic(&self) -> Result<(), Vec<Node>> {
        // Fast path: `of` ends every edge at an output, so a content cycle
        // needs an output as a source.
        if !self
            .edges
            .iter()
            .any(|e| e.demand == Demand::Content && matches!(e.from, Node::Output(_)))
        {
            return Ok(());
        }
        if let Some(e) = self
            .edges
            .iter()
            .find(|e| e.demand == Demand::Content && e.from == e.to)
        {
            return Err(vec![e.from.clone()]);
        }
        let mut indeg: HashMap<&Node, usize> = self.nodes.iter().map(|n| (n, 0)).collect();
        for e in &self.edges {
            if e.demand == Demand::Content && e.from != e.to {
                *indeg.get_mut(&e.to).expect("every node has a degree") += 1;
            }
        }
        let mut ready: Vec<&Node> = indeg
            .iter()
            .filter(|(_, d)| **d == 0)
            .map(|(n, _)| *n)
            .collect();
        let mut settled = 0usize;
        while let Some(n) = ready.pop() {
            settled += 1;
            for e in self.needed_by(n) {
                if e.demand != Demand::Content || e.from == e.to {
                    continue;
                }
                let d = indeg.get_mut(&e.to).expect("every node has a degree");
                *d -= 1;
                if *d == 0 {
                    ready.push(&e.to);
                }
            }
        }
        if settled == self.nodes.len() {
            return Ok(());
        }
        Err(self.name_a_cycle(&indeg))
    }

    /// The walk runs against edge direction, so `path[i]` depends on
    /// `path[i + 1]`. `min()` at each step keeps the error stable across
    /// runs, since the maps iterate in hash order.
    fn name_a_cycle(&self, indeg: &HashMap<&Node, usize>) -> Vec<Node> {
        let stuck = |n: &Node| indeg.get(n).is_some_and(|d| *d > 0);
        let start = self
            .nodes
            .iter()
            .filter(|n| stuck(n))
            .min()
            .cloned()
            .expect("an unsettled graph has an unsettled node");
        let mut path: Vec<Node> = Vec::new();
        let mut cur = start;
        loop {
            if let Some(i) = path.iter().position(|n| *n == cur) {
                return path.split_off(i);
            }
            path.push(cur.clone());
            let next = self
                .needs(&cur)
                .filter(|e| e.demand == Demand::Content && stuck(&e.from))
                .map(|e| e.from.clone())
                .min();
            match next {
                Some(n) => cur = n,
                None => return path,
            }
        }
    }
}

/// Formats a cycle for an error message. Each arrow points from a node to
/// one it depends on, and the first node repeats at the end.
pub fn describe_cycle(cycle: &[Node]) -> String {
    let mut names: Vec<String> = cycle.iter().map(|n| n.label()).collect();
    if let Some(first) = cycle.first() {
        names.push(first.label());
    }
    names.join(" -> ")
}

#[cfg(test)]
mod tests {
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

    #[test]
    fn a_content_self_edge_is_a_cycle_too() {
        let g = Graph::from_edges([(out("/x.png"), out("/x.png"), Demand::Content)]);
        let cycle = g.check_acyclic().expect_err("a self-edge is a cycle");
        assert_eq!(describe_cycle(&cycle), "output /x.png -> output /x.png");
    }

    #[test]
    fn the_pull_puts_dependencies_first() {
        let g = Graph::from_edges([
            (inp("a.png"), out("/a.png"), Demand::Content),
            (out("/a.png"), out("/a-256.png"), Demand::Content),
            (out("/a-256.png"), out("/page/"), Demand::Content),
        ]);
        let order = g.pull(&out("/page/"));
        assert_eq!(
            order,
            vec![
                inp("a.png"),
                out("/a.png"),
                out("/a-256.png"),
                out("/page/"),
            ]
        );
    }
}
