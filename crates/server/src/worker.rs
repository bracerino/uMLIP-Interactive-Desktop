//! The persistent Python process and the browser sessions attached to it.
use crate::Ctx;
use serde::Deserialize;
use serde_json::{json, value::RawValue, Value};
use std::{
    collections::{HashMap, HashSet}, io::Write, path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, Stdio}, sync::{atomic::{AtomicU64, Ordering::Relaxed}, Mutex}, time::Duration,
};
use tokio::sync::{mpsc, oneshot};

#[derive(Deserialize)]
struct Tree {
    sid: String,
    done: bool,
    ack: u64,
    ms: Option<f64>,
    running: bool,
    #[serde(default)]
    run: Option<Value>,
    /// A script to start now; reaches one browser once.
    #[serde(default)]
    auto: Option<Value>,
    main: Box<RawValue>,
    side: Box<RawValue>,
    refs: Option<HashSet<String>>,
    blobs: HashMap<String, Box<RawValue>>,
    toasts: Vec<String>,
}

struct Client { tx: mpsc::UnboundedSender<String>, sent: HashSet<String> }

#[derive(Default)]
struct Page {
    clients: HashMap<u64, Client>,
    /// Large element contents (scripts, tables, plots) by hash, sent once.
    blobs: HashMap<String, Box<RawValue>>,
    last: Option<Tree>,
}

struct Process { child: Child, stdin: ChildStdin }

pub struct Worker {
    envs: Mutex<Vec<PathBuf>>,
    python: Mutex<PathBuf>,
    root: PathBuf, workdir: PathBuf, media: PathBuf, online: bool,
    process: Mutex<Option<Process>>,
    pages: Mutex<HashMap<String, Page>>,
    exports: Mutex<HashMap<u64, oneshot::Sender<Value>>>,
    next: AtomicU64,
}

pub fn find_envs(dirs: &[PathBuf]) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = vec![];
    for d in dirs {
        let Ok(d) = crate::sys::full(d) else { continue };
        let mut here: Vec<PathBuf> = std::fs::read_dir(&d).into_iter().flatten().flatten()
            .filter(|e| { let n = e.file_name(); let n = n.to_string_lossy(); n.ends_with("_env") || n == ".venv" || n == "venv" })
            .map(|e| crate::sys::python_of(&e.path())).filter(|p| p.exists()).collect();
        here.sort();
        for p in here { if !out.contains(&p) { out.push(p); } }
    }
    out
}

impl Worker {
    pub fn new(python: PathBuf, mut envs: Vec<PathBuf>, root: PathBuf, workdir: PathBuf, media: PathBuf, online: bool) -> Self {
        if !python.as_os_str().is_empty() && !envs.contains(&python) { envs.insert(0, python.clone()); }
        Worker { envs: Mutex::new(envs), python: Mutex::new(python), root, workdir, media, online, process: Mutex::new(None),
                 pages: Default::default(), exports: Default::default(), next: AtomicU64::new(1) }
    }

    pub fn envs(&self) -> Vec<PathBuf> { self.envs.lock().unwrap().clone() }
    /// Environments were added or removed. The first one is taken into use at once.
    pub fn set_envs(&self, envs: Vec<PathBuf>) {
        let mut p = self.python.lock().unwrap();
        if p.as_os_str().is_empty() { if let Some(e) = envs.first() { *p = e.clone(); } }
        *self.envs.lock().unwrap() = envs;
    }

    pub fn python(&self) -> PathBuf { self.python.lock().unwrap().clone() }

    /// Keep one Python process alive; restart it when it dies.
    pub fn start(&self, app: Ctx) {
        std::thread::spawn(move || {
            let mut quick = 0;
            loop {
                // no environment yet: the page offers to install one
                if app.worker.python().as_os_str().is_empty() { std::thread::sleep(Duration::from_millis(300)); continue; }
                let t = std::time::Instant::now();
                let note = match app.worker.run() { Ok(()) => "The Python process ended and was restarted.".into(), Err(e) => format!("Python could not be started: {e}") };
                quick = if t.elapsed() < Duration::from_secs(5) { quick + 1 } else { 0 };
                app.worker.broadcast(&json!({"op": "restart", "note": note}).to_string());
                std::thread::sleep(Duration::from_secs((quick * 3).min(30)));
            }
        });
    }

    fn run(&self) -> std::io::Result<()> {
        let python = self.python();
        let mut cmd = Command::new(&python);
        cmd.arg(self.root.join("python/umlip_engine/worker.py"))
            .arg("--app").arg(self.root.join("python/app/app.py"))
            .arg("--workdir").arg(&self.workdir).arg("--media").arg(&self.media)
            .stdin(Stdio::piped()).stdout(Stdio::piped()).env("PYTHONUNBUFFERED", "1").env("PYTHONUTF8", "1");
        crate::sys::quiet(&mut cmd);
        with_env_path(&mut cmd, &python);
        if self.online { cmd.env("MLIP_ONLINE_MODE", "1"); }
        let mut child = cmd.spawn()?;
        let stdout = child.stdout.take().unwrap();
        let stdin = child.stdin.take().unwrap();
        *self.process.lock().unwrap() = Some(Process { child, stdin });
        // Pages that were open before a restart; a warm-up page otherwise, so
        // the slow imports are over before the browser asks.
        let mut open: Vec<String> = self.pages.lock().unwrap().keys().cloned().collect();
        if open.is_empty() { open.push("warmup".into()); }
        for sid in open { self.tell(&json!({"op": "open", "sid": sid})); }
        for line in std::io::BufRead::lines(std::io::BufReader::new(stdout)) {
            let Ok(line) = line else { break };
            if line.starts_with("{\"op\":\"tree\"") {
                match serde_json::from_str::<Tree>(&line) { Ok(t) => self.deliver(t), Err(e) => eprintln!("bad tree: {e}") }
                continue;
            }
            let Ok(m) = serde_json::from_str::<Value>(&line) else { continue };
            match m["op"].as_str() {
                Some("exported") => { if let Some(tx) = self.exports.lock().unwrap().remove(&m["id"].as_u64().unwrap_or(0)) { let _ = tx.send(m); } }
                Some("closed") => { self.pages.lock().unwrap().remove(m["sid"].as_str().unwrap_or("")); }
                _ => {}
            }
        }
        if let Some(mut p) = self.process.lock().unwrap().take() { let _ = p.child.kill(); let _ = p.child.wait(); }
        self.exports.lock().unwrap().clear();
        for p in self.pages.lock().unwrap().values_mut() { p.last = None; p.blobs.clear(); for c in p.clients.values_mut() { c.sent.clear(); } }
        Ok(())
    }

    pub fn kill(&self) { if let Some(p) = self.process.lock().unwrap().as_mut() { let _ = p.child.kill(); } }

    pub fn restart_with(&self, python: PathBuf) { *self.python.lock().unwrap() = python; self.kill(); }

    fn tell(&self, m: &Value) {
        if let Some(p) = self.process.lock().unwrap().as_mut() { let _ = writeln!(p.stdin, "{m}").and_then(|_| p.stdin.flush()); }
    }

    fn broadcast(&self, text: &str) {
        for c in self.pages.lock().unwrap().values().flat_map(|p| p.clients.values()) { let _ = c.tx.send(text.into()); }
    }

    fn deliver(&self, mut t: Tree) {
        if t.sid == "warmup" { return; }
        let mut pages = self.pages.lock().unwrap();
        let page = pages.entry(t.sid.clone()).or_default();
        page.blobs.extend(t.blobs.drain());
        if let Some(refs) = &t.refs { page.blobs.retain(|k, _| refs.contains(k)); }
        for c in page.clients.values_mut() { send(c, &page.blobs, &t); t.auto = None; }
        t.auto = None;
        t.toasts.clear();
        page.last = Some(t);
    }

    pub fn watched(&self) -> bool { self.pages.lock().unwrap().values().any(|p| !p.clients.is_empty()) }
    pub fn calculating(&self) -> bool { self.pages.lock().unwrap().values().any(|p| p.last.as_ref().is_some_and(|t| t.running)) }

    pub fn connect(&self, sid: &str) -> (u64, mpsc::UnboundedReceiver<String>) {
        let (tx, rx) = mpsc::unbounded_channel();
        let id = self.next.fetch_add(1, Relaxed);
        let mut pages = self.pages.lock().unwrap();
        let page = pages.entry(sid.into()).or_default();
        let mut c = Client { tx, sent: HashSet::new() };
        if let Some(t) = &page.last { send(&mut c, &page.blobs, t); }
        page.clients.insert(id, c);
        drop(pages);
        self.tell(&json!({"op": "open", "sid": sid}));
        (id, rx)
    }

    pub fn disconnect(&self, sid: &str, id: u64) {
        let mut pages = self.pages.lock().unwrap();
        let Some(p) = pages.get_mut(sid) else { return };
        p.clients.remove(&id);
        if p.clients.is_empty() { drop(pages); self.tell(&json!({"op": "idle", "sid": sid})); }
    }

    /// {"seq", "changes": {wid: value}, "click": wid} from the browser.
    pub fn event(&self, app: &Ctx, sid: &str, mut m: Value) {
        if let Some(changes) = m["changes"].as_object_mut() {
            for v in changes.values_mut().filter_map(Value::as_array_mut).flatten() {
                // uploaded files: the path is ours to say, never the browser's
                let Some(o) = v.as_object_mut() else { continue };
                let id = o.get("id").and_then(Value::as_str).unwrap_or("").to_string();
                if id.len() != 32 || !id.bytes().all(|b| b.is_ascii_hexdigit()) { o.clear(); continue; }
                o.insert("path".into(), json!(app.uploads.join(id)));
                let name = crate::safe_name(o.get("name").and_then(Value::as_str).unwrap_or(""));
                o.insert("name".into(), json!(name));
            }
        }
        self.tell(&json!({"op": "event", "sid": sid, "seq": m["seq"], "changes": m["changes"], "click": m["click"]}));
    }

    pub async fn export(&self, sid: &str, dir: &Path) -> Result<Vec<String>, String> {
        let (tx, rx) = oneshot::channel();
        let id = self.next.fetch_add(1, Relaxed);
        self.exports.lock().unwrap().insert(id, tx);
        self.tell(&json!({"op": "export", "sid": sid, "id": id, "dir": dir}));
        let m = tokio::time::timeout(Duration::from_secs(60), rx).await.map_err(|_| "timed out")?.map_err(|_| "Python restarted")?;
        if let Some(e) = m["error"].as_str() { return Err(e.into()); }
        Ok(m["files"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect())
    }
}

fn send(c: &mut Client, blobs: &HashMap<String, Box<RawValue>>, t: &Tree) {
    let fresh: HashMap<&String, &Box<RawValue>> = blobs.iter().filter(|(k, _)| !c.sent.contains(*k)).collect();
    let m = json!({"op": "tree", "done": t.done, "ack": t.ack, "ms": t.ms, "running": t.running, "run": t.run, "auto": t.auto, "toasts": t.toasts});
    let mut s = m.to_string();
    s.pop();
    s += &format!(",\"main\":{},\"side\":{},\"blobs\":{}}}", t.main, t.side, serde_json::to_string(&fresh).unwrap_or("{}".into()));
    let new: Vec<String> = fresh.into_keys().cloned().collect();
    c.sent.extend(new);
    if t.done { c.sent.retain(|k| blobs.contains_key(k)); }
    let _ = c.tx.send(s);
}

/// Folder of the GPUMD compiled here; on the PATH of everything that runs Python.
pub static GPUMD: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Activate the environment the way `source bin/activate` would.
pub fn with_env_path(cmd: &mut Command, python: &Path) {
    if let Some(bin) = python.parent().filter(|p| p.parent().is_some_and(|e| e.join("pyvenv.cfg").exists())) {
        let old = std::env::var_os("PATH").unwrap_or_default();
        let all = std::iter::once(bin.to_path_buf()).chain(GPUMD.lock().unwrap().clone()).chain(std::env::split_paths(&old));
        cmd.env("PATH", std::env::join_paths(all).unwrap_or(old)).env("VIRTUAL_ENV", bin.parent().unwrap()).env_remove("PYTHONHOME");
    }
}
