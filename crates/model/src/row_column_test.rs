use super::*;
use filter::Row as _;
use std::path::PathBuf;

fn row(rel: &str) -> Row {
    Row {
        rel: PathBuf::from(rel),
        size: 42,
        width: Some(800),
        height: Some(600),
        ..Default::default()
    }
}

#[test]
fn the_file_columns_derive_from_the_path() {
    let r = row("photos/holiday/beach.JPG");
    assert_eq!(r.field("name"), filter::Value::Str("beach.JPG".into()));
    assert_eq!(r.field("dir"), filter::Value::Str("photos/holiday".into()));
}

#[test]
fn file_and_image_metadata_are_namespaced() {
    use filter::Value as V;
    let img = row("photos/beach.jpg");
    assert_eq!(img.field("file.size"), V::Int(42));
    assert_eq!(img.field("image.width"), V::Int(800));
    assert_eq!(img.field("image.height"), V::Int(600));
    assert_eq!(img.field("size"), V::Null);
    assert_eq!(img.field("width"), V::Null);
    assert_eq!(img.field("height"), V::Null);
    let doc = Row {
        size: 10,
        ..Default::default()
    };
    assert_eq!(doc.field("image.width"), V::Null);
    assert_eq!(doc.field("file.size"), V::Int(10));
}

#[test]
fn ext_is_lowercased_and_empty_when_absent() {
    assert_eq!(
        row("a/b.JPG").field("ext"),
        filter::Value::Str("jpg".into())
    );
    assert_eq!(
        row("a/README").field("ext"),
        filter::Value::Str(String::new())
    );
}

#[test]
fn tags_is_not_a_built_in_row_field() {
    assert!(!row_schema().contains_key("tags"));
    let mut r = Row::default();
    r.fields
        .insert("tags".into(), filter::Value::str_list(vec!["x".into()]));
    assert_eq!(r.field("tags"), filter::Value::str_list(vec!["x".into()]));
    assert_eq!(r.list("tags"), vec!["x".to_string()]);
}
