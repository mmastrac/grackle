use super::*;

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
