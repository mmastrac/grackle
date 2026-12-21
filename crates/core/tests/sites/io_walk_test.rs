use std::path::{Path, PathBuf};

use crate::support;
use crate::support::render;

fn config(scopes: &[&str]) -> String {
    let mut out = String::from(
        "extends = \"none\"\n\
         [site]\nurl = \"https://example.com\"\ntitle = \"T\"\nauthor = \"A\"\n\n\
         [schema]\nshell = { type = \"string\" }\ndate = { type = \"date\" }\n\n",
    );
    out.extend(scopes.iter().copied());
    out
}

const POSTS: &str = "[[collections]]\n\
     name = \"posts\"\nsource = \"_posts\"\n\
     file = [\"{date.year}-{date.month}-{date.day}-{slug}\"]\n\n  \
     [[collections.rules]]\n  match = \"**/*.{md,markdown}\"\n  \
     route = \"/blog/{slug}/\"\n  defaults = { shell = \"html\" }\n\n";

const OBJECTS: &str = "[[collections]]\n\
     name = \"objects\"\n\n  \
     [[collections.rules]]\n  match = \"**/*.{png,jpg,gif}\"\n  \
     route = \"/{path}\"\n  on_demand = true\n\n";

const TREE: &str = "[[collections]]\n\
     name = \"entries\"\n\
     source = \".\"\n\n  \
     [[collections.rules]]\n  match = { pattern = \"**/*.{html,md}\", front_matter = true }\n  \
     route = \"/{dir}/{stem}/\"\n  defaults = { shell = \"html\" }\n\n  \
     [[collections.rules]]\n  match = \"**/*\"\n  route = \"/{path}\"\n  \
     defaults = { shell = \"raw\" }\n\n";

fn site(who: &str, config: &str, files: &[(&str, &[u8])]) -> PathBuf {
    let mut all: Vec<(&str, &[u8])> = vec![("grackle.toml", config.as_bytes())];
    all.extend_from_slice(files);
    support::site("io-walk", who, &all)
}

fn published(dir: &Path) -> Vec<String> {
    let mut urls: Vec<String> = render(dir).keys().cloned().collect();
    urls.sort();
    urls
}

#[test]
fn a_declared_source_punches_through_the_underscore_skip_and_nothing_else_does() {
    let dir = site(
        "punch",
        &config(&[POSTS, OBJECTS, TREE]),
        &[
            (
                "_posts/2020-01-01-hello.md",
                b"---\ntitle: Hello\n---\n\nProse.\n",
            ),
            ("_hidden/secret.md", b"---\ntitle: Secret\n---\n\nShh.\n"),
            ("_includes/social.html", b"<a>x</a>\n"),
            ("index.html", b"---\ntitle: Home\n---\nhi\n"),
        ],
    );

    let urls = published(&dir);
    assert!(
        urls.contains(&"/blog/hello/".to_string()),
        "the declared source is admitted: {urls:?}"
    );
    assert!(
        !urls.iter().any(|u| u.contains("secret")),
        "`_hidden/` is not declared by anything, so the skip still holds it: \
         {urls:?}"
    );
    assert!(
        !urls.iter().any(|u| u.contains("social")),
        "nor is `_includes/`: {urls:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
