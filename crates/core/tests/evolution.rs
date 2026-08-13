//! Trace one site through a sequence of edits, asserting the delta each makes
//! to the built output: which URLs appear, change or vanish, or that the build
//! errors. Each step pins what a change does rather than the exact bytes, so an
//! internal redesign does not churn the expectations. The chain reads
//! top-to-bottom as a spec.
//!
//! Deltas are asserted exactly, because the surprising entries are the point.
//! Step 2 of `posts_evolution` re-renders an existing post, since prev/next
//! navigation couples neighbours. When a behaviour change moves a step's delta,
//! re-record it with [`Evo::observe`], which prints the delta instead of
//! asserting it, then update the `step`.

mod support;

use grackle_core::build::SiteOutput;
use std::path::{Path, PathBuf};

// ---- the diff between two builds --------------------------------------------

#[derive(Default, Debug)]
struct Delta {
    added: Vec<String>,
    removed: Vec<String>,
    modified: Vec<String>,
}

fn diff(old: &SiteOutput, new: &SiteOutput) -> Delta {
    let mut d = Delta::default();
    for (k, v) in new {
        match old.get(k) {
            None => d.added.push(k.clone()),
            Some(prev) if prev != v => d.modified.push(k.clone()),
            _ => {}
        }
    }
    for k in old.keys() {
        if !new.contains_key(k) {
            d.removed.push(k.clone());
        }
    }
    d
}

fn build(dir: &Path) -> anyhow::Result<SiteOutput> {
    let cfg = grackle_core::config::Config::load(&dir.join("grackle.toml"))?;
    let mut db = grackle_source::load(&cfg)?;
    let (out, _) = grackle_core::build::render_site(&cfg, &mut db)?;
    let _ = std::fs::remove_dir_all(dir.join("_cache"));
    Ok(out)
}

// ---- the expected delta of one step -----------------------------------------

#[derive(Default)]
struct Want {
    added: Vec<&'static str>,
    removed: Vec<&'static str>,
    modified: Vec<&'static str>,
    /// Content-addressed additions: pin the count and the `/static/*.css`
    /// shape, since the names are hash-derived and change with the bytes.
    added_static: Option<usize>,
}

fn nothing() -> Want {
    Want::default()
}

impl Want {
    fn add(mut self, xs: &[&'static str]) -> Self {
        self.added.extend(xs);
        self
    }
    fn del(mut self, xs: &[&'static str]) -> Self {
        self.removed.extend(xs);
        self
    }
    fn edit(mut self, xs: &[&'static str]) -> Self {
        self.modified.extend(xs);
        self
    }
    fn adds_static(mut self, n: usize) -> Self {
        self.added_static = Some(n);
        self
    }
}

fn assert_set(step: usize, label: &str, kind: &str, got: &[String], want: &[&str]) {
    let mut got: Vec<&str> = got.iter().map(String::as_str).collect();
    let mut want = want.to_vec();
    got.sort_unstable();
    want.sort_unstable();
    assert_eq!(
        got, want,
        "step {step} ({label}): {kind} URLs differ.\n  expected: {want:?}\n  got:      {got:?}"
    );
}

// ---- the evolving site ------------------------------------------------------

struct Evo {
    dir: PathBuf,
    prev: SiteOutput,
    n: usize,
}

impl Evo {
    fn seed(name: &str, files: &[(&str, &str)]) -> Evo {
        let dir = support::site("evolution", name, files);
        let prev = build(&dir).expect("the seed builds");
        Evo { dir, prev, n: 0 }
    }

    fn step(&mut self, label: &str, edit: impl FnOnce(&Path), want: Want) {
        self.n += 1;
        edit(&self.dir);
        let out = build(&self.dir).unwrap_or_else(|e| {
            panic!(
                "step {} ({label}): expected a delta, the build errored: {e:#}",
                self.n
            )
        });
        let d = diff(&self.prev, &out);
        match want.added_static {
            Some(n) => {
                assert_eq!(
                    d.added.len(),
                    n,
                    "step {} ({label}): expected {n} content-addressed addition(s), got {:?}",
                    self.n,
                    d.added
                );
                assert!(
                    d.added
                        .iter()
                        .all(|p| p.starts_with("/static/") && p.ends_with(".css")),
                    "step {} ({label}): additions are not /static/*.css: {:?}",
                    self.n,
                    d.added
                );
            }
            None => assert_set(self.n, label, "added", &d.added, &want.added),
        }
        assert_set(self.n, label, "removed", &d.removed, &want.removed);
        assert_set(self.n, label, "modified", &d.modified, &want.modified);
        self.prev = out;
    }

    /// Apply an edit to a copy of the current site, assert the build fails with
    /// `needle`, and discard the copy. The main chain is left untouched.
    fn probe_error(&self, label: &str, edit: impl FnOnce(&Path), needle: &str) {
        let probe = self.dir.with_extension("probe");
        copy_tree(&self.dir, &probe);
        edit(&probe);
        let e = build(&probe)
            .err()
            .unwrap_or_else(|| panic!("probe ({label}): expected an error, the build succeeded"));
        let e = format!("{e:#}");
        assert!(
            e.contains(needle),
            "probe ({label}): expected an error containing {needle:?}, got: {e}"
        );
        let _ = std::fs::remove_dir_all(&probe);
    }

    /// Apply an edit and print its delta without asserting, to re-record a step
    /// whose behaviour changed.
    #[allow(dead_code)]
    fn observe(&mut self, label: &str, edit: impl FnOnce(&Path)) {
        self.n += 1;
        edit(&self.dir);
        match build(&self.dir) {
            Ok(out) => {
                let d = diff(&self.prev, &out);
                eprintln!(
                    "step {} ({label}):\n  + {:?}\n  - {:?}\n  ~ {:?}",
                    self.n, d.added, d.removed, d.modified
                );
                self.prev = out;
            }
            Err(e) => eprintln!("step {} ({label}): ERROR {e:#}", self.n),
        }
    }
}

// ---- edits ------------------------------------------------------------------

fn write(rel: &'static str, body: impl AsRef<[u8]>) -> impl FnOnce(&Path) {
    move |d| {
        let p = d.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, body).unwrap();
    }
}

fn post(title: &str) -> String {
    format!("---\ntitle: {title}\n---\n\nA body.\n")
}

fn copy_tree(src: &Path, dst: &Path) {
    let _ = std::fs::remove_dir_all(dst);
    std::fs::create_dir_all(dst).unwrap();
    for e in std::fs::read_dir(src).unwrap().flatten() {
        let to = dst.join(e.file_name());
        if e.file_type().unwrap().is_dir() {
            copy_tree(&e.path(), &to);
        } else {
            std::fs::copy(e.path(), &to).unwrap();
        }
    }
}

// ---- chains -----------------------------------------------------------------

/// From an empty config, add a post, a second post, then a page.
#[test]
fn posts_evolution() {
    // Empty config over an empty tree: the base's blog routes have nothing to
    // show, so only the sitemap exists.
    let mut ev = Evo::seed("posts", &[("grackle.toml", "")]);

    ev.step(
        "add the first post",
        write("_posts/2026-01-01-hello.md", post("Hello")),
        nothing()
            .add(&["/", "/atom.xml", "/blog/", "/blog/2026/01/01/hello/"])
            .edit(&["/sitemap.xml"]),
    );

    // The second post re-renders the first, because prev/next navigation
    // couples adjacent posts.
    ev.step(
        "add a second post",
        write("_posts/2026-02-01-world.md", post("World")),
        nothing().add(&["/blog/2026/02/01/world/"]).edit(&[
            "/",
            "/atom.xml",
            "/blog/",
            "/blog/2026/01/01/hello/",
            "/sitemap.xml",
        ]),
    );

    // A page touches only itself and the sitemap.
    ev.step(
        "add a page",
        write("about.md", post("About")),
        nothing().add(&["/about/"]).edit(&["/sitemap.xml"]),
    );

    // Strict links: a post linking a route nothing serves fails the build.
    ev.probe_error(
        "a broken internal link fails the build",
        write(
            "_posts/2026-03-01-broken.md",
            "---\ntitle: Broken\n---\n\n[gone](/nope/)\n",
        ),
        "nope",
    );
}

const A_POST: &str = "---\ntitle: P\n---\n\nA body.\n";

/// Switching `[assets] addressing` to `hashed` moves the stylesheet under
/// `/static` and rewrites the `<link>` in every page that carries it.
#[test]
fn assets_evolution() {
    let mut ev = Evo::seed(
        "assets",
        &[
            ("grackle.toml", ""),
            ("_posts/2026-01-01-hello.md", A_POST),
            ("_posts/2026-02-01-world.md", A_POST),
        ],
    );
    // The feed and sitemap carry no `<link>`, so they stay out of the modified
    // set.
    ev.step(
        "addressing = hashed",
        write("grackle.toml", "[assets]\naddressing = \"hashed\"\n"),
        nothing().adds_static(1).del(&["/css/main.css"]).edit(&[
            "/",
            "/blog/",
            "/blog/2026/01/01/hello/",
            "/blog/2026/02/01/world/",
        ]),
    );
}

const TOKENS: &str = ":root { --accent: hotpink; }\n";

/// Themes: add one, opt a single post in, then switch the site default.
#[test]
fn themes_evolution() {
    let mut ev = Evo::seed(
        "themes",
        &[
            ("grackle.toml", ""),
            ("_posts/2026-01-01-hello.md", A_POST),
            ("_posts/2026-02-01-world.md", A_POST),
        ],
    );

    // A theme's stylesheet is emitted as soon as the theme exists, before any
    // page links it.
    ev.step(
        "add a theme 'dark'",
        write("themes/dark/_tokens.scss", TOKENS),
        nothing().add(&["/css/dark.css"]),
    );

    ev.step(
        "one post opts into dark",
        write(
            "_posts/2026-01-01-hello.md",
            "---\ntitle: P\ntheme: dark\n---\n\nA body.\n",
        ),
        nothing().edit(&["/blog/2026/01/01/hello/"]),
    );

    // Switching the site default re-renders every page still on the default.
    // hello already opted into dark, so it stays put.
    ev.step(
        "site-wide theme = dark",
        write("grackle.toml", "[site]\ntheme = \"dark\"\n"),
        nothing().edit(&["/", "/blog/", "/blog/2026/02/01/world/"]),
    );

    ev.probe_error(
        "an unknown post theme fails the build",
        write(
            "_posts/2026-03-01-ghost.md",
            "---\ntitle: Ghost\ntheme: ghost\n---\n\nBoo.\n",
        ),
        "no theme named",
    );
}

fn append(rel: &'static str, text: &'static str) -> impl FnOnce(&Path) {
    move |d| {
        let p = d.join(rel);
        let mut s = std::fs::read_to_string(&p).unwrap_or_default();
        s.push_str(text);
        std::fs::write(p, s).unwrap();
    }
}

/// Config knobs, one at a time: a computed field, a per-post fact, a global
/// head tag, and a filter over an undeclared field.
#[test]
fn config_evolution() {
    let mut ev = Evo::seed(
        "config",
        &[
            ("grackle.toml", ""),
            ("_posts/2026-01-01-hello.md", A_POST),
            ("_posts/2026-02-01-world.md", A_POST),
        ],
    );

    // Config declares a field and a theme decides whether to show it. The
    // default theme shows no `lede`, so the output does not move.
    ev.step(
        "declare a computed `lede` field",
        write(
            "grackle.toml",
            "[schema.fields]\nlede = \"truncate_chars(content, 40)\"\n",
        ),
        nothing(),
    );

    // `noindex` on one post reaches every reference to it: its own page, its
    // card in each listing, and the neighbour link that points at it.
    ev.step(
        "one post goes noindex",
        write(
            "_posts/2026-01-01-hello.md",
            "---\ntitle: P\nnoindex: true\n---\n\nA body.\n",
        ),
        nothing().edit(&[
            "/",
            "/blog/",
            "/blog/2026/01/01/hello/",
            "/blog/2026/02/01/world/",
        ]),
    );

    // A global `[html.head.meta]` tag lands in every HTML page's <head>. The
    // feed and sitemap carry no <head>, so it misses them.
    ev.step(
        "add a global head meta",
        append(
            "grackle.toml",
            "[html.head.meta]\ngenerator = '\"grackle\"'\n",
        ),
        nothing().edit(&[
            "/",
            "/blog/",
            "/blog/2026/01/01/hello/",
            "/blog/2026/02/01/world/",
        ]),
    );

    // A set filtering on a field the schema never declared fails to load.
    ev.probe_error(
        "a filter over an unknown field fails to load",
        append(
            "grackle.toml",
            "[views.x]\nfrom = \"posts\"\nwhere = \"!bogus\"\n",
        ),
        "unknown field `bogus`",
    );
}
