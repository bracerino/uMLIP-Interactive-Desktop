//! Parts that live only in the browser and the Rust server: jobs drawer,
//! structure/trajectory viewer, data plots, settings search.
use crate::{dom::*, md, plot, viewer};
use serde_json::{json, Value};
use std::{cell::RefCell, collections::HashMap};
use wasm_bindgen::{JsCast, JsValue};
use web_sys::Element;

#[derive(Default)]
struct Jobs { list: Vec<Value>, at: Option<String>, next: u64, text: String, tick: u32, sizes: HashMap<String, u64>, files_sig: String,
    /// Ticked jobs; what the list shows apart from the times; structure whose files are shown.
    picked: std::collections::HashSet<String>, list_sig: String, group: String }
thread_local! {
    static JOBS: RefCell<Jobs> = Default::default();
    static VIEW: RefCell<Vec<Handle>> = const { RefCell::new(vec![]) };
    /// Local text of uploaded structures by upload id.
    pub static TEXTS: RefCell<HashMap<String, (String, String)>> = Default::default();
}

// ---- viewer overlay -------------------------------------------------------
pub fn overlay(title: &str, html: &str) -> Element {
    close_overlay();
    let o = el("div", "overlay");
    o.set_id("overlay");
    o.set_inner_html(&format!("<div class=sheet role=dialog aria-modal=true aria-label=\"{0}\"><header><h3>{0}</h3><button type=button class=x data-close aria-label=Close>×</button></header><div class=sheetbody>{html}</div></div>", esc(title)));
    let _ = body().append_child(&o);
    if let Some(b) = q(&o, "[data-close]") { let _ = b.focus(); }
    o
}
pub fn close_overlay() -> bool {
    VIEW.with(|v| std::mem::take(&mut *v.borrow_mut()));
    id("overlay").map(|o| o.remove()).is_some()
}
const OPEN: &str = "<label class=drop><input type=file data-local hidden><b>Drop a file here</b> or <u>browse</u><br><small>CIF, POSCAR/CONTCAR, XYZ and extended-XYZ trajectories, LAMMPS data · tables (.csv, .txt, .dat, .out) and Plotly figures (.json) are plotted</small></label>";
pub fn open_viewer() { overlay("Structure, trajectory and data viewer", OPEN); }

pub fn show_text(name: &str, text: &str) {
    let low = name.to_ascii_lowercase();
    if low.ends_with(".json") {
        if let Some(fig) = serde_json::from_str::<Value>(text).ok().filter(|f| f["data"].is_array() && f["layout"].is_object()) {
            let o = overlay(name, "<div class=databox></div>");
            let b = q(&o, ".databox").unwrap();
            b.set_inner_html(&plot::html(&fig));
            let h = plot::mount_plot(&b, &fig).0;
            return VIEW.with(|w| *w.borrow_mut() = vec![h]);
        }
    }
    let table = [".csv", ".txt", ".dat", ".out", ".tsv", ".log"].iter().any(|e| low.ends_with(e));
    if !table || umlip_core::parse(name, text).is_ok() {
        match umlip_core::parse(name, text) {
            Ok(f) => return show_frames(name, f),
            Err(_) if numbers(text).is_some() => {}
            Err(_) if low.ends_with(".py") || low.ends_with(".json") || table => {}
            Err(e) => { overlay(name, &format!("<div class=\"n alert error\">{}</div>{OPEN}", esc(&e))); return; }
        }
    }
    match numbers(text) {
        Some(t) => show_data(name, t),
        None => { let cut: String = text.chars().take(400_000).collect(); overlay(name, &format!("<pre class=\"src raw\">{}</pre>", md::highlight(&cut, if low.ends_with(".py") { "python" } else { "text" }))); }
    }
}

fn show_frames(name: &str, frames: Vec<umlip_core::Frame>) {
    let f = &frames[0];
    let mut info = vec![("Formula", f.formula()), ("Atoms", f.z.len().to_string())];
    if let Some(l) = f.lattice() {
        info.push(("a, b, c", format!("{:.3}, {:.3}, {:.3} Å", l[0], l[1], l[2])));
        info.push(("α, β, γ", format!("{:.2}, {:.2}, {:.2}°", l[3], l[4], l[5])));
        info.push(("Volume", format!("{:.2} Å³", f.volume().unwrap_or(0.0))));
        info.push(("Density", format!("{:.3} g/cm³", f.density().unwrap_or(0.0))));
    }
    if frames.len() > 1 { info.push(("Frames", frames.len().to_string())); }
    // numeric per-frame values of an extended-XYZ trajectory
    let mut keys: Vec<String> = vec![];
    if frames.len() > 1 { for (k, v) in &f.info { if v.parse::<f64>().is_ok() { keys.push(k.clone()); } } }
    let series = |k: &str| -> Vec<Option<f64>> { frames.iter().map(|f| f.get(k).and_then(|v| v.parse().ok())).collect() };
    let pick = keys.iter().position(|k| k.to_lowercase().contains("energy")).unwrap_or(0);
    let figs: Vec<Value> = keys.iter().map(|k| json!({"data": [{"type": "scatter", "mode": "lines+markers", "marker": {"size": 5}, "y": series(k), "x": (1..=frames.len()).collect::<Vec<_>>()}], "layout": {"height": 250, "xaxis": {"title": {"text": "Frame"}}, "yaxis": {"title": {"text": k}}, "shapes": [{"type": "line", "xref": "x", "yref": "y domain", "x0": 1, "x1": 1, "y0": 0, "y1": 1, "line": {"color": "#e5484d", "width": 1.5}}]}})).collect();
    let dl: String = info.iter().map(|(k, v)| format!("<div><dt>{k}</dt><dd>{}</dd></div>", esc(v))).collect();
    let sel = if keys.is_empty() { String::new() } else { format!("<div class=trace><select data-series aria-label=\"Quantity\">{}</select><span class=muted>Click a point to go to that frame</span></div><div class=tracebox></div>", keys.iter().enumerate().map(|(i, k)| format!("<option value={i} {}>{}</option>", if i == pick { "selected" } else { "" }, esc(k))).collect::<String>()) };
    let o = overlay(name, &format!("<dl class=facts>{dl}</dl>{}{sel}", viewer::html(true, &frames)));
    let (h, v) = viewer::mount_view(&q(&o, ".viewer").unwrap(), frames);
    viewer::playable(&h, &v);
    VIEW.with(|w| w.borrow_mut().push(h));
    let Some(tb) = q(&o, ".tracebox") else { return };
    let draw = move |i: usize| {
        let Some(fig) = figs.get(i).cloned() else { return };
        tb.set_inner_html(&plot::html(&fig));
        let (h, p) = plot::mount_plot(&tb, &fig);
        VIEW.with(|w| { let mut w = w.borrow_mut(); w.truncate(1); w.push(h); });
        let vv = std::rc::Rc::downgrade(&v);
        p.borrow_mut().on_click = Some(Box::new(move |i| if let Some(v) = vv.upgrade() { later(0, move || v.borrow_mut().show(i)); }));
        let pw = std::rc::Rc::downgrade(&p);
        v.borrow_mut().on_frame = Some(Box::new(move |k| if let Some(p) = pw.upgrade() { if let Ok(mut p) = p.try_borrow_mut() { let mut f = fig.clone(); f["layout"]["shapes"][0]["x0"] = json!(k + 1); f["layout"]["shapes"][0]["x1"] = json!(k + 1); p.set(&f); } }));
    };
    draw(pick);
    if let Some(s) = q(&o, "[data-series]") { let s2: web_sys::HtmlSelectElement = s.clone().unchecked_into(); on(&s, "change", move |_: web_sys::Event| draw(s2.selected_index().max(0) as usize)); }
}

/// Columns of numbers, with a header when there is one.
fn numbers(text: &str) -> Option<(Vec<String>, Vec<Vec<f64>>)> {
    let split = |l: &str| -> Vec<String> { let l = l.trim().trim_start_matches('#').trim(); if l.contains(',') { l.split(',').map(|x| x.trim().trim_matches('"').into()).collect() } else if l.contains('\t') { l.split('\t').map(|x| x.trim().into()).collect() } else { l.split_whitespace().map(String::from).collect() } };
    let mut head: Vec<String> = vec![];
    let mut rows: Vec<Vec<f64>> = vec![];
    let mut other = 0;
    for l in text.lines().filter(|l| !l.trim().is_empty()) {
        let p = split(l);
        let n: Vec<f64> = p.iter().map(|x| x.parse().unwrap_or(f64::NAN)).collect();
        let good = n.iter().filter(|x| x.is_finite()).count();
        if good >= 2 && good * 2 >= n.len() && !l.trim_start().starts_with('#') && rows.first().is_none_or(|r| r.len() == n.len()) { rows.push(n); } else { if rows.is_empty() { head = p; } other += 1; }
    }
    if rows.len() < 3 || other > rows.len() { return None; }
    let w = rows[0].len();
    if head.len() != w { head = (1..=w).map(|i| format!("column {i}")).collect(); }
    Some((head, rows))
}
fn show_data(name: &str, (head, rows): (Vec<String>, Vec<Vec<f64>>)) {
    let o = |sel: usize| head.iter().enumerate().map(|(i, h)| format!("<option value={i} {}>{}</option>", if i == sel { "selected" } else { "" }, esc(h))).collect::<String>();
    let ys: String = head.iter().enumerate().map(|(i, h)| format!("<label><input type=checkbox data-y={i} {}>{}</label>", if i == 1 { "checked" } else { "" }, esc(h))).collect();
    let ov = overlay(name, &format!("<div class=axes><label>x <select data-x>{}</select></label><span>y</span><div class=ys>{ys}</div></div><div class=databox></div>", o(0)));
    let (o2, name) = (ov.clone(), head.clone());
    let draw = move || {
        let Some(b) = q(&o2, ".databox") else { return };
        let x = q(&o2, "[data-x]").map_or(0, |s| s.unchecked_into::<web_sys::HtmlSelectElement>().selected_index().max(0) as usize);
        let c = |i: usize| rows.iter().map(|r| if r[i].is_finite() { json!(r[i]) } else { Value::Null }).collect::<Vec<_>>();
        let data: Vec<Value> = all(&o2, "[data-y]").iter().enumerate().filter(|(_, e)| e.unchecked_ref::<web_sys::HtmlInputElement>().checked()).map(|(i, _)| json!({"type": "scatter", "mode": "lines", "name": name[i], "x": c(x), "y": c(i)})).collect();
        let one = if data.len() == 1 { data[0]["name"].clone() } else { json!("") };
        let fig = json!({"data": data, "layout": {"height": 520, "showlegend": data.len() > 1, "xaxis": {"title": {"text": name[x]}}, "yaxis": {"title": {"text": one}}}});
        b.set_inner_html(&plot::html(&fig));
        let h = plot::mount_plot(&b, &fig).0;
        VIEW.with(|w| *w.borrow_mut() = vec![h]);
    };
    draw();
    on(&ov, "change", move |_: web_sys::Event| draw());
}

// ---- jobs -----------------------------------------------------------------
fn ago(sec: i64) -> String { let s = sec.max(0); if s < 60 { format!("{s} s") } else if s < 3600 { format!("{} min {:02} s", s / 60, s % 60) } else { format!("{} h {:02} min", s / 3600, s % 3600 / 60) } }
fn now() -> i64 { (js_sys::Date::now() / 1000.0) as i64 }

pub fn jobs_message(m: &Value) {
    let running = JOBS.with(|j| {
        let mut j = j.borrow_mut();
        let new = m["jobs"].as_array().cloned().unwrap_or_default();
        for x in &new { if !active(x) && j.list.iter().any(|o| o["id"] == x["id"] && active(o)) { toast(&format!("{} **{}**: {}", if s(x, "state") == "done" { "✅" } else { "⚠️" }, s(x, "name"), word(x))); } }
        // a job taken out of the queue
        if j.at.as_ref().is_some_and(|a| j.list.iter().any(|o| s(o, "id") == a) && !new.iter().any(|o| s(o, "id") == a)) {
            j.at = None; j.tick += 1;
            if let Some(v) = id("jobview") { v.set_inner_html(""); }
        }
        j.list = new;
        let n = |t: &str| j.list.iter().filter(|x| s(x, "state") == t).count();
        (n("running"), n("queued"))
    });
    if let Some(b) = id("jobcount") {
        let (r, w) = running;
        b.set_text_content(Some(&if w > 0 { format!("{r} + {w}") } else { r.to_string() }));
        let _ = b.set_attribute("title", &format!("{r} running, {w} waiting"));
        b.set_hidden(r + w == 0);
    }
    if let Some(l) = id("joblimit") { l.unchecked_into::<web_sys::HtmlSelectElement>().set_value(&m["limit"].as_u64().unwrap_or(1).to_string()); }
    if is_open() { draw_list(); }
}
fn active(j: &Value) -> bool { matches!(s(j, "state"), "running" | "queued") }
fn word(j: &Value) -> String { match s(j, "state") { "queued" => "waiting".into(), "running" => "running".into(), "done" => "finished".into(), "stopped" => "stopped".into(), "failed" => format!("failed (exit code {})", j["code"]), _ => "ended while the interface was closed".into() } }
pub fn is_open() -> bool { id("drawer").is_some_and(|d| d.class_list().contains("open")) }

/// "Run at once" in the jobs drawer.
pub fn set_limit(n: &str) {
    let m = json!({"limit": n.parse::<u64>().unwrap_or(1)}).to_string();
    fetch("POST", "/api/jobs/limit", Some(JsValue::from_str(&m)), true, |_| {}, |e| toast(&format!("⚠️ {e}")));
}
pub fn toggle_jobs(open: Option<bool>) {
    let Some(d) = id("drawer") else { return };
    let o = open.unwrap_or(!is_open());
    let _ = d.class_list().toggle_with_force("open", o);
    if o {
        let first = JOBS.with(|j| { let j = j.borrow(); j.at.clone().or_else(|| j.list.first().map(|x| s(x, "id").into())) });
        draw_list();
        if let Some(f) = first { select(&f); }
    } else { JOBS.with(|j| j.borrow_mut().tick += 1); }
}
fn draw_list() {
    let Some(l) = id("joblist") else { return };
    JOBS.with(|j| {
        let mut j = j.borrow_mut();
        let j = &mut *j;
        if j.list.is_empty() { j.list_sig.clear(); l.set_inner_html("<p class=muted>No jobs yet. Set up a calculation and press <b>▶ Run as job</b>. Jobs continue when this page is closed.</p>"); return; }
        j.picked.retain(|p| j.list.iter().any(|x| s(x, "id") == p && !active(x)));
        let ended = j.list.iter().filter(|x| !active(x)).count();
        let mut place = 0;
        let mut times = vec![];
        let rows: String = j.list.iter().map(|x| {
            let (i, end) = (s(x, "id"), x["ended"].as_i64().unwrap_or_else(now));
            times.push(if s(x, "state") == "queued" { place += 1; format!("no. {place} in the queue") } else { ago(end - x["started"].as_i64().unwrap_or(end)) });
            let tick = if active(x) { "<i></i>".into() } else { format!("<input type=checkbox data-tick=\"{}\" aria-label=\"Select {}\" {}>", esc(i), esc(s(x, "name")), if j.picked.contains(i) { "checked" } else { "" }) };
            let when = x["started"].as_i64().filter(|t| *t > 0).map_or(String::new(), |t| { let d = js_sys::Date::new(&JsValue::from_f64(t as f64 * 1000.0)); format!("{:02}.{:02}. {:02}:{:02} · ", d.get_date(), d.get_month() + 1, d.get_hours(), d.get_minutes()) });
            let short = match s(x, "state") { "lost" => "ended", "failed" => "failed", "done" => "finished", o => if o == "queued" { "waiting" } else { o } };
            format!("<div class=jobrow aria-current={}>{tick}<button type=button class=job data-job=\"{}\"><b>{}</b><em class=\"state {}\">{short}</em><span>{when}<span class=jt></span></span></button></div>", j.at.as_deref() == Some(i), esc(i), esc(s(x, "name")), s(x, "state"))
        }).collect();
        let n = j.picked.len();
        let html = if ended == 0 { rows } else { format!("<div class=jobtools><label><input type=checkbox data-tickall {}> All previous</label><button type=button class=\"btn danger\" data-clear {}>Remove{}…</button></div>{rows}", if n == ended { "checked" } else { "" }, if n == 0 { "disabled" } else { "" }, if n > 0 { format!(" {n}") } else { String::new() }) };
        // only the times change every second: a replaced row would lose a click
        if j.list_sig != html { l.set_inner_html(&html); j.list_sig = html; }
        for (e, t) in all(&l, ".jt").iter().zip(times) { if e.text_content().as_deref() != Some(&t) { e.set_text_content(Some(&t)); } }
    });
}
fn pick(id: &str) { JOBS.with(|j| { let mut j = j.borrow_mut(); if !j.picked.remove(id) { j.picked.insert(id.into()); } j.list_sig.clear(); }); draw_list(); }
fn pick_all() {
    JOBS.with(|j| {
        let mut j = j.borrow_mut();
        let ended: std::collections::HashSet<String> = j.list.iter().filter(|x| !active(x)).map(|x| s(x, "id").into()).collect();
        j.picked = if j.picked == ended { Default::default() } else { ended };
        j.list_sig.clear();
    });
    draw_list();
}
fn clear_dialog() {
    let (n, own) = JOBS.with(|j| { let j = j.borrow(); let l: Vec<_> = j.list.iter().filter(|x| j.picked.contains(s(x, "id"))).collect(); (l.len(), l.iter().filter(|x| x["work"].as_str().is_none()).count()) });
    if n == 0 { return; }
    let files = if own == 0 { String::new() } else { format!("<label class=check><input type=checkbox id=clearfiles><span>Also delete the results of {own} job{} from the disk (this cannot be undone)</span></label>", if own == 1 { "" } else { "s" }) };
    let kept = if own < n { "<p>Results saved in folders you chose always stay.</p>" } else { "" };
    overlay(&format!("Remove {n} job{} from the list?", if n == 1 { "" } else { "s" }), &format!("<p>The result files stay on the disk{}.</p>{kept}{files}<div class=folderrow><button type=button class=\"btn danger\" data-clearnow>Remove</button><button type=button class=btn data-close>Cancel</button></div>", if own > 0 { " unless you tick the box" } else { "" }));
}

pub fn select(job: &str) {
    let t = JOBS.with(|j| { let mut j = j.borrow_mut(); j.at = Some(job.into()); j.next = 0; j.text.clear(); j.files_sig.clear(); j.group.clear(); j.tick += 1; j.tick });
    draw_list();
    if let Some(d) = id("jobview") { d.set_inner_html("<div class=jobhead></div><pre class=joblog tabindex=0></pre><h4>Files</h4><div class=jobfiles></div>"); }
    poll(job.into(), t);
}
fn job(id: &str) -> Option<Value> { JOBS.with(|j| j.borrow().list.iter().find(|x| s(x, "id") == id).cloned()) }
fn poll(jid: String, t: u32) {
    let live = |t: u32| JOBS.with(|j| j.borrow().tick == t);
    if !live(t) { return; }
    let Some(j) = job(&jid) else { later(700, move || poll(jid, t)); return };
    let (running, waiting) = (active(&j), s(&j, "state") == "queued");
    if let Some(h) = id("jobview").and_then(|d| q(&d, ".jobhead")) {
        let end = j["ended"].as_i64().unwrap_or_else(now);
        let html = format!("<div><b>{}</b> <span class=\"state {}\">{}</span><br><small>{} · {}<br>{}</small></div>{}", esc(s(&j, "script")), s(&j, "state"), word(&j), if waiting { "starts when the jobs before it have ended".to_string() } else { ago(end - j["started"].as_i64().unwrap_or(end)) }, esc(s(&j, "python")), esc(j["work"].as_str().unwrap_or(s(&j, "dir"))), if waiting { format!("<span class=jobbtns><button type=button class=\"btn secondary\" data-now=\"{0}\" title=\"Start it now, next to the running jobs\">Start now</button><button type=button class=\"btn secondary danger\" data-dequeue=\"{0}\">Remove</button></span>", esc(&jid)) } else if running { format!("<button type=button class=\"btn secondary danger\" data-stop=\"{}\">🛑 Stop</button>", esc(&jid)) } else { String::new() });
        h.set_inner_html(&html);
    }
    if running { draw_list(); }
    let from = JOBS.with(|j| j.borrow().next);
    let (i2, i3) = (jid.clone(), jid.clone());
    fetch("GET", &format!("/api/jobs/{jid}/log?from={from}"), None, false, move |r| {
        if !live(t) { return; }
        let v: Value = serde_json::from_str(&r).unwrap_or_default();
        let new = s(&v, "text");
        if let (false, Some(p)) = (new.is_empty(), id("jobview").and_then(|d| q(&d, ".joblog"))) {
            let end = p.scroll_height() - p.scroll_top() - p.client_height() < 40;
            let txt = JOBS.with(|j| { let mut j = j.borrow_mut(); j.next = v["next"].as_u64().unwrap_or(0); j.text += new; if j.text.len() > 600_000 { let mut k = j.text.len() - 400_000; while !j.text.is_char_boundary(k) { k += 1; } j.text.drain(..k); } terminal(&j.text) });
            p.set_text_content(Some(&txt));
            if end { p.set_scroll_top(p.scroll_height()); }
        }
        files(&i2);
        if running || !new.is_empty() { later(1000, move || poll(i2, t)); } else { later(3000, move || if job(&i2).is_some_and(|j| active(&j)) { poll(i2, t) }); }
    }, move |_| later(3000, move || poll(i3, t)));
}
/// Progress bars rewrite their line with \r; keep the last version. No colours.
fn terminal(t: &str) -> String {
    t.split('\n').map(|l| {
        let l = l.trim_end_matches('\r').rsplit('\r').next().unwrap_or("");
        let mut o = String::new(); let mut it = l.chars().peekable();
        while let Some(c) = it.next() { if c == '\u{1b}' { if it.next_if_eq(&'[').is_some() { while let Some(x) = it.next() { if x.is_ascii_alphabetic() { break; } } } } else { o.push(c); } }
        o
    }).collect::<Vec<_>>().join("\n")
}
/// The files of the open job: first choose a structure, then its files by kind.
fn draw_files() {
    use umlip_core::outputs::{kind, owner, KINDS};
    let Some(d) = id("jobview").and_then(|d| q(&d, ".jobfiles")) else { return };
    let (jid, sig, at) = JOBS.with(|j| { let j = j.borrow(); (j.at.clone().unwrap_or_default(), j.files_sig.clone(), j.group.clone()) });
    let v: Value = serde_json::from_str(&sig).unwrap_or_default();
    let mut names: Vec<String> = v["structures"].as_array().into_iter().flatten().filter_map(|x| x.as_str().map(String::from)).collect();
    names.dedup_by(|a, b| umlip_core::outputs::stem(a) == umlip_core::outputs::stem(b));
    let files: Vec<(&Value, Option<usize>)> = v["files"].as_array().into_iter().flatten().map(|f| (f, owner(s(f, "path"), &names))).collect();
    let count = |o: Option<usize>| files.iter().filter(|f| f.1 == o).count();
    let now = names.iter().position(|n| *n == at);
    let name = |i: Option<usize>| i.map_or("All structures together".to_string(), |i| umlip_core::outputs::stem(&names[i]).to_string());
    let keys: Vec<Option<usize>> = std::iter::once(None).chain((0..names.len()).map(Some)).collect();
    let choose = if names.is_empty() { String::new() } else if names.len() > 10 {
        format!("<label class=groupsel>Structure <select data-group>{}</select></label>", keys.iter().map(|k| format!("<option value=\"{}\" {}>{} ({})</option>", k.map_or(String::new(), |i| esc(&names[i])), if *k == now { "selected" } else { "" }, esc(&name(*k)), count(*k))).collect::<String>())
    } else {
        format!("<div class=groups role=tablist>{}</div>", keys.iter().map(|k| format!("<button type=button role=tab data-group=\"{}\" aria-selected={}>{} <small>{}</small></button>", k.map_or(String::new(), |i| esc(&names[i])), *k == now, esc(&name(*k)), count(*k))).collect::<String>())
    };
    let line = |f: &Value| {
        let p = s(f, "path"); let low = p.to_lowercase();
        let (dir, name) = p.rsplit_once('/').unwrap_or(("", p));
        let see = [".cif", ".vasp", ".xyz", ".extxyz", ".lmp", ".data", ".csv", ".txt", ".dat", ".out", ".py", ".json", ".log", ".in", ".yaml"].iter().any(|e| low.ends_with(e)) || low.rsplit('/').next().is_some_and(|n| n.starts_with("poscar") || n.starts_with("contcar"));
        let img = [".png", ".jpg", ".svg"].iter().any(|e| low.ends_with(e));
        let size = f["size"].as_f64().unwrap_or(0.0);
        let u = esc(&format!("/api/jobs/{jid}/file?path={}", String::from(js_sys::encode_uri_component(p))));
        let view = if (see || img) && size < 4e8 { format!("<button type=button data-open=\"{u}\" data-name=\"{}\" {}>View</button>", esc(p), if img { "data-img" } else { "" }) } else { String::new() };
        format!("<div class=jf><span title=\"{}\">{}{}</span><small>{}</small>{view}<a href=\"{u}\" download>Save</a></div>", esc(p), esc(name), if dir.is_empty() { String::new() } else { format!(" <small>{}/</small>", esc(dir)) }, crate::render::size_text(size))
    };
    let body: String = KINDS.iter().enumerate().map(|(k, title)| {
        let l: String = files.iter().filter(|f| f.1 == now && kind(s(f.0, "path")) == k).map(|f| line(f.0)).collect();
        if l.is_empty() { l } else { format!("<section><h5>{title}</h5>{l}</section>") }
    }).collect();
    d.set_inner_html(&format!("{choose}{}", if body.is_empty() { "<p class=muted>No files yet.</p>".into() } else { body }));
}
pub fn set_group(g: &str) { JOBS.with(|j| j.borrow_mut().group = g.into()); draw_files(); }
fn files(jid: &str) {
    let j2 = jid.to_string();
    fetch("GET", &format!("/api/jobs/{jid}/files"), None, false, move |r| {
        let same = JOBS.with(|j| { let mut j = j.borrow_mut(); let s = j.files_sig == r || j.at.as_deref() != Some(&j2); if !s { j.files_sig = r.clone(); } s });
        if same { return; }
        draw_files();
    }, |_| {});
    JOBS.with(|j| j.borrow_mut().sizes.clear());
}

/// The page generated a script for "Run as job" or "Run in folder".
pub fn generated(a: &Value) {
    let (media, file) = (s(a, "media"), s(a, "file"));
    if media.is_empty() { toast("⚠️ No script was generated. The page shows what is missing."); }
    else if s(a, "how") == "folder" { folder_dialog(media, file); }
    else if let Some(b) = q(&body(), "[data-w='k:_umlip_job'] button").or_else(|| doc().create_element("button").ok().map(|e| e.unchecked_into())) { start_job(&b, media, file, None, s(a, "base")); }
}
fn start_job(b: &Element, media: &str, file: &str, folder: Option<String>, base: &str) {
    let bt: web_sys::HtmlButtonElement = b.clone().unchecked_into();
    bt.set_disabled(true);
    let mut m = json!({"sid": crate::sid(), "media": media, "file": file, "name": crate::job_name(file), "base": base});
    if let Some(f) = &folder { m["folder"] = json!(f); m["copy"] = json!(b.has_attribute("data-copy")); }
    let b2 = bt.clone();
    fetch("POST", "/api/jobs", Some(JsValue::from_str(&m.to_string())), true, move |r| {
        bt.set_disabled(false);
        if let Some(f) = &folder { close_overlay(); if let Ok(Some(l)) = win().local_storage() { let _ = l.set_item(FOLDER, f); } }
        let v: Value = serde_json::from_str(&r).unwrap_or_default();
        JOBS.with(|j| j.borrow_mut().at = Some(s(&v, "id").into()));
        toggle_jobs(Some(true));
    }, move |e| { b2.set_disabled(false); toast(&format!("⚠️ The job was not started: {e}")); });
}

/// Names of the structures loaded in the interface.
fn loaded() -> Vec<String> {
    q(&body(), "[data-card=Structures] [data-k=upload]").and_then(|w| crate::props(&attr(&w, "data-w")))
        .and_then(|p| p["v"].as_array().map(|v| v.iter().filter(|f| !flag(f, "bad")).map(|f| s(f, "name").to_string()).collect())).unwrap_or_default()
}
/// "Run in folder…": choose a folder, see the structures found in it, start.
const FOLDER: &str = "umlip-folder";
fn folder_dialog(media: &str, file: &str) {
    let o = overlay("Run on the structures in a folder", &format!("<p>The script reads every structure file in this folder and saves the results, the log and itself there. If there are none, or the folder does not exist yet, the structures loaded in the interface are copied there first.</p><div class=folderrow><input id=folderpath type=text spellcheck=false autocomplete=off aria-label=\"Folder\" placeholder=\"{}\"><button type=button class=\"btn primary\" data-start=\"{}\" data-file=\"{}\" disabled>▶ Run here</button></div><div id=folderinfo aria-live=polite></div>", if body().class_list().contains("windows") { "C:\\Users\\me\\structures" } else { "/home/me/structures" }, esc(media), esc(file)));
    let last = win().local_storage().ok().flatten().and_then(|l| l.get_item(FOLDER).ok().flatten()).unwrap_or_default();
    folder_field(&o, &last);
}
/// The field with the folder for "Run as job".
const PLACE: &str = "k:_umlip_jobs_in";
/// "Change…": choose where the folders of the jobs are made.
pub fn place_dialog() {
    let o = overlay("Where Run as job saves its results", "<p>Every job gets its own subfolder here, named by date and calculation.</p><div class=folderrow><input id=folderpath type=text spellcheck=false autocomplete=off aria-label=\"Folder\"><button type=button class=\"btn primary\" data-start=\"\" data-place disabled>Use this folder</button></div><div id=folderinfo aria-live=polite></div>");
    folder_field(&o, &q(&body(), &format!("[data-w='{PLACE}'] input")).map(|i| i.unchecked_into::<web_sys::HtmlInputElement>().value()).unwrap_or_default());
}
fn folder_field(o: &Element, last: &str) {
    let i: web_sys::HtmlInputElement = id("folderpath").unwrap().unchecked_into();
    i.set_value(last);
    let _ = i.focus();
    on(o, "input", |_: web_sys::Event| {
        if let Some(b) = id("overlay").and_then(|o| q(&o, "[data-start]")) { b.unchecked_into::<web_sys::HtmlButtonElement>().set_disabled(true); }
        let Some(i) = id("folderpath") else { return };
        let i: web_sys::HtmlInputElement = i.unchecked_into();
        let v = i.value();
        later(250, move || if i.value() == v { ask_folder(&v, false); });
    });
    ask_folder(last, true);
}
fn look(path: &str) { ask_folder(path, true); }
/// `fill`: put the folder's full path in the field (not while it is being typed).
fn ask_folder(path: &str, fill: bool) {
    let Some(b) = id("overlay").and_then(|o| q(&o, "[data-start]")) else { return };
    let b: web_sys::HtmlButtonElement = b.unchecked_into();
    b.set_disabled(true);
    let enc = |t: &str| String::from(js_sys::encode_uri_component(t));
    // an answer counts only while the field is as it was: never over what was typed meanwhile
    let field = || id("folderpath").map(|i| i.unchecked_into::<web_sys::HtmlInputElement>().value());
    let before = field();
    let current = move || field().is_some() && field() == before;
    let c2 = current.clone();
    fetch("GET", &format!("/api/folder?path={}&media={}", enc(path), enc(&attr(&b, "data-start"))), None, false, move |r| {
        let (Some(box_), true) = (id("folderinfo"), current()) else { return };
        let v: Value = serde_json::from_str(&r).unwrap_or_default();
        let p = s(&v, "path");
        if fill { if let Some(i) = id("folderpath") { i.unchecked_into::<web_sys::HtmlInputElement>().set_value(p); } }
        let found: Vec<&str> = v["structures"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        let place = b.has_attribute("data-place");
        let mine = if place { vec![] } else { loaded() };
        let (gone, copy) = (flag(&v, "missing"), found.is_empty() && !mine.is_empty());
        b.set_disabled(found.is_empty() && !copy && !place);
        let _ = if copy { b.set_attribute("data-copy", "") } else { b.remove_attribute("data-copy") };
        b.set_text_content(Some(if place { "Use this folder" } else if copy && gone { "▶ Create folder and run" } else if copy { "▶ Copy there and run" } else { "▶ Run here" }));
        if !place && !found.is_empty() { if let Ok(Some(l)) = win().local_storage() { let _ = l.set_item(FOLDER, p); } }
        let names = |l: &[String]| esc(&(l.iter().take(12).cloned().collect::<Vec<_>>().join(", ") + if l.len() > 12 { " …" } else { "" }));
        let mut h = if place {
            if gone { "<div class=\"n alert info\">This folder does not exist yet and will be created with the first job.</div>".to_string() } else { String::new() }
        } else if copy {
            format!("<div class=\"n alert info\">{} The <b>{} structure{} loaded in the interface</b> will be copied there and calculated: {}</div>", if gone { "This folder does not exist yet and will be created." } else { "No structure files directly in this folder." }, mine.len(), if mine.len() == 1 { "" } else { "s" }, names(&mine))
        } else if gone {
            format!("<div class=\"n alert warning\">This folder does not exist yet, and no structures are loaded in the interface to put there.</div><button type=button class=btn data-mkdir=\"{}\">📁 Create the empty folder</button>", esc(p))
        } else if found.is_empty() { "<div class=\"n alert warning\">No structure files directly in this folder.</div>".to_string() }
            else { format!("<div class=\"n alert success\"><b>{} structure file{}</b> will be calculated: {}{}</div>", found.len(), if found.len() == 1 { "" } else { "s" }, esc(&found.iter().take(12).copied().collect::<Vec<_>>().join(", ")), if found.len() > 12 { " …" } else { "" }) };
        h += "<div class=folders>";
        if !s(&v, "parent").is_empty() { h += &format!("<button type=button data-cd=\"{}\">↑ Up</button>", esc(s(&v, "parent"))); }
        for d in v["dirs"].as_array().into_iter().flatten().filter_map(Value::as_str) { h += &{ let w = p.contains('\\') && !p.starts_with('/'); format!("<button type=button data-cd=\"{}{}{}\">📁 {2}</button>", esc(p.trim_end_matches(['/', '\\'])), if w { "\\" } else { "/" }, esc(d)) }; }
        box_.set_inner_html(&(h + "</div>"));
    }, move |e| if c2() { if let Some(x) = id("folderinfo") { x.set_inner_html(&format!("<div class=\"n alert error\">{}</div>", esc(&e))); } });
}

/// Job, viewer and search clicks. True when handled.
pub fn click(t: &Element) -> bool {
    let has = |k: &str| closest(t, &format!("[{k}]"));
    if let Some(b) = has("data-run") { start_job(&b, &attr(&b, "data-run"), &attr(&b, "data-file"), None, "");
    } else if let Some(b) = has("data-runin") { folder_dialog(&attr(&b, "data-runin"), &attr(&b, "data-file"));
    } else if let Some(b) = has("data-mkdir") {
        let p = attr(&b, "data-mkdir");
        fetch("POST", "/api/folder", Some(JsValue::from_str(&json!({"path": p}).to_string())), true, move |_| look(&p), |e| toast(&format!("⚠️ {e}")));
    } else if let Some(b) = has("data-cd") { look(&attr(&b, "data-cd"));
    } else if let Some(b) = has("data-start") {
        let Some(p) = id("folderpath") else { return true };
        if b.has_attribute("data-place") {
            let v = p.unchecked_into::<web_sys::HtmlInputElement>().value();
            close_overlay();
            crate::change(PLACE, json!(v));
            return true;
        }
        start_job(&b, &attr(&b, "data-start"), &attr(&b, "data-file"), Some(p.unchecked_into::<web_sys::HtmlInputElement>().value()), "");
    } else if let Some(b) = has("data-job") { select(&attr(&b, "data-job")); }
    else if let Some(b) = has("data-stop") {
        let j = attr(&b, "data-stop");
        if win().confirm_with_message("Stop this job? Files written so far are kept.").unwrap_or(false) { fetch("POST", &format!("/api/jobs/{j}/stop"), None, false, |_| {}, |e| toast(&format!("⚠️ {e}"))); }
    } else if let Some(b) = has("data-tick") { pick(&attr(&b, "data-tick"));
    } else if has("data-tickall").is_some() { pick_all();
    } else if has("data-clear").is_some() { clear_dialog();
    } else if has("data-clearnow").is_some() {
        let files = id("clearfiles").is_some_and(|c| c.unchecked_into::<web_sys::HtmlInputElement>().checked());
        let ids: Vec<String> = JOBS.with(|j| j.borrow().picked.iter().cloned().collect());
        fetch("POST", "/api/jobs/clear", Some(JsValue::from_str(&json!({"ids": ids, "files": files}).to_string())), true, |_| {}, |e| toast(&format!("⚠️ {e}")));
        close_overlay();
    } else if let Some(b) = has("data-group").filter(|b| b.tag_name() == "BUTTON") { set_group(&attr(&b, "data-group"));
    } else if let Some(b) = has("data-now") { fetch("POST", &format!("/api/jobs/{}/start", attr(&b, "data-now")), None, false, |_| {}, |e| toast(&format!("⚠️ {e}")));
    } else if let Some(b) = has("data-dequeue") { fetch("POST", &format!("/api/jobs/{}/remove", attr(&b, "data-dequeue")), None, false, |_| {}, |e| toast(&format!("⚠️ {e}")));
    } else if let Some(b) = has("data-open") {
        let (u, n) = (attr(&b, "data-open"), attr(&b, "data-name"));
        if b.has_attribute("data-img") { overlay(&n, &format!("<img class=bigimg src=\"{}\" alt=\"{}\">", esc(&u), esc(&n))); }
        else { let n2 = n.clone(); fetch("GET", &u, None, false, move |t| show_text(&n, &t), move |e| toast(&format!("⚠️ {n2}: {e}"))); }
    } else if let Some(b) = has("data-see") { let fid = attr(&b, "data-see");
        // the file as dropped here (all frames), else the structure Python has loaded
        let t = TEXTS.with(|m| m.borrow().get(&fid).cloned()).or_else(|| {
            let p = crate::props(&closest(&b, "[data-w]").map(|w| attr(&w, "data-w"))?)?;
            let f = p["v"].as_array()?.iter().find(|f| s(f, "id") == fid)?.clone();
            let d = crate::render::blob(&f["data"]);
            Some((s(&d, "name").to_string(), s(&d, "text").to_string()))
        });
        if let Some((n, t)) = t { show_text(&n, &t); } }
    else if has("data-close").is_some() || t.id() == "overlay" { close_overlay(); }
    else { return false; }
    true
}

// ---- settings search ------------------------------------------------------
pub fn open_search() {
    let mut items: Vec<(String, String, Element)> = vec![];
    for root in ["side", "main"] { if let Some(r) = id(root) { for e in all(&r, "[data-w],.expander>summary,.tablist>button,.heading") {
        let name = if e.has_attribute("data-label") { attr(&e, "data-label") } else { e.text_content().unwrap_or_default() };
        let mut path = vec![];
        let mut p = e.parent_element();
        while let Some(x) = p {
            if x.class_list().contains("expander") { if let Some(s) = q(&x, ":scope > summary") { if !s.is_same_node(Some(&e)) { path.push(s.text_content().unwrap_or_default()); } } }
            if x.class_list().contains("tab") { if let Some(ts) = x.parent_element().and_then(|i| i.parent_element()) { let k = all(&ts, ":scope > .in > .tab").iter().position(|y| y.is_same_node(Some(&x))).unwrap_or(0); if let Some(b) = all(&ts, ":scope > .tablist > button").get(k) { path.push(b.text_content().unwrap_or_default()); } } }
            p = x.parent_element();
        }
        if root == "side" { path.push("Sidebar".into()); }
        path.reverse();
        if !name.trim().is_empty() { items.push((name.trim().into(), path.join(" › "), e)); }
    } } }
    let o = overlay("Find a setting", "<input type=search class=txt id=findbox placeholder=\"Type part of a name, e.g. temperature\" autocomplete=off><div id=findlist role=listbox></div>");
    let list = q(&o, "#findlist").unwrap();
    let draw = { let list = list.clone(); move |t: &str| {
        let w: Vec<String> = t.to_lowercase().split_whitespace().map(String::from).collect();
        let h: String = items.iter().enumerate().filter(|(_, i)| { let x = format!("{} {}", i.0, i.1).to_lowercase(); w.iter().all(|w| x.contains(w)) }).take(60).map(|(k, i)| format!("<button type=button data-goto={k}><b>{}</b><small>{}</small></button>", esc(&i.0), esc(&i.1))).collect();
        list.set_inner_html(if h.is_empty() { "<p class=muted>Nothing on the current page matches.</p>" } else { &h });
        items.clone()
    } };
    let items = draw("");
    let b: web_sys::HtmlInputElement = q(&o, "#findbox").unwrap().unchecked_into();
    let _ = b.focus();
    let (b2, l2) = (b.clone(), list.clone());
    on(&b, "input", move |_: web_sys::Event| { draw(&b2.value()); });
    on(&b, "keydown", move |e: web_sys::KeyboardEvent| if e.key() == "Enter" { if let Some(f) = q(&l2, "button") { f.click(); } });
    on(&list, "click", move |e: web_sys::MouseEvent| {
        let Some(b) = e.target().and_then(|t| t.dyn_into::<Element>().ok()).and_then(|t| closest(&t, "[data-goto]")) else { return };
        let Some((_, _, e)) = attr(&b, "data-goto").parse::<usize>().ok().and_then(|k| items.get(k).cloned()) else { return };
        close_overlay();
        reveal(&e);
    });
}
/// Open the tabs and sections around an element and scroll to it.
pub fn reveal(e: &Element) {
    let mut p = Some(e.clone());
    while let Some(x) = p {
        if x.class_list().contains("expander") { let _ = x.set_attribute("open", ""); }
        if x.class_list().contains("tab") { if let Some(ts) = x.parent_element().and_then(|i| i.parent_element()) { if let Some(k) = all(&ts, ":scope > .in > .tab").iter().position(|y| y.is_same_node(Some(&x))) { crate::render::select_tab(&ts, k); } } }
        p = x.parent_element();
    }
    if closest(e, "#side").is_some() { let _ = body().class_list().remove_1("noside"); }
    if let Some(b) = e.dyn_ref::<web_sys::HtmlElement>().filter(|_| attr(e, "role") == "tab") { b.click(); }
    let o = web_sys::ScrollIntoViewOptions::new();
    js_sys::Reflect::set(&o, &"block".into(), &"center".into()).ok();
    e.scroll_into_view_with_scroll_into_view_options(&o);
    let _ = e.class_list().add_1("flash");
    let e = e.clone();
    later(1600, move || { let _ = e.class_list().remove_1("flash"); });
}
