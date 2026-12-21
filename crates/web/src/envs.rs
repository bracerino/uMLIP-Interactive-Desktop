//! Page to install and remove the Python environments of the model families.
//! Shown by itself when there is none yet, later behind the button "Models".
use crate::dom::*;
use serde_json::{json, Value};
use std::{cell::RefCell, collections::HashSet};
use wasm_bindgen::{JsCast, JsValue};
use web_sys::{Element, HtmlInputElement};

#[derive(Default)]
struct State { last: Value, picked: HashSet<String>, kind: Option<String>, gpu: Option<String>, sig: String, with: bool, lic: bool, add: bool }
thread_local! { static ST: RefCell<State> = Default::default(); }

/// The folder name of an environment, from the path of its Python.
pub fn name(p: &str) -> String {
    let u = p.replace('\\', "/");
    u.trim_end_matches("/bin/python").trim_end_matches("/Scripts/python.exe").rsplit('/').next().unwrap_or(p).to_string()
}
/// Fill the list in the top bar.
pub fn list(v: &Value) {
    let Some(e) = id("env") else { return };
    let cur = s(v, "python");
    let h = v["envs"].as_array().into_iter().flatten().filter_map(Value::as_str).map(|p| format!("<option value=\"{0}\" title=\"{0}\" {1}>{2}</option>", esc(p), if p == cur { "selected" } else { "" }, esc(&name(p)))).collect::<String>();
    if attr(&e, "data-sig") != format!("{cur}|{h}") { e.set_inner_html(&h); let _ = e.set_attribute("data-cur", cur); let _ = e.set_attribute("data-sig", &format!("{cur}|{h}")); }
}

/// The name of the graphics card, from the meters.
pub fn gpu(n: Option<&str>) {
    let new = ST.with(|t| { let mut t = t.borrow_mut(); let c = t.gpu.as_deref() != n; if c { t.gpu = n.map(String::from); } c });
    if new { draw(); }
}

pub fn message(v: Value) {
    list(&v);
    let none = s(&v, "python").is_empty();
    // the last environment was removed: start over
    if none && id("boot").is_none() { let _ = win().location().reload(); return; }
    let chip = ST.with(|t| { let mut t = t.borrow_mut(); t.last = v; let l = &t.last; l["at"].as_object().map(|_| format!("Installing… {:.0}%", 100.0 * l["at"]["part"].as_f64().unwrap_or(0.0))) });
    if let Some(b) = id("envbtn") { let t = chip.unwrap_or("Models".into()); if b.text_content().as_deref() != Some(&t) { b.set_text_content(Some(&t)); } }
    if let Some(b) = id("boot") {
        let first = q(&b, ".envs").is_some();
        if none && !first { b.set_class_name("first"); b.set_inner_html("<div class=envs></div>"); ST.with(|t| t.borrow_mut().sig.clear()); }
        else if !none && first { b.set_class_name(""); b.set_inner_html("<i class=wheel></i><b>Loading the Python environment…</b><span>The first start after an installation can take a minute. Other installations go on meanwhile.</span>"); }
    }
    draw();
}

pub fn open() { crate::panels::overlay("Models and their environments", "<div class=envs></div>"); ST.with(|t| t.borrow_mut().sig.clear()); draw(); }

fn gb(x: f64) -> String { if x < 0.95 { format!("{:.1} GB", x.max(0.1)) } else { format!("{x:.0} GB") } }

fn draw() {
    let Some(e) = q(&body(), "#overlay .envs").or_else(|| q(&body(), "#boot .envs")) else { return };
    let h = ST.with(|t| {
        let t = t.borrow();
        let v = &t.last;
        let kind = t.kind.clone().unwrap_or(if t.gpu.is_some() { "gpu" } else { "cpu" }.into());
        let first = s(v, "python").is_empty();
        let mut h = String::new();
        if first { h += "<h2>Which models do you want to use?</h2>"; }
        if !flag(v, "possible") { return h + "<div class=\"n alert warning\">The installer program <code>uv</code> was not found, so environments cannot be installed from here. Environments made by hand are used when they are in this folder and their names end with <code>_env</code>.</div>"; }
        h += "<p>Each model family has its own Python environment. The tool downloads Python and all packages; nothing has to be installed before, and more can be added later.</p>";
        let card = t.gpu.as_ref().map_or("no NVIDIA card was found".into(), |g| esc(g));
        for (k, n, d) in [("gpu", "NVIDIA graphics card", format!("Fast. Larger download; {card}.")), ("cpu", "Processor only", "Works everywhere. Smaller download, slower calculations.".into())] {
            h += &format!("<label class=envkind><input type=radio name=envkind data-envkind={k} {}><span><b>{n}</b><small>{d}</small></span></label>", if kind == k { "checked" } else { "" });
        }
        h = format!("{h}<div class=envlist>");
        let (mut need, mut n, mut blocked) = (0.0, 0, false);
        for f in v["families"].as_array().into_iter().flatten() {
            let (i, st) = (s(f, "id"), s(f, "state"));
            let k = if flag(f, &kind) { kind.as_str() } else { "cpu" };
            let can = (flag(f, &kind) || flag(f, "cpu")) && matches!(st, "" | "failed");
            let size = f["gb"][k].as_f64().unwrap_or(0.0);
            let on = can && t.picked.contains(i);
            if on { need += size; n += 1; }
            let g = &f["gpumd"];
            let (gs, has) = (s(g, "state"), matches!(s(g, "state"), "ready" | "installing" | "waiting") || g["own"].is_string());
            let right = match st {
                "ready" if gs == "installing" || gs == "waiting" => format!("<b>{}</b><button type=button class=\"btn danger\" data-envstop=gpumd>Stop</button>", if gs == "waiting" { "GPUMD waits" } else { "Compiling GPUMD" }),
                "ready" if g.is_object() => format!("<b class=ok>✓ {}</b>{}<button type=button class=\"btn danger\" data-envdel=\"{i}\">Remove</button>", if has { "Installed with GPUMD" } else { "Installed for scripts" }, if has { "" } else { "<button type=button class=btn data-gpumdadd>Add GPUMD…</button>" }),
                "ready" => format!("<b class=ok>✓ Installed</b><button type=button class=\"btn danger\" data-envdel=\"{i}\">Remove</button>"),
                "installing" => format!("<b>Installing</b><button type=button class=\"btn danger\" data-envstop=\"{i}\">Stop</button>"),
                "waiting" => format!("<span>Waiting</span><button type=button class=btn data-envstop=\"{i}\">Cancel</button>"),
                "unavailable" => "<span>Linux only</span>".into(),
                _ if !can => "<span>Needs an NVIDIA card</span>".into(),
                _ if size > 0.0 => format!("<span>about {}</span>", gb(size)),
                _ => String::new(),
            };
            h += &format!("<div class=\"envrow {st}\"><label><input type=checkbox data-envpick=\"{i}\" {} {}><span><b>{}</b>{}</span></label><div>{right}</div></div>", if on { "checked" } else { "" }, if can { "" } else { "disabled" }, esc(s(f, "name")),
                if s(f, "about").is_empty() { String::new() } else { format!("<small>{}</small>", esc(s(f, "about"))) });
            let a = &v["at"];
            let ask = g.is_object() && !has && (on || st == "ready" && t.add);
            if ask {
                h += "<div class=envmore>";
                if on { for (k, n, d) in [(false, "For scripts only", "Set up calculations and generate their scripts."), (true, "With GPUMD, to run the calculations here", "Checks for a C++ compiler and the CUDA toolkit, downloads what is missing (up to 3 GB) and compiles GPUMD for your card. This takes 5 to 30 minutes and about 9 GB of disk space; afterwards the downloaded tools are deleted and 2 GB remain.")] {
                    h += &format!("<label><input type=radio name=gpumd data-gpumd=\"{k}\" {} {}><span><b>{n}</b><small>{d}</small></span></label>", if t.with == k { "checked" } else { "" }, if k && t.gpu.is_none() { "disabled" } else { "" });
                } } else { h += "<small>Checks for a C++ compiler and the CUDA toolkit, downloads what is missing (up to 3 GB) and compiles GPUMD for your card. This takes 5 to 30 minutes and about 9 GB of disk space; afterwards the downloaded tools are deleted and 2 GB remain.</small>"; }
                if t.gpu.is_none() { h += "<small>GPUMD needs an NVIDIA card, and none was found.</small>"; }
                else if t.with || !on { h += &format!("<label><input type=checkbox data-gpumdlic {}><span>I accept the licence terms of <a href=\"https://docs.nvidia.com/cuda/eula/index.html\" target=_blank rel=noopener>NVIDIA CUDA</a>{}</span></label>", if t.lic { "checked" } else { "" }, if body().class_list().contains("windows") { " and <a href=\"https://go.microsoft.com/fwlink/?LinkId=2179911\" target=_blank rel=noopener>Microsoft Visual Studio Build Tools</a>" } else { "" }); }
                if !on { h += &format!("<button type=button class=\"btn primary\" data-gpumdgo {}>Compile GPUMD</button>", if t.lic && t.gpu.is_some() { "" } else { "disabled" }); }
                h += "</div>";
            }
            if on && ask && t.with && t.gpu.is_some() { need += 9.0; blocked |= !t.lic; }
            if gs == "failed" && !(on && !t.with) { h += &format!("<div class=\"n alert error\"><b>GPUMD could not be installed.</b> The scripts still work.<pre>{}</pre></div>", esc(s(g, "error"))); }
            if st == "installing" || gs == "installing" {
                let sec = a["seconds"].as_u64().unwrap_or(0);
                let log: Vec<&str> = a["log"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
                h += &format!("<div class=envrun><div class=rbar><i style=\"width:{:.0}%\"></i></div><small>{} · {}:{:02}</small><details><summary>Details</summary><pre>{}</pre></details></div>", 100.0 * a["part"].as_f64().unwrap_or(0.0), esc(s(a, "step")), sec / 60, sec % 60, esc(&log.join("\n")));
            }
            if st == "failed" { h += &format!("<div class=\"n alert error\"><b>The installation failed.</b> Select it to try again.<pre>{}</pre></div>", esc(s(f, "error"))); }
        }
        let free = v["free"].as_f64().unwrap_or(0.0);
        h += "</div>";
        if !flag(v, "fixed") { h += &format!("<label class=envdir>Folder for the environments<input type=text id=envdir spellcheck=false value=\"{}\"></label>", esc(s(v, "dir"))); }
        else { h += &format!("<p><small>Folder: {}</small></p>", esc(s(v, "dir"))); }
        // packages are unpacked before they are put in place
        let tight = need * 1.3 + 2.0 > free && need > 0.0;
        if tight { h += &format!("<div class=\"n alert warning\">Only {} are free on this disk.</div>", gb(free)); }
        h + &format!("<div class=folderrow><button type=button class=\"btn primary\" data-envgo {}>{}</button><small>{} free on the disk</small></div>", if n > 0 && !blocked { "" } else { "disabled" }, if blocked { "Accept the licence terms first".into() } else if n > 0 && need > 0.0 { format!("Install ({})", gb(need)) } else if n > 0 { "Install".into() } else { "Select at least one".into() }, gb(free))
    });
    if ST.with(|t| { let mut t = t.borrow_mut(); let same = t.sig == h; if !same { t.sig = h.clone(); } same }) && e.child_element_count() > 0 { return; }
    // what the user is doing on the page is kept
    let typed = q(&e, "#envdir").map(|i| i.unchecked_into::<HtmlInputElement>().value());
    let open = q(&e, "details[open]").is_some();
    let at = doc().active_element().filter(|a| e.contains(Some(a))).and_then(|a| ["data-envpick", "data-envkind", "data-gpumd", "data-gpumdlic"].iter().find_map(|k| a.get_attribute(k).map(|v| format!("[{k}=\"{v}\"]"))).or((a.id() == "envdir").then(|| "#envdir".into())));
    e.set_inner_html(&h);
    if let (Some(v), Some(i)) = (typed, q(&e, "#envdir")) { i.unchecked_into::<HtmlInputElement>().set_value(&v); }
    if open { if let Some(d) = q(&e, "details") { let _ = d.set_attribute("open", ""); } }
    if let Some(p) = q(&e, "pre") { p.set_scroll_top(p.scroll_height()); }
    if let Some(a) = at.and_then(|a| q(&e, &a)) { let _ = a.focus(); }
}

/// A tick or the choice of the hardware. True when handled.
pub fn change(t: &Element) -> bool {
    if let Some(i) = t.get_attribute("data-envpick") { ST.with(|x| { let mut x = x.borrow_mut(); if !x.picked.remove(&i) { x.picked.insert(i); } }); }
    else if let Some(k) = t.get_attribute("data-envkind") { ST.with(|x| x.borrow_mut().kind = Some(k)); }
    else if let Some(k) = t.get_attribute("data-gpumd") { ST.with(|x| x.borrow_mut().with = k == "true"); }
    else if t.has_attribute("data-gpumdlic") { ST.with(|x| { let mut x = x.borrow_mut(); x.lic = !x.lic; }); }
    else { return t.id() == "envdir"; }
    draw();
    true
}

fn post(url: &str, v: Value) { fetch("POST", url, Some(JsValue::from_str(&v.to_string())), true, |_| {}, |e| toast(&format!("⚠️ {e}"))); }

pub fn click(t: &Element) -> bool {
    let has = |k: &str| closest(t, &format!("[{k}]"));
    if has("data-envgo").is_some() {
        let dir = id("envdir").map(|i| i.unchecked_into::<HtmlInputElement>().value());
        let v = ST.with(|x| {
            let mut x = x.borrow_mut();
            let kind = x.kind.clone().unwrap_or(if x.gpu.is_some() { "gpu" } else { "cpu" }.into());
            // in the order of the list
            let ids: Vec<String> = x.last["families"].as_array().into_iter().flatten().map(|f| s(f, "id").to_string()).filter(|i| x.picked.contains(i)).collect();
            x.picked.clear();
            let nep = x.last["families"].as_array().into_iter().flatten().find(|f| s(f, "id") == "nep").map(|f| f["gpumd"].clone()).unwrap_or_default();
            let gpumd = x.with && x.gpu.is_some() && s(&nep, "state") != "ready" && !nep["own"].is_string() && ids.iter().any(|i| i == "nep");
            json!({"ids": ids, "kind": kind, "dir": dir, "gpumd": gpumd, "licences": x.lic})
        });
        post("/api/envs/install", v);
    } else if has("data-gpumdadd").is_some() { ST.with(|x| { let mut x = x.borrow_mut(); x.add = !x.add; }); draw();
    } else if has("data-gpumdgo").is_some() {
        ST.with(|x| x.borrow_mut().add = false);
        post("/api/envs/install", json!({"ids": [], "kind": "gpu", "gpumd": true, "licences": true}));
    } else if let Some(b) = has("data-envstop") { post("/api/envs/cancel", json!({"id": attr(&b, "data-envstop")}));
    } else if let Some(b) = has("data-envdel") {
        if win().confirm_with_message("Delete this environment? Results and settings are kept; it can be installed again later.").unwrap_or(false) { b.set_text_content(Some("Removing…")); post("/api/envs/remove", json!({"id": attr(&b, "data-envdel")})); }
    } else { return false; }
    true
}
