//! The walk: a view's ordered members as a forest, and the adjacency family
//! read off it.
//!
//! Shape comes from URL containment. A member whose pretty URL is a proper
//! prefix of another's is its ancestor, and the nearest such member is its
//! parent. A view of non-nesting URLs (a posts feed) degenerates to a flat
//! chain where `next` and `prev` are list adjacency. A section-shaped view
//! walks depth-first with each directory's index leading, since the index is
//! the directory URL and prefix order makes it the parent node. Sibling order
//! everywhere is view order.
//!
//! Front matter reshapes the forest where URL nesting lies: `parent:`
//! reparents a row, and `prev_sibling:` moves it directly after the named row,
//! adopting that row's parent. Both name another member by source path, in the
//! reference form body links use, resolved against the row's own directory
//! first and then the root. A shape that loops, a row made its own ancestor,
//! is a build error naming the rows off the tree.

use std::collections::HashMap;

use anyhow::{bail, Result};
use grackle_model::Row;

/// One row's family lists, each holding zero or one URL. Read into the
/// relation env under the `WALK_RELATIONS` names.
#[derive(Debug, Default, Clone)]
pub struct Family {
    pub next: Vec<String>,
    pub prev: Vec<String>,
    pub next_sibling: Vec<String>,
    pub prev_sibling: Vec<String>,
    pub first_child: Vec<String>,
    pub last_child: Vec<String>,
}

impl Family {
    /// The list for a walk name. Returns `None` unless `name` is one of
    /// `WALK_RELATIONS`.
    pub fn list(&self, name: &str) -> Option<&Vec<String>> {
        match name {
            "next" => Some(&self.next),
            "prev" => Some(&self.prev),
            "next_sibling" => Some(&self.next_sibling),
            "prev_sibling" => Some(&self.prev_sibling),
            "first_child" => Some(&self.first_child),
            "last_child" => Some(&self.last_child),
            _ => None,
        }
    }
}

/// Family tables for every member of one walked view, keyed by member URL.
pub type Tables = HashMap<String, Family>;

/// Nearest enclosing member: the longest member URL that is a proper prefix
/// of `url` ending at a segment. Pretty URLs only: a non-directory URL
/// (`/a/x.png`) parents nothing.
fn nearest_ancestor<'a>(url: &str, urls: &'a [String]) -> Option<&'a str> {
    urls.iter()
        .filter(|u| u.ends_with('/') && u.len() < url.len() && url.starts_with(u.as_str()))
        .max_by_key(|u| u.len())
        .map(|u| u.as_str())
}

/// A view's members as a forest: node indices into the member slice.
pub struct Forest {
    /// Top-level members in order.
    pub roots: Vec<usize>,
    /// Each member's children in order.
    pub children: Vec<Vec<usize>>,
    /// Depth-first preorder, the reading order.
    pub seq: Vec<usize>,
}

/// Builds the family tables for one view's members, in view order. `rows` are
/// the pivoted member rows, one locale member, deduped. `view` names the view
/// for error text.
pub fn tables(view: &str, rows: &[&Row]) -> Result<Tables> {
    family(rows, &forest(view, rows)?)
}

/// The built-in shape: URL containment plus the front-matter overrides.
pub fn forest(view: &str, rows: &[&Row]) -> Result<Forest> {
    let urls: Vec<String> = rows.iter().map(|r| r.url.clone()).collect();
    let by_rel: HashMap<String, usize> = rows
        .iter()
        .enumerate()
        .map(|(i, r)| (r.rel.to_string_lossy().replace('\\', "/"), i))
        .collect();
    let by_url: HashMap<&str, usize> = urls
        .iter()
        .enumerate()
        .map(|(i, u)| (u.as_str(), i))
        .collect();

    // Parent of each member, by index: URL containment first, then the
    // `parent:` override, then `prev_sibling:` (which implies the named
    // row's parent). An override names a member by root-relative source
    // path. Naming anything else is a build error.
    let mut parent: Vec<Option<usize>> = urls
        .iter()
        .map(|u| nearest_ancestor(u, &urls).and_then(|p| by_url.get(p).copied()))
        .collect();
    // The `prev_sibling:` override target of each overridden row.
    let mut after: Vec<Option<usize>> = vec![None; rows.len()];
    for (i, row) in rows.iter().enumerate() {
        let named = |field: &str| -> Result<Option<usize>> {
            let Some(path) = row.string(field) else {
                return Ok(None);
            };
            // The reference form body links use: a source path resolved
            // against the row's own directory first, then the root. A
            // leading `/` forces the root form.
            let clean = path.replace('\\', "/");
            let hit: Option<usize> = match clean.strip_prefix('/') {
                Some(rooted) => by_rel.get(rooted).copied(),
                None => row
                    .rel
                    .parent()
                    .map(|d| d.join(&clean).to_string_lossy().replace('\\', "/"))
                    .and_then(|sib| by_rel.get(&sib).copied())
                    .or_else(|| by_rel.get(&clean).copied()),
            };
            match hit {
                Some(j) if j != i => Ok(Some(j)),
                Some(_) => bail!(
                    "{}: {field} = {path:?} names the row itself",
                    row.rel.display()
                ),
                None => bail!(
                    "{}: {field} = {path:?} names no member of the walked \
                     view {view:?} — the value is another member's source \
                     path, relative to this row's directory or to the root",
                    row.rel.display()
                ),
            }
        };
        let p = named("parent")?;
        let s = named("prev_sibling")?;
        if p.is_some() && s.is_some() {
            bail!(
                "{}: parent and prev_sibling both declared — prev_sibling \
                 already implies the named row's parent, declare one",
                row.rel.display()
            );
        }
        if let Some(j) = p {
            parent[i] = Some(j);
        }
        if let Some(j) = s {
            after[i] = Some(j);
        }
    }
    // A prev_sibling override adopts its target's parent, after the target's
    // own overrides applied, so chained declarations agree. Each hop follows
    // one `after`, and a loop of `after`s is caught below as an orphaned
    // cycle.
    for i in 0..rows.len() {
        if let Some(mut j) = after[i] {
            let mut hops = 0;
            while let Some(k) = after[j] {
                j = k;
                hops += 1;
                if hops > rows.len() {
                    break; // cycle: the reachability check names it
                }
            }
            parent[i] = parent[j];
        }
    }

    // Children of each parent in view order, then `prev_sibling` moves:
    // each overridden row is pulled out and reinserted directly after its
    // target (after rows already moved there, so two rows naming the same
    // target keep their view order).
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); rows.len()];
    let mut roots: Vec<usize> = Vec::new();
    let mut slot = |i: usize, parent: Option<usize>| match parent {
        Some(p) => children[p].push(i),
        None => roots.push(i),
    };
    for i in 0..rows.len() {
        if after[i].is_none() {
            slot(i, parent[i]);
        }
    }
    for i in 0..rows.len() {
        let Some(t) = after[i] else { continue };
        let list: &mut Vec<usize> = match parent[i] {
            Some(p) => &mut children[p],
            None => &mut roots,
        };
        // Directly after the target and any prior movers behind it.
        let mut at = match list.iter().position(|&x| x == t) {
            Some(p) => p + 1,
            None => list.len(), // target moved into a cycle, caught below
        };
        while at < list.len() && after[list[at]].is_some() {
            at += 1;
        }
        list.insert(at, i);
    }

    traverse(view, rows, roots, children)
}

/// Depth-first preorder from the roots. Anything unreached loops, a row made
/// its own ancestor, and that fails the build.
fn traverse(
    view: &str,
    rows: &[&Row],
    roots: Vec<usize>,
    children: Vec<Vec<usize>>,
) -> Result<Forest> {
    let mut seq: Vec<usize> = Vec::new();
    let mut stack: Vec<usize> = roots.iter().rev().copied().collect();
    while let Some(i) = stack.pop() {
        seq.push(i);
        stack.extend(children[i].iter().rev());
    }
    if seq.len() < rows.len() {
        let mut off: Vec<String> = (0..rows.len())
            .filter(|i| !seq.contains(i))
            .map(|i| rows[i].rel.display().to_string())
            .collect();
        off.sort();
        bail!(
            "view {view:?}: the walk's shape loops — these rows are their \
             own ancestors: {}",
            off.join(", ")
        );
    }
    Ok(Forest {
        roots,
        children,
        seq,
    })
}

/// Decodes an explicit two-edge protocol: `first_child` and `next_sibling`
/// per member, by index. This is the complete LCRS encoding, and every other
/// edge derives from it.
///
/// An edge target claimed twice, or a row that is both a first child and a
/// next sibling, is an ambiguous shape and fails the build. Unreached rows
/// raise the cycle error.
pub fn forest_from_edges(
    view: &str,
    rows: &[&Row],
    first_child: &[Option<usize>],
    next_sibling: &[Option<usize>],
) -> Result<Forest> {
    let n = rows.len();
    let name = |i: usize| rows[i].rel.display().to_string();
    // Inverted edges, uniqueness-checked.
    let mut child_of: Vec<Option<usize>> = vec![None; n];
    let mut prev_of: Vec<Option<usize>> = vec![None; n];
    for i in 0..n {
        if let Some(c) = first_child[i] {
            if let Some(prior) = child_of[c] {
                bail!(
                    "view {view:?}: {} is the first_child of both {} and {}",
                    name(c),
                    name(prior),
                    name(i)
                );
            }
            child_of[c] = Some(i);
        }
        if let Some(s) = next_sibling[i] {
            if let Some(prior) = prev_of[s] {
                bail!(
                    "view {view:?}: {} is the next_sibling of both {} and {}",
                    name(s),
                    name(prior),
                    name(i)
                );
            }
            prev_of[s] = Some(i);
        }
    }
    for i in 0..n {
        if child_of[i].is_some() && prev_of[i].is_some() {
            bail!(
                "view {view:?}: {} is both a first_child and a next_sibling \
                 — a chain head cannot sit mid-chain",
                name(i)
            );
        }
    }
    // Children: each parent's chain from its first_child. Roots: unclaimed
    // rows head root chains, in view order. Chain cycles exhaust the hop
    // budget and fall to the traversal check.
    let chain = |head: usize| {
        let mut out = vec![head];
        let mut cur = head;
        while let Some(nx) = next_sibling[cur] {
            if out.len() > n {
                break;
            }
            out.push(nx);
            cur = nx;
        }
        out
    };
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); n];
    for p in 0..n {
        if let Some(fc) = first_child[p] {
            children[p] = chain(fc);
        }
    }
    let mut roots: Vec<usize> = Vec::new();
    for i in 0..n {
        if child_of[i].is_none() && prev_of[i].is_none() {
            roots.extend(chain(i));
        }
    }
    traverse(view, rows, roots, children)
}

/// The built-in edges read off a forest: what an absent protocol key means,
/// so a view may override one edge and inherit the other.
pub fn edges(f: &Forest) -> (Vec<Option<usize>>, Vec<Option<usize>>) {
    let n = f.children.len();
    let mut first_child: Vec<Option<usize>> = vec![None; n];
    let mut next_sibling: Vec<Option<usize>> = vec![None; n];
    for (p, kids) in f.children.iter().enumerate() {
        first_child[p] = kids.first().copied();
        for w in kids.windows(2) {
            next_sibling[w[0]] = Some(w[1]);
        }
    }
    for w in f.roots.windows(2) {
        next_sibling[w[0]] = Some(w[1]);
    }
    (first_child, next_sibling)
}

/// Reads the adjacency family off a finished shape.
fn family(rows: &[&Row], forest: &Forest) -> Result<Tables> {
    let urls: Vec<String> = rows.iter().map(|r| r.url.clone()).collect();
    let (roots, children, seq) = (&forest.roots, &forest.children, &forest.seq);
    let mut tables = Tables::new();
    let sibling_chain = |list: &[usize], tables: &mut Tables| {
        for w in list.windows(2) {
            tables.entry(urls[w[0]].clone()).or_default().next_sibling = vec![urls[w[1]].clone()];
            tables.entry(urls[w[1]].clone()).or_default().prev_sibling = vec![urls[w[0]].clone()];
        }
    };
    sibling_chain(roots, &mut tables);
    for (i, kids) in children.iter().enumerate() {
        sibling_chain(kids, &mut tables);
        if let (Some(&first), Some(&last)) = (kids.first(), kids.last()) {
            let fam = tables.entry(urls[i].clone()).or_default();
            fam.first_child = vec![urls[first].clone()];
            fam.last_child = vec![urls[last].clone()];
        }
    }
    for w in seq.windows(2) {
        tables.entry(urls[w[0]].clone()).or_default().next = vec![urls[w[1]].clone()];
        tables.entry(urls[w[1]].clone()).or_default().prev = vec![urls[w[0]].clone()];
    }
    // Every member gets an entry, empty when it has no neighbours, so a
    // lookup hit distinguishes a boundary member from a non-member.
    for u in &urls {
        tables.entry(u.clone()).or_default();
    }
    Ok(tables)
}

#[cfg(test)]
mod tests {
    use super::*;
    use grackle_model::Row;

    fn row(rel: &str, url: &str) -> Row {
        Row {
            rel: std::path::PathBuf::from(rel),
            url: url.to_string(),
            rendered: true,
            ..Row::default()
        }
    }

    fn with(mut r: Row, field: &str, v: &str) -> Row {
        r.fields
            .insert(field.into(), grackle_db::Value::Str(v.into()));
        r
    }

    fn family<'a>(t: &'a Tables, url: &str) -> &'a Family {
        t.get(url).unwrap_or_else(|| panic!("no entry for {url}"))
    }

    /// A feed: nothing nests, every member is a root, and next/prev are list
    /// adjacency in view order, including between same-day posts.
    #[test]
    fn a_flat_view_is_the_degenerate_forest() {
        let rows = [
            row("_posts/c.md", "/blog/c/"),
            row("_posts/b.md", "/blog/b/"),
            row("_posts/a.md", "/blog/a/"),
        ];
        let refs: Vec<&Row> = rows.iter().collect();
        let t = tables("published", &refs).unwrap();
        assert_eq!(family(&t, "/blog/c/").next, ["/blog/b/"]);
        assert_eq!(family(&t, "/blog/b/").prev, ["/blog/c/"]);
        assert_eq!(family(&t, "/blog/b/").next_sibling, ["/blog/a/"]);
        assert!(family(&t, "/blog/c/").prev.is_empty());
        assert!(family(&t, "/blog/a/").next.is_empty());
        assert!(family(&t, "/blog/a/").first_child.is_empty());
    }

    /// A section: the index URL is the directory URL, so prefix containment
    /// makes it the parent. Depth-first `next` walks into a part before
    /// crossing to the next part.
    #[test]
    fn a_nested_view_walks_depth_first_with_the_index_leading() {
        let rows = [
            row("manual/10-start/index.md", "/manual/start/"),
            row("manual/10-start/10-install.md", "/manual/start/install/"),
            row("manual/10-start/20-first.md", "/manual/start/first/"),
            row("manual/20-shape/index.md", "/manual/shape/"),
            row("manual/20-shape/10-queries.md", "/manual/shape/queries/"),
        ];
        let refs: Vec<&Row> = rows.iter().collect();
        let t = tables("chapters", &refs).unwrap();
        // Into the part:
        assert_eq!(
            family(&t, "/manual/start/").next,
            ["/manual/start/install/"]
        );
        assert_eq!(
            family(&t, "/manual/start/").first_child,
            ["/manual/start/install/"]
        );
        assert_eq!(
            family(&t, "/manual/start/").last_child,
            ["/manual/start/first/"]
        );
        // Across the part boundary: the last chapter of I goes to the opening
        // page of II.
        assert_eq!(family(&t, "/manual/start/first/").next, ["/manual/shape/"]);
        assert_eq!(family(&t, "/manual/shape/").prev, ["/manual/start/first/"]);
        // Sibling hops stay inside the part:
        assert!(family(&t, "/manual/start/first/").next_sibling.is_empty());
        assert_eq!(
            family(&t, "/manual/start/").next_sibling,
            ["/manual/shape/"]
        );
    }

    /// `parent:` reparents: the row leaves its URL position and its
    /// subtree follows it in the depth-first order.
    #[test]
    fn a_parent_override_reshapes_the_walk() {
        let rows = [
            row("a/index.md", "/a/"),
            row("a/one.md", "/a/one/"),
            row("b/index.md", "/b/"),
            // URL says /b/'s child, front matter says /a/'s.
            with(row("b/two.md", "/b/two/"), "parent", "a/index.md"),
        ];
        let refs: Vec<&Row> = rows.iter().collect();
        let t = tables("v", &refs).unwrap();
        assert_eq!(family(&t, "/a/").last_child, ["/b/two/"]);
        assert_eq!(family(&t, "/a/one/").next_sibling, ["/b/two/"]);
        assert_eq!(family(&t, "/b/two/").next, ["/b/"]);
        assert!(family(&t, "/b/").first_child.is_empty());
    }

    /// `prev_sibling:` moves a row directly after its target, adopting the
    /// target's parent.
    #[test]
    fn a_prev_sibling_override_reorders_the_chain() {
        let rows = [
            row("a.md", "/a/"),
            row("b.md", "/b/"),
            // View order says last, the override says directly after /a/.
            with(row("c.md", "/c/"), "prev_sibling", "a.md"),
        ];
        let refs: Vec<&Row> = rows.iter().collect();
        let t = tables("v", &refs).unwrap();
        assert_eq!(family(&t, "/a/").next, ["/c/"]);
        assert_eq!(family(&t, "/c/").next, ["/b/"]);
        assert_eq!(family(&t, "/c/").prev_sibling, ["/a/"]);
        assert_eq!(family(&t, "/b/").prev_sibling, ["/c/"]);
    }

    /// A row parented into its own subtree loops. The error names it.
    #[test]
    fn a_cycle_is_a_build_error_naming_the_rows() {
        let rows = [
            row("root.md", "/"),
            with(row("a/index.md", "/a/"), "parent", "a/x.md"),
            row("a/x.md", "/a/x/"),
        ];
        let refs: Vec<&Row> = rows.iter().collect();
        let e = format!("{:#}", tables("v", &refs).unwrap_err());
        assert!(e.contains("own ancestors"), "{e}");
        assert!(e.contains("a/index.md") && e.contains("a/x.md"), "{e}");
    }

    /// References resolve against the row's own directory first, so a chapter
    /// that says `prev_sibling: index.md` names its part's index. A leading
    /// `/` forces the root form.
    #[test]
    fn overrides_resolve_relative_to_the_rows_directory_then_root() {
        let rows = [
            row("a/index.md", "/a/"),
            // View order puts two first. `one.md` resolves against a/.
            with(row("a/two.md", "/a/two/"), "prev_sibling", "one.md"),
            row("a/one.md", "/a/one/"),
            with(row("b.md", "/b/"), "parent", "/a/index.md"),
        ];
        let refs: Vec<&Row> = rows.iter().collect();
        let t = tables("v", &refs).unwrap();
        // The dir-relative reference reordered the chapters.
        assert_eq!(family(&t, "/a/").first_child, ["/a/one/"]);
        assert_eq!(family(&t, "/a/two/").prev_sibling, ["/a/one/"]);
        // The rooted form pulled /b/ under /a/, after them.
        assert_eq!(family(&t, "/a/two/").next_sibling, ["/b/"]);
        assert_eq!(family(&t, "/a/").last_child, ["/b/"]);
    }

    /// An override naming a non-member fails the build.
    #[test]
    fn an_override_must_name_a_member() {
        let rows = [
            with(row("a.md", "/a/"), "parent", "nope.md"),
            row("b.md", "/b/"),
        ];
        let refs: Vec<&Row> = rows.iter().collect();
        let e = format!("{:#}", tables("v", &refs).unwrap_err());
        assert!(
            e.contains("names no member") && e.contains("nope.md"),
            "{e}"
        );
    }

    /// Declaring both overrides on one row is ambiguous and refused.
    #[test]
    fn both_overrides_on_one_row_is_an_error() {
        let rows = [
            row("a.md", "/a/"),
            with(
                with(row("b.md", "/b/"), "parent", "a.md"),
                "prev_sibling",
                "a.md",
            ),
        ];
        let refs: Vec<&Row> = rows.iter().collect();
        let e = format!("{:#}", tables("v", &refs).unwrap_err());
        assert!(e.contains("declare one"), "{e}");
    }

    /// A member with no relatives still answers as a member, through an empty
    /// entry.
    #[test]
    fn a_lone_member_gets_an_empty_entry() {
        let rows = [row("a.md", "/a/")];
        let refs: Vec<&Row> = rows.iter().collect();
        let t = tables("v", &refs).unwrap();
        assert!(t.contains_key("/a/"));
        assert!(family(&t, "/a/").next.is_empty());
    }
}
