use super::markdown_test::render_doc;

#[test]
fn concat_equals_whole_over_corpus() {
    let root = crate::root_test::workspace_root().join("examples/field-notes");
    let mut n = 0;
    let mut mismatched: Vec<String> = Vec::new();
    for e in walkdir::WalkDir::new(&root).into_iter().flatten() {
        if !e.file_type().is_file() || e.path().extension().is_none_or(|x| x != "md") {
            continue;
        }
        if e.path().components().any(|c| c.as_os_str() == "themes") {
            continue;
        }
        let text = std::fs::read_to_string(e.path()).unwrap();
        let (_, _, body) = grackle_source::store::split_front_matter(&text);
        let d = render_doc(body);
        n += 1;
        let cat: String = d.blocks.concat();
        if cat != d.whole {
            mismatched.push(e.path().file_name().unwrap().to_string_lossy().into());
        }
    }
    assert!(n >= 25, "the field-notes corpus ({n} notes)");
    assert!(
        mismatched.is_empty(),
        "block concat should equal the whole render: {mismatched:?}"
    );
}
