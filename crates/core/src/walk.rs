use std::collections::HashMap;

use anyhow::{bail, Result};
use grackle_model::Row;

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

pub type Tables = HashMap<String, Family>;

fn nearest_ancestor<'a>(url: &str, urls: &'a [String]) -> Option<&'a str> {
    urls.iter()
        .filter(|u| u.ends_with('/') && u.len() < url.len() && url.starts_with(u.as_str()))
        .max_by_key(|u| u.len())
        .map(|u| u.as_str())
}

pub struct Forest {
    pub roots: Vec<usize>,
    pub children: Vec<Vec<usize>>,
    pub seq: Vec<usize>,
}

pub fn tables(view: &str, rows: &[&Row]) -> Result<Tables> {
    Ok(family(rows, &forest(view, rows)?))
}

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

    let mut parent: Vec<Option<usize>> = urls
        .iter()
        .map(|u| nearest_ancestor(u, &urls).and_then(|p| by_url.get(p).copied()))
        .collect();
    let mut after: Vec<Option<usize>> = vec![None; rows.len()];
    for (i, row) in rows.iter().enumerate() {
        let named = |field: &str| -> Result<Option<usize>> {
            let Some(path) = row.string(field) else {
                return Ok(None);
            };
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
    for i in 0..rows.len() {
        if let Some(mut j) = after[i] {
            let mut hops = 0;
            while let Some(k) = after[j] {
                j = k;
                hops += 1;
                if hops > rows.len() {
                    break;
                }
            }
            parent[i] = parent[j];
        }
    }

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
    let mut pending: Vec<usize> = (0..rows.len()).filter(|&i| after[i].is_some()).collect();
    while !pending.is_empty() {
        let mut waiting = Vec::new();
        for &i in &pending {
            let Some(t) = after[i] else { continue };
            let list: &mut Vec<usize> = match parent[i] {
                Some(p) => &mut children[p],
                None => &mut roots,
            };
            let Some(pos) = list.iter().position(|&x| x == t) else {
                waiting.push(i);
                continue;
            };
            let mut at = pos + 1;
            while at < list.len() && after[list[at]].is_some() {
                at += 1;
            }
            list.insert(at, i);
        }
        if waiting.len() == pending.len() {
            break;
        }
        pending = waiting;
    }

    traverse(view, rows, roots, children)
}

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
            "view {view:?}: the walk's shape loops, so these rows never \
             reach a root: {}",
            off.join(", ")
        );
    }
    Ok(Forest {
        roots,
        children,
        seq,
    })
}

pub fn forest_from_edges(
    view: &str,
    rows: &[&Row],
    first_child: &[Option<usize>],
    next_sibling: &[Option<usize>],
) -> Result<Forest> {
    let n = rows.len();
    let name = |i: usize| rows[i].rel.display().to_string();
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
    let chain = |head: usize| {
        let mut out = vec![head];
        let mut cur = head;
        while let Some(nx) = next_sibling[cur] {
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

fn family(rows: &[&Row], forest: &Forest) -> Tables {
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
    for u in &urls {
        tables.entry(u.clone()).or_default();
    }
    tables
}

#[cfg(test)]
mod tests {
    use super::*;
    use grackle_model::Row;

    fn row(rel: &str, url: &str) -> Row {
        Row {
            rel: std::path::PathBuf::from(rel),
            url: url.to_string(),
            ..Row::default()
        }
    }

    fn with(mut r: Row, field: &str, v: &str) -> Row {
        r.fields
            .insert(field.into(), grackle_db::Value::Str(v.into()));
        r
    }

    fn entry<'a>(t: &'a Tables, url: &str) -> &'a Family {
        t.get(url).unwrap_or_else(|| panic!("no entry for {url}"))
    }

    #[test]
    fn a_flat_view_is_the_degenerate_forest() {
        let rows = [
            row("_posts/c.md", "/blog/c/"),
            row("_posts/b.md", "/blog/b/"),
            row("_posts/a.md", "/blog/a/"),
        ];
        let refs: Vec<&Row> = rows.iter().collect();
        let t = tables("published", &refs).unwrap();
        assert_eq!(entry(&t, "/blog/c/").next, ["/blog/b/"]);
        assert_eq!(entry(&t, "/blog/b/").prev, ["/blog/c/"]);
        assert_eq!(entry(&t, "/blog/b/").next_sibling, ["/blog/a/"]);
        assert!(entry(&t, "/blog/c/").prev.is_empty());
        assert!(entry(&t, "/blog/a/").next.is_empty());
        assert!(entry(&t, "/blog/a/").first_child.is_empty());
    }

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
        assert_eq!(entry(&t, "/manual/start/").next, ["/manual/start/install/"]);
        assert_eq!(
            entry(&t, "/manual/start/").first_child,
            ["/manual/start/install/"]
        );
        assert_eq!(
            entry(&t, "/manual/start/").last_child,
            ["/manual/start/first/"]
        );
        assert_eq!(entry(&t, "/manual/start/first/").next, ["/manual/shape/"]);
        assert_eq!(entry(&t, "/manual/shape/").prev, ["/manual/start/first/"]);
        assert!(entry(&t, "/manual/start/first/").next_sibling.is_empty());
        assert_eq!(entry(&t, "/manual/start/").next_sibling, ["/manual/shape/"]);
    }

    #[test]
    fn a_parent_override_reshapes_the_walk() {
        let rows = [
            row("a/index.md", "/a/"),
            row("a/one.md", "/a/one/"),
            row("b/index.md", "/b/"),
            with(row("b/two.md", "/b/two/"), "parent", "a/index.md"),
        ];
        let refs: Vec<&Row> = rows.iter().collect();
        let t = tables("v", &refs).unwrap();
        assert_eq!(entry(&t, "/a/").last_child, ["/b/two/"]);
        assert_eq!(entry(&t, "/a/one/").next_sibling, ["/b/two/"]);
        assert_eq!(entry(&t, "/b/two/").next, ["/b/"]);
        assert!(entry(&t, "/b/").first_child.is_empty());
    }

    #[test]
    fn a_prev_sibling_override_reorders_the_chain() {
        let rows = [
            row("a.md", "/a/"),
            row("b.md", "/b/"),
            with(row("c.md", "/c/"), "prev_sibling", "a.md"),
        ];
        let refs: Vec<&Row> = rows.iter().collect();
        let t = tables("v", &refs).unwrap();
        assert_eq!(entry(&t, "/a/").next, ["/c/"]);
        assert_eq!(entry(&t, "/c/").next, ["/b/"]);
        assert_eq!(entry(&t, "/c/").prev_sibling, ["/a/"]);
        assert_eq!(entry(&t, "/b/").prev_sibling, ["/c/"]);
    }

    #[test]
    fn a_cycle_is_a_build_error_naming_the_rows() {
        let rows = [
            row("root.md", "/"),
            with(row("a/index.md", "/a/"), "parent", "a/x.md"),
            row("a/x.md", "/a/x/"),
        ];
        let refs: Vec<&Row> = rows.iter().collect();
        let e = format!("{:#}", tables("v", &refs).unwrap_err());
        assert!(e.contains("never reach a root"), "{e}");
        assert!(e.contains("a/index.md") && e.contains("a/x.md"), "{e}");
    }

    #[test]
    fn a_sibling_cycle_is_refused() {
        let rows = [
            with(row("a.md", "/a/"), "prev_sibling", "b.md"),
            with(row("b.md", "/b/"), "prev_sibling", "a.md"),
        ];
        let refs: Vec<&Row> = rows.iter().collect();
        let e = format!("{:#}", tables("v", &refs).unwrap_err());
        assert!(e.contains("never reach a root"), "{e}");
        assert!(e.contains("a.md") && e.contains("b.md"), "{e}");
    }

    #[test]
    fn a_forward_target_still_lands() {
        let rows = [
            row("a.md", "/a/"),
            with(row("d.md", "/d/"), "prev_sibling", "c.md"),
            row("b.md", "/b/"),
            with(row("c.md", "/c/"), "prev_sibling", "a.md"),
        ];
        let refs: Vec<&Row> = rows.iter().collect();
        let f = forest("v", &refs).unwrap();
        let order: Vec<&str> = f.seq.iter().map(|&i| refs[i].url.as_str()).collect();
        assert_eq!(order, ["/a/", "/c/", "/d/", "/b/"]);
    }

    #[test]
    fn overrides_resolve_relative_to_the_rows_directory_then_root() {
        let rows = [
            row("a/index.md", "/a/"),
            with(row("a/two.md", "/a/two/"), "prev_sibling", "one.md"),
            row("a/one.md", "/a/one/"),
            with(row("b.md", "/b/"), "parent", "/a/index.md"),
        ];
        let refs: Vec<&Row> = rows.iter().collect();
        let t = tables("v", &refs).unwrap();
        assert_eq!(entry(&t, "/a/").first_child, ["/a/one/"]);
        assert_eq!(entry(&t, "/a/two/").prev_sibling, ["/a/one/"]);
        assert_eq!(entry(&t, "/a/two/").next_sibling, ["/b/"]);
        assert_eq!(entry(&t, "/a/").last_child, ["/b/"]);
    }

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
}
