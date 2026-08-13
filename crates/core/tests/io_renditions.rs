//! Renditions as demand-driven outputs.
//!
//! An image is an input row, and a rendition of it (a resize, a re-encode) is
//! another output of that input, the way a listing or a feed is an output of
//! the rows it arranges. A rendition carries a transform, and the transform's
//! parameters come from demand.
//!
//! The claims:
//!
//! 1. a rendition is an output with a content edge from its input, carrying
//!    the parameters it was made with, so `inputs` plus `rendition` is the
//!    reproduction recipe;
//! 2. the citing edge carries the ask: `{% image ... width=N %}` is where the
//!    parameters are written, so two pages asking differently of one image get
//!    two outputs;
//! 3. the address is a function of the input bytes and the parameters, so it
//!    is nameable at planning and a page can embed it before the transform
//!    runs;
//! 4. the edge runs input to output, because the transform reads the input's
//!    bytes;
//! 5. an affordance showing a rendition and linking nothing else still puts
//!    the image in the citing output's `inputs`, or an edit to that image
//!    would ship a stale page.
//!
//! These build sites throughout, because a rendition exists only because a
//! citation asked for it, and citations live in finished bytes.

use grackle_core::model::graph::{Demand, Graph, Node};
use grackle_core::model::{Key, Rendition, SiteDb};
use std::path::{Path, PathBuf};

mod support;

/// A PNG of noise, big enough that a resize is visible and a re-encode changes
/// the bytes.
fn png_bytes(w: u32, h: u32, salt: u8) -> Vec<u8> {
    let mut img = image::RgbImage::new(w, h);
    for (i, px) in img.pixels_mut().enumerate() {
        *px = image::Rgb([
            (i % 251) as u8,
            ((i / 7) % 251) as u8,
            salt.wrapping_add((i % 13) as u8),
        ]);
    }
    let dy = image::DynamicImage::ImageRgb8(img);
    let mut buf = Vec::new();
    dy.write_to(&mut std::io::Cursor::new(&mut buf), image::ImageFormat::Png)
        .expect("the fixture image encodes");
    buf
}

/// One site with every rendition shape beside each other:
///
/// - `wide.png`, cited by two posts at two different widths;
/// - `cover.png`, an image-typed schema field, which a listing shows as a
///   thumbnail and links nothing else, so its rendition address is the
///   listing's only reference to it;
/// - `lonely.png`, which nothing cites.
///
/// `extends = "none"` because one test builds the site twice and diffs the
/// bytes, which a wall-clock feed would break.
const SITE: &str = r#"
extends = "none"
[site]
url = "https://example.com"
title = "Renditions"
author = "Tester"

[schema]
shell = { type = "string" }
draft = { type = "bool" }
cover = { type = "image" }

[[collections]]
name = "objects"

  [[collections.rules]]
  match = "pics/**/*.png"
  route = "/{path}"
  on_demand = true
  defaults = { shell = "raw" }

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

# The shape that matters: a card that IS its picture. Its `<a>` links the ROW
# and its `<img>` names the rendition, so `/` cites the cover image through its
# rendition address and through nothing else.
[views.featured]
from = "entries"
where = 'glob(path, "small.md")'
limit = 1
layout = "card"
variant = "figure"

  [views.featured.fields]
  hero = 'cover'

[profiles.hide]
force = { draft = true }
"#;

fn site(who: &str) -> PathBuf {
    let files: &[(&str, Vec<u8>)] = &[
        ("grackle.toml", SITE.as_bytes().to_vec()),
        (
            "index.md",
            b"---\ntitle: Home\n---\nPick of the day:\n\n{% view featured %}\n".to_vec(),
        ),
        (
            "small.md",
            b"---\ntitle: Small\ncover: pics/cover.png\n---\nA narrow one: {% image pics/wide.png width=256 %}\n".to_vec(),
        ),
        (
            "large.md",
            b"---\ntitle: Large\n---\nA wider one: {% image pics/wide.png width=512 %}\n".to_vec(),
        ),
        ("pics/wide.png", png_bytes(800, 800, 0)),
        ("pics/cover.png", png_bytes(800, 800, 40)),
        ("pics/lonely.png", png_bytes(800, 800, 90)),
    ];
    support::site("io-renditions", who, files)
}

fn built(dir: &Path, profile: Option<&str>) -> (grackle_core::build::SiteOutput, SiteDb) {
    let cfg = grackle_core::config::Config::load_profile(&dir.join("grackle.toml"), profile)
        .expect("the config loads");
    let mut db = grackle_source::load(&cfg).expect("the site loads");
    let (out, _) = grackle_core::build::render_site(&cfg, &mut db).expect("the site renders");
    (out, db)
}

fn out(url: &str) -> Node {
    Node::Output(Key::new(url))
}
fn inp(rel: &str) -> Node {
    Node::Input(Key::new(rel))
}

/// Every rendition output in a built database: the URL, the inputs it stands
/// on, and the parameters it was made with.
fn renditions(db: &SiteDb) -> Vec<(String, Vec<String>, Rendition)> {
    let mut v: Vec<(String, Vec<String>, Rendition)> = db
        .routes
        .iter()
        .filter_map(|r| {
            r.rendition.map(|p| {
                (
                    r.url.clone(),
                    r.inputs.iter().map(|k| k.to_string()).collect(),
                    p,
                )
            })
        })
        .collect();
    v.sort();
    v
}

// ---------------------------------------------------------------------------

/// A rendition is an output of its input carrying its parameters, and the two
/// together reproduce it.
///
/// The parameters live on the output rather than on the edge, and
/// `rendition.rs`'s module doc carries the argument: a rendition's address
/// hashes the inputs plus the parameters, so every edge arriving at one
/// rendition output carries the same ones, and a slot on the edge would be N
/// copies of one value with nothing keeping them equal.
///
/// The reproduction is run rather than described: read the input's bytes, run
/// the transform with the output's own parameters, and get the published bytes
/// back.
///
/// Mutations, each red and each restored:
///
/// - drop `rendition: Some(*rendition)` from the route `join_renditions` mints
///   and nothing says what the output is a transform of, so the reproduction
///   below has no parameters and the `expect` fires;
/// - drop `inputs: inputs.clone()` and the rendition stands on nothing, so
///   there are no bytes to reproduce it from and `fanout` loses it;
/// - drop the `join_renditions` call in `render_site` and the artifacts
///   publish with no output row.
#[test]
fn a_rendition_is_an_output_of_its_input_with_the_parameters_it_was_made_with() {
    let dir = site("recipe");
    let (out_map, db) = built(&dir, None);

    let made = renditions(&db);
    // Three demands: two widths of wide.png, and the hero's default.
    assert_eq!(made.len(), 3, "{made:#?}");

    for (url, inputs, params) in &made {
        let published = out_map
            .get(url)
            .unwrap_or_else(|| panic!("{url} publishes bytes"));

        assert_eq!(inputs.len(), 1, "{url}: {inputs:?}");
        let source = dir.join(&inputs[0]);
        let bytes = std::fs::read(&source).expect("the input is a file");
        let (rebuilt, ext) = grackle_core::thumbs::render(&bytes, "png", *params)
            .expect("the transform runs from the graph alone");
        assert_eq!(&rebuilt, published, "{url} is reproducible from its edges");

        // The address it landed at is the one the recipe names.
        let planned = grackle_source::strong::digest(&bytes, &params.variant());
        assert_eq!(*url, grackle_source::strong::at(&planned, &ext), "{url}");
    }

    // The edge is a content edge, because the transform reads the input's
    // bytes, so the input's content stage has to exist first.
    let g = Graph::of(&db);
    let (url, inputs, _) = &made[0];
    let edges: Vec<(Demand, String)> = g
        .needs(&out(url))
        .map(|e| (e.demand, e.from.key().to_string()))
        .collect();
    assert_eq!(edges, vec![(Demand::Content, inputs[0].clone())]);
}

/// An image's rendition set is the union of its consumers' asks. Two pages,
/// two asks, one image: two outputs from one input, with no config saying so.
/// The ask is written at the citation and nowhere else.
///
/// Mutations, each red and each restored:
///
/// - key the rendition map by `src` alone instead of by the whole ask (drop
///   `t.rendition` from `Ask`) and one image is one output whatever anyone
///   asked, so the two widths collapse;
/// - ignore the parsed ask in `tags::image_tag` (always `Rendition::THUMB`)
///   and two demands become one, so `{% image %}` publishes a size nobody
///   wrote.
#[test]
fn two_pages_asking_different_widths_are_two_outputs_of_one_input() {
    let (out_map, db) = built(&site("union"), None);

    let of_wide: Vec<(String, Rendition)> = renditions(&db)
        .into_iter()
        .filter(|(_, ins, _)| ins == &["pics/wide.png".to_string()])
        .map(|(u, _, p)| (u, p))
        .collect();
    assert_eq!(of_wide.len(), 2, "two asks, two outputs: {of_wide:#?}");
    assert_eq!(
        of_wide.iter().map(|(_, p)| *p).collect::<Vec<_>>(),
        {
            let mut want = vec![Rendition::width(256), Rendition::width(512)];
            want.sort_by_key(|p| {
                of_wide
                    .iter()
                    .position(|(_, q)| q == p)
                    .expect("both asks are present")
            });
            want
        },
        "the asks the citations wrote: {of_wide:#?}"
    );

    // The parameters are in the address, so one rendition never lands on
    // another.
    assert_ne!(of_wide[0].0, of_wide[1].0);
    assert_ne!(out_map.get(&of_wide[0].0), out_map.get(&of_wide[1].0));

    // Each page embeds the rendition it asked for.
    let small = std::str::from_utf8(&out_map["/small/"]).expect("html");
    let large = std::str::from_utf8(&out_map["/large/"]).expect("html");
    let url_of = |p: Rendition| {
        of_wide
            .iter()
            .find(|(_, q)| *q == p)
            .map(|(u, _)| u.clone())
            .expect("the ask has an output")
    };
    assert!(
        small.contains(&format!("src='{}'", url_of(Rendition::width(256)))),
        "{small}"
    );
    assert!(
        large.contains(&format!("src='{}'", url_of(Rendition::width(512)))),
        "{large}"
    );

    // Nothing cited `lonely.png`, so no transform ran and no output exists.
    assert!(
        !renditions(&db)
            .iter()
            .any(|(_, ins, _)| ins.contains(&"pics/lonely.png".to_string())),
        "an image nothing cites gets no rendition"
    );
}

/// A content-hashed URL hashes the inputs plus the transform parameters, so
/// the address is computable at planning, before the transform runs. An output
/// embedding a rendition therefore depends on the rendition's facts rather
/// than its content, which is what keeps the content subgraph bipartite.
///
/// The extension is the exception: which of original, PNG or JPEG wins is a
/// size contest, so the extension is a fact about the output. The digest is
/// not.
///
/// Mutation, red and restored: hash `out_bytes` instead of the source bytes in
/// `thumbs::one` and the planned digest below stops matching the published
/// address, from a fixture that never runs the transform.
#[test]
fn a_rendition_address_is_computable_before_the_transform_runs() {
    let dir = site("planning");
    let (_, db) = built(&dir, None);

    for (url, inputs, params) in renditions(&db) {
        let bytes = std::fs::read(dir.join(&inputs[0])).expect("the input is a file");
        // Planning: bytes in, parameters in, address out. No decode, resize
        // or encode runs here.
        let planned = grackle_source::strong::at(
            &grackle_source::strong::digest(&bytes, &params.variant()),
            "",
        );
        assert!(
            url.starts_with(&planned),
            "{url} is {planned} plus the contest's extension"
        );
        assert!(
            url[planned.len()..].starts_with('.') || url.len() == planned.len(),
            "and nothing else: {url}"
        );
    }
}

/// The edge direction renditions introduce, measured. A rendition's transform
/// reads the input's bytes, so its content edge runs input to output like
/// every other one. The citing page reads the rendition's URL, which the
/// hashing rule makes knowable at planning, so that edge is `Demand::Facts`
/// and a page can render before its thumbnails exist.
///
/// The content subgraph therefore stays bipartite and `check_acyclic`'s fast
/// path returns on one linear scan. No site fixture can build a cycle, because
/// nothing in the engine consumes an output's bytes to make another output, so
/// `graph.rs`'s unit tests are the only place the detector can be seen to
/// fire.
///
/// Mutations, each red and each restored:
///
/// - push the citing edge into `inputs` instead of `route_members` in
///   `join_renditions`' second half and the demand becomes a content edge, so
///   the `Facts` assertion fails and the bipartite scan below finds the edge;
/// - drop the `route_members` half and the citing page names no rendition, so
///   the demand is invisible in the graph.
#[test]
fn the_citing_edge_demands_facts_and_the_content_subgraph_stays_bipartite() {
    let (_, db) = built(&site("direction"), None);
    let g = Graph::of(&db);

    let (rendition, _, _) = renditions(&db)
        .into_iter()
        .find(|(_, ins, p)| ins == &["pics/wide.png".to_string()] && *p == Rendition::width(256))
        .expect("the 256 ask has an output");

    // The page that wrote the ask demands facts of the rendition: its address,
    // which planning knew.
    let demand = g
        .needs(&out("/small/"))
        .find(|e| e.from == out(&rendition))
        .map(|e| e.demand);
    assert_eq!(demand, Some(Demand::Facts), "the citing edge");

    // The page's own content edges still reach the image, because its bytes
    // hold a string that is a function of that image's bytes.
    assert!(
        g.needs(&out("/small/"))
            .any(|e| e.demand == Demand::Content && e.from == inp("pics/wide.png")),
        "the citing output stands on the input behind the rendition"
    );

    // No content edge leaves an output. This is the predicate
    // `check_acyclic`'s fast path tests, asserted from outside it over every
    // output the built site has, renditions included.
    for r in db.routes.iter() {
        for e in g.needed_by(&out(&r.url)) {
            assert_ne!(
                e.demand,
                Demand::Content,
                "an output-to-output content edge would be the first cycle the \
                 engine could describe: {} -> {}",
                e.from.label(),
                e.to.label()
            );
        }
    }
    assert!(g.check_acyclic().is_ok());
}

/// A listing showing each post's hero as a thumbnail links the post, so the
/// rendition address is its only reference to that image. `/static/{hash}`
/// once resolved to nothing in either address index, so the listing's `inputs`
/// lost the image: editing the image moved the listing's bytes (a new address
/// in the `<img src>`) while the graph said it could not have, which an
/// incremental rebuild would ship as a stale page.
///
/// Asserted by editing one input, rebuilding, and requiring every output whose
/// bytes moved to lie inside that input's fanout.
///
/// Mutation, red and restored: drop `r.inputs.extend(content)` from
/// `join_renditions`' second half and `/list/` moves while staying outside the
/// fanout. The post's own page stays green on that mutation, because
/// `{% image %}` links the original beside its thumbnail, so `join_citations`
/// re-derives the same edge from the anchor. The listing has no anchor to fall
/// back on.
#[test]
fn an_output_that_only_shows_a_rendition_still_depends_on_the_image() {
    let dir = site("fanout");
    let (before, db) = built(&dir, None);

    let g = Graph::of(&db);
    let fan: Vec<String> = g
        .fanout(&inp("pics/cover.png"))
        .iter()
        .map(|n| n.key().to_string())
        .collect();
    assert!(
        fan.iter().any(|u| u == "/index/"),
        "the card shows this image's rendition and nothing else of it: {fan:?}"
    );
    assert!(
        !fan.iter().any(|u| u == "/large/"),
        "and not everything: {fan:?}"
    );

    std::fs::write(dir.join("pics/cover.png"), png_bytes(800, 800, 137)).unwrap();
    let (after, _) = built(&dir, None);

    let moved: Vec<&String> = after
        .iter()
        .filter(|(u, b)| before.get(*u).is_none_or(|old| old != *b))
        .map(|(u, _)| u)
        .collect();
    assert!(!moved.is_empty(), "the edit moved something");
    for u in &moved {
        // A rendition's own address moves with its input, so the new artifact
        // lands at a new URL. The fanout has to hold every existing output
        // that moved.
        if before.contains_key(*u) {
            assert!(
                fan.contains(u),
                "{u} moved but is not in the fanout {fan:?}: a missing edge"
            );
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Every seam that mints an output applies the profile's forced fields, and
/// renditions are the third such seam.
///
/// A rendition is a byte publish with no head, so nothing here moves bytes
/// today. It is asserted so the next seam finds the rule already applied.
///
/// Mutation, red and restored: delete the `forced` loop in `join_renditions`
/// and the rendition carries nothing while every other route on the same build
/// carries `draft`.
#[test]
fn a_rendition_minted_at_build_sees_rung_zero() {
    let (_, db) = built(&site("rung0"), Some("hide"));
    let (url, _, _) = renditions(&db).into_iter().next().expect("a rendition");
    assert_eq!(
        db.routes
            .get(&Key::new(&url))
            .expect("the route")
            .fields
            .get("draft"),
        Some(&grackle_core::filter::Value::Bool(true)),
        "the profile forces `draft` on every route, renditions included"
    );

    // The control: the value comes from the profile rather than a default.
    let (_, plain) = built(&site("rung0-plain"), None);
    let (url, _, _) = renditions(&plain).into_iter().next().expect("a rendition");
    assert_eq!(
        plain
            .routes
            .get(&Key::new(&url))
            .expect("the route")
            .fields
            .get("draft"),
        None
    );
}
