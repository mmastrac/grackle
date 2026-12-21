use grackle_model::Key;
use grackle_source::strong;
use std::path::PathBuf;

use crate::support;
use crate::support::{built, row, text, PNG};

fn png_variant(tag: u8) -> Vec<u8> {
    let mut v = PNG.to_vec();
    v.push(tag);
    v
}

fn addr(bytes: &[u8]) -> String {
    strong::address(bytes, strong::IDENTITY, "png")
}

const SITE: &str = r#"
extends = "none"
[site]
url = "https://example.com"
title = "Embeds"
author = "Tester"

[schema]
shell = { type = "string" }

[[collections]]
name = "objects"

  [[collections.rules]]
  match = "pics/**/*.png"
  route = "/{path}"
  defaults = { shell = "raw" }

  [[collections.rules]]
  match = "**/*.png"
  embed = true
  defaults = { shell = "raw" }

[[collections]]
name = "entries"
source = "."

  [[collections.rules]]
  match = { pattern = "**/*.{md,html}", front_matter = true }
  route = "/{stem}/"
  defaults = { shell = "html" }

  [[collections.rules]]
  match = "**/*"
  route = "/{path}"
  defaults = { shell = "raw" }

[views.all]
path = "/all.xml"
shell = "sitemap"
"#;

fn files() -> Vec<(String, Vec<u8>)> {
    vec![
        ("grackle.toml".into(), SITE.as_bytes().to_vec()),
        (
            "a.md".into(),
            b"---\ntitle: Ay\n---\n\nAn embed: ![kite](/assets/kite.png)\n\n\
              And a download: [the plate](pics/plate.png)\n"
                .to_vec(),
        ),
        (
            "d.html".into(),
            b"---\ntitle: Dee\n---\n<p><img src=\"/assets/kite.png\" alt=\"\">\
              <iframe src=\"assets/kite.png\"></iframe></p>\n"
                .to_vec(),
        ),
        (
            "b.md".into(),
            b"---\ntitle: Bee\n---\n\nA twin: ![twin](/assets/twin.png)\n".to_vec(),
        ),
        (
            "c.md".into(),
            b"---\ntitle: Cee\n---\n\nThe other twin: ![twin](/assets/twin2.png)\n".to_vec(),
        ),
        ("notes.txt".into(), b"Bytes, verbatim.\n".to_vec()),
        ("assets/kite.png".into(), png_variant(1)),
        ("assets/unseen.png".into(), png_variant(2)),
        ("assets/twin.png".into(), PNG.to_vec()),
        ("assets/twin2.png".into(), PNG.to_vec()),
        ("pics/plate.png".into(), PNG.to_vec()),
    ]
}

fn site(who: &str) -> PathBuf {
    site_with(who, SITE)
}

fn site_with(who: &str, config: &str) -> PathBuf {
    let mut f = files();
    f[0].1 = config.as_bytes().to_vec();
    let refs: Vec<(&str, &[u8])> = f.iter().map(|(r, b)| (r.as_str(), b.as_slice())).collect();
    support::site("io-embeds", who, &refs)
}

#[test]
fn the_policy_addresses_an_embedded_asset_no_rule_routed() {
    let dir = site("default");
    let (out, db) = built(&dir);

    let kite = addr(&png_variant(1));
    assert_eq!(
        out.get(&kite).map(Vec::as_slice),
        Some(png_variant(1).as_slice()),
        "the bytes land at their content address"
    );
    assert!(
        text(&out, "/a/").contains(&format!("src=\"{kite}\"")),
        "and the embed points at it: {}",
        text(&out, "/a/")
    );
    let d = text(&out, "/d/");
    assert_eq!(
        d.matches(&format!("src=\"{kite}\"")).count(),
        2,
        "the raw-HTML seam resolves img and iframe alike: {d}"
    );
    assert!(
        !out.contains_key(&addr(&png_variant(2))),
        "an asset no rule routes and nothing embeds ships nowhere. The pull is \
         the garbage collector"
    );

    let r = row(&db, "assets/kite.png");
    assert_eq!(r.url, "", "an embed-addressed row has no canonical address");
    assert_eq!(r.strong_url.as_deref(), Some(kite.as_str()));
    assert!(
        r.output.is_some(),
        "and it landed, because something embedded it"
    );
    assert!(
        row(&db, "assets/unseen.png").output.is_none(),
        "while its uncited neighbour did not"
    );
}

#[test]
fn untransformed_twins_share_one_address_and_one_entry() {
    let dir = site("twins");
    let (out, db) = built(&dir);

    let shared = addr(PNG);
    assert_eq!(out.get(&shared).map(Vec::as_slice), Some(PNG), "one entry");
    assert_eq!(
        out.keys().filter(|u| u.as_str() == shared).count(),
        1,
        "and exactly one"
    );
    for (page, who) in [("/b/", "twin"), ("/c/", "twin2")] {
        assert!(
            text(&out, page).contains(&format!("src=\"{shared}\"")),
            "{who}'s page embeds the shared address: {}",
            text(&out, page)
        );
    }

    assert_eq!(out.get("/pics/plate.png").map(Vec::as_slice), Some(PNG));
    assert!(
        text(&out, "/a/").contains("href=\"/pics/plate.png\""),
        "an authored link takes the canonical address: {}",
        text(&out, "/a/")
    );

    let o = db
        .routes
        .get(&Key::new(&shared))
        .expect("the strong output is a route like any other");
    let inputs: Vec<String> = o.inputs.iter().map(|k| k.to_string()).collect();
    assert!(
        inputs.iter().any(|i| i == "assets/twin.png")
            && inputs.iter().any(|i| i == "assets/twin2.png"),
        "both twins are inputs to the one artifact: {inputs:?}"
    );
    assert_eq!(
        o.strong_url.as_deref(),
        Some(shared.as_str()),
        "and the output carries the slot, equal to its url because no rule \
         gave it another address"
    );
}
