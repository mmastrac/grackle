use super::*;

#[test]
fn newest_commit_per_path_wins() {
    let out = "\u{1e}h1\u{1f}2026-07-20\u{1f}Ada\u{1f}fix a\n\
                   a.md\nb.md\n\n\
                   \u{1e}h0\u{1f}2026-01-01\u{1f}Ada\u{1f}add a\n\
                   a.md\n";
    let m = parse(out);
    assert_eq!(m.len(), 2);
    assert_eq!(m[&PathBuf::from("a.md")].lastmod, "2026-07-20");
    assert_eq!(m[&PathBuf::from("a.md")].commit, "h1");
    assert_eq!(m[&PathBuf::from("a.md")].comment, "fix a");
    assert_eq!(m[&PathBuf::from("b.md")].lastmod, "2026-07-20");
}

#[test]
fn a_non_ascii_path_keys_the_map() {
    let dir = std::env::temp_dir().join("grackle-git-non-ascii");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let git = |args: &[&str]| {
        Command::new("git")
            .arg("-C")
            .arg(&dir)
            .args(args)
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    };
    if !git(&["init", "-q", "."]) {
        return;
    }
    assert!(git(&["config", "user.email", "t@t"]));
    assert!(git(&["config", "user.name", "t"]));
    std::fs::write(dir.join("café.md"), "x").unwrap();
    assert!(git(&["add", "-A"]));
    assert!(git(&["commit", "-qm", "one"]));
    let m = last_commits(&dir);
    assert!(m.contains_key(&PathBuf::from("café.md")), "{m:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn empty_output_is_empty_map() {
    assert!(parse("").is_empty());
}

#[test]
fn cache_round_trips() {
    let dir = std::env::temp_dir().join("grackle-git-cache-round-trip");
    let _ = std::fs::remove_dir_all(&dir);
    let mut map = HashMap::new();
    map.insert(
        PathBuf::from("a.md"),
        GitMeta {
            commit: "h1".into(),
            lastmod: "2026-07-20".into(),
            author: "Ada".into(),
            comment: "fix a".into(),
        },
    );
    write_cache(&dir, "HEADSHA", &map);
    let (head, back) = read_cache(&dir).expect("the cache reads back");
    assert_eq!(head, "HEADSHA");
    assert_eq!(back[&PathBuf::from("a.md")].lastmod, "2026-07-20");
    assert_eq!(back[&PathBuf::from("a.md")].comment, "fix a");
    let _ = std::fs::remove_dir_all(&dir);
}
