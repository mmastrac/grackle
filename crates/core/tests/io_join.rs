//! The fields the row/route join writes: `output`, `output.url`, `alternates`
//! and `viewed_by` on a row, `inputs` on a route. `join_outputs` and
//! `join_arrangement` write them at load. `join_citations` adds the cited rows
//! to `inputs` after a render.

use grackle_core::filter::{Filter, Row as _, Value};
use grackle_core::model::SiteDb;
use std::path::PathBuf;

mod support;
use support::{built, load, row, PNG};

fn site(who: &str, files: &[(&str, &[u8])]) -> PathBuf {
    support::site("io-join", who, files)
}

fn output_url(r: &grackle_core::model::Row) -> Option<String> {
    match r.field("output.url") {
        Value::Str(s) => Some(s),
        Value::Null => None,
        other => panic!("output.url answered {other:?}"),
    }
}

fn lands(r: &grackle_core::model::Row) -> bool {
    r.field("output") == Value::Bool(true)
}

fn keys(ks: &[grackle_core::model::Key]) -> Vec<String> {
    ks.iter().map(|k| k.to_string()).collect()
}

fn route<'a>(db: &'a SiteDb, url: &str) -> &'a grackle_core::model::Route {
    db.routes
        .get(&grackle_core::model::Key::new(url))
        .unwrap_or_else(|| panic!("no route at {url}"))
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
            // The external link checks that a citation off-site adds no input.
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

/// An on-demand row's `output` is false in the loaded database and true in the
/// database a build hands back, once a rendered output cited the file.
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
        grackle_core::debug::row_facts(row(&db, "landing.md"))
            .contains("output      - (claimed — the landing at that URL owns it)"),
        "the claimed row says why it has none"
    );
    assert!(
        grackle_core::debug::row_facts(row(&db, "pics/unseen.png"))
            .contains("output      - (on demand — nothing has referenced it)"),
        "and so does the one nothing has asked for"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

/// The literal claim settles at load and the templated claim after the group
/// routes exist. `!output` selects both. The site has no on-demand or
/// embed-addressed rows, so the selection is the claimed rows alone.
#[test]
fn not_output_is_the_landings_exclusion() {
    let dir = site(
        "landings",
        &[
            (
                "grackle.toml",
                br#"
extends = "none"
[site]
url = "https://example.com"
title = "Landings"
author = "Tester"

[schema]
shell = { type = "string" }
topic = { type = "string" }
date = { type = "date" }

[[collections]]
name = "posts"
source = "_posts"
file = ["{date.year}-{date.month}-{date.day}-{slug}"]

  [[collections.rules]]
  match = "**/*.{md,markdown}"
  route = "/blog/{slug}/"
  defaults = { shell = "html" }

[[collections]]
name = "entries"
source = "."

  [[collections.rules]]
  match = { pattern = "*/index.md", front_matter = true }
  route = "/{dir}/"
  defaults = { shell = "html" }

  [[collections.rules]]
  match = { pattern = "**/*.md", front_matter = true }
  route = "/{stem}/"
  defaults = { shell = "html" }

  [[collections.rules]]
  match = "**/*"
  route = "/{path}"
  defaults = { shell = "raw" }

# A templated claim settles after the group routes exist, and the claimed
# rows lose the routes they already had.
[views.topics]
path = "/{group:key}/"
from = "posts"
group_by = "topic"
layout = "card"
content = "{group:key}/index.md"
title = "{group:key}"

# A literal claim settles at load. The row never gets a route.
[views.everything]
path = "/everything/"
from = "posts"
layout = "card"
content = "everything.md"
title = "Everything"

# `output` is joined before views are built, so a `where` can read it.
[views.landed]
path = "/landed/"
from = "entries"
where = "output"
layout = "card"
title = "Landed"
"#,
            ),
            (
                "_posts/2020-01-01-first.md",
                b"---\ntitle: First\ntopic: alpha\n---\nOne.\n",
            ),
            (
                "_posts/2020-01-02-second.md",
                b"---\ntitle: Second\ntopic: beta\n---\nTwo.\n",
            ),
            ("alpha/index.md", b"---\ntitle: Alpha\n---\nAlpha words.\n"),
            ("beta/index.md", b"---\ntitle: Beta\n---\nBeta words.\n"),
            (
                "everything.md",
                b"---\ntitle: Everything\n---\nAll of it.\n",
            ),
            ("loose.md", b"---\ntitle: Loose\n---\nUnclaimed.\n"),
        ],
    );
    let db = load(&dir);

    let landless =
        Filter::parse("!output", &grackle_core::model::row_schema()).expect("`!output` parses");
    let mut selected: Vec<String> = db
        .rows
        .matching(&landless)
        .map(|r| r.rel.to_string_lossy().to_string())
        .collect();
    selected.sort();
    assert_eq!(
        selected,
        ["alpha/index.md", "beta/index.md", "everything.md"],
        "the claimed rows alone: two settled by the templated claim after the \
         routes existed, one by the literal claim before"
    );
    for rel in &selected {
        assert!(row(&db, rel).claimed, "{rel} is claimed");
    }

    let landed = keys(&route(&db, "/landed/").inputs);
    assert!(
        landed.contains(&"loose.md".to_string()),
        "the listing selected on `output` and found the rows that land: {landed:?}"
    );
    assert!(
        !landed.contains(&"everything.md".to_string()),
        "and not the claimed ones"
    );

    let output = Filter::parse("output", &grackle_core::model::row_schema()).unwrap();
    let landing_rows: Vec<String> = db
        .rows
        .matching(&output)
        .map(|r| r.rel.to_string_lossy().to_string())
        .collect();
    assert!(
        landing_rows.contains(&"loose.md".to_string())
            && landing_rows.contains(&"_posts/2020-01-01-first.md".to_string()),
        "every other row lands: {landing_rows:?}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn viewed_by_is_arrangement_and_not_citation() {
    let dir = site(
        "arrangement",
        &[
            (
                "grackle.toml",
                br#"
extends = "none"
[site]
url = "https://example.com"
title = "Arrangement"
author = "Tester"

[schema]
shell = { type = "string" }
date = { type = "date" }

[[collections]]
name = "posts"
source = "_posts"
file = ["{date.year}-{date.month}-{date.day}-{slug}"]

  [[collections.rules]]
  match = "**/*.{md,markdown}"
  route = "/blog/{slug}/"
  defaults = { shell = "html" }

[[collections]]
name = "entries"
source = "."

  [[collections.rules]]
  match = { pattern = "**/*.md", front_matter = true }
  route = "/{stem}/"
  defaults = { shell = "html" }

  [[collections.rules]]
  match = "**/*"
  route = "/{path}"
  defaults = { shell = "raw" }

[views.blog]
path = "/blog/"
from = "posts"
layout = "card"
title = "Blog"
"#,
            ),
            (
                "_posts/2020-01-01-listed.md",
                b"---\ntitle: Listed\n---\nA post a listing carries.\n",
            ),
            (
                "citing.md",
                b"---\ntitle: Citing\n---\nSee [it](/blog/listed/).\n",
            ),
        ],
    );
    let db = load(&dir);

    let listed = row(&db, "_posts/2020-01-01-listed.md");
    assert_eq!(
        keys(&listed.viewed_by),
        ["/blog/"],
        "the listing carrying it as a member, and only that: the page citing \
         it belongs to `linked_from`"
    );
    assert!(
        !keys(&listed.viewed_by).contains(&"/citing/".to_string()),
        "a citation belongs to `linked_from`"
    );

    assert_eq!(
        keys(&route(&db, "/blog/").inputs),
        ["_posts/2020-01-01-listed.md"],
        "a listing's inputs are its members"
    );
    assert!(row(&db, "citing.md").viewed_by.is_empty());
    assert_eq!(keys(&route(&db, "/citing/").inputs), ["citing.md"]);

    let _ = std::fs::remove_dir_all(&dir);
}

/// Citations are read off rendered bytes, so `inputs` holds a cited row only
/// after a build.
#[test]
fn inputs_closes_over_citations() {
    let dir = shapes_site("closure");
    let (_, db) = built(&dir);

    assert_eq!(
        keys(&route(&db, "/gallery/").inputs),
        ["gallery.md", "pics/kite.png"],
        "the row it renders, and the rows its finished bytes cite"
    );
    assert!(
        !keys(&route(&db, "/gallery/").inputs).contains(&"pics/unseen.png".to_string()),
        "an image nothing cites is not an input"
    );

    let things = keys(&route(&db, "/things/").inputs);
    assert!(
        things.contains(&"landing.md".to_string()),
        "the claimed content row is an input: {things:?}"
    );
    assert!(
        things.contains(&"notes/plain-note.md".to_string()),
        "so are the members: {things:?}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_axis_rows_output_is_canonical_and_the_rest_are_alternates() {
    let dir = site(
        "axis",
        &[
            (
                "grackle.toml",
                br#"
extends = "none"
[site]
url = "https://example.com"
title = "Axes"
author = "Tester"

[schema]
shell = { type = "string" }
theme = { type = "string" }

[files]
exclude = ["themes/**"]

[[collections]]
name = "entries"
source = "."

  [[collections.rules]]
  match = { pattern = "look.md", front_matter = true }
  route = "/{theme}/look/"
  defaults = { shell = "html" }

  [[collections.rules]]
  match = { pattern = "tiers.md", front_matter = true }
  route = "/tiers/{serialization}.html"
  defaults = { shell = "html" }

  [[collections.rules]]
  match = { pattern = "**/*.md", front_matter = true }
  route = "/{stem}/"
  defaults = { shell = "html" }

  [[collections.rules]]
  match = "**/*"
  route = "/{path}"
  defaults = { shell = "raw" }

[axes.theme]
values = ["default", "loud"]
field = "theme"

[axes.serialization]
values = ["html", "light_html"]
field = "shell"
"#,
            ),
            ("look.md", b"---\ntitle: Look\n---\nTwo looks.\n"),
            ("tiers.md", b"---\ntitle: Tiers\n---\nTwo tiers.\n"),
            ("plain.md", b"---\ntitle: Plain\n---\nOne form.\n"),
            ("themes/loud/theme.scss", b"body { color: red; }\n"),
        ],
    );
    let db = load(&dir);

    let look = row(&db, "look.md");
    assert_eq!(
        output_url(look).as_deref(),
        Some("/default/look/"),
        "the first-declared member is canonical, and that is the output"
    );
    assert_eq!(
        keys(&look.alternates),
        ["/loud/look/"],
        "the other form, which the head emits as rel=alternate"
    );
    assert_eq!(output_url(look).as_deref(), Some(look.url.as_str()));

    let tiers = row(&db, "tiers.md");
    assert_eq!(output_url(tiers).as_deref(), Some("/tiers/html.html"));
    assert_eq!(keys(&tiers.alternates), ["/tiers/light_html.html"]);

    let plain = row(&db, "plain.md");
    assert_eq!(output_url(plain).as_deref(), Some("/plain/"));
    assert!(plain.alternates.is_empty());

    let multi = Filter::parse("alternates", &grackle_core::model::row_schema()).expect("parses");
    let mut with_forms: Vec<String> = db
        .rows
        .matching(&multi)
        .map(|r| r.rel.to_string_lossy().to_string())
        .collect();
    with_forms.sort();
    assert_eq!(with_forms, ["look.md", "tiers.md"]);

    let _ = std::fs::remove_dir_all(&dir);
}

const PAGED: &str = r#"
extends = "none"
[site]
url = "https://example.com"
title = "Paged"
author = "Tester"

[schema]
shell = { type = "string" }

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

[views.things]
paths = ["/things/", "/things/page/{n}/"]
from = "entries"
where = 'glob(path, "notes/*.md")'
paginate = 1
layout = "card"
content = "landing.md"
title = "Things"
"#;

/// An ungrouped paginated view keys page 1 `page 1`, and the claim lookup
/// wanted a keyless route, so the claimed row's url came out "".
#[test]
fn paginated_claims_keep_their_url() {
    let dir = site(
        "paged",
        &[
            ("grackle.toml", PAGED.as_bytes()),
            ("notes/a.md", b"---\ntitle: A\n---\nOne.\n"),
            ("notes/b.md", b"---\ntitle: B\n---\nTwo.\n"),
            (
                "landing.md",
                b"---\ntitle: Things\n---\nWords.\n\n{% view things %}\n",
            ),
        ],
    );
    let db = load(&dir);
    let landing = row(&db, "landing.md");
    assert!(landing.claimed);
    assert_eq!(landing.url, "/things/");
    let _ = std::fs::remove_dir_all(&dir);
}
