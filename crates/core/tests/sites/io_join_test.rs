use grackle_db::filter::{Row as _, Value};
use std::path::PathBuf;

use crate::support;
use crate::support::{built, load, row, PNG};

fn site(who: &str, files: &[(&str, &[u8])]) -> PathBuf {
    support::site("io-join", who, files)
}

fn output_url(r: &grackle_model::Row) -> Option<String> {
    match r.field("output.url") {
        Value::Str(s) => Some(s),
        Value::Null => None,
        other => panic!("output.url answered {other:?}"),
    }
}

fn lands(r: &grackle_model::Row) -> bool {
    r.field("output") == Value::Bool(true)
}

const SHAPES: &str = r#"
extends = "none"
[site]
url = "https://example.com"
title = "Shapes"
author = "Tester"

[schema]
shell = { type = "string" }
alt = { type = "string" }

[[collections]]
name = "objects"

  # The URL is computed at load. The route exists only once a rendered
  # output cites the file.
  [[collections.rules]]
  match = "pics/**/*.png"
  route = "/{path}"
  on_demand = true
  defaults = { shell = "raw" }

[[collections]]
name = "entries"
source = "."

  [[collections.rules]]
  match = "notes/*.md"
  route = "/notes/{stem}/"
  defaults = { shell = "html" }

  [[collections.rules]]
  match = { pattern = "**/*.md", front_matter = true }
  route = "/{stem}/"
  defaults = { shell = "html" }

  [[collections.rules]]
  match = "**/*"
  route = "/{path}"
  defaults = { shell = "raw" }

# `content` claims `landing.md`, so that row gets no route of its own.
[views.things]
path = "/things/"
from = "entries"
where = 'glob(path, "notes/*.md")'
layout = "card"
content = "landing.md"
title = "Things"
"#;

fn shapes_site(who: &str) -> PathBuf {
    site(
        who,
        &[
            ("grackle.toml", SHAPES.as_bytes()),
            ("notes/plain-note.md", b"Just words, no block.\n"),
            (
                "landing.md",
                b"---\ntitle: Things\n---\nThe landing's own words.\n\n{% view things %}\n",
            ),
            (
                "gallery.md",
                b"---\ntitle: Gallery\n---\n![kite](/pics/kite.png)\n\nSee [elsewhere](https://example.org/away).\n",
            ),
            ("pics/kite.png", PNG),
            ("pics/unseen.png", PNG),
            ("assets/badge.png", PNG),
            (
                "assets/badge.png.toml",
                b"title = \"Badge\"\nalt = \"a badge\"\n",
            ),
        ],
    )
}

#[test]
fn every_row_shape_answers_output() {
    let dir = shapes_site("shapes");
    let db = load(&dir);

    let degenerate = row(&db, "notes/plain-note.md");
    assert!(!degenerate.front_mattered, "no block, so no identity");
    assert!(lands(degenerate));
    assert_eq!(
        output_url(degenerate).as_deref(),
        Some("/notes/plain-note/")
    );

    let badge = row(&db, "assets/badge.png");
    assert!(badge.front_mattered && badge.sidecar && !badge.rendered);
    assert_eq!(output_url(badge).as_deref(), Some("/assets/badge.png"));

    let landing = row(&db, "landing.md");
    assert!(landing.claimed);
    assert!(!lands(landing), "a claimed row has no output of its own");
    assert_eq!(output_url(landing), None, "and no address to report");

    let kite = row(&db, "pics/kite.png");
    assert_eq!(kite.url, "/pics/kite.png", "the URL is computed at load");
    assert!(!lands(kite), "nothing has referenced it yet");
    assert!(!lands(row(&db, "pics/unseen.png")));

    let (out, db) = built(&dir);
    assert!(
        out.contains_key("/pics/kite.png"),
        "the citation published it"
    );
    assert!(!out.contains_key("/pics/unseen.png"));
    let kite = row(&db, "pics/kite.png");
    assert!(
        lands(kite),
        "bare `output` is truthy once something referenced it"
    );
    assert_eq!(output_url(kite).as_deref(), Some("/pics/kite.png"));
    assert!(
        !lands(row(&db, "pics/unseen.png")),
        "the uncited twin still lands nowhere"
    );

    assert!(
        grackle_inspect::debug::row_facts(row(&db, "landing.md"))
            .contains("output      - (claimed — the landing at that URL owns it)"),
        "the claimed row says why it has none"
    );
    assert!(
        grackle_inspect::debug::row_facts(row(&db, "pics/unseen.png"))
            .contains("output      - (on demand — nothing has referenced it)"),
        "and so does the one nothing has asked for"
    );

    let _ = std::fs::remove_dir_all(&dir);
}
