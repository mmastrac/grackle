use std::path::PathBuf;

use crate::support;
use crate::support::load_err;

fn site(who: &str, files: &[(&str, &str)]) -> PathBuf {
    support::site("io-tokens", who, files)
}

#[test]
fn an_undated_row_under_a_dated_template_names_the_file_and_the_rule() {
    let dir = site(
        "undated",
        &[
            (
                "grackle.toml",
                "[site]\nurl = \"https://example.com\"\ntitle = \"T\"\nauthor = \"A\"\n\n\
                 [[collections]]\nname = \"posts\"\nsource = \"_posts\"\n\
                 file = [\"{date.year}-{date.month}-{date.day}-{slug}\"]\n\n\
                 [[collections.rules]]\nmatch = \"notes/**\"\n\
                 route = \"/blog/{year}/{slug}/\"\n",
            ),
            ("_posts/notes/undated.md", "---\ntitle: U\n---\n\nProse.\n"),
        ],
    );
    let e = load_err(&dir);
    assert!(e.contains("undated.md"), "names the file: {e}");
    assert!(e.contains("match = \"notes/**\""), "names the rule: {e}");
    assert!(e.contains("has no date"), "says why: {e}");
    assert!(e.contains("{year}"), "names the token: {e}");
    let _ = std::fs::remove_dir_all(&dir);
}
