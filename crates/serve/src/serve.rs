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

use grackle_core::pipeline::{self, SiteOutput};
use grackle_core::pipeline::{emit, pull};
use grackle_model::graph::Node;
use grackle_model::{Key, SiteDb};
use grackle_source::config::Config;
use grackle_source::store::NotContent;

enum Reply {
    Bytes(Vec<u8>),
    MissingSlash,
    NotFound,
    Failed(String),
}

enum Req {
    Page {
        path: String,
        reply: oneshot::Sender<Reply>,
    },
    Inspect {
        reply: oneshot::Sender<Vec<u8>>,
    },
    Changed {
        paths: Vec<PathBuf>,
    },
}

struct OverrideCtx {
    config_path: PathBuf,
    profile: Option<String>,
    dev: bool,
    version: Arc<AtomicU64>,
    cache: keepcalm::SharedMut<BTreeMap<String, (u64, Arc<SiteOutput>)>>,
}

const VERSION_PATH: &str = "/__grackle/version";

pub fn serve(config_path: &Path, port: u16, profile: Option<&str>) -> Result<()> {
    if grackle_assemble::base::enable_dev_source() {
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
                let _ = http1::Builder::new().serve_connection(io, service).await;
            });
        }
    })
}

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
        let built = (|| -> Result<(Config, SiteDb, pipeline::Prep, pipeline::Stats)> {
            let cfg = Config::load_profile(config_path, profile)?;
            let mut db = grackle_source::load(&cfg).context("loading site database")?;
            let (prep, stats) = pipeline::prepare(&cfg, &mut db, None)?;
            Ok((cfg, db, prep, stats))
        })();
        let (cfg, db, prep, mut stats) = match built {
            Ok(x) => x,
            Err(e) => {
                eprintln!("grackle: reload failed: {e:#}");
                let msg = format!("{e:#}");
                match hold(&mut rx, &store, &debug, &msg) {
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
        debug = match grackle_inspect::debug::payload(&cfg, &db) {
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
        embed_in_background(&root, std::mem::take(&mut stats.embed_pending), tx.clone());

        let site = prep.site(&cfg);
        let ctx = prep.ctx(&cfg, &db, &site);
        let mut trees = emit::Trees::new();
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

fn respond(
    ctx: &grackle_core::passes::Ctx,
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
    if let Some(b) = base.get(path) {
        return Reply::Bytes(b.clone());
    }
    let target = Node::Output(Key::new(path));
    if ctx.db.routes.get(&Key::new(path)).is_some() {
        let t = Instant::now();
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
        return Reply::NotFound;
    }
    match pull::on_demand(ctx.db, path) {
        Ok(Some((key, bytes))) => {
            store.put(ctx, vec![(path.to_string(), bytes.clone())]);
            store.cited.entry(path.to_string()).or_default().insert(key);
            return Reply::Bytes(bytes);
        }
        Ok(None) => {}
        Err(e) => return fail(path, &e),
    }
    if !path.ends_with('/') {
        let slashed = format!("{path}/");
        if facts.urls.contains(&slashed) {
            return Reply::MissingSlash;
        }
    }
    Reply::NotFound
}

#[derive(Default)]
struct Store {
    pages: BTreeMap<String, Vec<u8>>,
    cited: HashMap<String, HashSet<Key>>,
}

impl Store {
    fn put(&mut self, ctx: &grackle_core::passes::Ctx, pairs: pull::Outputs) {
        for (url, bytes) in pairs {
            let keys = pull::cited_keys(ctx, &url, &bytes);
            if !keys.is_empty() {
                self.cited.insert(url.clone(), keys);
            }
            self.pages.insert(url, bytes);
        }
    }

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
    let path = grackle_markup::util::decode_url(req.uri().path());
    let theme_q = req
        .uri()
        .query()
        .and_then(|q| q.split('&').find_map(|kv| kv.strip_prefix("theme=")))
        .map(str::to_string);
    if let Some(spec) = theme_q.filter(|_| ctx.dev && path != VERSION_PATH) {
        return Ok(themed(&path, &spec, &ctx));
    }

    if path == VERSION_PATH {
        return Ok(reply(
            StatusCode::OK,
            "text/plain",
            version.load(Ordering::SeqCst).to_string().into_bytes(),
        ));
    }

    if grackle_inspect::debug::is_debug_path(&path) {
        if path == "/__debug/site.json" {
            let (rtx, rrx) = oneshot::channel();
            let sent = tx.send(Req::Inspect { reply: rtx }).is_ok();
            let bytes = match sent {
                true => rrx.await.unwrap_or_default(),
                false => Vec::new(),
            };
            return Ok(reply(StatusCode::OK, "application/json", bytes));
        }
        return Ok(match grackle_inspect::debug::asset(&path) {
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
                grackle_assemble::render::esc(&msg)
            )
            .into_bytes(),
        ),
        Some(Reply::NotFound) => reply(
            StatusCode::NOT_FOUND,
            "text/html; charset=utf-8",
            format!(
                "<!doctype html><meta charset=utf-8><title>404</title>\
                 <h1>404 — no route</h1><p><code>{}</code> is not in the database.</p>",
                grackle_assemble::render::esc(&path)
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
                            grackle_assemble::render::esc(spec),
                            grackle_assemble::render::esc(&format!("{e:#}"))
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

fn render_forced(config_path: &Path, profile: Option<&str>, spec: &str) -> Result<SiteOutput> {
    let cfg = Config::load_profile(config_path, profile)?;
    let mut db = grackle_source::load(&cfg).context("loading site database")?;
    let (pages, _) = pipeline::render_site_forced(&cfg, &mut db, Some(spec))?;
    Ok(pages)
}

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

fn embed_in_background(
    root: &Path,
    pending: Vec<grackle_graph::embed::Pending>,
    tx: mpsc::UnboundedSender<Req>,
) {
    static IN_FLIGHT: AtomicBool = AtomicBool::new(false);
    if pending.is_empty() || IN_FLIGHT.swap(true, Ordering::SeqCst) {
        return;
    }
    let cache = root.join("_cache/embeddings");
    let paths: Vec<PathBuf> = pending.iter().map(|p| root.join(&p.name)).collect();
    std::thread::spawn(move || {
        let n = pending.len();
        let t = Instant::now();
        let ok = grackle_graph::embed::embed_pending(&cache, &pending);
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

    let themes = root.join("themes");
    if let Ok(real) = std::fs::canonicalize(&themes) {
        if real != themes {
            let _ = watcher.watch(&real, RecursiveMode::Recursive);
        }
    }

    if let Some(base) = grackle_assemble::base::dev_source() {
        let _ = watcher.watch(base, RecursiveMode::Recursive);
    }

    tokio::spawn(async move {
        while let Some(first) = prx.recv().await {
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
