//! `grackle serve`: the resident database behind a raw-hyper HTTP server.
//!
//! The `SiteDb` and the rendered output live in the process across requests
//! and are served from memory, with no output directory. A file watcher turns
//! saves into a background re-render and pings the browser to reload.
//!
//! The watcher rebuilds the whole site on any content change. At about 0.4s
//! warm that is imperceptible for this site. Incremental invalidation,
//! rebuilding only the pages that depend on the changed row, comes later.
//!
//! `grackle_model::graph` builds the dependency graph at planning and answers
//! both halves of the pull model (`Graph::fanout` for what a changed input
//! invalidates, `Graph::pull` for the ordered work one output stands on).
//! Nothing here calls either yet. The two upgrades this file owes: `render`
//! becoming a fanout-scoped re-render, and `handle` materializing a route it
//! has not built yet rather than 404ing. Both want an output map that can be
//! written into mid-flight, which this does not have.

use anyhow::{Context, Result};
use keepcalm::SharedMut;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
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

use crate::build::{self, SiteOutput};
use crate::config::Config;
use grackle_source::store::NotContent;
use std::sync::atomic::{AtomicBool, Ordering};

/// A rendered snapshot plus a version the browser polls to know when to reload.
///
/// `new_rcu` requires `Clone` to build its copy-on-write cloner. The watcher
/// replaces the whole snapshot with `set` rather than `write`, so the map is
/// never deep-copied at runtime.
#[derive(Clone)]
struct Snapshot {
    version: u64,
    pages: SiteOutput,
    /// The inspector's payload, rebuilt with the site so it always describes
    /// the database the pages came from.
    debug: Vec<u8>,
}

/// An RCU cell (keepcalm): a read is a lock-free clone of the current snapshot
/// and does not contend with the writer. The watcher swaps a whole new snapshot
/// in with `set`, which skips the copy an RCU write lock would make.
type Shared = SharedMut<Snapshot>;

/// The `?theme=` override: full renders keyed by spec, dev profile only.
/// An entry is stale when its version is not the snapshot's.
struct OverrideCtx {
    config_path: PathBuf,
    profile: Option<String>,
    dev: bool,
    cache: SharedMut<std::collections::BTreeMap<String, (u64, std::sync::Arc<SiteOutput>)>>,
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
    let t = Instant::now();
    let (snap, pending) = render(config_path, 1, profile)?;
    println!(
        "grackle: rendered {} routes in {:.0}ms",
        snap.pages.len(),
        t.elapsed().as_secs_f64() * 1000.0
    );
    let shared: Shared = SharedMut::new_rcu(snap);

    let cfg = Config::load(config_path)?;
    let root = cfg.root();
    let not_content = cfg.not_content()?;

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    rt.block_on(async move {
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel::<()>();
        // Keep the watcher alive for the process lifetime by binding it here.
        let _watcher = spawn_watcher(
            config_path.to_path_buf(),
            root.clone(),
            not_content,
            profile.map(str::to_string),
            shared.clone(),
            tx.clone(),
            rx,
        )?;
        // Stale-while-revalidate: the first render served whatever embeddings
        // the cache had. Bring them current off-thread and re-render when done.
        embed_in_background(&root, pending, tx);

        let addr = SocketAddr::from(([127, 0, 0, 1], port));
        let listener = TcpListener::bind(addr)
            .await
            .with_context(|| format!("binding http://{addr}/ (is the port in use?)"))?;
        println!("grackle: serving http://{addr}/  — watching for changes, Ctrl-C to stop");

        let ctx = std::sync::Arc::new(OverrideCtx {
            config_path: config_path.to_path_buf(),
            profile: profile.map(str::to_string),
            dev: profile == Some("dev"),
            cache: SharedMut::new(std::collections::BTreeMap::new()),
        });
        loop {
            let (stream, _) = listener.accept().await?;
            let io = TokioIo::new(stream);
            let shared = shared.clone();
            let ctx = ctx.clone();
            tokio::task::spawn(async move {
                let service = service_fn(move |req: Request<Incoming>| {
                    let shared = shared.clone();
                    let ctx = ctx.clone();
                    async move { handle(req, shared, ctx).await }
                });
                // Client-side resets (BrokenPipe etc.) are normal, so ignore them.
                let _ = http1::Builder::new().serve_connection(io, service).await;
            });
        }
    })
}

async fn handle(
    req: Request<Incoming>,
    shared: Shared,
    ctx: std::sync::Arc<OverrideCtx>,
) -> Result<Response<Full<Bytes>>, std::convert::Infallible> {
    // RCU read: a cheap snapshot of the current site, no lock held. The whole
    // response is built synchronously below (no `.await`), so the guard never
    // crosses a suspend point.
    let snap = shared.read();
    let path = req.uri().path().to_string();
    let theme_q = req
        .uri()
        .query()
        .and_then(|q| q.split('&').find_map(|kv| kv.strip_prefix("theme=")))
        .map(str::to_string);
    if let Some(spec) = theme_q.filter(|_| ctx.dev && path != VERSION_PATH) {
        return Ok(themed(&path, &spec, &snap, &ctx));
    }

    // Live-reload: the injected script polls this for the current version.
    if path == VERSION_PATH {
        return Ok(reply(
            StatusCode::OK,
            "text/plain",
            snap.version.to_string().into_bytes(),
        ));
    }

    // The inspector owns `/__debug/` outright, served from the binary. A miss
    // inside the prefix 404s here rather than falling through, so a site page
    // cannot shadow it.
    if crate::debug::is_debug_path(&path) {
        if path == "/__debug/site.json" {
            return Ok(reply(
                StatusCode::OK,
                "application/json",
                snap.debug.clone(),
            ));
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

    if let Some(bytes) = snap.pages.get(&path) {
        return Ok(page(&path, bytes));
    }
    // A directory URL requested without its trailing slash (e.g. the
    // `/blog/page/2` pagination links) redirects to the real route.
    if !path.ends_with('/') {
        let slashed = format!("{path}/");
        if snap.pages.contains_key(&slashed) {
            return Ok(Response::builder()
                .status(StatusCode::FOUND)
                .header(LOCATION, slashed)
                .body(Full::new(Bytes::new()))
                .unwrap());
        }
    }
    Ok(reply(
        StatusCode::NOT_FOUND,
        "text/html; charset=utf-8",
        format!(
            "<!doctype html><meta charset=utf-8><title>404</title>\
                 <h1>404 — no route</h1><p><code>{}</code> is not in the database.</p>",
            crate::render::esc(&path)
        )
        .into_bytes(),
    ))
}

/// One page through a forced theme.
fn themed(path: &str, spec: &str, snap: &Snapshot, ctx: &OverrideCtx) -> Response<Full<Bytes>> {
    let cached = {
        let g = ctx.cache.read();
        g.get(spec)
            .filter(|(v, _)| *v == snap.version)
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
                    let map = std::sync::Arc::new(map);
                    ctx.cache
                        .write()
                        .insert(spec.to_string(), (snap.version, map.clone()));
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

/// Reloads config and database and renders the whole site into memory.
///
/// Config and db are re-read every time, so an edit to `grackle.toml`, a post,
/// a page or the SCSS all take effect.
///
/// Also returns the missing or stale embeddings. The render used the old
/// vectors, and the caller re-embeds off-thread.
fn render(
    config_path: &Path,
    version: u64,
    profile: Option<&str>,
) -> Result<(Snapshot, Vec<crate::embed::Pending>)> {
    let cfg = Config::load_profile(config_path, profile)?;
    let db = grackle_source::load(&cfg).context("loading site database")?;
    let mut db = db;
    let (pages, mut stats) = build::render_site(&cfg, &mut db)?;
    let pending = std::mem::take(&mut stats.embed_pending);
    let debug = crate::debug::payload(&cfg, &db)?;
    Ok((
        Snapshot {
            version,
            pages,
            debug,
        },
        pending,
    ))
}

/// Embeds pending posts on a plain thread, then pokes the rebuild channel so
/// the next render picks up the fresh vectors.
///
/// One flight at a time. A failure (an offline model download, say) logs and
/// leaves the channel alone, so the next rebuild retries instead of spinning.
fn embed_in_background(
    root: &Path,
    pending: Vec<crate::embed::Pending>,
    tx: tokio::sync::mpsc::UnboundedSender<()>,
) {
    static IN_FLIGHT: AtomicBool = AtomicBool::new(false);
    if pending.is_empty() || IN_FLIGHT.swap(true, Ordering::SeqCst) {
        return;
    }
    let cache = root.join("_cache/embeddings");
    std::thread::spawn(move || {
        let n = pending.len();
        let t = Instant::now();
        let ok = crate::embed::embed_pending(&cache, &pending);
        IN_FLIGHT.store(false, Ordering::SeqCst);
        match ok {
            Ok(()) => {
                println!(
                    "grackle: embedded {n} posts in {:.1}s (background), re-rendering",
                    t.elapsed().as_secs_f64()
                );
                let _ = tx.send(());
            }
            Err(e) => eprintln!("grackle: background embedding failed: {e:#}"),
        }
    });
}

fn spawn_watcher(
    config_path: PathBuf,
    root: PathBuf,
    not_content: NotContent,
    profile: Option<String>,
    shared: Shared,
    tx: tokio::sync::mpsc::UnboundedSender<()>,
    mut rx: tokio::sync::mpsc::UnboundedReceiver<()>,
) -> Result<notify::RecommendedWatcher> {
    let watch_tx = tx.clone();
    let content_root = root.clone();
    let mut watcher = notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
        let Ok(ev) = res else { return };
        // Access events are noise. Create, modify, remove and rename are the
        // ones that matter.
        if matches!(ev.kind, EventKind::Access(_)) {
            return;
        }
        if ev
            .paths
            .iter()
            .any(|p| is_content(&content_root, &not_content, p))
        {
            let _ = watch_tx.send(());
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
        let mut version = 1u64;
        while rx.recv().await.is_some() {
            // Debounce the save-storm (write + rename + chmod), then drain.
            tokio::time::sleep(Duration::from_millis(150)).await;
            while rx.try_recv().is_ok() {}
            version += 1;
            let t = Instant::now();
            let cp = config_path.clone();
            let pr = profile.clone();
            let result =
                tokio::task::spawn_blocking(move || render(&cp, version, pr.as_deref())).await;
            match result {
                Ok(Ok((snap, pending))) => {
                    let n = snap.pages.len();
                    shared.set(snap); // RCU full replace, no copy of the old map
                    println!(
                        "grackle: rebuilt {n} routes in {:.0}ms (v{version})",
                        t.elapsed().as_secs_f64() * 1000.0
                    );
                    // An edited post rendered with its stale embedding.
                    // Refresh it off-thread and re-render on completion.
                    embed_in_background(&root, pending, tx.clone());
                }
                Ok(Err(e)) => eprintln!("grackle: rebuild failed: {e:#}"),
                Err(e) => eprintln!("grackle: rebuild task panicked: {e}"),
            }
        }
    });

    Ok(watcher)
}

/// Whether a changed path is content worth rebuilding for.
///
/// Prunes what the site's `exclude` calls not-content, reading the same
/// `NotContent` the render walk does, so watcher and build agree. That covers
/// `_cache/`, which a rebuild writes thumbnails into and watching would loop.
/// VCS and editor scratch are the watcher's own to know: the walk prunes
/// `.git` in `is_git_dir`, and a `.swp` is not a tree file. A path outside the
/// root (a watched theme symlink target, the dev base) has no `exclude` to
/// answer to and counts as content.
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
        Ok(rel) => not.keeps(rel),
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
