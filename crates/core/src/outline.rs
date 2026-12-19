//! The two trees behind a row's `section` and `outline` slots: the pages
//! under a `.section` directory, and a page's own headings.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::model::SiteDb;
use crate::parts::{Part, PartMap};
use crate::util::encode_url;
use grackle_model::Heading;

pub use grackle_model::OutlineNode as Node;

/// Returns the deepest section directory that contains `rel`. `sections`
/// holds the directories the loader found a `.section` marker in. If no
/// section contains `rel`, this returns `None`.
pub fn nearest<'a>(sections: &'a [PathBuf], rel: &Path) -> Option<&'a Path> {
    sections
        .iter()
        .filter(|s| rel.starts_with(s))
        .max_by_key(|s| s.components().count())
        .map(PathBuf::as_path)
}

#[derive(Default)]
struct Dir {
    url: Option<String>,
    title: Option<String>,
    order: Option<i64>,
    dirs: BTreeMap<String, Dir>,
    pages: Vec<Node>,
}

impl Dir {
    fn at(&mut self, comps: &[String]) -> &mut Dir {
        let mut cur = self;
        for c in comps {
            cur = cur.dirs.entry(c.clone()).or_default();
        }
        cur
    }

    fn into_nodes(self) -> Vec<Node> {
        let mut out: Vec<Node> = self
            .dirs
            .into_iter()
            .map(|(name, d)| {
                let label = d.title.clone().unwrap_or_else(|| name.clone());
                let (url, order) = (d.url.clone(), d.order);
                Node {
                    label,
                    url,
                    order,
                    heading: false,
                    children: d.into_nodes(),
                }
            })
            .collect();
        out.extend(self.pages);
        out.sort_by(|a, b| {
            (a.order.unwrap_or(i64::MAX), a.label.to_lowercase())
                .cmp(&(b.order.unwrap_or(i64::MAX), b.label.to_lowercase()))
        });
        out
    }
}

/// Builds the page tree under the section directory `root`, a site-relative
/// path. The section's own `index` page comes first and stays out of the
/// sort. Every other level sorts by `order`, then unordered entries, ties
/// by lowercase label. A directory with no `index` page becomes a node with
/// `url: None` and the directory name as label.
pub fn section_tree(db: &SiteDb, root: &Path, pairing_keep: Option<(&str, &str)>) -> Vec<Node> {
    let mut top = Dir::default();
    let mut root_index: Option<Node> = None;

    // `pairing_keep` is the pairing axis field and its canonical value. With
    // it, one row per translation set appears. Without it, each translation
    // would be its own entry.
    for p in db.rows.iter().filter(|p| {
        p.rendered
            && match pairing_keep {
                Some((field, canon)) => p.string(field) == Some(canon),
                None => true,
            }
    }) {
        let Ok(rest) = p.rel.strip_prefix(root) else {
            continue;
        };
        let comps: Vec<String> = rest
            .iter()
            .map(|c| c.to_string_lossy().to_string())
            .collect();
        let Some((file, dirs)) = comps.split_last() else {
            continue;
        };
        let stem = file.rsplit_once('.').map(|(s, _)| s).unwrap_or(file);
        let label = p.title.clone().unwrap_or_else(|| stem.to_string());

        if stem == "index" {
            if dirs.is_empty() {
                root_index = Some(Node {
                    label,
                    url: Some(p.url.clone()),
                    order: p.order,
                    heading: false,
                    children: Vec::new(),
                });
            } else {
                let d = top.at(dirs);
                d.url = Some(p.url.clone());
                d.title = Some(label);
                d.order = p.order;
            }
        } else {
            top.at(dirs).pages.push(Node {
                label,
                url: Some(p.url.clone()),
                order: p.order,
                heading: false,
                children: Vec::new(),
            });
        }
    }

    let mut out = Vec::new();
    out.extend(root_index);
    out.extend(top.into_nodes());
    out
}

/// Returns a copy of `nodes` with `headings` inserted under the node whose
/// url is `page_url`, ahead of that node's child pages. Every other node
/// keeps its children as they are.
pub fn graft_own(nodes: &[Node], page_url: &str, headings: &[Node]) -> Vec<Node> {
    nodes
        .iter()
        .map(|n| {
            let mut n2 = n.clone();
            if n.url.as_deref() == Some(page_url) {
                let mut kids: Vec<Node> = headings.to_vec();
                kids.extend(std::mem::take(&mut n2.children));
                n2.children = kids;
            } else {
                n2.children = graft_own(&n.children, page_url, headings);
            }
            n2
        })
        .collect()
}

/// Returns the row's h2 and h3 headings as a tree, each url in the form
/// `<row url>#<id>`. If the `toc` field is not the boolean `true`, or `doc`
/// is `None`, this returns an empty list. The urls are absolute because the
/// nodes are grafted into a section tree that other pages also show.
pub fn own_toc(row: &grackle_model::Row, doc: Option<&crate::markdown::Doc>) -> Vec<Node> {
    if grackle_db::filter::Row::field(row, "toc") != grackle_db::Value::Bool(true) {
        return Vec::new();
    }
    let Some(doc) = doc else { return Vec::new() };
    heading_tree(&doc.headings(), 2, 3)
        .into_iter()
        .map(|n| anchor(n, &row.url))
        .collect()
}

/// Backslash-escapes `\` and `"` for a CSS string literal.
fn css_string(id: &str) -> String {
    id.replace('\\', "\\\\").replace('"', "\\\"")
}

/// Returns a `<style>` block with one rule per heading in `own`. While a
/// heading's id is the URL fragment, the rule sets `--spy: 1` on that
/// heading's link inside the `section` slot. The theme's stylesheet decides
/// what `--spy` looks like. If `own` has no anchored heading, this returns
/// an empty string.
pub fn target_rules(own: &[Node]) -> String {
    fn ids(nodes: &[Node], out: &mut Vec<String>) {
        for n in nodes {
            if let Some((_, id)) = n.url.as_deref().and_then(|u| u.split_once('#')) {
                out.push(id.to_string());
            }
            ids(&n.children, out);
        }
    }
    let mut list = Vec::new();
    ids(own, &mut list);
    if list.is_empty() {
        return String::new();
    }
    let rules: String = list
        .iter()
        .map(|id| {
            let q = css_string(id);
            let href = css_string(&encode_url(id));
            format!(
                "html:has([id=\"{q}\"]:target) [data-slot=\"section\"] \
                 a[href$=\"#{href}\"]{{--spy:1}}"
            )
        })
        .collect();
    format!("<style>{rules}</style>")
}

fn anchor(mut n: Node, page: &str) -> Node {
    if let Some(u) = &n.url {
        if u.starts_with('#') {
            n.url = Some(format!("{page}{u}"));
        }
    }
    n.children = n.children.into_iter().map(|c| anchor(c, page)).collect();
    n
}

/// Nests `hs` by level after dropping levels outside `min..=max`. A jump
/// such as h2 then h4 nests the h4 under the h2.
pub fn heading_tree(hs: &[Heading], min: u8, max: u8) -> Vec<Node> {
    let db_hs: Vec<grackle_db::Heading> = hs
        .iter()
        .map(|h| grackle_db::Heading {
            level: h.level,
            id: h.id.clone(),
            text: h.text.clone(),
        })
        .collect();
    grackle_db::filter::heading_tree(&db_hs, min, max)
        .into_iter()
        .map(db_to_node)
        .collect()
}

fn db_to_node(n: grackle_db::OutlineNode) -> Node {
    Node {
        label: n.label,
        url: n.url,
        order: None,
        heading: true,
        children: n.children.into_iter().map(db_to_node).collect(),
    }
}

/// Converts `nodes` to `outline_entry` part maps. `node` is `heading` or
/// `page` and renders as `data-node`. The entry whose url is `current_url`
/// gets `current` set to `page`, the `aria-current` token.
pub fn to_parts(nodes: &[Node], current_url: &str) -> Vec<PartMap> {
    nodes
        .iter()
        .map(|n| {
            let mut m = PartMap::new("outline_entry");
            m.set("label", Part::Text(n.label.clone()));
            m.set(
                "node",
                Part::Text(if n.heading { "heading" } else { "page" }.into()),
            );
            if let Some(u) = &n.url {
                m.set("url", Part::Text(u.clone()));
            }
            if n.url.as_deref() == Some(current_url) {
                m.set("current", Part::Text("page".into()));
            }
            let kids = to_parts(&n.children, current_url);
            if !kids.is_empty() {
                m.set("children", Part::Stream(kids));
            }
            m
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn anchored(id: &str) -> Node {
        Node {
            label: "H".into(),
            url: Some(format!("/p/#{id}")),
            order: None,
            heading: true,
            children: Vec::new(),
        }
    }

    /// `#2024-review` is not a valid id selector, so the browser dropped the
    /// whole rule, and a `"` in a raw heading's id broke the string.
    #[test]
    fn a_spy_rule_survives_any_id() {
        let css = target_rules(&[anchored("2024-review"), anchored("a\"b")]);
        assert!(
            css.contains(r##"html:has([id="2024-review"]:target)"##),
            "{css}"
        );
        assert!(css.contains(r##"a[href$="#2024-review"]"##), "{css}");
        assert!(css.contains(r##"[id="a\"b"]"##), "{css}");
        assert!(!css.contains("has(#"), "no bare id selector: {css}");
    }

    #[test]
    fn heading_tree_nests_by_level_and_tolerates_jumps() {
        let hs: Vec<Heading> = [
            (2, "a", "A"),
            (3, "a1", "A1"),
            (3, "a2", "A2"),
            (2, "b", "B"),
        ]
        .iter()
        .map(|(l, id, t)| Heading {
            level: *l,
            id: id.to_string(),
            text: t.to_string(),
        })
        .collect();
        let t = heading_tree(&hs, 2, 3);
        assert_eq!(t.len(), 2);
        assert_eq!(t[0].children.len(), 2);
        assert_eq!(t[0].children[1].url.as_deref(), Some("#a2"));
        assert!(t[1].children.is_empty());

        let jump: Vec<Heading> = [(2, "x", "X"), (4, "deep", "Deep"), (3, "y", "Y")]
            .iter()
            .map(|(l, id, t)| Heading {
                level: *l,
                id: id.to_string(),
                text: t.to_string(),
            })
            .collect();
        let t = heading_tree(&jump, 2, 4);
        assert_eq!(t[0].children.len(), 2, "Deep and Y both under X");
        let t = heading_tree(&jump, 2, 3);
        assert_eq!(t[0].children.len(), 1, "depth window drops h4");
    }

    #[test]
    fn nearest_wins_on_nested_sections() {
        let sections = vec![PathBuf::from("manual"), PathBuf::from("manual/advanced")];
        assert_eq!(
            nearest(&sections, Path::new("manual/advanced/x.md")).unwrap(),
            Path::new("manual/advanced")
        );
        assert_eq!(
            nearest(&sections, Path::new("manual/install.md")).unwrap(),
            Path::new("manual")
        );
        assert!(nearest(&sections, Path::new("recipes/x.md")).is_none());
    }
}
