use super::*;

fn includes(who: &str, files: &[(&str, &str)]) -> PathBuf {
    grackle_testkit::site("includes", who, files)
}

#[test]
fn mutual_include_refused() {
    let dir = includes(
        "mutual",
        &[
            ("a.html", "{% include b.html %}"),
            ("b.html", "{% include a.html %}"),
        ],
    );
    let db = SiteDb::default();
    let c = Ctx {
        includes: Some(dir),
        ..Ctx::new(&db, "", "t")
    };
    let e = expand_used("{% include a.html %}", &c, &mut Default::default())
        .unwrap_err()
        .to_string();
    assert!(e.contains("is a cycle"), "{e}");
    assert!(e.contains("a.html -> ") && e.contains("b.html -> "), "{e}");
}
