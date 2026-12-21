use grackle_model::graph::{Graph, Node};
use grackle_model::{Key, Rendition, SiteDb};
use std::path::PathBuf;

use crate::support;
use crate::support::render_profile as built;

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

const HEAD: &str = r#"
extends = "none"
[site]
url = "https://example.com"
title = "Renditions"
author = "Tester"

[schema]
shell = { type = "string" }
draft = { type = "bool" }
cover = { type = "image" }

"#;

const VIEWS: &str = r#"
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
    let toml = [HEAD, support::COLLECTIONS, VIEWS].concat();
    let files: &[(&str, Vec<u8>)] = &[
        ("grackle.toml", toml.as_bytes().to_vec()),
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
fn two_pages_asking_different_widths_are_two_outputs_of_one_input() {
    let (out_map, db) = built(&site("union"), None);

    let of_wide: Vec<(String, Rendition)> = renditions(&db)
        .into_iter()
        .filter(|(_, ins, _)| ins == &["pics/wide.png".to_string()])
        .map(|(u, _, p)| (u, p))
        .collect();
    assert_eq!(of_wide.len(), 2, "two asks, two outputs: {of_wide:#?}");
    let mut asks: Vec<Rendition> = of_wide.iter().map(|(_, p)| *p).collect();
    asks.sort();
    let mut want = [Rendition::width(256), Rendition::width(512)];
    want.sort();
    assert_eq!(asks, want, "the asks the citations wrote: {of_wide:#?}");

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
        if before.contains_key(*u) {
            assert!(
                fan.contains(u),
                "{u} moved but is not in the fanout {fan:?}: a missing edge"
            );
        }
    }
    let _ = std::fs::remove_dir_all(&dir);
}
