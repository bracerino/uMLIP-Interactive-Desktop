//! Installable Python environments, one per model family (envs/families.json).
//! `uv` next to the program downloads Python and the pinned packages of
//! envs/lock/; nothing has to be on the computer before.
//! GPUMD, which runs the NEP models, is compiled here by envs/gpumd/build.py.
use crate::{fail, sys, worker::GPUMD, Ctx, Fail};
use axum::{extract::State, http::StatusCode, routing::post, Json, Router};
use serde_json::{json, Value};
use std::{collections::{HashMap, VecDeque}, io::{BufRead, BufReader}, path::{Path, PathBuf}, process::{Command, Stdio}, sync::{Arc, Mutex}, time::{Duration, Instant}};
use tokio::sync::watch;

/// In an environment that is complete.
const DONE: &str = ".umlip-ready";
/// In the default folder: the folder the user chose instead.
const PLACE: &str = "location.txt";

#[derive(Default)]
struct Now { queue: VecDeque<(String, String)>, at: Option<At>, errors: HashMap<String, String> }
struct At { id: String, step: String, log: VecDeque<String>, since: Instant, free: u64, need: f64, pid: u32, stop: bool, part: f64 }

pub struct Setup { build: PathBuf, base: PathBuf, dir: Mutex<PathBuf>, lists: PathBuf, uv: Option<PathBuf>, fams: Vec<Value>, now: Mutex<Now>, tx: watch::Sender<String> }

pub fn ready(python: &Path) -> bool { python.ancestors().nth(2).is_some_and(|e| e.join(DONE).exists()) }
const GPUMD_EXE: &str = if cfg!(windows) { "gpumd.exe" } else { "gpumd" };
fn system() -> &'static str { if cfg!(windows) { "windows" } else { "linux" } }

impl Setup {
    pub fn new(root: &Path, base: PathBuf) -> Arc<Self> {
        let dir = std::fs::read_to_string(base.join(PLACE)).ok().map(|t| PathBuf::from(t.trim())).filter(|p| p.is_absolute()).unwrap_or(base.clone());
        let name = if cfg!(windows) { "uv.exe" } else { "uv" };
        let uv = [root.join(name), root.join("tools").join(name)].into_iter().chain(std::env::var_os("PATH").iter().flat_map(std::env::split_paths).map(|d| d.join(name))).find(|p| p.is_file());
        let fams = std::fs::read_to_string(root.join("envs/families.json")).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        *GPUMD.lock().unwrap() = Some(dir.join("gpumd"));
        Arc::new(Setup { build: root.join("envs/gpumd/build.py"), base, dir: Mutex::new(dir), lists: root.join("envs/lock"), uv, fams, now: Default::default(), tx: watch::channel(String::new()).0 })
    }
    pub fn busy(&self) -> bool { let n = self.now.lock().unwrap(); n.at.is_some() || !n.queue.is_empty() }
    pub fn envs(&self) -> PathBuf { self.dir.lock().unwrap().join("envs") }
    pub fn subscribe(&self) -> watch::Receiver<String> { let mut r = self.tx.subscribe(); r.mark_changed(); r }
    fn env(&self, f: &Value) -> PathBuf { self.envs().join(f["env"].as_str().unwrap_or("_")) }
    fn gpumd(&self) -> PathBuf { self.dir.lock().unwrap().join("gpumd") }
    fn fam(&self, id: &str) -> Option<&Value> { self.fams.iter().find(|f| f["id"] == id) }
    fn list(&self, id: &str, kind: &str) -> Option<PathBuf> {
        // one list for both kinds when there is no difference
        [kind, "cpu"].iter().map(|k| self.lists.join(format!("{id}-{}-{k}.txt", system()))).find(|p| p.exists())
    }

    pub fn publish(&self, app: &Ctx) {
        let (n, dir) = (self.now.lock().unwrap(), self.dir.lock().unwrap().clone());
        let free = free(&dir);
        // one the user has compiled and put on the PATH
        let own = std::env::var_os("PATH").iter().flat_map(std::env::split_paths).map(|d| d.join(GPUMD_EXE)).find(|p| p.is_file());
        let fams: Vec<Value> = self.fams.iter().map(|f| {
            let id = f["id"].as_str().unwrap_or("");
            let env = self.env(f);
            let lists = |k: &str| self.lists.join(format!("{id}-{}-{k}.txt", system())).exists();
            let state = if n.at.as_ref().is_some_and(|a| a.id == id) { "installing" } else if n.queue.iter().any(|q| q.0 == id) { "waiting" }
                else if env.join(DONE).exists() { "ready" } else if !lists("gpu") && !lists("cpu") { "unavailable" } else if n.errors.contains_key(id) { "failed" } else { "" };
            let gb = |k: &str| f["gb"][format!("{}-{k}", system())].clone();
            let gpumd = if id == "nep" && self.build.exists() {
                let state = if n.at.as_ref().is_some_and(|a| a.id == "gpumd") { "installing" } else if n.queue.iter().any(|q| q.0 == "gpumd") { "waiting" }
                    else if dir.join("gpumd").join(GPUMD_EXE).exists() { "ready" } else if n.errors.contains_key("gpumd") { "failed" } else { "" };
                json!({"state": state, "error": n.errors.get("gpumd"), "own": own})
            } else { Value::Null };
            json!({"gpumd": gpumd, "id": id, "name": f["name"], "about": f["about"], "state": state, "error": n.errors.get(id), "kind": std::fs::read_to_string(env.join(DONE)).ok(),
                   "gpu": lists("gpu"), "cpu": lists("cpu"), "gb": {"gpu": gb("gpu"), "cpu": gb("cpu")}})
        }).collect();
        let at = n.at.as_ref().map(|a| {
            let got = a.free.saturating_sub(free) as f64 / 1e9;
            json!({"id": a.id, "step": a.step, "log": a.log, "seconds": a.since.elapsed().as_secs(),
                   // how full the disk has become, against the usual size: an estimate
                   "part": if a.part > 0.0 { a.part } else if a.need > 0.0 { (got / a.need).min(0.93) } else { 0.0 }})
        });
        let any = fams.iter().any(|f| f["state"] == "ready");
        self.tx.send_replace(json!({"op": "envs", "families": fams, "at": at, "free": free as f64 / 1e9, "dir": dir, "fixed": any || n.at.is_some(),
            "possible": self.uv.is_some() && !self.fams.is_empty(), "envs": app.worker.envs(), "python": app.worker.python()}).to_string());
    }

    fn say(&self, app: &Ctx, f: impl FnOnce(&mut At)) { if let Some(a) = self.now.lock().unwrap().at.as_mut() { f(a); } self.publish(app); }

    /// Install what waits, one after the other.
    fn work(self: Arc<Self>, app: Ctx) {
        std::thread::spawn(move || loop {
            let (id, kind) = {
                let mut n = self.now.lock().unwrap();
                let Some((id, kind)) = n.queue.pop_front() else { break };
                let f = self.fam(&id).cloned().unwrap_or_default();
                n.errors.remove(&id);
                n.at = Some(At { id: id.clone(), step: "Starting".into(), log: Default::default(), since: Instant::now(), free: free(&self.dir.lock().unwrap()),
                                 need: f["gb"][format!("{}-{kind}", system())].as_f64().unwrap_or(0.0), pid: 0, stop: false, part: 0.0 });
                (id, kind)
            };
            self.publish(&app);
            let r = if id == "gpumd" { self.compile(&app) } else { self.install(&app, &id, &kind) };
            {
                let mut n = self.now.lock().unwrap();
                let a = n.at.take();
                if let Err(e) = r { if !a.is_some_and(|a| a.stop) { eprintln!("{id}: {e}"); n.errors.insert(id.clone(), e); } }
            }
            app.refresh_envs();
            self.publish(&app);
        });
    }

    /// Compile GPUMD with the Python of the NEP environment.
    fn compile(&self, app: &Ctx) -> Result<(), String> {
        let env = self.env(self.fam("nep").ok_or("unknown")?);
        if !env.join(DONE).exists() { return Err("the NEP environment has to be installed first".into()); }
        let (py, to) = (sys::python_of(&env), self.gpumd());
        let mut c = Command::new(&py);
        c.arg("-u").arg(&self.build).arg(&to).env("PYTHONUTF8", "1").env("PYTHONDONTWRITEBYTECODE", "1").current_dir(self.dir.lock().unwrap().clone());
        let r = self.run(app, c);
        // stopped in the middle: the downloaded tools stay behind
        for _ in 0..10 { if !to.join("b").exists() || std::fs::remove_dir_all(to.join("b")).is_ok() { break; } std::thread::sleep(Duration::from_millis(700)); }
        r
    }

    fn install(&self, app: &Ctx, id: &str, kind: &str) -> Result<(), String> {
        let f = self.fam(id).ok_or("unknown")?;
        let list = self.list(id, kind).ok_or("not available on this system")?;
        let (env, dir) = (self.env(f), self.dir.lock().unwrap().clone());
        std::fs::create_dir_all(dir.join("envs")).map_err(|e| format!("{}: {e}", dir.display()))?;
        let text = std::fs::read_to_string(&list).map_err(|e| e.to_string())?;
        let backend = text.lines().next().and_then(|l| l.strip_prefix("# torch-backend: ")).unwrap_or("cpu").to_string();
        self.say(app, |a| a.step = "Preparing Python 3.12".into());
        // only ours: a folder somebody made here by hand is not replaced
        if env.exists() && !env.join("pyvenv.cfg").exists() { return Err(format!("{} exists already and is not a Python environment", env.display())); }
        let _ = std::fs::remove_file(env.join(DONE));
        self.uv(app, &dir, &["venv", "--clear", "--python", "3.12"], &[&env])?;
        self.say(app, |a| a.step = "Downloading and installing the packages".into());
        let py = sys::python_of(&env);
        self.uv(app, &dir, &["pip", "install", "--torch-backend", &backend, "--python"], &[&py, Path::new("-r"), &list])?;
        #[cfg(windows)]
        runtime(&env);
        #[cfg(windows)]
        if f["windows_fcntl"] == true { stand_in_fcntl(&env); }
        self.say(app, |a| { a.step = "Checking".into(); a.part = 0.96; });
        let mods = f["check"].as_str().unwrap_or("ase");
        let mut c = Command::new(&py);
        c.args(["-c", "import importlib,sys\nfor m in sys.argv[1].split(): importlib.import_module(m)\nprint('All packages load.')", mods]).env("PYTHONUTF8", "1").current_dir(&dir);
        crate::worker::with_env_path(&mut c, &py);
        self.run(app, c).map_err(|e| format!("The packages were installed but do not load: {e}"))?;
        std::fs::write(env.join(DONE), kind).map_err(|e| e.to_string())
    }

    fn uv(&self, app: &Ctx, dir: &Path, args: &[&str], paths: &[&Path]) -> Result<(), String> {
        let mut c = self.command(dir);
        c.args(args).args(paths);
        self.run(app, c)
    }
    fn command(&self, dir: &Path) -> Command {
        let mut c = Command::new(self.uv.clone().unwrap_or("uv".into()));
        for (k, v) in [("UV_CACHE_DIR", "cache"), ("UV_PYTHON_INSTALL_DIR", "python")] { c.env(k, dir.join(v)); }
        for (k, v) in [("UV_PYTHON_PREFERENCE", "only-managed"), ("UV_NO_CONFIG", "1"), ("UV_PYTHON_INSTALL_BIN", "0"), ("UV_PYTHON_INSTALL_REGISTRY", "0"), ("UV_HTTP_TIMEOUT", "300"), ("NO_COLOR", "1"), ("UV_NO_PROGRESS", "1"), ("PYTHONUTF8", "1")] { c.env(k, v); }
        c.env_remove("VIRTUAL_ENV").env_remove("PYTHONHOME").env_remove("PYTHONPATH").current_dir(dir);
        c
    }

    /// Run a step; its output is shown on the page. The error is its last lines.
    fn run(&self, app: &Ctx, mut c: Command) -> Result<(), String> {
        sys::detached(&mut c).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
        let mut child = {
            let mut n = self.now.lock().unwrap();
            let a = n.at.as_mut().ok_or("stopped")?;
            if a.stop { return Err("stopped".into()); }
            let child = c.spawn().map_err(|e| format!("{}: {e}", c.get_program().to_string_lossy()))?;
            a.pid = child.id();
            child
        };
        let err = BufReader::new(child.stderr.take().unwrap());
        let mut tail: VecDeque<String> = VecDeque::new();
        for l in err.split(b'\n').map_while(Result::ok) {
            let l = String::from_utf8_lossy(&l).trim_end().to_string();
            if l.trim().is_empty() { continue; }
            if let Some(t) = l.strip_prefix("@step ") { self.say(app, |a| a.step = t.into()); continue; }
            if let Some(x) = l.strip_prefix("@part ") { let x = x.parse().unwrap_or(0.0); self.say(app, |a| a.part = x); continue; }
            tail.push_back(l.clone());
            if tail.len() > 12 { tail.pop_front(); }
            self.say(app, |a| { a.log.push_back(l); if a.log.len() > 300 { a.log.pop_front(); } });
        }
        let st = child.wait().map_err(|e| e.to_string())?;
        if let Some(a) = self.now.lock().unwrap().at.as_mut() { a.pid = 0; }
        if st.success() { Ok(()) } else { Err(Vec::from(tail).join("\n")) }
    }

    /// The program ends: so does a running installation; it can be started again.
    pub fn halt(&self) { let mut n = self.now.lock().unwrap(); n.queue.clear(); if let Some(a) = n.at.as_mut() { a.stop = true; if a.pid != 0 { sys::end(a.pid, true); } } }

    /// Progress and free space, while something is going on.
    pub fn watch(self: &Arc<Self>, app: Ctx) {
        let me = self.clone();
        me.publish(&app);
        std::thread::spawn(move || loop { std::thread::sleep(Duration::from_secs(2)); if me.now.lock().unwrap().at.is_some() { me.publish(&app); } });
    }
}

/// PyTorch and others need Microsoft's C++ runtime, which a fresh Windows does
/// not have. The package `msvc-runtime` brings it; next to python.exe all find it.
#[cfg(windows)]
fn runtime(env: &Path) {
    let cfg = std::fs::read_to_string(env.join("pyvenv.cfg")).unwrap_or_default();
    let Some(home) = cfg.lines().find_map(|l| l.strip_prefix("home = ")).map(|h| PathBuf::from(h.trim())) else { return };
    for e in std::fs::read_dir(env.join("Scripts")).into_iter().flatten().flatten() {
        let n = e.file_name().to_string_lossy().to_lowercase();
        if n.ends_with(".dll") && ["msvcp140", "vcomp140", "concrt140", "vcruntime140"].iter().any(|p| n.starts_with(p)) && !home.join(&n).exists() { let _ = std::fs::copy(e.path(), home.join(&n)); }
    }
}

/// SevenNet imports the Unix-only `fcntl` unconditionally, but uses it only to lock files while
/// precompiling its optional LunaTP kernels: a module with harmless locks lets it run on Windows.
#[cfg_attr(not(windows), allow(dead_code))]
fn stand_in_fcntl(env: &Path) {
    let _ = std::fs::write(env.join("Lib/site-packages/fcntl.py"), "\"\"\"Stand-in for the Unix-only fcntl module on Windows (put here by uMLIP-Interactive).\n\nSevenNet imports fcntl but uses it only to lock files while precompiling its optional\nLunaTP kernels, which are not used on Windows.\"\"\"\nLOCK_SH, LOCK_EX, LOCK_NB, LOCK_UN = 1, 2, 4, 8\n\n\ndef flock(fd, operation):\n    return None\n\n\ndef lockf(fd, cmd, len=0, start=0, whence=0):\n    return None\n");
}

fn free(dir: &Path) -> u64 {
    let Some(d) = dir.ancestors().find_map(|p| sys::full(p).ok()) else { return 0 };
    let disks = sysinfo::Disks::new_with_refreshed_list_specifics(sysinfo::DiskRefreshKind::nothing().with_storage());
    disks.iter().filter(|x| d.starts_with(x.mount_point())).max_by_key(|x| x.mount_point().as_os_str().len()).map_or(0, |x| x.available_space())
}

pub fn routes() -> Router<Ctx> {
    Router::new().route("/api/envs/install", post(install)).route("/api/envs/cancel", post(cancel)).route("/api/envs/remove", post(remove))
}
fn allowed(app: &Ctx) -> Result<(), Fail> { if app.args.online { Err((StatusCode::FORBIDDEN, "not in the online version".into())) } else { Ok(()) } }

/// "gpumd": also compile GPUMD for NEP; "licences": those of its tools are accepted.
/// {"ids": [...], "kind": "gpu"|"cpu", "dir": folder, only before the first one}
async fn install(State(app): State<Ctx>, Json(m): Json<Value>) -> Result<(), Fail> {
    allowed(&app)?;
    let s = &app.setup;
    if s.uv.is_none() { return Err(fail("the installer program `uv` is missing next to this program")); }
    let kind = if m["kind"] == "gpu" { "gpu" } else { "cpu" };
    let ids: Vec<String> = m["ids"].as_array().into_iter().flatten().filter_map(Value::as_str).filter(|i| s.fam(i).is_some() && s.list(i, kind).is_some()).map(String::from).collect();
    let gpumd = m["gpumd"] == true;
    if gpumd && m["licences"] != true { return Err(fail("the licence terms of the compiler and of CUDA have to be accepted")); }
    if ids.is_empty() && !gpumd { return Err(fail("nothing to install")); }
    let idle = s.now.lock().unwrap().at.is_none();
    if let Some(d) = m["dir"].as_str().map(str::trim).filter(|d| !d.is_empty() && idle && Path::new(d) != s.dir.lock().unwrap().as_path()) {
        let d = PathBuf::from(d);
        if s.fams.iter().any(|f| s.env(f).join(DONE).exists()) { return Err(fail("the folder cannot be changed any more: environments are installed already")); }
        if !d.is_absolute() { return Err(fail("write the full path of the folder")); }
        std::fs::create_dir_all(&d).map_err(|e| fail(format!("{}: {e}", d.display())))?;
        if !sys::writable(&d) { return Err(fail(format!("{} is write-protected", d.display()))); }
        std::fs::create_dir_all(&s.base).and_then(|_| std::fs::write(s.base.join(PLACE), d.display().to_string())).map_err(fail)?;
        *GPUMD.lock().unwrap() = Some(d.join("gpumd"));
        *s.dir.lock().unwrap() = d;
    }
    {
        let mut n = s.now.lock().unwrap();
        for i in ids { if n.at.as_ref().is_none_or(|a| a.id != i) && !n.queue.iter().any(|q| q.0 == i) && !s.env(s.fam(&i).unwrap()).join(DONE).exists() { n.errors.remove(&i); n.queue.push_back((i, kind.into())); } }
        // after the environment whose Python it uses
        if gpumd && n.at.as_ref().is_none_or(|a| a.id != "gpumd") && !n.queue.iter().any(|q| q.0 == "gpumd") { n.errors.remove("gpumd"); n.queue.push_back(("gpumd".into(), "gpu".into())); }
    }
    if idle { s.clone().work(app.clone()); }
    s.publish(&app);
    Ok(())
}

/// {"id"}: stop this installation, or take it out of the queue.
async fn cancel(State(app): State<Ctx>, Json(m): Json<Value>) -> Result<(), Fail> {
    allowed(&app)?;
    let pid = {
        let mut n = app.setup.now.lock().unwrap();
        n.queue.retain(|q| m["id"] != q.0.as_str() && !(m["id"] == "nep" && q.0 == "gpumd"));
        n.at.as_mut().filter(|a| m["id"] == a.id.as_str()).map_or(0, |a| { a.stop = true; a.pid })
    };
    if pid != 0 { tokio::task::spawn_blocking(move || sys::end(pid, true)).await.map_err(fail)?; }
    app.setup.publish(&app);
    Ok(())
}

/// {"id"}: delete an environment made here.
async fn remove(State(app): State<Ctx>, Json(m): Json<Value>) -> Result<(), Fail> {
    allowed(&app)?;
    let s = app.setup.clone();
    let f = s.fam(m["id"].as_str().unwrap_or("")).cloned().ok_or_else(|| fail("unknown"))?;
    let env = s.env(&f);
    if !env.join(DONE).exists() { return Err(fail("not installed here")); }
    if s.now.lock().unwrap().at.is_some() { return Err(fail("wait until the installation has ended")); }
    let py = sys::python_of(&env);
    if app.jobs.uses(&py) { return Err(fail("a job is using this environment")); }
    let _ = std::fs::remove_file(env.join(DONE));
    app.refresh_envs();
    if app.worker.python() == py { app.worker.restart_with(app.worker.envs().first().cloned().unwrap_or_default()); }
    let a = app.clone();
    tokio::task::spawn_blocking(move || {
        // Windows keeps the files of a program for a moment after its end
        let mut r = Ok(());
        for _ in 0..10 { r = std::fs::remove_dir_all(&env); if r.is_ok() { break; } std::thread::sleep(Duration::from_millis(700)); }
        if f["id"] == "nep" { let _ = std::fs::remove_dir_all(s.gpumd()); }
        // the kept downloads hold the same files; without this no space is freed
        let dir = s.dir.lock().unwrap().clone();
        let _ = sys::quiet(s.command(&dir).args(["cache", "clean"])).stdout(Stdio::null()).stderr(Stdio::null()).status();
        s.publish(&a);
        r.map_err(|e| fail(format!("{}: {e}", env.display())))
    }).await.map_err(fail)?
}
