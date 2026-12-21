use super::*;

fn not_content(exclude: &[&str], include: &[&str]) -> NotContent {
    NotContent::from_globs(exclude, include).unwrap()
}

#[test]
fn an_excluded_subtree_is_pruned_at_its_own_root() {
    let not = not_content(&["embedded/**"], &[]);
    assert!(not.keeps(Path::new("embedded")));
    assert!(!not.keeps_dir(Path::new("embedded")));
    assert!(!not.keeps_dir(Path::new("embedded/books")));
    assert!(not.keeps_dir(Path::new("books")));
    assert!(not.keeps_dir(Path::new("")));
}

#[test]
fn a_file_shaped_pattern_still_does_not_prune_a_directory() {
    let not = not_content(&["*.toml", "Gemfile*", "*.sh"], &[]);
    assert!(not.keeps_dir(Path::new("posts")));
    assert!(not.keeps_dir(Path::new("posts/2026")));
    assert!(!not.keeps(Path::new("posts/thing.toml")));
}

#[test]
fn include_re_adds_at_the_same_granularity() {
    let not = not_content(&["vendor/**"], &["vendor/**"]);
    assert!(not.keeps_dir(Path::new("vendor")));
    assert!(not.keeps_dir(Path::new("vendor/keep")));
}

#[test]
fn the_positional_hatch_is_asked_of_the_directory() {
    let not = not_content(&[], &["themes/**"]);
    assert!(!not.included(Path::new("themes")));
    assert!(not.included_dir(Path::new("themes")));
    let not = not_content(&[], &["*.toml"]);
    assert!(!not.included_dir(Path::new("themes")));
}

#[test]
fn the_punch_through_names_whole_components_in_both_directions() {
    let sources = vec![PathBuf::from("_drafts"), PathBuf::from("_a/_b")];
    assert!(punches_through(Path::new("_drafts"), &sources));
    assert!(punches_through(Path::new("_drafts/caret/x.md"), &sources));
    assert!(!punches_through(Path::new("_drafts_temp"), &sources));
    assert!(!punches_through(Path::new("_drafts_temp/x.md"), &sources));
    assert!(punches_through(Path::new("_a"), &sources));
    assert!(punches_through(Path::new("_a/_b/x.md"), &sources));
    assert!(!punches_through(Path::new("_a2"), &sources));
    assert!(!punches_through(Path::new("_posts"), &[]));
}

#[test]
fn splits_front_matter() {
    let (fmt, yaml, body) = split_front_matter("---\ntitle: x\n---\nhello\n");
    assert_eq!(fmt, Some(FmFmt::Yaml));
    assert_eq!(yaml, "title: x\n");
    assert_eq!(body, "hello\n");
}

#[test]
fn splits_toml_front_matter() {
    let (fmt, toml, body) = split_front_matter("+++\ntitle = \"x\"\n+++\nhello\n");
    assert_eq!(fmt, Some(FmFmt::Toml));
    assert_eq!(toml, "title = \"x\"\n");
    assert_eq!(body, "hello\n");
}

#[test]
fn four_dashes_open_no_block() {
    let text = "----\nnot front matter\n---\nhello\n";
    let (fmt, block, body) = split_front_matter(text);
    assert_eq!(fmt, None);
    assert_eq!(block, "");
    assert_eq!(body, text);
    assert!(!opens_front_matter(text));
}

#[test]
fn a_toml_block_needs_a_toml_close() {
    let (fmt, block, body) = split_front_matter("+++\ntitle = \"x\"\n---\nhello\n");
    assert_eq!(fmt, None);
    assert_eq!(block, "");
    assert_eq!(body, "+++\ntitle = \"x\"\n---\nhello\n");
}

#[test]
fn body_containing_hr_is_not_a_terminator() {
    let (fmt, yaml, body) = split_front_matter("---\na: 1\n---\nx\n\n---\n\ny\n");
    assert_eq!(fmt, Some(FmFmt::Yaml));
    assert_eq!(yaml, "a: 1\n");
    assert_eq!(body, "x\n\n---\n\ny\n");
}
