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

#[test]
fn cycle_names_rows() {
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
