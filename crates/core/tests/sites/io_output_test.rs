use crate::support::{site, COLLECTIONS};
use grackle_core::pipeline::build;

#[test]
fn foreign_folder_survives() {
    let config = format!(
        "extends = \"none\"\n[site]\nurl = \"https://example.com\"\ntitle = \"T\"\n\
         author = \"A\"\n[schema]\nshell = {{ type = \"string\" }}\n{COLLECTIONS}"
    );
    let files = [
        ("grackle.toml", config.as_str()),
        ("notes/plain.txt", "Notes.\n"),
    ];
    let dir = site("io-output", "guard", &files);
    let cfg = grackle_config::Config::load(&dir.join("grackle.toml")).expect("the config loads");
    let db = grackle_source::load(&cfg).expect("the site loads");

    let Err(err) = build(&cfg, &db, &dir.join("notes")) else {
        panic!("the folder holds a source file");
    };
    assert!(err.to_string().contains("did not write"), "{err}");
    assert!(dir.join("notes/plain.txt").exists());

    let out = dir.join("out");
    build(&cfg, &db, &out).expect("a missing folder is created");
    std::fs::write(out.join("stale.html"), "old").unwrap();
    build(&cfg, &db, &out).expect("a past build is replaced");
    assert!(!out.join("stale.html").exists());
    assert!(out.join("notes/plain.txt").exists());
}
