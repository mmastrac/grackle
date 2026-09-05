//! Rendition routes: one output per distinct ask against one image.
//!
//! Every test renders the site. The prepass reads asks out of `{% image %}`
//! tags and the postpass reads citations out of finished output bytes, so
//! a load alone makes no rendition route.

use grackle_core::model::graph::{Demand, Graph, Node};
use grackle_core::model::{Key, Rendition, SiteDb};
use std::path::{Path, PathBuf};

mod support;

/// `salt` keeps the fixture images from sharing bytes. Two images with one
/// byte string and one ask share one rendition route.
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

/// `wide.png` is cited at widths 256 and 512, `cover.png` only through the
/// featured card's hero, and `lonely.png` by nothing.
///
/// `extends = "none"` keeps the base config's `/atom.xml` out. With no dated
/// entry its `<updated>` is the build clock, and one test diffs two builds.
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

#[test]
fn a_rendition_is_an_output_of_its_input_with_the_parameters_it_was_made_with() {
    let dir = site("recipe");
    let (out_map, db) = built(&dir, None);

    let made = renditions(&db);
    // wide.png at 256 and at 512, and cover.png at Rendition::THUMB for the
    // featured card's hero.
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

        let planned = grackle_source::strong::digest(&bytes, &params.variant());
        assert_eq!(*url, grackle_source::strong::at(&planned, &ext), "{url}");
    }

    let g = Graph::of(&db);
    let (url, inputs, _) = &made[0];
    let edges: Vec<(Demand, String)> = g
        .needs(&out(url))
        .map(|e| (e.demand, e.from.key().to_string()))
        .collect();
    assert_eq!(edges, vec![(Demand::Content, inputs[0].clone())]);
}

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

    assert_ne!(of_wide[0].0, of_wide[1].0);
    assert_ne!(out_map.get(&of_wide[0].0), out_map.get(&of_wide[1].0));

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

    assert!(
        !renditions(&db)
            .iter()
            .any(|(_, ins, _)| ins.contains(&"pics/lonely.png".to_string())),
        "an image nothing cites gets no rendition"
    );
}

/// `thumbs::render` picks the extension by output size, so the digest is the
/// only part of the address known before the transform runs.
#[test]
fn a_rendition_address_is_computable_before_the_transform_runs() {
    let dir = site("planning");
    let (_, db) = built(&dir, None);

    for (url, inputs, params) in renditions(&db) {
        let bytes = std::fs::read(dir.join(&inputs[0])).expect("the input is a file");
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

#[test]
fn the_citing_edge_demands_facts_and_the_content_subgraph_stays_bipartite() {
    let (_, db) = built(&site("direction"), None);
    let g = Graph::of(&db);

    let (rendition, _, _) = renditions(&db)
        .into_iter()
        .find(|(_, ins, p)| ins == &["pics/wide.png".to_string()] && *p == Rendition::width(256))
        .expect("the 256 ask has an output");

    // The page embeds the rendition's address, which `strong::digest` fixes
    // from the input bytes and the ask, so the page needs no rendition bytes.
    let demand = g
        .needs(&out("/small/"))
        .find(|e| e.from == out(&rendition))
        .map(|e| e.demand);
    assert_eq!(demand, Some(Demand::Facts), "the citing edge");

    // `{% image %}` also links the full image beside the rendition, so this
    // edge exists with or without `join_renditions`. The card test below is
    // the one that proves `join_renditions` adds it.
    assert!(
        g.needs(&out("/small/"))
            .any(|e| e.demand == Demand::Content && e.from == inp("pics/wide.png")),
        "the citing output stands on the input behind the rendition"
    );

    // The predicate `check_acyclic` returns early on.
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

/// A rendition address is neither a row url nor a strong url, so a citation
/// of it once resolved to nothing. A card that shows an image only through
/// its rendition then lost the image from `inputs`, and an edit to the image
/// moved the card's bytes outside the fanout.
///
/// The card is the probe because a post's `{% image %}` also links the full
/// image, which puts the image in `inputs` on its own.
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
        // The edit moves the rendition's address, so `after` holds a URL the
        // first graph never had and `fan` cannot name.
        if before.contains_key(*u) {
            assert!(
                fan.contains(u),
                "{u} moved but is not in the fanout {fan:?}: a missing edge"
            );
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Rendition routes are made in `join_renditions` after load, so the
/// loader's per-row force does not reach them and `join_renditions` applies
/// `db.forced_fields` itself. io_graph.rs checks the same for routes made by
/// `materialize_referenced`.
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
