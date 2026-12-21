//! Generated scripts run as jobs: own folder, own process group, log on disk.
//! Jobs outlive the interface and are found again after a restart.
//! A job can also run in a folder of the user: it reads the structures there and
//! writes its results there; only its description stays in the jobs folder.
//! Jobs wait in a queue: at most `limit` run at once, oldest first, and never two
//! in the same folder of the user. Waiting jobs are on disk and survive a restart.
use crate::{attachment, fail, media_bytes, safe_name, sys::{self, birth}, worker::with_env_path, App, Ctx, Fail};
use axum::{extract::{Path as UrlPath, Query, State}, http::StatusCode, response::Response, routing::{get, post}, Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{collections::{BTreeMap, HashMap}, io::{Read, Seek, SeekFrom}, path::{Component, Path, PathBuf}, process::{Command, Stdio}, sync::{atomic::{AtomicUsize, Ordering}, Arc, Mutex}};
use tokio::sync::watch;

#[derive(Serialize, Deserialize, Clone)]
pub struct Job {
    id: String, name: String, script: String, python: String, dir: PathBuf,
    pid: u32,
    /// Kernel start time of `pid`, so a recycled number is never mistaken for the job.
    birth: u64,
    started: i64, ended: Option<i64>,
    /// queued | running | done | failed | stopped | lost
    state: String, code: Option<i32>,
    /// The user's folder the job runs in, and the log there.
    #[serde(default)] work: Option<PathBuf>,
    #[serde(default)] log: Option<PathBuf>,
    /// When it was put in the queue, in ms: the order of the queue.
    #[serde(default)] queued: i64,
}
impl Job {
    fn place(&self) -> &Path { self.work.as_deref().unwrap_or(&self.dir) }
    fn log(&self) -> PathBuf { self.log.clone().unwrap_or_else(|| self.dir.join(LOG)) }
}

type List = BTreeMap<String, Job>;
pub struct Jobs { root: PathBuf, list: Mutex<List>, tx: watch::Sender<String>, limit: AtomicUsize }

const LOG: &str = "job.log";
const META: &str = ".job.json";
/// How many jobs run at once (file in the jobs folder).
const LIMIT: &str = ".limit";
/// Made by the server that starts a job: two servers on one folder start it once.
const CLAIM: &str = ".started";

const MOST: usize = 16;
fn now() -> i64 { chrono::Local::now().timestamp() }

impl Jobs {
    pub fn load(root: PathBuf) -> Arc<Self> {
        let mut list = BTreeMap::new();
        for e in std::fs::read_dir(&root).into_iter().flatten().flatten() {
            let Some(mut j) = read(&e.path()) else { continue };
            j.dir = e.path();
            let _ = std::fs::remove_file(j.dir.join(".owned"));
            list.insert(j.id.clone(), j);
        }
        let limit = std::fs::read_to_string(root.join(LIMIT)).ok().and_then(|t| t.trim().parse().ok()).unwrap_or(1usize).clamp(1, MOST);
        let jobs = Arc::new(Jobs { root, list: Mutex::new(list), tx: watch::channel(String::new()).0, limit: limit.into() });
        jobs.pump();
        // Jobs started by an earlier run of the server are not our children, so
        // their end is seen by polling.
        let me = jobs.clone();
        std::thread::spawn(move || loop {
            std::thread::sleep(std::time::Duration::from_secs(3));
            let mut changed = false;
            for j in me.list.lock().unwrap().values_mut().filter(|j| j.state == "running") {
                if j.pid != 0 && birth(j.pid) != Some(j.birth) && std::fs::metadata(j.dir.join(".owned")).is_err() {
                    j.state = "lost".into();
                    j.ended = std::fs::metadata(j.log()).and_then(|m| m.modified()).ok()
                        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs() as i64);
                    save(j);
                    changed = true;
                }
            }
            if changed { me.pump(); }
        });
        jobs
    }
    pub fn subscribe(&self) -> watch::Receiver<String> { let mut r = self.tx.subscribe(); r.mark_changed(); r }
    fn get(&self, id: &str) -> Result<Job, Fail> {
        self.list.lock().unwrap().get(id).cloned().ok_or((StatusCode::NOT_FOUND, "no such job".into()))
    }
    pub fn busy(&self) -> bool { self.list.lock().unwrap().values().any(|j| matches!(j.state.as_str(), "running" | "queued")) }
    pub fn uses(&self, python: &Path) -> bool { self.list.lock().unwrap().values().any(|j| matches!(j.state.as_str(), "running" | "queued") && Path::new(&j.python) == python) }
    /// Running jobs, the queue in its order, then the ended ones, newest first.
    fn publish(&self) {
        let mut l: Vec<Job> = self.list.lock().unwrap().values().rev().cloned().collect();
        l.sort_by_key(|j| match j.state.as_str() { "running" => (0, 0), "queued" => (1, j.queued), _ => (2, 0) });
        self.tx.send_replace(json!({"op": "jobs", "jobs": l, "limit": self.limit.load(Ordering::Relaxed)}).to_string());
    }
    /// Start waiting jobs while there is room, then tell the browsers.
    fn pump(self: &Arc<Self>) {
        {
            let mut list = self.list.lock().unwrap();
            let mut wait: Vec<(i64, String)> = list.values().filter(|j| j.state == "queued").map(|j| (j.queued, j.id.clone())).collect();
            wait.sort();
            for (_, id) in wait {
                if list.values().filter(|j| j.state == "running").count() >= self.limit.load(Ordering::Relaxed) { break; }
                if !occupied(&list, &list[&id]) { self.launch(&mut list, &id); }
            }
        }
        self.publish();
    }
    fn launch(self: &Arc<Self>, list: &mut List, id: &str) {
        let Some(j) = list.get_mut(id) else { return };
        if std::fs::OpenOptions::new().write(true).create_new(true).open(j.dir.join(CLAIM)).is_err() {
            // started by another server on this folder
            if let Some(mut n) = read(&j.dir) { n.dir = j.dir.clone(); *j = n; }
            return;
        }
        j.started = now();
        match run(j) {
            Ok(mut child) => {
                j.pid = child.id();
                j.birth = birth(j.pid).unwrap_or(0);
                j.state = "running".into();
                let _ = std::fs::write(j.dir.join(".owned"), "");
                save(j);
                let (me, key) = (self.clone(), id.to_string());
                std::thread::spawn(move || {
                    let st = child.wait().ok();
                    if let Some(j) = me.list.lock().unwrap().get_mut(&key) {
                        j.code = st.and_then(sys::code);
                        if j.state != "stopped" { j.state = if j.code == Some(0) { "done" } else { "failed" }.into(); }
                        j.ended = Some(now());
                        let _ = std::fs::remove_file(j.dir.join(".owned"));
                        save(j);
                    }
                    me.pump();
                });
            }
            Err(e) => {
                j.state = "failed".into();
                j.ended = Some(now());
                j.log = None;
                let _ = std::fs::write(j.dir.join(LOG), format!("The job could not be started: {e}\n"));
                save(j);
            }
        }
    }
}

/// Another job runs in the user's folder this one needs.
fn occupied(list: &List, j: &Job) -> bool { j.work.is_some() && list.values().any(|o| o.state == "running" && o.work == j.work) }

/// Start the process of a job; its script waits in the job's own folder.
fn run(j: &mut Job) -> std::io::Result<std::process::Child> {
    if let Some(w) = &j.work {
        let code = std::fs::read(j.dir.join(&j.script))?;
        // a script of the same name but with other settings is kept
        if std::fs::read(w.join(&j.script)).is_ok_and(|old| old != code) { j.script = format!("{}_{}.py", j.script.trim_end_matches(".py"), chrono::Local::now().format("%Y%m%d_%H%M%S")); }
        std::fs::write(w.join(&j.script), &code)?;
        j.log = Some(w.join(format!("{}.log", j.id)));
    }
    let python = PathBuf::from(&j.python);
    let out = std::fs::File::create(j.log())?;
    let mut cmd = Command::new(&python);
    cmd.arg("-u").arg(&j.script).current_dir(j.place()).stdin(Stdio::null())
        .stdout(out.try_clone()?).stderr(out)
        .env("MPLBACKEND", "Agg").env("PYTHONIOENCODING", "utf-8").env("PYTHONUTF8", "1").env_remove("MLIP_ONLINE_MODE");
    sys::detached(&mut cmd);
    with_env_path(&mut cmd, &python);
    cmd.spawn()
}
fn read(dir: &Path) -> Option<Job> { serde_json::from_str(&std::fs::read_to_string(dir.join(META)).ok()?).ok() }
fn save(j: &Job) { let _ = std::fs::write(j.dir.join(META), serde_json::to_string_pretty(j).unwrap()); }

pub fn routes() -> Router<Ctx> {
    Router::new()
        .route("/api/jobs", post(create))
        .route("/api/folder", get(folder).post(make_folder))
        .route("/api/jobs/limit", post(limit))
        .route("/api/jobs/clear", post(clear))
        .route("/api/jobs/{id}/stop", post(stop))
        .route("/api/jobs/{id}/start", post(start))
        .route("/api/jobs/{id}/remove", post(remove))
        .route("/api/jobs/{id}/log", get(log))
        .route("/api/jobs/{id}/files", get(files))
        .route("/api/jobs/{id}/file", get(file))
}

fn allowed(app: &App) -> Result<(), Fail> {
    if app.args.online { Err((StatusCode::FORBIDDEN, "running scripts is disabled in the online version".into())) } else { Ok(()) }
}

/// A folder as typed or pasted: `~`, quotes and Windows paths (WSL) are understood.
fn typed(p: &str) -> PathBuf {
    let p = p.trim().trim_matches(['"', '\'']).trim();
    let home = sys::home;
    if cfg!(windows) { return if p.is_empty() || p == "~" { home() } else if let Some(r) = p.strip_prefix("~/").or(p.strip_prefix("~\\")) { home().join(r) } else { p.replace('/', "\\").into() }; }
    if p.is_empty() || p == "~" { return home(); }
    if let Some(r) = p.strip_prefix("~/") { return home().join(r); }
    let u = p.replace('\\', "/");
    let b = p.as_bytes();
    if b.len() > 2 && b[0].is_ascii_alphabetic() && b[1] == b':' && (b[2] == b'\\' || b[2] == b'/') {
        return format!("/mnt/{}/{}", (b[0] as char).to_ascii_lowercase(), &u[3..]).into();
    }
    if p.starts_with("\\\\wsl") { return format!("/{}", u.splitn(5, '/').nth(4).unwrap_or("")).into(); }
    p.into()
}
fn open_folder(p: &str) -> Result<PathBuf, Fail> {
    let d = typed(p);
    if !d.is_absolute() { return Err(fail(if cfg!(windows) { r"write the full path, for example C:\Users\me\structures" } else { "write the full path, for example /home/me/structures" })); }
    let d = sys::full(&d).map_err(|e| fail(format!("{}: {}", d.display(), if e.kind() == std::io::ErrorKind::NotFound { "this folder does not exist".into() } else { e.to_string() })))?;
    if d.is_dir() { Ok(d) } else { Err(fail(format!("{} is a file, not a folder", d.display()))) }
}
/// Not there yet, but a full path: the folder can be made.
fn missing(p: &str) -> Option<PathBuf> { Some(typed(p)).filter(|d| d.is_absolute() && !d.exists()) }
/// Structure files the script will find in its folder.
fn structures(d: &Path, code: &str) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(d).into_iter().flatten().flatten().filter(|e| e.path().is_file())
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with("POSCAR") || [".cif", ".vasp", ".poscar", ".xyz", ".extxyz"].iter().any(|x| n.ends_with(x))
            || [".lmp", ".data"].iter().any(|x| n.ends_with(x) && code.contains(&format!("\"*{x}\"")))
            || n.starts_with("CONTCAR") && code.contains("\"CONTCAR*\""))
        .collect();
    v.sort();
    v
}
/// Generated scripts may first write the loaded structures next to themselves.
/// In a folder of the user only the structures that are there count.
fn without_embedded(code: &str) -> String {
    let l: Vec<&str> = code.split('\n').collect();
    let (mut out, mut i) = (Vec::with_capacity(l.len()), 0);
    while i < l.len() {
        let t = |k: usize| l.get(i + k).map_or("", |x| x.trim_start());
        if t(0).starts_with("with open(") && t(0).ends_with("\"w\") as f:") && t(1).starts_with("f.write(") && t(2).starts_with("print(f\"✅ Created {") { i += 3; } else { out.push(l[i]); i += 1; }
    }
    out.join("\n")
}

/// Subfolders and structures of ?path=, for the folder dialog.
async fn folder(State(app): State<Ctx>, Query(q): Query<HashMap<String, String>>) -> Result<Json<Value>, Fail> {
    allowed(&app)?;
    let path = q.get("path").map_or("", String::as_str);
    if let Some(d) = missing(path) { return Ok(Json(json!({"path": d, "missing": true, "dirs": [], "structures": []}))); }
    let d = open_folder(path)?;
    let code = match q.get("media") { Some(m) if !m.is_empty() => String::from_utf8_lossy(&media_bytes(&app, m).await?).into_owned(), _ => String::new() };
    let mut dirs: Vec<String> = std::fs::read_dir(&d).map_err(|e| fail(format!("{}: {e}", d.display())))?.flatten()
        .filter(|e| e.path().is_dir()).map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| !n.starts_with('.')).collect();
    dirs.sort_by_key(|n| n.to_lowercase());
    Ok(Json(json!({"path": d, "parent": d.parent(), "dirs": dirs, "structures": structures(&d, &code)})))
}

/// {"path"}: make a folder.
async fn make_folder(State(app): State<Ctx>, Json(m): Json<Value>) -> Result<(), Fail> {
    allowed(&app)?;
    if let Some(d) = missing(m["path"].as_str().unwrap_or("")) { std::fs::create_dir_all(&d).map_err(|e| fail(format!("{} could not be created: {e}", d.display())))?; }
    Ok(())
}

/// With "copy" the folder is made if needed and gets the loaded structures,
/// unless it has some already.
/// With "base" the job gets its own new folder in that one instead of in the jobs folder.
/// {"sid", "media": key, "file": "x.py", "name": "...", "folder" or "base": "/…" or absent}: queue a generated script.
async fn create(State(app): State<Ctx>, Json(m): Json<Value>) -> Result<Json<Value>, Fail> {
    allowed(&app)?;
    let script = safe_name(m["file"].as_str().unwrap_or("script.py"));
    if !script.ends_with(".py") { return Err(fail("only Python scripts can be run")); }
    let code = media_bytes(&app, m["media"].as_str().unwrap_or("")).await?;
    let label = m["name"].as_str().filter(|s| !s.trim().is_empty()).unwrap_or(script.trim_end_matches(".py")).to_string();
    let slug: String = label.chars().map(|c| if c.is_alphanumeric() || c == '-' { c } else { '_' }).take(40).collect();
    let base = match m["base"].as_str().filter(|b| !b.trim().is_empty()) {
        Some(b) => {
            if let Some(d) = missing(b) { std::fs::create_dir_all(&d).map_err(|e| fail(format!("{} could not be created: {e}", d.display())))?; }
            let d = open_folder(b)?;
            if sys::full(&app.jobs.root).is_ok_and(|r| r == d) { None } else if sys::writable(&d) { Some(d) }
            else { return Err(fail(format!("{} is write-protected, the results could not be saved", d.display()))); }
        }
        None => None,
    };
    let mut id = format!("{}_{slug}", chrono::Local::now().format("%Y%m%d_%H%M%S"));
    while app.jobs.root.join(&id).exists() || base.as_ref().is_some_and(|b| b.join(&id).exists()) { id.push('b'); }
    let copy = flag_of(&m, "copy") || base.is_some();
    if let (true, Some(d)) = (copy, m["folder"].as_str().and_then(missing)) { std::fs::create_dir_all(&d).map_err(|e| fail(format!("{} could not be created: {e}", d.display())))?; }
    let work = match (&base, m["folder"].as_str()) {
        (Some(b), _) => { let d = b.join(&id); std::fs::create_dir(&d).map_err(|e| fail(format!("{} could not be created: {e}", d.display())))?; Some(d) }
        (_, Some(f)) => Some(open_folder(f)?),
        _ => None,
    };
    let mut code = code.to_vec();
    if let Some(w) = &work {
        let text = String::from_utf8_lossy(&code).into_owned();
        if !sys::writable(w) { return Err(fail(format!("{} is write-protected, the results could not be saved", w.display()))); }
        if copy && structures(w, &text).is_empty() {
            app.worker.export(m["sid"].as_str().unwrap_or(""), w).await.map_err(|e| fail(format!("structures could not be written: {e}")))?;
        }
        if structures(w, &text).is_empty() { if base.is_some() { let _ = std::fs::remove_dir(w); } return Err(fail(format!("no structure files in {}", w.display()))); }
        code = without_embedded(&text).into_bytes();
    }
    let dir = app.jobs.root.join(&id);
    std::fs::create_dir_all(&dir).map_err(fail)?;
    std::fs::write(dir.join(&script), &code).map_err(fail)?;
    let structures = match &work {
        Some(w) => json!(structures(w, &String::from_utf8_lossy(&code))),
        // the script writes the loaded structures itself; a second copy would be calculated too
        None if { let t = String::from_utf8_lossy(&code); without_embedded(&t) != t } => json!([]),
        None => match app.worker.export(m["sid"].as_str().unwrap_or(""), &dir).await {
            Ok(v) => json!(v),
            Err(e) => { let _ = std::fs::remove_dir_all(&dir); return Err(fail(format!("structures could not be written: {e}"))); }
        },
    };
    let job = Job { id: id.clone(), name: label, script, python: app.worker.python().display().to_string(), dir, pid: 0, birth: 0, started: 0, ended: None,
                    state: "queued".into(), code: None, work, log: None, queued: chrono::Local::now().timestamp_millis() };
    save(&job);
    app.jobs.list.lock().unwrap().insert(id.clone(), job);
    app.jobs.pump();
    Ok(Json(json!({"id": id, "structures": structures})))
}

/// {"limit": n}: how many jobs may run at once.
async fn limit(State(app): State<Ctx>, Json(m): Json<Value>) -> Result<(), Fail> {
    allowed(&app)?;
    let n = (m["limit"].as_u64().ok_or_else(|| fail("bad number"))? as usize).clamp(1, MOST);
    app.jobs.limit.store(n, Ordering::Relaxed);
    std::fs::create_dir_all(&app.jobs.root).and_then(|_| std::fs::write(app.jobs.root.join(LIMIT), n.to_string())).map_err(fail)?;
    app.jobs.pump();
    Ok(())
}

/// Start a waiting job now, whatever the limit.
async fn start(State(app): State<Ctx>, UrlPath(id): UrlPath<String>) -> Result<(), Fail> {
    allowed(&app)?;
    {
        let mut list = app.jobs.list.lock().unwrap();
        let Some(j) = list.get(&id).filter(|j| j.state == "queued") else { return Err(fail("the job is not waiting any more")) };
        if occupied(&list, j) { return Err(fail("another job is running in the same folder; this one starts after it")); }
        app.jobs.launch(&mut list, &id);
    }
    app.jobs.publish();
    Ok(())
}

/// {"ids": [...], "files": bool}: take ended jobs off the list. Results in the
/// jobs folder are deleted only with "files"; those in a user's folder never.
async fn clear(State(app): State<Ctx>, Json(m): Json<Value>) -> Result<(), Fail> {
    allowed(&app)?;
    let mut wrong = None;
    {
        let mut list = app.jobs.list.lock().unwrap();
        for id in m["ids"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            let Some(j) = list.get(id).filter(|j| j.state != "running" && j.state != "queued") else { continue };
            // with its own folder elsewhere, only a copy of the script is left here
            let r = if flag_of(&m, "files") || j.work.is_some() { std::fs::remove_dir_all(&j.dir) } else { std::fs::remove_file(j.dir.join(META)) };
            match r {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => wrong = Some(format!("{}: {e}", j.dir.display())),
                _ => { list.remove(id); }
            }
        }
    }
    app.jobs.publish();
    wrong.map_or(Ok(()), |e| Err(fail(e)))
}

fn flag_of(m: &Value, k: &str) -> bool { m[k].as_bool().unwrap_or(false) }

/// Take a waiting job out of the queue. Its folder holds only our copies.
async fn remove(State(app): State<Ctx>, UrlPath(id): UrlPath<String>) -> Result<(), Fail> {
    allowed(&app)?;
    {
        let mut list = app.jobs.list.lock().unwrap();
        let Some(j) = list.get(&id).filter(|j| j.state == "queued") else { return Err(fail("the job is not waiting any more")) };
        std::fs::remove_dir_all(&j.dir).map_err(fail)?;
        list.remove(&id);
    }
    app.jobs.publish();
    Ok(())
}

async fn stop(State(app): State<Ctx>, UrlPath(id): UrlPath<String>) -> Result<(), Fail> {
    allowed(&app)?;
    let j = app.jobs.get(&id)?;
    if j.state != "running" || birth(j.pid) != Some(j.birth) { return Err(fail("the job is not running")); }
    if let Some(j) = app.jobs.list.lock().unwrap().get_mut(&id) { j.state = "stopped".into(); save(j); }
    app.jobs.publish();
    let pid = j.pid;
    tokio::task::spawn_blocking(move || sys::end(pid, false)).await.map_err(fail)?;
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_secs(8)).await;
        if birth(j.pid) == Some(j.birth) { sys::end(j.pid, true); }
    });
    Ok(())
}

/// New log text from byte `from`; the first request gets the last 256 kB.
async fn log(State(app): State<Ctx>, UrlPath(id): UrlPath<String>, Query(q): Query<HashMap<String, u64>>) -> Result<Json<Value>, Fail> {
    allowed(&app)?;
    let j = app.jobs.get(&id)?;
    if j.state == "queued" { return Ok(Json(json!({"text": "", "next": 0, "from": 0}))); }
    let mut f = std::fs::File::open(j.log()).map_err(fail)?;
    let len = f.metadata().map_err(fail)?.len();
    let tail = len.saturating_sub(256 << 10);
    let from = q.get("from").copied().filter(|&x| x <= len).unwrap_or(0).max(tail);
    f.seek(SeekFrom::Start(from)).map_err(fail)?;
    let mut buf = vec![];
    f.take(256 << 10).read_to_end(&mut buf).map_err(fail)?;
    // do not cut a multi-byte character in half
    let mut end = buf.len();
    if let Err(e) = std::str::from_utf8(&buf) { if e.error_len().is_none() { end = e.valid_up_to(); } }
    Ok(Json(json!({"text": String::from_utf8_lossy(&buf[..end]), "next": from + end as u64, "from": from})))
}

async fn files(State(app): State<Ctx>, UrlPath(id): UrlPath<String>) -> Result<Json<Value>, Fail> {
    allowed(&app)?;
    let j = app.jobs.get(&id)?;
    let mut out = vec![];
    let mut stack = if j.state == "queued" { vec![] } else { vec![j.place().to_path_buf()] };
    let mut visited = 0;
    while let Some(d) = stack.pop() {
        visited += 1;
        if visited > 3000 { break; }
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let (p, Ok(ft)) = (e.path(), e.file_type()) else { continue };
            if e.file_name().to_string_lossy().starts_with('.') { continue; }
            if ft.is_dir() { if stack.len() < 200 { stack.push(p); } }
            else if ft.is_file() && out.len() < 2000 {
                let Ok(m) = e.metadata() else { continue };
                let t = m.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
                // in the user's folder: only what was written since the job started
                if j.work.is_some() && (t as i64) < j.started - 2 { continue; }
                out.push(json!({"path": p.strip_prefix(j.place()).unwrap().to_string_lossy().replace(std::path::MAIN_SEPARATOR, "/"), "size": m.len(), "time": t}));
            }
        }
    }
    out.sort_by(|a, b| a["path"].as_str().cmp(&b["path"].as_str()));
    // the calculated structures, to group the files by
    let names: Vec<String> = structures(j.place(), "\"*.lmp\"\"*.data\"\"CONTCAR*\"").into_iter()
        .filter(|n| j.work.is_none() || !out.iter().any(|f| f["path"].as_str() == Some(n) && f["time"].as_i64() > Some(j.started))).collect();
    Ok(Json(json!({"dir": j.place(), "files": out, "structures": if j.state == "queued" { vec![] } else { names }})))
}

fn inside(dir: &Path, rel: &str) -> Result<PathBuf, Fail> {
    let r = Path::new(rel);
    if r.components().any(|c| !matches!(c, Component::Normal(_))) { return Err(fail("bad path")); }
    let (p, d) = (dir.join(r).canonicalize().map_err(fail)?, dir.canonicalize().map_err(fail)?);
    if p.starts_with(&d) && p.is_file() { Ok(p) } else { Err(fail("bad path")) }
}

async fn file(State(app): State<Ctx>, UrlPath(id): UrlPath<String>, Query(q): Query<HashMap<String, String>>) -> Result<Response, Fail> {
    allowed(&app)?;
    let j = app.jobs.get(&id)?;
    let p = inside(j.place(), q.get("path").map_or("", String::as_str))?;
    let body = tokio::fs::read(&p).await.map_err(fail)?;
    Ok(attachment(&p.file_name().unwrap().to_string_lossy(), body.into()))
}
