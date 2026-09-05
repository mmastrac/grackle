//! Joins a rendered body to the theme. `document_page` and `wrap` produce a
//! whole page. `light_page` is the page for a `shell = "light_html"` route.
//! `member_faces` and `tree_faces` produce the html for a view's members.

use anyhow::Result;
use grackle_model::AxisMember;
use std::path::Path;

use super::parts::{self, PartMap};
use super::theme::Theme;
use crate::model::Row;
use crate::render;

/// Which fragment the row's body goes into.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Slot {
    /// The body fills the `row` fragment, which fills the `root` fragment.
    Document,
    /// The body fills the `root` fragment directly. The `row` fragment is
    /// skipped.
    Root,
}

impl Slot {
    /// Returns `Root` for `Some("root")` and `Document` for every other
    /// value. Nothing else validates the `slot` field, so a misspelling is
    /// quietly `Document`.
    pub fn parse(s: Option<&str>) -> Slot {
        match s {
            Some("root") => Slot::Root,
            _ => Slot::Document,
        }
    }

    /// Reads the row's `slot` field. A sourceless route (`None`) is
    /// `Document`.
    pub fn of_row(row: Option<&Row>) -> Slot {
        let Some(row) = row else {
            return Slot::Document;
        };
        match row.fields.get("slot") {
            Some(grackle_db::Value::Str(s)) => Self::parse(Some(s)),
            _ => Slot::Document,
        }
    }
}

/// The per-page inputs to `Theme::page`.
pub struct Page<'a> {
    pub theme: &'a Theme,
    pub head_html: String,
    pub site_title: &'a str,
    /// Searched upward to the site root for `.slots/` fills and a chrome
    /// override.
    pub source_dir: &'a Path,
    /// Selects a `<slot>.<lang>` fill over `<slot>`.
    pub lang: &'a str,
    /// Evaluated `[html.html.attribute]` and `[html.body.attribute]`.
    pub html_attrs: Vec<(String, String)>,
    pub body_attrs: Vec<(String, String)>,
    #[allow(clippy::type_complexity)]
    pub resolve_link: &'a dyn Fn(crate::links::Cite, &Path, &str) -> Result<Option<String>>,
    /// Space-joined subtheme tokens, as `split_spec` returns them. Becomes
    /// `data-subtheme` on `<html>`.
    pub subtheme: Option<&'a str>,
    pub profile: Option<&'a str>,
    /// The route's axis members. Each becomes a `data-axis-<name>` attribute
    /// on `<html>`.
    pub axis: &'a [AxisMember],
    /// The rendered axis switcher, which the chrome places. Distinct from
    /// `axis`.
    pub axes: Vec<PartMap>,
    pub chrome: super::theme::ChromeInput,
}

/// Wraps `inner`, already rendered html, in the theme's `root` fragment and
/// the root shell.
pub fn wrap(page: Page<'_>, inner: String) -> Result<String> {
    page.theme.page(
        page.head_html,
        page.site_title,
        inner,
        page.source_dir,
        page.lang,
        &page.html_attrs,
        &page.body_attrs,
        page.resolve_link,
        page.subtheme,
        page.profile,
        page.axis,
        page.axes,
        &page.chrome,
    )
}

/// Renders a page for `row`, or for a sourceless route when `row` is `None`.
/// With a row, `doc` is filled from the row's fields first. The row's `slot`
/// picks whether the rendered `doc` or the bare `body` goes into the `root`
/// fragment.
pub fn document_page(
    page: Page<'_>,
    cfg: &crate::config::Config,
    row: Option<&Row>,
    doc: PartMap,
    body: &str,
    resolve_asset: &dyn Fn(&str) -> String,
    fill: parts::FillOpts<'_>,
) -> Result<String> {
    let mut doc = doc;
    if let Some(row) = row {
        parts::fill_from_fields(
            cfg,
            &mut doc,
            row,
            page.theme.schemas(),
            resolve_asset,
            fill,
        )?;
    }
    let inner = match Slot::of_row(row) {
        Slot::Root => body.to_string(),
        Slot::Document => page.theme.fragments.render(&doc),
    };
    wrap(page, inner)
}

/// Wraps `body` in `root_shell` with `light_head`. The theme plays no part,
/// so `subtheme` is `None`.
pub fn light_page(
    head: &render::Head,
    html_attrs: &[(String, String)],
    body_attrs: &[(String, String)],
    profile: Option<&str>,
    axis: &[AxisMember],
    body: &str,
) -> String {
    render::root_shell(
        &render::light_head(head),
        html_attrs,
        body_attrs,
        None,
        profile,
        axis,
        &parts::canonical(&parts::raw(body)),
    )
}

/// The view keys the tree layout reads.
pub struct TreeSpec<'a> {
    /// Names the view in error text.
    pub view: &'a str,
    /// Edge expressions over `self`, `children`, `siblings` and `parent`.
    /// Each returns a member url, or the empty string for no edge. Either
    /// may be given alone.
    pub first_child: Option<&'a str>,
    pub next_sibling: Option<&'a str>,
    /// Levels kept. 1 keeps the roots alone.
    pub depth: Option<usize>,
}

/// Renders a view's members as nested `outline_entry` fragments, for
/// `layout = "tree"`.
///
/// The forest comes from `walk::forest`. When `spec` gives an edge
/// expression, the expression replaces that one edge list of the forest. A
/// row whose `toc` field is the boolean `true` gets `outline_of(row)` nested
/// under its entry, with `#id` urls prefixed by the row url because the tree
/// renders on other pages. The entry whose url is `page_url` is marked
/// current.
///
/// Errors: an expression that does not parse, an expression result that is
/// no member's url, and the errors of `walk::forest` and
/// `walk::forest_from_edges`.
pub fn tree_faces(
    spec: TreeSpec<'_>,
    theme: &Theme,
    rows: &[&Row],
    page_url: &str,
    outline_of: &dyn Fn(&Row) -> Vec<crate::outline::Node>,
) -> Result<String> {
    use anyhow::Context;
    let TreeSpec {
        view,
        first_child,
        next_sibling,
        depth,
    } = spec;
    let base = crate::walk::forest(view, rows)?;
    let forest = match (first_child, next_sibling) {
        (None, None) => base,
        _ => {
            let (mut fc, mut ns) = crate::walk::edges(&base);
            let by_url: std::collections::HashMap<&str, usize> = rows
                .iter()
                .enumerate()
                .map(|(i, r)| (r.url.as_str(), i))
                .collect();
            let mut parent: Vec<Option<usize>> = vec![None; rows.len()];
            for (p, kids) in base.children.iter().enumerate() {
                for &k in kids {
                    parent[k] = Some(p);
                }
            }
            // The env lists read `base`, so an expression sees the edges it
            // replaces.
            let chain_of = |i: usize| -> Vec<String> {
                let list = match parent[i] {
                    Some(p) => &base.children[p],
                    None => &base.roots,
                };
                list.iter().map(|&j| rows[j].url.clone()).collect()
            };
            let schema = grackle_model::walk_env_schema(&grackle_model::row_schema());
            for (key, src, out) in [
                ("first_child", first_child, &mut fc),
                ("next_sibling", next_sibling, &mut ns),
            ] {
                let Some(src) = src else { continue };
                let expr = grackle_db::FieldExpr::parse(src, &schema, grackle_db::Type::Str)
                    .with_context(|| format!("view {view}: {key} = {src:?}"))?;
                for i in 0..rows.len() {
                    let bind = WalkBind {
                        row: rows[i],
                        children: base.children[i]
                            .iter()
                            .map(|&j| rows[j].url.clone())
                            .collect(),
                        siblings: chain_of(i),
                        parent: parent[i].map(|p| rows[p].url.clone()),
                    };
                    out[i] = match expr.eval(&bind) {
                        grackle_db::Value::Str(u) if !u.is_empty() => {
                            match by_url.get(u.as_str()) {
                                Some(&j) => Some(j),
                                None => anyhow::bail!(
                                    "view {view}: {key} on {} returned {u:?}, \
                                     which is not a member — the walk may not \
                                     escape the query",
                                    rows[i].rel.display()
                                ),
                            }
                        }
                        _ => None,
                    };
                }
            }
            crate::walk::forest_from_edges(view, rows, &fc, &ns)?
        }
    };
    let descend = |row: &Row| -> Vec<crate::outline::Node> {
        if grackle_db::filter::Row::field(row, "toc") != grackle_db::Value::Bool(true) {
            return Vec::new();
        }
        outline_of(row)
            .into_iter()
            .map(|n| anchored(n, &row.url))
            .collect()
    };
    let mut nodes = tree_nodes(&forest, rows, &forest.roots, &descend);
    if let Some(d) = depth {
        prune(&mut nodes, d.max(1));
    }
    let stream = crate::outline::to_parts(&nodes, page_url);
    Ok(stream
        .iter()
        .map(|m| theme.fragments.render(m))
        .collect::<Vec<_>>()
        .concat())
}

fn tree_nodes(
    f: &crate::walk::Forest,
    rows: &[&Row],
    list: &[usize],
    descend: &dyn Fn(&Row) -> Vec<crate::outline::Node>,
) -> Vec<crate::outline::Node> {
    list.iter()
        .map(|&i| {
            let mut children = descend(rows[i]);
            children.extend(tree_nodes(f, rows, &f.children[i], descend));
            crate::outline::Node {
                label: rows[i]
                    .title
                    .clone()
                    .unwrap_or_else(|| rows[i].stem.clone()),
                url: Some(rows[i].url.clone()),
                order: None,
                heading: false,
                children,
            }
        })
        .collect()
}

fn prune(nodes: &mut Vec<crate::outline::Node>, depth: usize) {
    for n in nodes {
        match depth <= 1 {
            true => n.children.clear(),
            false => prune(&mut n.children, depth - 1),
        }
    }
}

fn anchored(mut n: crate::outline::Node, page: &str) -> crate::outline::Node {
    if let Some(u) = &n.url {
        if u.starts_with('#') {
            n.url = Some(format!("{page}{u}"));
        }
    }
    n.children = n.children.into_iter().map(|c| anchored(c, page)).collect();
    n
}

/// The expression env for one member. `self`, `children`, `siblings` and
/// `parent` shadow row fields of the same name. `siblings` includes the row
/// itself so an expression can index from its own position. The relation
/// env's `siblings` leaves the row out.
struct WalkBind<'a> {
    row: &'a Row,
    children: Vec<String>,
    siblings: Vec<String>,
    parent: Option<String>,
}

impl grackle_db::filter::Row for WalkBind<'_> {
    fn field(&self, name: &str) -> grackle_db::Value {
        use grackle_db::Value as V;
        match name {
            "self" => V::Str(self.row.url.clone()),
            "children" => V::str_list(self.children.clone()),
            "siblings" => V::str_list(self.siblings.clone()),
            "parent" => V::str_list(self.parent.clone().into_iter().collect::<Vec<String>>()),
            _ => self.row.field(name),
        }
    }
}

/// Renders each of `items` with the face `member_face` picks and
/// concatenates the results. Errors when the theme has no `row--{layout}`
/// face. Callers add the view name to that error.
pub fn member_faces(
    theme: &Theme,
    layout: &str,
    variant: Option<&str>,
    items: &[PartMap],
) -> Result<String> {
    let face = parts::member_face(&theme.fragments, layout, variant)?;
    let mut out = String::new();
    for m in items {
        out.push_str(&theme.fragments.render_with(m, Some(face)));
    }
    Ok(out)
}
