use super::*;

fn set(v: &[&str]) -> BTreeSet<String> {
    v.iter().map(|s| s.to_string()).collect()
}

#[test]
fn an_index_is_its_directory() {
    assert_eq!(
        url_of(Path::new("blog/2022/index.html")).unwrap(),
        "/blog/2022/"
    );
    assert_eq!(url_of(Path::new("index.html")).unwrap(), "/");
    assert_eq!(url_of(Path::new("atom.xml")).unwrap(), "/atom.xml");
    assert_eq!(
        url_of(Path::new("code/legacy/nnet/nnet")).unwrap(),
        "/code/legacy/nnet/nnet"
    );
}

#[test]
fn dotfiles_are_not_urls() {
    assert!(url_of(Path::new(".htaccess")).is_none());
    assert!(url_of(Path::new("_thumbs/.htaccess")).is_none());
}

#[test]
fn derived_assets_are_exempt_on_both_sides() {
    let ex = vec!["/static/".to_string(), "/_thumbs/".to_string()];
    let ours = parity_set(["/a/".to_string(), "/static/abc.jpg".to_string()], &ex);
    let reference = parity_set(["/a/".to_string(), "/_thumbs/def-600-600".to_string()], &ex);
    let p = Parity::compare(&ours, &reference);
    assert!(
        p.missing.is_empty() && p.extra.is_empty(),
        "thumbs leaked into parity"
    );
    assert_eq!(p.shared, 1);
}

#[test]
fn dotfiles_drop_from_both_sides() {
    let s = parity_set(["/.htaccess".to_string(), "/a/".to_string()], &[]);
    assert_eq!(s, set(&["/a/"]));
}

#[test]
fn missing_fails_and_extra_does_not() {
    let reference = set(&["/a/", "/b/"]);

    let dropped = Parity::compare(&set(&["/a/"]), &reference);
    assert_eq!(dropped.missing, vec!["/b/"]);
    assert!(!dropped.ok(), "a dropped URL must fail the check");

    let added = Parity::compare(&set(&["/a/", "/b/", "/c/"]), &reference);
    assert_eq!(added.extra, vec!["/c/"]);
    assert!(added.ok(), "new content must pass the check");
    assert_eq!(added.shared, 2);
}
