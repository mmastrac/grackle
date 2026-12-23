use crate::support::{load, render, row, site, text};

const SITE: &str = "[site]\nurl = \"https://example.com\"\ntitle = \"T\"\nauthor = \"A\"\n";

#[test]
fn spare_field_ignored() {
    let config = format!("{SITE}[schema]\narchived = {{ type = \"date\" }}\n");
    let files = [
        ("grackle.toml", config.as_str()),
        ("_posts/2020-01-01-hello.md", "---\ntitle: Old\n---\nOld.\n"),
        ("_posts/2021-01-01-hello.md", "---\ntitle: New\n---\nNew.\n"),
    ];
    let db = load(&site("io-dates", "spare", &files));
    let newest: Vec<&str> = db.adjacency["posts"].iter().map(|k| k.as_str()).collect();
    assert_eq!(
        newest,
        ["_posts/2021-01-01-hello.md", "_posts/2020-01-01-hello.md"]
    );
}

#[test]
fn sole_field_serves() {
    let config = format!(
        "extends = \"none\"\n{SITE}[schema]\npublished = {{ type = \"date\" }}\n\
         [[collections]]\nname = \"notes\"\nsource = \"notes\"\nfile = [\"{{slug}}\"]\n\
         [[collections.rules]]\nmatch = \"**/*.md\"\nroute = \"/{{slug}}/\"\n\
         [views.feed]\npath = \"/atom.xml\"\nfrom = \"notes\"\nshell = \"atom\"\n"
    );
    let files = [
        ("grackle.toml", config.as_str()),
        (
            "notes/hello.md",
            "---\ntitle: Hello\npublished: 2020-01-02\n---\nHello.\n",
        ),
    ];
    let dir = site("io-dates", "sole", &files);
    let db = load(&dir);
    assert!(row(&db, "notes/hello.md").date.is_some());
    let feed = text(&render(&dir), "/atom.xml");
    assert!(feed.contains("<updated>2020-01-02T"), "{feed}");
}
