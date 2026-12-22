use grackle_config::Config;
use grackle_core::pipeline::emit::Trees;
use grackle_core::pipeline::{self, pull};
use grackle_model::Key;
use std::path::PathBuf;

use crate::support;
use crate::support::{render, text};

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

#[test]
fn widths_split_outputs() {
    let out = render(&site("union"));
    let src = |page: &str| {
        let html = text(&out, page);
        let (_, rest) = html.split_once("src='").expect("the page has an image");
        rest.split_once('\'').expect("the src closes").0.to_string()
    };
    let (small, large) = (src("/small/"), src("/large/"));
    assert_ne!(small, large, "two widths, two addresses");
    for (address, width) in [(small, 256), (large, 512)] {
        let image = image::load_from_memory(&out[&address]).expect("the rendition decodes");
        assert_eq!(image.width(), width, "{address}");
    }
}

#[test]
fn rendition_cites_source() {
    let dir = site("cites");
    let cfg = Config::load(&dir.join("grackle.toml")).expect("the config loads");
    let db = grackle_source::load(&cfg).expect("the site loads");
    let (prep, _) = pipeline::prepare(&cfg, &db, None).expect("the prepasses run");
    let site = prep.site(&cfg);
    let ctx = prep.ctx(&cfg, &db, &site);
    let cites_cover = |url: &str| {
        let route = db.routes.get(&Key::new(url)).expect("the route exists");
        let pages = pull::route(&ctx, route, &mut Trees::new()).expect("the route renders");
        pages
            .expect("the route has output")
            .iter()
            .any(|(u, b)| pull::cited_keys(&ctx, u, b).contains(&Key::new("pics/cover.png")))
    };
    assert!(
        cites_cover("/index/"),
        "the card shows this image's rendition and nothing else of it"
    );
    assert!(!cites_cover("/large/"));
    let _ = std::fs::remove_dir_all(&dir);
}
