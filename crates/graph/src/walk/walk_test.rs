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
