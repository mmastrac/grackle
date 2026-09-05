//! `embed = true` rules and the `/static/` content addresses the `[embeds]`
//! policy gives their rows.

use grackle_core::model::graph::Graph;
use grackle_core::model::{Key, SiteDb};
use grackle_source::strong;
use std::path::{Path, PathBuf};

mod support;
use support::{build_err, built, load};

/// A 2x3 RGB PNG. The build only reads and hashes these bytes: nothing in
/// this file asks for a rendition, so nothing decodes them.
const PNG: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x03, 0x08, 0x02, 0x00, 0x00, 0x00, 0x36, 0x88, 0x49,
    0xd6, 0x00, 0x00, 0x00, 0x16, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0x60, 0x10, 0x91, 0x03,
    0x21, 0x2e, 0x11, 0x39, 0x2e, 0x10, 0x4b, 0x44, 0x0e, 0x88, 0x00, 0x0d, 0x49, 0x01, 0x69, 0x37,
    0x8b, 0x8f, 0x82, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
];

fn png_variant(tag: u8) -> Vec<u8> {
    let mut v = PNG.to_vec();
    v.push(tag);
    v
}

/// The policy's address for untransformed bytes:
/// `/static/<32 hex chars of blake3(bytes + variant)>.png`.
fn addr(bytes: &[u8]) -> String {
    strong::address(bytes, strong::IDENTITY, "png")
}

/// `extends = "none"` because the base config's own png rule is `embed = true`.
/// The first matching rule fixes a file's address and later rules only add
/// defaults, so `pics/**/*.png` has to come before `**/*.png` for plate.png
/// to be routed.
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
            // An HTML source skips comrak. Its `src` attributes resolve through the
            // lol_html rewriter alone, whose selector includes `iframe[src]`.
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
        // Gives the `**/*` rule a row. A rule governing no rows is a load warning.
        ("notes.txt".into(), b"Bytes, verbatim.\n".to_vec()),
        ("assets/kite.png".into(), png_variant(1)),
        ("assets/unseen.png".into(), png_variant(2)),
        ("assets/twin.png".into(), PNG.to_vec()),
        ("assets/twin2.png".into(), PNG.to_vec()),
        ("pics/plate.png".into(), PNG.to_vec()),
    ]
}

fn site(who: &str) -> PathBuf {
    let f = files();
    let refs: Vec<(&str, &[u8])> = f.iter().map(|(r, b)| (r.as_str(), b.as_slice())).collect();
    support::site("io-embeds", who, &refs)
}

fn site_with(who: &str, config: &str) -> PathBuf {
    let mut f = files();
    f[0].1 = config.as_bytes().to_vec();
    let refs: Vec<(&str, &[u8])> = f.iter().map(|(r, b)| (r.as_str(), b.as_slice())).collect();
    support::site("io-embeds", who, &refs)
}

/// Unlike `support::load_err`, this also catches a `Config::load` failure.
/// The rule address checks run there. The `[embeds]` reachability checks run
/// in `grackle_source::load`.
fn load_err(dir: &Path) -> String {
    let cfg = grackle_core::config::Config::load(&dir.join("grackle.toml"));
    match cfg {
        Err(e) => format!("{e:#}"),
        Ok(cfg) => format!(
            "{:#}",
            grackle_source::load(&cfg).expect_err("the site must not load")
        ),
    }
}

fn row<'a>(db: &'a SiteDb, rel: &str) -> &'a grackle_core::model::Row {
    db.rows
        .iter()
        .find(|r| r.rel.to_string_lossy() == rel)
        .unwrap_or_else(|| panic!("{rel} is a row"))
}

fn text(out: &grackle_core::build::SiteOutput, url: &str) -> String {
    String::from_utf8(
        out.get(url)
            .unwrap_or_else(|| panic!("{url} was published"))
            .clone(),
    )
    .expect("a document is text")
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
fn the_address_is_the_inputs_and_the_parameters() {
    let db = load(&site("law"));
    assert_eq!(
        row(&db, "assets/kite.png").strong_url.as_deref(),
        Some(addr(&png_variant(1)).as_str()),
        "the address exists at load, and it is blake3(input bytes + variant)"
    );
    assert_eq!(
        row(&db, "assets/twin.png").strong_url,
        row(&db, "assets/twin2.png").strong_url,
        "two paths, one byte string, one address"
    );
    assert_ne!(
        row(&db, "assets/kite.png").strong_url,
        row(&db, "assets/twin.png").strong_url,
        "and different bytes are a different key"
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

/// `db.by_url` holds canonical URLs only, so `resolve_citation` falls back to
/// `by_strong` for a `/static/` citation. Without that fallback the page's
/// `inputs` loses the asset and an incremental rebuild ships the page stale.
#[test]
fn a_strong_citation_produces_the_inputs_edge() {
    let dir = site("edge");
    let (_, db) = built(&dir);

    let page = db
        .routes
        .get(&Key::new("/a/"))
        .expect("the embedding page is an output");
    let inputs: Vec<String> = page.inputs.iter().map(|k| k.to_string()).collect();
    assert!(
        inputs.iter().any(|i| i == "assets/kite.png"),
        "the embedded asset is an input to the page's bytes: {inputs:?}"
    );

    let fan: Vec<String> = Graph::of(&db)
        .fanout(&grackle_core::model::graph::Node::Input(Key::new(
            "assets/kite.png",
        )))
        .iter()
        .map(|n| n.key().to_string())
        .collect();
    assert!(
        fan.iter().any(|u| u == "/a/"),
        "so editing the asset reaches the page that shows it: {fan:?}"
    );
}

#[test]
fn an_authored_link_to_an_unrouted_asset_is_refused() {
    let dir = site("link");
    std::fs::write(
        dir.join("a.md"),
        b"---\ntitle: Ay\n---\n\nA link: [the kite](/assets/kite.png)\n\n\
          And a good one: [the plate](pics/plate.png)\n",
    )
    .unwrap();
    let e = build_err(&dir);
    assert!(e.contains("assets/kite.png"), "it names the asset: {e}");
    assert!(e.contains("no rule routes"), "and the diagnosis: {e}");
    assert!(
        e.contains("route = \"/{path}\"") && e.contains("embed it instead"),
        "and both fixes: {e}"
    );

    let dir = site("link-control");
    std::fs::write(
        dir.join("a.md"),
        b"---\ntitle: Ay\n---\n\nA good one: [the plate](pics/plate.png)\n",
    )
    .unwrap();
    let (out, _) = built(&dir);
    assert!(text(&out, "/a/").contains("href=\"/pics/plate.png\""));
}

#[test]
fn the_policy_off_or_narrowed_is_a_load_error_naming_the_asset() {
    let off = SITE.replace("[views.all]", "[embeds]\nenabled = false\n\n[views.all]");
    let e = load_err(&site_with("off", &off));
    assert!(e.contains("assets/kite.png"), "it names the asset: {e}");
    assert!(e.contains("enabled = false"), "and the key: {e}");
    assert!(e.contains("reached by nothing"), "and the consequence: {e}");

    let narrow = SITE.replace(
        "[views.all]",
        "[embeds]\nmatch = \"gallery/**\"\n\n[views.all]",
    );
    let e = load_err(&site_with("narrow", &narrow));
    assert!(e.contains("assets/kite.png"), "it names the asset: {e}");
    assert!(
        e.contains("does not admit it") && e.contains("gallery/**"),
        "and the filter that would have to widen: {e}"
    );

    let wide = SITE.replace(
        "[views.all]",
        "[embeds]\nmatch = [\"assets/**\", \"gallery/**\"]\n\n[views.all]",
    );
    let (out, _) = built(&site_with("wide", &wide));
    assert!(out.contains_key(&addr(&png_variant(1))));
}

/// `on_demand` beside `embed = true` is refused too. It defers a route, and an
/// embed rule has none.
#[test]
fn a_rule_may_not_declare_two_addresses() {
    let both = SITE.replace(
        "  match = \"**/*.png\"\n  embed = true",
        "  match = \"**/*.png\"\n  route = \"/x/{path}\"\n  embed = true",
    );
    let e = load_err(&site_with("both", &both));
    assert!(
        e.contains("the address question has one"),
        "the diagnosis: {e}"
    );

    let defer = SITE.replace(
        "  match = \"**/*.png\"\n  embed = true",
        "  match = \"**/*.png\"\n  embed = true\n  on_demand = true",
    );
    let e = load_err(&site_with("defer", &defer));
    assert!(e.contains("configures nothing"), "the dead key: {e}");
}

/// `{hash}` is the bare 32 hex digest, computed with the same identity variant
/// the policy uses, so the route spells `.{ext}` itself and `digest` below
/// carries the `.png`. The rule names one file: routing both twins by `{hash}`
/// would give two rows the same URL, and the load refuses that as a collision.
#[test]
fn a_route_may_spend_the_content_hash() {
    let hashed = SITE.replace(
        "  match = \"**/*.png\"\n  embed = true",
        "  match = \"assets/kite.png\"\n  route = \"/img/{hash}.{ext}\"\n\n\
         \x20 [[collections.rules]]\n  match = \"**/*.png\"\n  embed = true",
    );
    let dir = site_with("hash", &hashed);
    let db = load(&dir);
    let r = row(&db, "assets/kite.png");
    let want = addr(&png_variant(1));
    let digest = want.rsplit('/').next().expect("an address has a basename");
    assert_eq!(
        r.url,
        format!("/img/{digest}"),
        "the token spends the same digest the policy would have"
    );
    assert!(
        r.strong_url.is_none(),
        "this row is routed, so the canonical slot is the one filled"
    );

    std::fs::write(
        dir.join("a.md"),
        b"---\ntitle: Ay\n---\n\nA link: [the kite](/assets/kite.png)\n",
    )
    .unwrap();
    let (out, _) = built(&dir);
    assert!(
        text(&out, "/a/").contains(&format!("href=\"/img/{digest}\"")),
        "{}",
        text(&out, "/a/")
    );
}

/// A rule that only contributes defaults has to say `partial = true`.
#[test]
fn a_rule_that_declares_no_address_at_all_still_fails() {
    let silent = SITE.replace(
        "  match = \"**/*\"\n  route = \"/{path}\"\n  defaults = { shell = \"raw\" }",
        "  match = \"**/*\"\n  defaults = { shell = \"raw\" }",
    );
    let e = load_err(&site_with("silent", &silent));
    assert!(
        e.contains("answers no address question"),
        "the refusal: {e}"
    );
}
