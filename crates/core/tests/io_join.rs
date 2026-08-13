//! The join fields: `output` and `viewed_by` on an input row, `inputs` on an
//! output. Each test asks what a column says for a given row shape and when
//! the column is built, because a column read before it is built selects
//! nothing.
//!
//! These build a site where the claim needs bytes (the citation closure, the
//! pull model's on-demand row) and load one elsewhere. `render_site` takes
//! `&mut SiteDb`, so a test can ask the database what the render pass wrote
//! into it.

use grackle_core::filter::{Filter, Row as _, Value};
use grackle_core::model::SiteDb;
use std::path::PathBuf;

mod support;
use support::{built, load};

/// A 2x3 PNG, so an image row carries real image bytes.
const PNG: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x03, 0x08, 0x02, 0x00, 0x00, 0x00, 0x36, 0x88, 0x49,
    0xd6, 0x00, 0x00, 0x00, 0x16, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0x60, 0x10, 0x91, 0x03,
    0x21, 0x2e, 0x11, 0x39, 0x2e, 0x10, 0x4b, 0x44, 0x0e, 0x88, 0x00, 0x0d, 0x49, 0x01, 0x69, 0x37,
    0x8b, 0x8f, 0x82, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
];

fn site(who: &str, files: &[(&str, &[u8])]) -> PathBuf {
    support::site("io-join", who, files)
}

/// A row by source path, so a row with no URL is still reachable.
fn row<'a>(db: &'a SiteDb, rel: &str) -> &'a grackle_core::model::Row {
    db.rows
        .get(&grackle_core::model::Key::new(rel))
        .unwrap_or_else(|| panic!("no row at {rel}"))
}

/// `output.url` as a plain string, or `None` for a row that lands nowhere.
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

// ---------------------------------------------------------------------------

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

  # on-demand: the URL is computed, the route is not minted until something
  # references the file. grack.com's own images rule, minimised.
  [[collections.rules]]
  match = "pics/**/*.png"
  route = "/{path}"
  on_demand = true
  defaults = { shell = "raw" }

[[collections]]
name = "entries"
source = "."

  # A blockless `.md` sent through a document shell is a DEGENERATE row:
  # it renders, it lands, and it has no identity.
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

# the landing owns the URL, and `landing.md` loses its own route — the
# `!output` shape the join makes sayable.
[views.things]
path = "/things/"
from = "entries"
where = 'glob(path, "notes/*.md")'
layout = "card"
content = "landing.md"
title = "Things"
"#;

/// A per-test copy of the shapes site. Two tests read it and each removes its
/// tree, which races when they share one directory.
fn shapes_site(who: &str) -> PathBuf {
    site(
        who,
        &[
            ("grackle.toml", SHAPES.as_bytes()),
            // Degenerate: no block, a document shell.
            ("notes/plain-note.md", b"Just words, no block.\n"),
            // The landing body a view claims.
            (
                "landing.md",
                b"---\ntitle: Things\n---\nThe landing's own words.\n\n{% view things %}\n",
            ),
            // A page that cites one of the two images.
            (
                "gallery.md",
                b"---\ntitle: Gallery\n---\n![kite](/pics/kite.png)\n\nSee [elsewhere](https://example.org/away).\n",
            ),
            ("pics/kite.png", PNG),
            ("pics/unseen.png", PNG),
            // Identity from a sidecar: a row whose bytes are never parsed.
            ("assets/badge.png", PNG),
            (
                "assets/badge.png.toml",
                b"title = \"Badge\"\nalt = \"a badge\"\n",
            ),
        ],
    )
}

/// `output` on every row shape, in one site because the answers are only
/// interesting beside each other: a row with no identity, a row with identity
/// and no parsed content, a row whose URL belongs to something else, and a row
/// whose URL exists while its route does not.
///
/// The on-demand row needs the render pass: `output` is `None` throughout the
/// load and `Some` after `materialize_referenced`, for the cited image alone.
/// The uncited twin stays `None`.
///
/// Mutations, each red: delete `join_outputs`' call after route minting and
/// every row lands nowhere; delete the `row.output` assignment in
/// `materialize_referenced` and the cited image never lands while the site
/// still publishes it; make `output.url` answer `Str("")` instead of `Null`
/// and the claimed row reads as landing at the empty URL, so `lands` and
/// `output_url` stop agreeing.
#[test]
fn every_row_shape_answers_output() {
    let dir = shapes_site("shapes");
    let db = load(&dir);

    // 1. Degenerate: no identity, and it lands all the same. The rule mints
    //  the URL.
    let degenerate = row(&db, "notes/plain-note.md");
    assert!(!degenerate.front_mattered, "no block, so no identity");
    assert!(lands(degenerate));
    assert_eq!(
        output_url(degenerate).as_deref(),
        Some("/notes/plain-note/")
    );

    // 2. Sidecar'd: identity without content, and its output is its bytes.
    let badge = row(&db, "assets/badge.png");
    assert!(badge.front_mattered && badge.sidecar && !badge.rendered);
    assert_eq!(output_url(badge).as_deref(), Some("/assets/badge.png"));

    // 3. Claimed: the landing owns the URL, so the row lands nowhere.
    let landing = row(&db, "landing.md");
    assert!(landing.claimed);
    assert!(!lands(landing), "a claimed row has no output of its own");
    assert_eq!(output_url(landing), None, "and no address to report");

    // 4. On-demand and unreferenced at load, for both images. The URL is
    //  computed so a citation can resolve it; the output is not.
    let kite = row(&db, "pics/kite.png");
    assert_eq!(kite.url, "/pics/kite.png", "the URL is computed at load");
    assert!(!lands(kite), "nothing has referenced it yet");
    assert!(!lands(row(&db, "pics/unseen.png")));

    // 5. After the render pass, the cited one alone.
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

    // `explain` prints `url` two lines above `output`, and for a claimed row
    // those are the landing's URL and no output, which reads as a
    // contradiction without the reason beside it. Mutations: hardcode either
    // reason and the other row fails; drop both and the claimed row and the
    // unreferenced image read like a row no rule routed.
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

/// `!output` selects the rows a landing claimed.
///
/// Both claim shapes sit in one site because they settle at different times: a
/// literal claim withholds the route before it is minted, while a templated
/// one mints routes and retracts them once the group keys exist. A
/// `join_outputs` called only at minting gets the literal case right and the
/// templated case wrong.
///
/// The site has no on-demand rows, so `!output` is the claimed set exactly.
/// The pull model is the other way a row lands nowhere, and mixing the two
/// would make the assertion vacuous.
///
/// Mutations, each red: delete either `join_outputs` call. The first empties
/// the selection's complement, the second leaves `beta/index.md` reporting the
/// route it lost.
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

# A TEMPLATED claim: one route per group, each embedding its own body, and the
# claim is only settled once the group keys exist.
[views.topics]
path = "/{group:key}/"
from = "posts"
group_by = "topic"
layout = "card"
content = "{group:key}/index.md"
title = "{group:key}"

# A LITERAL claim: settled at load, the route never minted.
[views.everything]
path = "/everything/"
from = "posts"
layout = "card"
content = "everything.md"
title = "Everything"

# The column read by a VIEW, which is the whole reason `output` is built at
# route-minting time rather than with the other two join fields: a filter that
# runs before the fact exists selects nothing, forever, silently.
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

    // `build_views` runs before the templated claim settles, so `output` has
    // to exist before it: a `where` evaluated against an unbuilt column
    // selects nothing and reports nothing. Mutation: delete `join_outputs`'
    // call after route minting and this listing is empty while the site still
    // builds.
    let landed = keys(&route(&db, "/landed/").inputs);
    assert!(
        landed.contains(&"loose.md".to_string()),
        "the listing selected on `output` and found the rows that land: {landed:?}"
    );
    assert!(
        !landed.contains(&"everything.md".to_string()),
        "and not the claimed ones"
    );

    // The control: something has to fail the predicate.
    let lands = Filter::parse("output", &grackle_core::model::row_schema()).unwrap();
    let landing_rows: Vec<String> = db
        .rows
        .matching(&lands)
        .map(|r| r.rel.to_string_lossy().to_string())
        .collect();
    assert!(
        landing_rows.contains(&"loose.md".to_string())
            && landing_rows.contains(&"_posts/2020-01-01-first.md".to_string()),
        "every other row lands: {landing_rows:?}"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

/// `viewed_by` names arrangement. A citation stays in the link graph, so this
/// is about which field answers.
///
/// One row is carried by a listing and a second links to it. `viewed_by` fires
/// for the first alone. `inputs` is the same edge read backwards: the
/// listing's `inputs` is its members, so a mutation that breaks one breaks
/// both.
///
/// Mutations, each red: delete the `join_arrangement` call and `viewed_by` and
/// `inputs` both empty; fill `viewed_by` from `route_members` instead of
/// `members` and the listing stops naming the row it lists; push the citing
/// page's route into `viewed_by` and the arrangement split collapses, which
/// only the second assertion sees.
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

    // The same edge from the output side.
    assert_eq!(
        keys(&route(&db, "/blog/").inputs),
        ["_posts/2020-01-01-listed.md"],
        "a listing's inputs are its members"
    );
    // The citing page is arranged by nothing and carries only itself.
    assert!(row(&db, "citing.md").viewed_by.is_empty());
    assert_eq!(keys(&route(&db, "/citing/").inputs), ["citing.md"]);

    let _ = std::fs::remove_dir_all(&dir);
}

/// `inputs` is the row-level closure. Its two halves are built at different
/// times because a citation is a fact about content.
///
/// The gallery page's inputs are its own row from planning plus the image it
/// cites from render, and the image is on-demand, so that edge is why it got
/// published. A `.slots/` fill or a theme file is not a row, so a row-level
/// closure excludes them and the typed invalidation keys carry them.
///
/// The scanner here is the unfenced `cited_urls`, the one on-demand publishing
/// reads, rather than the backlink graph's `cited_urls_cited`. The splice
/// fence keeps a listing's arrangement out of "linked from", a presentation
/// question, while an image a listing arranged is still an input to the bytes.
/// The two agree on every shape this suite and the corpus can build (a splice
/// cites its members, already inputs by membership, and thumbnail URLs, which
/// are not rows), so no fixture can make the choice red.
///
/// Mutations, each red: delete the `join_citations` call and the image leaves
/// the gallery's inputs while the site still publishes it; resolve a cited URL
/// to a key whether or not `by_url` knows it and the external link becomes an
/// edge, which the exact-equality assertion below catches.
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

    // The landing's inputs are its members plus the row it claims as its body,
    // the one input its member list does not name.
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

// ---------------------------------------------------------------------------

/// An axis row's output is the canonical member's URL, and the rest are
/// `alternates`.
///
/// The axis fixture minimised: one row published under two themes and one row
/// published at two serializations. Each row has one output and one alternate,
/// and the alternate is what the head emits as `rel="alternate"`.
///
/// `alternates` holds output URLs and `output.url` is the address, so a
/// relation reading `candidate.output.url` gets the canonical form without
/// knowing an axis exists.
///
/// Mutations, each red: make `join_outputs`' canonical test `true` and the
/// last route minted wins while `alternates` empties; make it `false` and no
/// row has an output; drop the `alternates.sort()` and the order becomes the
/// axis product's, which nothing else in the database reports.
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
    // The canonical URL is `Row.url` too.
    assert_eq!(output_url(look).as_deref(), Some(look.url.as_str()));

    let tiers = row(&db, "tiers.md");
    assert_eq!(output_url(tiers).as_deref(), Some("/tiers/html.html"));
    assert_eq!(keys(&tiers.alternates), ["/tiers/light_html.html"]);

    // The control: a row published once has an output and no alternates, so
    // `alternates` tracks the axis rather than routing.
    let plain = row(&db, "plain.md");
    assert_eq!(output_url(plain).as_deref(), Some("/plain/"));
    assert!(plain.alternates.is_empty());

    // A filter can select on the column, so it is query vocabulary.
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
