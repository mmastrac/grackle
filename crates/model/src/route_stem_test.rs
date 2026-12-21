use super::*;
use crate::filter::Filter;
use std::path::PathBuf;

#[test]
fn stem_filters_index_pages_only() {
    let f = Filter::parse("stem != \"index\"", &route_schema(&filter::Schema::new())).unwrap();
    let index_page = Route {
        source: Some(PathBuf::from("recipes/index.md")),
        ..Route::new("/recipes/".into())
    };
    let content_page = Route {
        source: Some(PathBuf::from("recipes/carbonara.md")),
        ..Route::new("/recipes/carbonara/".into())
    };
    let view_route = Route::new("/blog/".into());
    assert!(!f.eval(&index_page));
    assert!(f.eval(&content_page));
    assert!(f.eval(&view_route));
}
