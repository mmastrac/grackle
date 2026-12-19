//! `grackle serve`: the resident database behind a raw-hyper HTTP server.
//!
//! Nothing renders at startup: a worker thread runs `pipeline::prepare` and
//! materializes routes per request (`pipeline::pull`), caching each one. A
//! save invalidates the changed inputs' fanout (a body edit) or the whole
//! cache (anything planning can see), and the browser's reload pulls fresh
//! pages through.

use anyhow::{Context, Result};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use http_body_util::Full;
use hyper::body::{Bytes, Incoming};
use hyper::header::{CONTENT_TYPE, LOCATION};
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper::{Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use notify::{EventKind, RecursiveMode, Watcher};
use tokio::net::TcpListener;
use tokio::sync::{mpsc, oneshot};

use crate::build::{self, SiteOutput};
use crate::config::Config;
use crate::model::graph::Node;
use crate::model::{Key, SiteDb};
use crate::pipeline::{emit, pull};
use grackle_source::store::NotContent;

/// What the render worker answers a request with.
enum Reply {
    Bytes(Vec<u8>),
    MissingSlash,
    NotFound,
    /// The last reload failed and the cache has no answer. Carries the
    /// build error.
    Failed(String),
}

/// One message to the render worker.
enum Req {
    Page {
        path: String,
        reply: oneshot::Sender<Reply>,
    },
    /// The inspector's payload for the current database.
    Inspect { reply: oneshot::Sender<Vec<u8>> },
    /// Saved files, debounced. Empty means invalidate everything.
    Changed { paths: Vec<PathBuf> },
}

/// The `?theme=` override: full renders keyed by spec, dev profile only.
/// An entry is stale when its version is not the current one.
struct OverrideCtx {
    config_path: PathBuf,
    profile: Option<String>,
    dev: bool,
    version: Arc<AtomicU64>,
    cache: keepcalm::SharedMut<BTreeMap<String, (u64, Arc<SiteOutput>)>>,
}

const VERSION_PATH: &str = "/__grackle/version";

pub fn serve(config_path: &Path, port: u16, profile: Option<&str>) -> Result<()> {
    // The base theme is compiled into the binary, so an edit to `assets/base/`
    // would need a rebuild before the preview moved. When the source tree this
    // binary came from is still on disk, read from it instead, so the base
    // gets the same edit-reload loop the gallery has.
    if crate::base::enable_dev_source() {
        println!("grackle: base theme is live from the source tree (dev build)");
    }
    let cfg = Config::load(config_path)?;
    let root = cfg.root();
    let not_content = cfg.not_content()?;

    let version = Arc::new(AtomicU64::new(0));
    let (tx, rx) = mpsc::unbounded_channel::<Req>();
    {
        let config_path = config_path.to_path_buf();
        let profile = profile.map(str::to_string);
        let tx = tx.clone();
        let version = version.clone();
        std::thread::spawn(move || worker(&config_path, profile.as_deref(), rx, tx, &version));
    }

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    rt.block_on(async move {
        // Keep the watcher alive for the process lifetime by binding it here.
        let _watcher = spawn_watcher(root, not_content, tx.clone())?;

        let addr = SocketAddr::from(([127, 0, 0, 1], port));
        let listener = TcpListener::bind(addr)
            .await
            .with_context(|| format!("binding http://{addr}/ (is the port in use?)"))?;
        println!("grackle: serving http://{addr}/  — watching for changes, Ctrl-C to stop");

        let ctx = Arc::new(OverrideCtx {
            config_path: config_path.to_path_buf(),
            profile: profile.map(str::to_string),
            dev: profile == Some("dev"),
            version: version.clone(),
            cache: keepcalm::SharedMut::new(BTreeMap::new()),
        });
        loop {
            let (stream, _) = listener.accept().await?;
            let io = TokioIo::new(stream);
            let tx = tx.clone();
            let version = version.clone();
            let ctx = ctx.clone();
            tokio::task::spawn(async move {
                let service = service_fn(move |req: Request<Incoming>| {
                    let tx = tx.clone();
                    let version = version.clone();
                    let ctx = ctx.clone();
                    async move { handle(req, tx, version, ctx).await }
                });
                // Client-side resets (BrokenPipe etc.) are normal, so ignore them.
                let _ = http1::Builder::new().serve_connection(io, service).await;
            });
        }
    })
}

/// The render worker: owns the database and the prepass products, answers
/// page requests by materializing routes, and reloads on `Changed`. The
/// outer loop runs once per version. The emitters borrow the config and
/// database for the whole version, so those borrows live inside one
/// iteration and only the store and the last planning facts cross it.
fn worker(
    config_path: &Path,
    profile: Option<&str>,
    mut rx: mpsc::UnboundedReceiver<Req>,
    tx: mpsc::UnboundedSender<Req>,
    version: &AtomicU64,
) {
    let mut store = Store::default();
    let mut prev: Option<pull::Facts> = None;
    let mut changed: Option<Vec<PathBuf>> = None;
    let mut debug: Vec<u8> = Vec::new();
    loop {
        let v = version.fetch_add(1, Ordering::SeqCst) + 1;
        let t = Instant::now();
        let built = (|| -> Result<(Config, SiteDb, build::Prep, build::Stats)> {
            let cfg = Config::load_profile(config_path, profile)?;
            let mut db = grackle_source::load(&cfg).context("loading site database")?;
            let (prep, stats) = build::prepare(&cfg, &mut db, None)?;
            Ok((cfg, db, prep, stats))
        })();
        let (cfg, db, prep, mut stats) = match built {
            Ok(x) => x,
            Err(e) => {
                eprintln!("grackle: reload failed: {e:#}");
                // Cached pages keep serving. A miss carries the error to
                // the browser, and the next save retries.
                let msg = format!("{e:#}");
                match hold(&mut rx, &store, &debug, &msg) {
                    // The failed batch stays pending, so the eventual
                    // successful build invalidates for both saves.
                    Some(paths) => changed = Some(merge(changed.take(), paths)),
                    None => return,
                }
                continue;
            }
        };
        for e in &stats.css_errors {
            eprintln!("grackle: {e}");
        }
        let facts = pull::Facts::of(&db, &prep);
        let root = cfg.root();
        match prev.take().map(|old| {
            match pull::changed_keys(&root, changed.as_deref().unwrap_or_default()) {
                Some(keys) => pull::invalidation(&old, &facts, &keys, &store.cited),
                None => pull::Invalidate::All,
            }
        }) {
            None | Some(pull::Invalidate::All) => store.clear(),
            Some(pull::Invalidate::Urls(urls)) => {
                let dropped = urls.iter().filter(|u| store.remove(u)).count();
                println!(
                    "grackle: invalidated {} outputs ({dropped} cached), kept {} cached",
                    urls.len(),
                    store.pages.len()
                );
            }
        }
        debug = match crate::debug::payload(&cfg, &db) {
            Ok(d) => d,
            Err(e) => {
                eprintln!("grackle: inspector payload failed: {e:#}");
                Vec::new()
            }
        };
        println!(
            "grackle: planned {} routes in {:.0}ms (v{v}), rendering on request",
            facts.urls.len(),
            t.elapsed().as_secs_f64() * 1000.0
        );
        // Stale-while-revalidate: pages render with whatever embeddings the
        // cache had. Bring them current off-thread and reload when done.
        embed_in_background(&root, std::mem::take(&mut stats.embed_pending), tx.clone());

        let site = prep.site(&cfg);
        let ctx = prep.ctx(&cfg, &db, &site);
        let mut trees = emit::Trees::new();
        // The search artifacts refresh per version: `/search.js` and the wasm
        // have no route of their own to request through.
        match pull::search(&ctx) {
            Ok(pairs) => store.put(&ctx, pairs),
            Err(e) => eprintln!("grackle: search index failed: {e:#}"),
        }

        loop {
            match rx.blocking_recv() {
                None => return,
                Some(Req::Changed { paths }) => {
                    changed = Some(paths);
                    break;
                }
                Some(Req::Inspect { reply }) => {
                    let _ = reply.send(debug.clone());
                }
                Some(Req::Page { path, reply }) => {
                    let r = respond(&ctx, &facts, &prep.base, &path, &mut store, &mut trees, v);
                    let _ = reply.send(r);
                }
            }
        }
        prev = Some(facts);
    }
}

/// Pending change batches joined, where an empty batch means "invalidate
/// everything" and wins the merge.
fn merge(pending: Option<Vec<PathBuf>>, next: Vec<PathBuf>) -> Vec<PathBuf> {
    match pending {
        Some(mut prior) if !prior.is_empty() && !next.is_empty() => {
            prior.extend(next);
            prior
        }
        Some(_) => Vec::new(),
        None => next,
    }
}

/// Serves requests from the cache while the last reload's error stands.
/// Returns the next change batch, or `None` when the channel closed.
fn hold(
    rx: &mut mpsc::UnboundedReceiver<Req>,
    store: &Store,
    debug: &[u8],
    error: &str,
) -> Option<Vec<PathBuf>> {
    loop {
        match rx.blocking_recv()? {
            Req::Changed { paths } => return Some(paths),
            Req::Inspect { reply } => {
                let _ = reply.send(debug.to_vec());
            }
            Req::Page { path, reply } => {
                let _ = reply.send(match store.pages.get(&path) {
                    Some(b) => Reply::Bytes(b.clone()),
                    None => Reply::Failed(error.to_string()),
                });
            }
        }
    }
}

/// One request against the current version: cache, prepass outputs, then a
/// materialization walk of `Graph::pull`.
fn respond(
    ctx: &crate::passes::Ctx,
    facts: &pull::Facts,
    base: &SiteOutput,
    path: &str,
    store: &mut Store,
    trees: &mut emit::Trees,
    v: u64,
) -> Reply {
    if let Some(b) = store.pages.get(path) {
        return Reply::Bytes(b.clone());
    }
    // Prepass outputs: stylesheets and thumbnails, fresh every version.
    if let Some(b) = base.get(path) {
        return Reply::Bytes(b.clone());
    }
    let target = Node::Output(Key::new(path));
    if ctx.db.routes.get(&Key::new(path)).is_some() {
        let t = Instant::now();
        // Dependencies first: today's planning graph orders only input rows
        // ahead of the target, so the walk mostly guards the target's own
        // membership, but an output standing on another output renders here.
        for n in facts.graph.pull(&target) {
            let Node::Output(k) = n else { continue };
            if store.pages.contains_key(k.as_str()) {
                continue;
            }
            let Some(r) = ctx.db.routes.get(&k) else {
                continue;
            };
            match pull::route(ctx, r, trees) {
                Ok(Some(pairs)) => store.put(ctx, pairs),
                Ok(None) => {}
                Err(e) if k.as_str() == path => return fail(path, &e),
                Err(e) => eprintln!("grackle: rendering {k} failed: {e:#}"),
            }
        }
        if let Some(b) = store.pages.get(path) {
            println!(
                "grackle: rendered {path} in {:.0}ms (v{v})",
                t.elapsed().as_secs_f64() * 1000.0
            );
            return Reply::Bytes(b.clone());
        }
        return Reply::NotFound; // a planned route that emits nothing (skipped)
    }
    match pull::on_demand(ctx.db, path) {
        Ok(Some((key, bytes))) => {
            store.put(ctx, vec![(path.to_string(), bytes.clone())]);
            // The file's own edge: a PNG cites nothing, and the row must
            // still invalidate its URL.
            store.cited.entry(path.to_string()).or_default().insert(key);
            return Reply::Bytes(bytes);
        }
        Ok(None) => {}
        Err(e) => return fail(path, &e),
    }
    // A directory URL requested without its trailing slash (e.g. the
    // `/blog/page/2` pagination links) redirects to the real route.
    if !path.ends_with('/') {
        let slashed = format!("{path}/");
        if facts.urls.contains(&slashed) {
            return Reply::MissingSlash;
        }
    }
    Reply::NotFound
}

/// Materialized outputs and the rows each one's bytes cite, kept across
/// versions so unaffected pages survive a reload.
#[derive(Default)]
struct Store {
    pages: BTreeMap<String, Vec<u8>>,
    /// Citation edges per URL; `pull::invalidation` reads them.
    cited: HashMap<String, HashSet<Key>>,
}

impl Store {
    /// Enters materialized outputs with their citation record.
    fn put(&mut self, ctx: &crate::passes::Ctx, pairs: pull::Outputs) {
        for (url, bytes) in pairs {
            let keys = pull::cited_keys(ctx, &url, &bytes);
            if !keys.is_empty() {
                self.cited.insert(url.clone(), keys);
            }
            self.pages.insert(url, bytes);
        }
    }

    /// Drops one URL. True if its bytes were cached.
    fn remove(&mut self, url: &str) -> bool {
        self.cited.remove(url);
        self.pages.remove(url).is_some()
    }

    fn clear(&mut self) {
        self.pages.clear();
        self.cited.clear();
    }
}

fn fail(path: &str, e: &anyhow::Error) -> Reply {
    eprintln!("grackle: rendering {path} failed: {e:#}");
    Reply::Failed(format!("{e:#}"))
}

async fn handle(
    req: Request<Incoming>,
    tx: mpsc::UnboundedSender<Req>,
    version: Arc<AtomicU64>,
    ctx: Arc<OverrideCtx>,
) -> Result<Response<Full<Bytes>>, std::convert::Infallible> {
    let path = decode_path(req.uri().path());
    let theme_q = req
        .uri()
        .query()
        .and_then(|q| q.split('&').find_map(|kv| kv.strip_prefix("theme=")))
        .map(str::to_string);
    if let Some(spec) = theme_q.filter(|_| ctx.dev && path != VERSION_PATH) {
        return Ok(themed(&path, &spec, &ctx));
    }

    // Live-reload: the injected script polls this for the current version.
    if path == VERSION_PATH {
        return Ok(reply(
            StatusCode::OK,
            "text/plain",
            version.load(Ordering::SeqCst).to_string().into_bytes(),
        ));
    }

    // The inspector owns `/__debug/` outright, served from the binary. A miss
    // inside the prefix 404s here rather than falling through, so a site page
    // cannot shadow it.
    if crate::debug::is_debug_path(&path) {
        if path == "/__debug/site.json" {
            let (rtx, rrx) = oneshot::channel();
            let sent = tx.send(Req::Inspect { reply: rtx }).is_ok();
            let bytes = match sent {
                true => rrx.await.unwrap_or_default(),
                false => Vec::new(),
            };
            return Ok(reply(StatusCode::OK, "application/json", bytes));
        }
        return Ok(match crate::debug::asset(&path) {
            Some((ct, bytes)) => reply(StatusCode::OK, ct, bytes.to_vec()),
            None => reply(
                StatusCode::NOT_FOUND,
                "text/plain",
                b"no such inspector asset".to_vec(),
            ),
        });
    }

    let (rtx, rrx) = oneshot::channel();
    let answer = match tx.send(Req::Page {
        path: path.clone(),
        reply: rtx,
    }) {
        Ok(()) => rrx.await.ok(),
        Err(_) => None,
    };
    Ok(match answer {
        Some(Reply::Bytes(bytes)) => page(&path, &bytes),
        Some(Reply::MissingSlash) => Response::builder()
            .status(StatusCode::FOUND)
            .header(LOCATION, format!("{}/", req.uri().path()))
            .body(Full::new(Bytes::new()))
            .unwrap(),
        Some(Reply::Failed(msg)) => reply(
            StatusCode::INTERNAL_SERVER_ERROR,
            "text/html; charset=utf-8",
            format!(
                "<!doctype html><meta charset=utf-8><title>render error</title>\
                 <h1>render failed</h1><pre>{}</pre>{RELOAD_SCRIPT}",
                crate::render::esc(&msg)
            )
            .into_bytes(),
        ),
        Some(Reply::NotFound) => reply(
            StatusCode::NOT_FOUND,
            "text/html; charset=utf-8",
            format!(
                "<!doctype html><meta charset=utf-8><title>404</title>\
                 <h1>404 — no route</h1><p><code>{}</code> is not in the database.</p>",
                crate::render::esc(&path)
            )
            .into_bytes(),
        ),
        None => reply(
            StatusCode::INTERNAL_SERVER_ERROR,
            "text/plain",
            b"render worker exited".to_vec(),
        ),
    })
}

fn decode_path(path: &str) -> String {
    percent_encoding::percent_decode_str(path)
        .decode_utf8_lossy()
        .into_owned()
}

/// One page through a forced theme.
fn themed(path: &str, spec: &str, ctx: &OverrideCtx) -> Response<Full<Bytes>> {
    let v = ctx.version.load(Ordering::SeqCst);
    let cached = {
        let g = ctx.cache.read();
        g.get(spec)
            .filter(|(cv, _)| *cv == v)
            .map(|(_, m)| m.clone())
    };
    let pages = match cached {
        Some(p) => p,
        None => {
            let rendered = tokio::task::block_in_place(|| {
                render_forced(&ctx.config_path, ctx.profile.as_deref(), spec)
            });
            match rendered {
                Ok(map) => {
                    let map = Arc::new(map);
                    ctx.cache.write().insert(spec.to_string(), (v, map.clone()));
                    map
                }
                Err(e) => {
                    return reply(
                        StatusCode::BAD_REQUEST,
                        "text/html; charset=utf-8",
                        format!(
                            "<!doctype html><meta charset=utf-8>\
                             <title>theme override</title>\
                             <h1>?theme={} failed</h1><pre>{}</pre>",
                            crate::render::esc(spec),
                            crate::render::esc(&format!("{e:#}"))
                        )
                        .into_bytes(),
                    );
                }
            }
        }
    };
    match pages.get(path) {
        Some(bytes) => page(path, bytes),
        None => reply(
            StatusCode::NOT_FOUND,
            "text/plain",
            b"no route under this theme".to_vec(),
        ),
    }
}

/// One full render under the forced spec.
fn render_forced(config_path: &Path, profile: Option<&str>, spec: &str) -> Result<SiteOutput> {
    let cfg = Config::load_profile(config_path, profile)?;
    let mut db = grackle_source::load(&cfg).context("loading site database")?;
    let (pages, _) = build::render_site_forced(&cfg, &mut db, Some(spec))?;
    Ok(pages)
}

/// Serve a rendered page, injecting the live-reload script into HTML.
fn page(path: &str, bytes: &[u8]) -> Response<Full<Bytes>> {
    let ct = content_type(path);
    let body = if ct.starts_with("text/html") {
        inject_reload(bytes)
    } else {
        bytes.to_vec()
    };
    reply(StatusCode::OK, ct, body)
}

fn reply(status: StatusCode, ct: &'static str, body: Vec<u8>) -> Response<Full<Bytes>> {
    Response::builder()
        .status(status)
        .header(CONTENT_TYPE, ct)
        .body(Full::new(Bytes::from(body)))
        .unwrap()
}

/// Embeds pending posts on a plain thread, then pokes the worker with the
/// re-embedded rows, so the reload invalidates as a body edit would: fresh
/// vectors move only relation groups, and the group delta names the pages
/// that show them. One flight at a time. A failure (an offline model
/// download, say) logs and leaves the channel alone, so the next reload
/// retries instead of spinning.
fn embed_in_background(
    root: &Path,
    pending: Vec<crate::embed::Pending>,
    tx: mpsc::UnboundedSender<Req>,
) {
    static IN_FLIGHT: AtomicBool = AtomicBool::new(false);
    if pending.is_empty() || IN_FLIGHT.swap(true, Ordering::SeqCst) {
        return;
    }
    let cache = root.join("_cache/embeddings");
    // `Pending.name` is the row's root-relative path.
    let paths: Vec<PathBuf> = pending.iter().map(|p| root.join(&p.name)).collect();
    std::thread::spawn(move || {
        let n = pending.len();
        let t = Instant::now();
        let ok = crate::embed::embed_pending(&cache, &pending);
        IN_FLIGHT.store(false, Ordering::SeqCst);
        match ok {
            Ok(()) => {
                println!(
                    "grackle: embedded {n} posts in {:.1}s (background), reloading",
                    t.elapsed().as_secs_f64()
                );
                let _ = tx.send(Req::Changed { paths });
            }
            Err(e) => eprintln!("grackle: background embedding failed: {e:#}"),
        }
    });
}

fn spawn_watcher(
    root: PathBuf,
    not_content: NotContent,
    tx: mpsc::UnboundedSender<Req>,
) -> Result<notify::RecommendedWatcher> {
    let (ptx, mut prx) = mpsc::unbounded_channel::<Vec<PathBuf>>();
    let content_root = root.clone();
    let mut watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
        let Ok(ev) = res else { return };
        // Access events are noise. Create, modify, remove and rename are the
        // ones that matter.
        if matches!(ev.kind, EventKind::Access(_)) {
            return;
        }
        let paths: Vec<PathBuf> = ev
            .paths
            .iter()
            .filter(|p| is_content(&content_root, &not_content, p))
            .cloned()
            .collect();
        if !paths.is_empty() {
            let _ = ptx.send(paths);
        }
    })
    .context("creating file watcher")?;
    watcher
        .watch(&root, RecursiveMode::Recursive)
        .with_context(|| format!("watching {}", root.display()))?;

    // A recursive watch does not descend a symlinked directory: the kernel
    // watches inodes under the root, and a symlink's target is not one of
    // them. `themes/` is the one place a site plausibly points elsewhere (a
    // gallery kept outside the site, as `grackle/examples/theme-preview`
    // does). Best effort: a dangling or unreadable link leaves the rest of the
    // site watched.
    let themes = root.join("themes");
    if let Ok(real) = std::fs::canonicalize(&themes) {
        if real != themes {
            let _ = watcher.watch(&real, RecursiveMode::Recursive);
        }
    }

    // The engine's own base, when a dev build reads it from source
    // (`base::enable_dev_source`). It sits outside the site, so
    // nothing else watches it.
    if let Some(base) = crate::base::dev_source() {
        let _ = watcher.watch(base, RecursiveMode::Recursive);
    }

    tokio::spawn(async move {
        while let Some(first) = prx.recv().await {
            // Debounce the save-storm (write + rename + chmod), then drain.
            let mut paths = first;
            tokio::time::sleep(Duration::from_millis(150)).await;
            while let Ok(more) = prx.try_recv() {
                paths.extend(more);
            }
            paths.sort();
            paths.dedup();
            if tx.send(Req::Changed { paths }).is_err() {
                return;
            }
        }
    });

    Ok(watcher)
}

/// Whether a changed path is content worth rebuilding for. Prunes what the
/// site's `exclude` calls not-content, reading the render walk's own
/// `NotContent`. `_cache/` is pruned unconditionally: the engine writes it
/// during builds, so watching it loops, and a site's `exclude` can replace
/// the base glob that covered it. A path outside the root (a theme symlink
/// target, the dev base) has no `exclude` to answer to and counts as content.
fn is_content(root: &Path, not: &NotContent, p: &Path) -> bool {
    let s = p.to_string_lossy();
    if s.contains("/.git")
        || s.ends_with('~')
        || s.ends_with(".swp")
        || s.ends_with(".tmp")
        || s.contains("/.#")
    {
        return false;
    }
    match p.strip_prefix(root) {
        Ok(rel) => !rel.starts_with("_cache") && not.keeps(rel),
        Err(_) => true,
    }
}

fn content_type(path: &str) -> &'static str {
    if path.ends_with('/') {
        return "text/html; charset=utf-8";
    }
    match path.rsplit('.').next().unwrap_or("") {
        "html" | "htm" => "text/html; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "xml" => "application/xml; charset=utf-8",
        "json" => "application/json",
        "txt" => "text/plain; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "ico" => "image/x-icon",
        "pdf" => "application/pdf",
        "woff2" => "font/woff2",
        "woff" => "font/woff",
        "ttf" => "font/ttf",
        "zip" => "application/zip",
        "wasm" => "application/wasm",
        "bin" => "application/octet-stream",
        "mp4" => "video/mp4",
        _ => "application/octet-stream",
    }
}

/// Polls `/__grackle/version` and reloads when it changes. Injected before
/// `</body>`, or appended when there is none. Polling avoids a streaming body
/// and extra endpoint state.
const RELOAD_SCRIPT: &str = r#"<script>
(function () {
  var known = null;
  setInterval(function () {
    fetch('/__grackle/version', { cache: 'no-store' })
      .then(function (r) { return r.text(); })
      .then(function (v) {
        if (known === null) { known = v; return; }
        if (v !== known) { location.reload(); }
      })
      .catch(function () {});
  }, 500);
})();
</script>
"#;

fn inject_reload(bytes: &[u8]) -> Vec<u8> {
    let s = String::from_utf8_lossy(bytes);
    match s.rfind("</body>") {
        Some(i) => {
            let mut out = String::with_capacity(s.len() + RELOAD_SCRIPT.len());
            out.push_str(&s[..i]);
            out.push_str(RELOAD_SCRIPT);
            out.push_str(&s[i..]);
            out.into_bytes()
        }
        None => {
            let mut v = bytes.to_vec();
            v.extend_from_slice(RELOAD_SCRIPT.as_bytes());
            v
        }
    }
}

#[cfg(test)]
mod tests {
    use super::decode_path;

    #[test]
    fn an_encoded_path_decodes_to_the_route_spelling() {
        assert_eq!(
            decode_path("/tags/MD%20Simulations/"),
            "/tags/MD Simulations/"
        );
        assert_eq!(decode_path("/tags/Ci%C3%AAncia/"), "/tags/Ci\u{ea}ncia/");
    }
}
