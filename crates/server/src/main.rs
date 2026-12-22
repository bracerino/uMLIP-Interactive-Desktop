//! uMLIP-Interactive, Rust edition: local web server, Python worker, jobs.
#![cfg_attr(windows, windows_subsystem = "windows")]
mod jobs;
mod monitor;
mod setup;
mod sys;
mod worker;

use axum::{
    body::Bytes,
    extract::{ws::{Message, WebSocket, WebSocketUpgrade}, DefaultBodyLimit, Multipart, Path as UrlPath, Query, Request, State},
    http::{header, HeaderMap, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use clap::Parser;
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use std::{collections::HashMap, net::SocketAddr, path::{Path, PathBuf}, sync::Arc};
use tower_http::{compression::CompressionLayer, services::ServeDir};

#[derive(Parser, Clone)]
#[command(version, about = "uMLIP-Interactive with a Rust interface. Opens in the browser.")]
pub struct Args {
    /// Python of the environment with the MLIP packages (default: first one found)
    #[arg(long, env = "UMLIP_PYTHON")]
    python: Option<PathBuf>,
    /// Folder(s) searched for `*_env/bin/python`; can be repeated
    #[arg(long = "envs")]
    envs: Vec<PathBuf>,
    /// Port (default: 8600, or the next free one)
    #[arg(long)]
    port: Option<u16>,
    /// Address to listen on. Keep 127.0.0.1 unless the network is trusted: the interface runs code
    #[arg(long, default_value = "127.0.0.1")]
    host: String,
    /// Folder for results, defaults and jobs
    #[arg(long)]
    workdir: Option<PathBuf>,
    /// Folder for the environments installed from the page
    #[arg(long)]
    data: Option<PathBuf>,
    /// Public demo: script generation only, no uploads and no calculations
    #[arg(long)]
    online: bool,
    /// Do not open the browser
    #[arg(long)]
    no_browser: bool,
}

pub struct App {
    pub args: Args,
    pub root: PathBuf,
    pub workdir: PathBuf,
    pub uploads: PathBuf,
    pub media: PathBuf,
    pub worker: worker::Worker,
    pub jobs: Arc<jobs::Jobs>,
    pub monitor: monitor::Monitor,
    pub setup: Arc<setup::Setup>,
    pub data: PathBuf,
    pub installed: bool,
    search: Vec<PathBuf>,
    quit: tokio::sync::Notify,
}
impl App {
    /// Look again which environments there are.
    pub fn refresh_envs(&self) { self.worker.set_envs(find_all(&self.search, &self.setup)); }
}
/// Those installed from the page count only when they are complete.
fn find_all(search: &[PathBuf], setup: &setup::Setup) -> Vec<PathBuf> {
    let mut v = worker::find_envs(&[setup.envs()]);
    v.retain(|p| setup::ready(p));
    for p in worker::find_envs(search) { if !v.contains(&p) { v.push(p); } }
    v
}
pub type Ctx = Arc<App>;

type Fail = (StatusCode, String);
pub fn fail(e: impl std::fmt::Display) -> Fail { (StatusCode::BAD_REQUEST, e.to_string()) }

/// Last path component only, without anything a shell or a path could trip over.
pub fn safe_name(name: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or("");
    let s: String = base.chars().filter(|c| !c.is_control()).collect();
    let s = s.trim_start_matches('.').trim();
    if s.is_empty() { "file".into() } else { s.into() }
}

/// Folder holding python/ and dist/: next to the binary's project, or the cwd.
fn find_root() -> PathBuf {
    let exe = std::env::current_exe().unwrap_or_default();
    exe.ancestors().map(Path::to_path_buf).chain(std::env::current_dir())
        .find(|p| p.join("python/umlip_engine/worker.py").exists())
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../.."))
}

#[tokio::main]
async fn main() {
    let args = Args::parse();
    let root = find_root();
    // put in place by the installer: programs and data are kept apart
    let installed = root.join("installed").exists();
    let workdir = args.workdir.clone().unwrap_or_else(|| if installed { sys::home().join("uMLIP-Interactive") } else { root.join("workspace") });
    let abs = |p: PathBuf| std::path::absolute(&p).unwrap_or(p);
    let workdir = abs(workdir);
    let data = abs(args.data.clone().unwrap_or_else(|| if installed { sys::data_dir(&root) } else { root.join("data") }));
    if let Some(u) = installed.then(|| running(args.port.unwrap_or(PORT), &data)).flatten() { if !args.no_browser { sys::open_browser(&u); } return; }
    let tmp = std::env::temp_dir().join(format!("umlip-rust-{}", std::process::id()));
    let (uploads, media) = (tmp.join("uploads"), tmp.join("media"));
    for d in [&workdir, &uploads, &media] {
        std::fs::create_dir_all(d).unwrap_or_else(|e| panic!("cannot create {}: {e}", d.display()));
    }
    if !root.join("dist/index.html").exists() {
        eprintln!("The browser part is not built yet; run ./build.sh first.");
        std::process::exit(1);
    }
    let mut search = args.envs.clone();
    if !installed { search.extend([root.clone(), root.join("../mace-md-gui")]); }
    let setup = setup::Setup::new(&root, data.clone());
    let envs = find_all(&search, &setup);
    let python = args.python.clone().map(abs).or_else(|| {
        let saved = std::fs::read_to_string(workdir.join(".python_env")).ok().map(|s| PathBuf::from(s.trim()));
        saved.filter(|p| p.exists() && (envs.contains(p) || !p.starts_with(setup.envs()))).or_else(|| envs.iter().find(|e| e.components().any(|c| c.as_os_str() == "mace_env")).or(envs.first()).cloned())
    }).unwrap_or_else(|| if args.online { "python3".into() } else { PathBuf::new() });

    let worker = worker::Worker::new(python, envs, root.clone(), workdir.clone(), media.clone(), args.online);
    let app: Ctx = Arc::new(App {
        jobs: jobs::Jobs::load(workdir.join("jobs")),
        monitor: monitor::Monitor::start(),
        args: args.clone(), root: root.clone(), workdir, uploads, media, worker, setup, data, installed, search, quit: Default::default(),
    });
    app.worker.start(app.clone());
    app.setup.watch(app.clone());

    let router = Router::new()
        .route("/ws", get(ws))
        .route("/upload", post(upload))
        .route("/media/{key}/{name}", get(media_file))
        .route("/api/info", get(info))
        .route("/api/env", post(set_env))
        .route("/api/quit", post(quit))
        .route("/api/bye", post(bye))
        .route("/api/tutorial", post(tutorial))
        .merge(jobs::routes())
        .merge(setup::routes())
        .fallback_service(ServeDir::new(root.join("dist")))
        .layer(middleware::from_fn_with_state(app.clone(), guard))
        .layer(CompressionLayer::new())
        .layer(DefaultBodyLimit::max(2 << 30))
        .with_state(app.clone());

    let (first, last) = args.port.map_or((PORT, PORT + 20), |p| (p, p));
    let mut port = first;
    let listener = loop {
        match tokio::net::TcpListener::bind((args.host.as_str(), port)).await {
            Ok(l) => break l,
            Err(_) if port < last => port += 1,
            Err(e) => { eprintln!("Cannot listen on {}:{port} ({e}). Try --port <other>.", args.host); std::process::exit(1); }
        }
    };
    let url = format!("http://{}:{port}", if cfg!(windows) { "127.0.0.1" } else { "localhost" });
    println!("\n  uMLIP-Interactive (Rust)  →  {url}\n  Python: {}\n  Results: {}\n  Ctrl+C stops the interface; running jobs continue.\n",
             app.worker.python().display(), app.workdir.display());
    if !args.no_browser { sys::open_browser(&url); }
    let stop = async {
        #[cfg(unix)]
        {
            let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).unwrap();
            tokio::select! { _ = tokio::signal::ctrl_c() => {}, _ = term.recv() => {}, _ = app.quit.notified() => {} }
        }
        #[cfg(windows)]
        tokio::select! { r = tokio::signal::ctrl_c() => { if r.is_err() { app.quit.notified().await } }, _ = app.quit.notified() => {} }
    };
    tokio::select! {
        r = axum::serve(listener, router.into_make_service_with_connect_info::<SocketAddr>()) => { r.unwrap(); }
        _ = stop => {}
    }
    app.setup.halt();
    app.worker.kill();
    // Windows keeps the files until Python has really ended
    for _ in 0..10 { if std::fs::remove_dir_all(&tmp).is_ok() || !tmp.exists() { break; } std::thread::sleep(std::time::Duration::from_millis(200)); }
    std::process::exit(0);
}

const PORT: u16 = 8600;

/// Address of a copy that runs already with the same data, so that starting the
/// program again only opens its page.
fn running(port: u16, data: &Path) -> Option<String> {
    use std::io::{Read, Write};
    let me = &data.display().to_string();
    let ask = |p: u16| {
        let mut s = std::net::TcpStream::connect_timeout(&([127, 0, 0, 1], p).into(), std::time::Duration::from_millis(250)).ok()?;
        s.set_read_timeout(Some(std::time::Duration::from_millis(1500))).ok()?;
        write!(s, "GET /api/info HTTP/1.0\r\nHost: 127.0.0.1:{p}\r\n\r\n").ok()?;
        let mut t = String::new();
        s.read_to_string(&mut t).ok()?;
        let v: Value = serde_json::from_str(t.split_once("\r\n\r\n")?.1).ok()?;
        (v["data"] == me.as_str()).then(|| format!("http://127.0.0.1:{p}"))
    };
    // all at once: Windows takes its time to refuse a connection
    std::thread::scope(|t| { let l: Vec<_> = (port..=port + 20).map(|p| t.spawn(move || ask(p))).collect(); l.into_iter().filter_map(|h| h.join().ok().flatten()).next() })
}

/// Folders for the quick tutorial: example structures for "Run in folder", and a place for its jobs.
async fn tutorial(State(app): State<Ctx>) -> Result<Json<Value>, Fail> {
    if app.args.online { return Err((StatusCode::FORBIDDEN, "not in the online version".into())); }
    let (top, from) = (app.workdir.join("Tutorial"), app.root.join("dist").join("examples"));
    let (structures, jobs) = (top.join("structures"), top.join("jobs"));
    let made = (|| -> std::io::Result<()> {
        std::fs::create_dir_all(&structures)?;
        std::fs::create_dir_all(&jobs)?;
        for n in ["alpha-Ti.cif", "beta-Ti.cif", "SrTiO3-cubic.cif"] { if !structures.join(n).exists() { std::fs::copy(from.join(n), structures.join(n))?; } }
        Ok(())
    })();
    made.map_err(|e| (StatusCode::INTERNAL_SERVER_ERROR, format!("the tutorial folder could not be made: {e}")))?;
    Ok(Json(json!({"structures": structures, "jobs": jobs})))
}

/// End the program from its page; jobs go on.
async fn quit(State(app): State<Ctx>) -> Result<(), Fail> {
    if app.args.online { return Err((StatusCode::FORBIDDEN, "not in the online version".into())); }
    tokio::spawn(async move { tokio::time::sleep(std::time::Duration::from_millis(300)).await; app.quit.notify_one(); });
    Ok(())
}

/// The interface can start programs, so other web sites must not be able to
/// talk to it: a browser request has to come from our own origin.
async fn guard(State(app): State<Ctx>, req: Request, next: Next) -> Response {
    let (same, cross) = {
        let h = |k: header::HeaderName| req.headers().get(k).and_then(|v| v.to_str().ok());
        let host = h(header::HOST).unwrap_or("");
        // a page elsewhere whose name was pointed at this machine has its own Host
        let local = app.args.online || app.args.host != "127.0.0.1" || ["localhost", "127.0.0.1", "[::1]"].contains(&host.rsplit_once(':').map_or(host, |x| x.0));
        (local && h(header::ORIGIN).is_none_or(|o| o.split_once("://").is_some_and(|(_, o)| o == host)),
         req.headers().get("sec-fetch-site").is_some_and(|v| v == "cross-site") && req.uri().path() != "/")
    };
    if !same || cross { return (StatusCode::FORBIDDEN, "cross-origin request refused").into_response(); }
    let mut r = next.run(req).await;
    r.headers_mut().entry(header::CACHE_CONTROL).or_insert("no-cache".parse().unwrap());
    r.headers_mut().insert(header::CONTENT_SECURITY_POLICY, "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob: https:; frame-src https://www.youtube-nocookie.com 'self'; object-src 'none'; base-uri 'none'; frame-ancestors 'none'".parse().unwrap());
    r
}

async fn info(State(app): State<Ctx>) -> Json<Value> {
    Json(json!({"version": env!("CARGO_PKG_VERSION"), "online": app.args.online, "python": app.worker.python(),
        "envs": app.worker.envs(), "workdir": app.workdir, "data": if app.args.online { json!(null) } else { json!(app.data) }, "installed": app.installed,
        "windows": cfg!(windows),
        "source": std::fs::read_to_string(app.root.join("python/app/SOURCE_COMMIT")).unwrap_or_default().trim()}))
}

async fn set_env(State(app): State<Ctx>, Json(m): Json<Value>) -> Result<(), Fail> {
    let p = PathBuf::from(m["python"].as_str().unwrap_or(""));
    if app.args.online || !app.worker.envs().contains(&p) { return Err(fail("unknown environment")); }
    let _ = std::fs::write(app.workdir.join(".python_env"), p.display().to_string());
    app.worker.restart_with(p);
    app.setup.publish(&app);
    Ok(())
}

async fn upload(State(app): State<Ctx>, mut form: Multipart) -> Result<Json<Value>, Fail> {
    if app.args.online { return Err(fail("uploads are disabled in the online version")); }
    let mut out = vec![];
    while let Some(mut field) = form.next_field().await.map_err(fail)? {
        let name = safe_name(field.file_name().unwrap_or("file"));
        let id = uuid::Uuid::new_v4().simple().to_string();
        let path = app.uploads.join(&id);
        let mut fh = tokio::fs::File::create(&path).await.map_err(fail)?;
        let mut size = 0;
        while let Some(chunk) = field.chunk().await.map_err(fail)? {
            size += chunk.len();
            tokio::io::AsyncWriteExt::write_all(&mut fh, &chunk).await.map_err(fail)?;
        }
        tokio::io::AsyncWriteExt::flush(&mut fh).await.map_err(fail)?;
        out.push(json!({"id": id, "name": name, "size": size}));
    }
    Ok(Json(json!(out)))
}

pub fn attachment(name: &str, body: Bytes) -> Response {
    let plain: String = name.chars().map(|c| if c.is_ascii() && c != '"' && c != '\\' { c } else { '_' }).collect();
    let enc: String = name.bytes().map(|b| if b.is_ascii_alphanumeric() || b"._-".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
    ([(header::CONTENT_TYPE, "application/octet-stream".to_string()),
      (header::CONTENT_DISPOSITION, format!("attachment; filename=\"{plain}\"; filename*=UTF-8''{enc}"))], body).into_response()
}

pub async fn media_bytes(app: &App, key: &str) -> Result<Bytes, Fail> {
    if key.is_empty() || !key.bytes().all(|b| b.is_ascii_hexdigit()) { return Err(fail("bad key")); }
    tokio::fs::read(app.media.join(key)).await.map(Bytes::from)
        .map_err(|_| (StatusCode::NOT_FOUND, "this file is no longer available; generate it again".into()))
}

async fn media_file(State(app): State<Ctx>, UrlPath((key, name)): UrlPath<(String, String)>) -> Result<Response, Fail> {
    Ok(attachment(&safe_name(&name), media_bytes(&app, &key).await?))
}

async fn ws(State(app): State<Ctx>, Query(q): Query<HashMap<String, String>>, headers: HeaderMap, up: WebSocketUpgrade) -> Response {
    // Browsers always send Origin on a WebSocket; `guard` has compared it.
    let sid = q.get("sid").filter(|s| s.len() >= 16 && s.len() <= 64 && s.bytes().all(|b| b.is_ascii_alphanumeric())).cloned();
    match (sid, headers.contains_key(header::ORIGIN)) {
        (Some(sid), true) => up.max_message_size(64 << 20).on_upgrade(move |s| socket(app, sid, s)),
        _ => fail("bad session").into_response(),
    }
}

async fn socket(app: Ctx, sid: String, socket: WebSocket) {
    let (mut tx, mut rx) = socket.split();
    let (id, mut feed) = app.worker.connect(&sid);
    let mut stats = app.monitor.subscribe();
    let mut jobs = app.jobs.subscribe();
    let mut envs = app.setup.subscribe();
    let online = app.args.online;
    let out = tokio::spawn(async move {
        loop {
            let text = tokio::select! {
                m = feed.recv() => match m { Some(t) => t, None => break },
                r = stats.changed(), if !online => { if r.is_err() { break } let s = stats.borrow_and_update().clone(); s }
                r = jobs.changed(), if !online => { if r.is_err() { break } let s = jobs.borrow_and_update().clone(); s }
                r = envs.changed(), if !online => { if r.is_err() { break } let s = envs.borrow_and_update().clone(); s }
            };
            if tx.send(Message::Text(text.into())).await.is_err() { break; }
        }
    });
    while let Some(Ok(m)) = rx.next().await {
        if let Message::Text(t) = m {
            if let Ok(v) = serde_json::from_str::<Value>(&t) { app.worker.event(&app, &sid, v); }
        }
    }
    out.abort();
    app.worker.disconnect(&sid, id);
    // a browser that was ended at once says no goodbye
    if app.installed && !app.args.online && !app.worker.watched() { tokio::spawn(leave(app, GONE)); }
}

/// Seconds without any window after which the installed program ends.
const GONE: u64 = if cfg!(debug_assertions) { 30 } else { 1800 };

/// A window was closed or reloaded.
async fn bye(State(app): State<Ctx>) { if app.installed && !app.args.online { tokio::spawn(leave(app, 15)); } }

/// The installed program ends when its last window was closed and nothing is running or waiting. A reload is back at once.
async fn leave(app: Ctx, seconds: u64) {
    let mut quiet = 0;
    while quiet * 3 < seconds {
        tokio::time::sleep(std::time::Duration::from_secs(3)).await;
        if app.worker.watched() { return; }
        if app.worker.calculating() || app.setup.busy() || app.jobs.busy() { quiet = 0; } else { quiet += 1; }
    }
    app.quit.notify_one();
}
