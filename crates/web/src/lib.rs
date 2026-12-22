//! uMLIP-Interactive in the browser: connection, events, page shell.
mod dom;
mod envs;
mod md;
mod panels;
mod plot;
mod render;
mod run;
mod tour;
mod viewer;

use dom::*;
use render::{Node, LOCAL};
use serde_json::{json, Map, Value};
use std::{cell::{Cell, RefCell}, rc::Rc};
use wasm_bindgen::{prelude::*, JsCast};
use web_sys::{Element, Event, HtmlInputElement, KeyboardEvent, MouseEvent, PointerEvent, WebSocket};

#[derive(Default)]
struct App { ws: Option<WebSocket>, seq: u64, acked: u64, main: Option<Node>, side: Option<Node>, changes: Map<String, Value>, queued: bool, sent_at: f64, shown: bool }
thread_local! {
    static APP: RefCell<App> = Default::default();
    static ONLINE: Cell<bool> = const { Cell::new(false) };
    static PRESS: RefCell<Option<(u32, Shared, Element, bool)>> = const { RefCell::new(None) };
}
pub fn online() -> bool { ONLINE.get() }
pub fn sid() -> String {
    // one session per browser tab, kept over reloads
    let st = win().session_storage().ok().flatten();
    if let Some(s) = st.as_ref().and_then(|s| s.get_item("sid").ok().flatten()) { return s; }
    let s: String = (0..32).map(|_| char::from_digit((js_sys::Math::random() * 16.0) as u32, 16).unwrap()).collect();
    if let Some(x) = st { let _ = x.set_item("sid", &s); }
    s
}
/// "Ion Implantation" rather than the file name, when the page knows it.
pub fn job_name(file: &str) -> String {
    let base = file.trim_end_matches(".py").to_string();
    let t = id("main").and_then(|m| all(&m, "[data-k=radio]").into_iter().find(|e| attr(e, "data-label") == "Calculation Type"));
    t.and_then(|e| q(&e, "input:checked")).and_then(|i| i.parent_element()).and_then(|l| l.text_content()).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).unwrap_or(base)
}

#[wasm_bindgen(start)]
pub fn start() {
    console_error_panic_hook::set_once();
    if let Some(t) = store_get("theme") { theme(&t); } else if win().match_media("(prefers-color-scheme: dark)").ok().flatten().is_some_and(|m| m.matches()) { theme("dark"); }
    if store_get("side").as_deref() == Some("off") { let _ = body().class_list().add_1("noside"); }
    if let Some(w) = store_get("sidew") { side_width(w.parse().unwrap_or(350.0)); }
    APP.with(|a| { let mut a = a.borrow_mut(); a.main = id("main").map(|e| render::root(&e)); a.side = id("side").map(|e| render::root(&e)); });
    events();
    // canvases drawn before the font arrived
    if let Ok(f) = doc().fonts().ready() { let cb = Closure::once_into_js(|_: JsValue| redraw_all()); let _ = js_then(&f, cb.unchecked_ref(), &noop()); }
    fetch("GET", "/api/info", None, false, |r| {
        let v: Value = serde_json::from_str(&r).unwrap_or_default();
        ONLINE.set(flag(&v, "online"));
        let _ = body().class_list().toggle_with_force("online", flag(&v, "online"));
        for c in ["installed", "windows"] { let _ = body().class_list().toggle_with_force(c, flag(&v, c)); }
        envs::list(&v);
        connect();
    }, |_| later(1500, || { let _ = win().location().reload(); }));
}

fn status(text: &str) { if let Some(e) = id("status") { e.set_inner_html(text); e.set_hidden(text.is_empty()); } }

/// The window is closed or reloaded, as opposed to a lost connection.
fn goodbye() { let _ = win().navigator().send_beacon_with_opt_str("/api/bye", Some("")); }

fn connect() {
    let l = win().location();
    let url = format!("{}//{}/ws?sid={}", if l.protocol().unwrap() == "https:" { "wss:" } else { "ws:" }, l.host().unwrap(), sid());
    let Ok(ws) = WebSocket::new(&url) else { return };
    on(&ws, "message", |e: web_sys::MessageEvent| { if let Some(t) = e.data().as_string() { if let Ok(v) = serde_json::from_str::<Value>(&t) { message(v); } } });
    on(&ws, "close", |_: web_sys::CloseEvent| { if body().class_list().contains("over") { return; } status("<i class=wheel></i>Connection lost. Is the server running? Trying again…"); APP.with(|a| a.borrow_mut().ws = None); later(1500, connect); });
    on(&ws, "open", |_: Event| { status(""); flush(); });
    APP.with(|a| a.borrow_mut().ws = Some(ws));
}

fn message(mut m: Value) {
    match s(&m, "op") {
        "tree" => {
            let (done, ack) = (flag(&m, "done"), m["ack"].as_u64().unwrap_or(0));
            render::store_blobs(m["blobs"].take());
            for t in m["toasts"].as_array().into_iter().flatten().filter_map(Value::as_str) { toast(t); }
            LOCAL.with(|l| l.borrow_mut().retain(|_, v| v.0 > ack));
            APP.with(|a| {
                let mut a = a.borrow_mut();
                if ack > a.seq { a.seq = ack; }             // page reloaded, same session
                if done { a.acked = a.acked.max(ack); }
                if let Some(n) = &mut a.main { render::update_root(n, m["main"].take(), done); }
                if let Some(n) = &mut a.side { render::update_root(n, m["side"].take(), done); }
                if done { if let (Some(x), Some(y)) = (&a.main, &a.side) { render::prune(&[x, y]); } }
                a.shown = true;
            });
            let _ = body().class_list().toggle_with_force("calc", flag(&m, "running"));
            run::update(&m["run"], flag(&m, "running"));
            if done && m["auto"].is_object() { panels::generated(&m["auto"]); }
            if done { if let Some(b) = id("boot") { b.remove(); } let wait = APP.with(|a| { let a = a.borrow(); a.seq > a.acked }); if !wait { busy(false); } }
            // while a calculation runs the page refreshes all the time: that is not a wait
            if flag(&m, "running") && APP.with(|a| ack >= a.borrow().seq) { busy(false); APP.with(|a| { let mut a = a.borrow_mut(); a.acked = a.acked.max(ack); }); }
            if let (true, Some(e)) = (done, id("speed")) { let _ = e.set_attribute("title", &format!("Last update: {} ms in Python", m["ms"])); }
        }
        "stats" => stats(&m),
        "jobs" => panels::jobs_message(&m),
        "envs" => envs::message(m),
        "restart" => { toast(&format!("⚠️ {} Uploaded files and settings of the previous session are gone.", s(&m, "note"))); APP.with(|a| a.borrow_mut().acked = u64::MAX / 2); LOCAL.with(|l| l.borrow_mut().clear()); busy(true); later(300, || APP.with(|a| { let mut a = a.borrow_mut(); a.seq = 0; a.acked = 0; })); }
        _ => {}
    }
}
fn stats(m: &Value) {
    let Some(e) = id("meters") else { return };
    let bar = |n: &str, p: f64, t: String, more: &str| format!("<span class=meter title=\"{}\"><b>{n}</b><i><u style=\"width:{:.0}%\" class={}></u></i><em>{p:.0}%</em>{}</span>", esc(&t), p.clamp(0.0, 100.0), if p > 90.0 { "hot" } else { "ok" }, if more.is_empty() { String::new() } else { format!("<small>{}</small>", esc(more)) });
    let (r, rt) = (m["ram"].as_f64().unwrap_or(0.0), m["ram_total"].as_f64().unwrap_or(1.0));
    let mut h = bar("CPU", m["cpu"].as_f64().unwrap_or(0.0), "Processor load".into(), "") + &bar("RAM", 100.0 * r / rt, format!("{r:.1} of {rt:.1} GB"), &format!("of {rt:.0} GB"));
    for g in m["gpus"].as_array().into_iter().flatten() {
        let (n, u, t) = (g[0].as_str().unwrap_or("GPU"), g[2].as_f64().unwrap_or(0.0), g[3].as_f64().unwrap_or(1.0));
        h += &bar("GPU", g[1].as_f64().unwrap_or(0.0), n.into(), n.trim_start_matches("NVIDIA ").trim_start_matches("GeForce "));
        h += &bar("VRAM", 100.0 * u / t.max(0.1), format!("{n}: {u:.1} of {t:.1} GB"), &format!("of {t:.0} GB"));
    }
    e.set_inner_html(&h);
    envs::gpu(m["gpus"][0][0].as_str());
}
/// End the installed program; there is no window to close.
fn quit() {
    let calc = body().class_list().contains("calc");
    if !win().confirm_with_message(if calc { "Close uMLIP-Interactive? The calculation running in the interface is ended; background jobs go on." } else { "Close uMLIP-Interactive? Background jobs go on." }).unwrap_or(false) { return; }
    fetch("POST", "/api/quit", None, false, |_| { let _ = body().class_list().add_1("over"); body().set_inner_html("<div id=boot><b>uMLIP-Interactive is closed.</b><span>You can close this window. Start it again from the menu.</span></div>"); win().close().ok(); }, |e| toast(&format!("⚠️ {e}")));
}
fn busy(on: bool) { let _ = body().class_list().toggle_with_force("busy", on); }

// ---- sending --------------------------------------------------------------
fn flush() {
    APP.with(|a| {
        let mut a = a.borrow_mut();
        a.queued = false;
        if a.changes.is_empty() { return; }
        let c = std::mem::take(&mut a.changes);
        send(&mut a, c, None);
    });
}
fn send(a: &mut App, changes: Map<String, Value>, click: Option<&str>) {
    let Some(ws) = a.ws.as_ref().filter(|w| w.ready_state() == 1) else { a.changes.extend(changes); return };
    a.seq += 1;
    let n = a.seq;
    LOCAL.with(|l| for (k, v) in &changes { l.borrow_mut().insert(k.clone(), (n, v.clone())); });
    let _ = ws.send_with_str(&json!({"seq": n, "changes": changes, "click": click}).to_string());
    a.sent_at = js_sys::Date::now();
    later(180, move || if APP.with(|a| a.borrow().acked < n) { busy(true) });
}
/// A widget got a new value: show it, tell Python.
fn change(wid: &str, v: Value) {
    APP.with(|a| {
        let mut a = a.borrow_mut();
        let found = a.main.as_mut().is_some_and(|n| render::set_local(n, wid, &v)) || a.side.as_mut().is_some_and(|n| render::set_local(n, wid, &v));
        if !found { return; }
        LOCAL.with(|l| l.borrow_mut().insert(wid.into(), (u64::MAX, v.clone())));
        a.changes.insert(wid.into(), v);
        if !a.queued { a.queued = true; later(0, flush); }
    });
}
fn press(wid: &str) { APP.with(|a| { let mut a = a.borrow_mut(); a.queued = false; let c = std::mem::take(&mut a.changes); send(&mut a, c, Some(wid)); }); }
fn props(wid: &str) -> Option<Value> { APP.with(|a| { let a = a.borrow(); a.main.as_ref().and_then(|n| render::find(n, wid)).or_else(|| a.side.as_ref().and_then(|n| render::find(n, wid))) }) }

// ---- number fields ----------------------------------------------------------
fn number(wid: &str, text: Option<String>, step: f64) {
    let Some(p) = props(wid) else { return };
    let cur = p["v"].as_f64();
    let typed = text.map(|t| t.trim().replace(',', "."));
    let base = match &typed { Some(t) if t.is_empty() && p["v"].is_null() => None, Some(t) => t.parse::<f64>().ok().filter(|v| v.is_finite()).or(cur), None => cur };
    let shown = cur.map(|_| render::number_text(&p));
    // text left as displayed must not round the stored value
    let base = if typed.is_some() && typed == shown { cur } else { base };
    let Some(mut v) = base.or((step != 0.0).then(|| p["min"].as_f64().unwrap_or(0.0))) else { return };
    if step != 0.0 { let st = p["step"].as_f64().unwrap_or(1.0); v = ((v + step * st) / st * 1e6).round() / 1e6 * st; v = format!("{v:.12}").parse().unwrap_or(v); }
    if let Some(a) = p["min"].as_f64() { v = v.max(a); }
    if let Some(b) = p["max"].as_f64() { v = v.min(b); }
    let val = if flag(&p, "int") { json!(v.round() as i64) } else { json!(v) };
    if Some(v) == cur { change_view_only(wid, val); } else { change(wid, val); }
}
fn change_view_only(wid: &str, v: Value) { APP.with(|a| { let mut a = a.borrow_mut(); let _ = a.main.as_mut().is_some_and(|n| render::set_local(n, wid, &v)) || a.side.as_mut().is_some_and(|n| render::set_local(n, wid, &v)); }); }

// ---- option lists -----------------------------------------------------------
fn close_pop() { if let Some(p) = id("pop") { let b = attr(&p, "data-for"); p.remove(); let _ = b; } }
fn open_pop(w: &Element) {
    close_pop();
    let wid = attr(w, "data-w");
    let Some(p) = props(&wid) else { return };
    let multi = attr(w, "data-k") == "multiselect";
    let o: Vec<String> = p["opts"].as_array().into_iter().flatten().map(|x| x.as_str().unwrap_or("").into()).collect();
    let pop = el("div", "pop");
    pop.set_id("pop");
    let _ = pop.set_attribute("data-for", &wid);
    let on = |i: usize| if multi { p["v"].as_array().is_some_and(|a| a.contains(&json!(i))) } else { p["v"].as_u64() == Some(i as u64) };
    let list: String = o.iter().enumerate().map(|(i, t)| format!("<div role=option data-pick={i} aria-selected={}>{}</div>", on(i), render::dated(t))).collect();
    pop.set_inner_html(&format!("<input type=search placeholder=\"Type to filter {} options\" aria-label=Filter {}><div class=poplist role=listbox>{list}</div>", o.len(), if o.len() > 7 { "" } else { "class=mini" }));
    let _ = body().append_child(&pop);
    let anchor = q(w, ".combo").unwrap_or(w.clone().unchecked_into());
    let (r, vh) = (anchor.get_bounding_client_rect(), win().inner_height().ok().and_then(|x| x.as_f64()).unwrap_or(800.0));
    let vw = win().inner_width().ok().and_then(|x| x.as_f64()).unwrap_or(1200.0);
    let (below, above) = (vh - r.bottom() - 12.0, r.top() - 12.0);
    let up = below < 260.0 && above > below;
    let width = r.width().max(260.0).min(vw - 16.0);
    let _ = pop.set_attribute("style", &format!("left:{}px;min-width:{width}px;max-height:{}px;{}", r.left().min(vw - width - 8.0).max(8.0), (if up { above } else { below }).min(440.0), if up { format!("bottom:{}px", vh - r.top() + 4.0) } else { format!("top:{}px", r.bottom() + 4.0) }));
    let cur = q(&pop, "[aria-selected=true]").or(q(&pop, "[role=option]"));
    if let Some(c) = cur { let _ = c.class_list().add_1("at"); near(&c); }
    if let Some(i) = q(&pop, "input") { let _ = i.focus(); }
}
fn near(e: &Element) { let o = web_sys::ScrollIntoViewOptions::new(); js_sys::Reflect::set(&o, &"block".into(), &"nearest".into()).ok(); e.scroll_into_view_with_scroll_into_view_options(&o); }
fn pick(i: usize) {
    let Some(pop) = id("pop") else { return };
    let wid = attr(&pop, "data-for");
    let Some(p) = props(&wid) else { return };
    if s(&p, "t") == "multiselect" {
        let mut v = p["v"].as_array().cloned().unwrap_or_default();
        if let Some(k) = v.iter().position(|x| *x == json!(i)) { v.remove(k); } else { v.push(json!(i)); }
        if let Some(e) = q(&pop, &format!("[data-pick='{i}']")) { let _ = e.set_attribute("aria-selected", &v.contains(&json!(i)).to_string()); }
        change(&wid, json!(v));
    } else { close_pop(); change(&wid, json!(i)); if let Some(b) = widget(&wid).and_then(|w| q(&w, "[data-combo]")) { let _ = b.focus(); } }
}
fn widget(wid: &str) -> Option<Element> { all(&body(), "[data-w]").into_iter().find(|e| attr(e, "data-w") == wid) }

// ---- uploads ----------------------------------------------------------------
fn listed(f: &web_sys::FileList) -> Vec<web_sys::File> { (0..f.length()).filter_map(|i| f.get(i)).collect() }
/// The example structures, loaded like files of the user.
fn examples(w: Element) {
    const NAMES: [&str; 3] = ["alpha-Ti.cif", "beta-Ti.cif", "SrTiO3-cubic.cif"];
    let got: Rc<RefCell<Vec<Option<web_sys::File>>>> = Rc::new(RefCell::new(vec![None; 3]));
    for (i, n) in NAMES.iter().enumerate() {
        let (got, w) = (got.clone(), w.clone());
        fetch("GET", &format!("/examples/{n}"), None, false, move |t| {
            got.borrow_mut()[i] = web_sys::File::new_with_str_sequence(&js_sys::Array::of1(&t.into()), n).ok();
            let all: Option<Vec<_>> = got.borrow().iter().cloned().collect();
            if let Some(f) = all { upload(&w, f); }
        }, |e| toast(&format!("⚠️ The examples could not be loaded: {e}")));
    }
}
fn upload(w: &Element, files: Vec<web_sys::File>) {
    let wid = attr(w, "data-w");
    if files.is_empty() { return; }
    if props(&wid).is_some_and(|p| flag(&p, "disabled")) { toast("Structures can be changed after the calculation ends."); return; }
    let form = web_sys::FormData::new().unwrap();
    for f in &files { let _ = form.append_with_blob_and_filename("file", f, &f.name()); }
    let _ = w.class_list().add_1("loading");
    let w2 = w.clone();
    fetch("POST", "/upload", Some(form.into()), false, move |r| {
        let _ = w2.class_list().remove_1("loading");
        let new: Vec<Value> = serde_json::from_str(&r).unwrap_or_default();
        for (i, f) in new.iter().enumerate() { if let Some(x) = files.get(i).filter(|x| x.size() < 3e7) { local_text(x, s(f, "id").into(), wid.clone()); } }
        let Some(p) = props(&wid) else { return };
        let mut v = if flag(&p, "multiple") { p["v"].as_array().cloned().unwrap_or_default() } else { vec![] };
        // the same file again replaces the earlier one
        v.retain(|o| !new.iter().any(|f| s(f, "name") == s(o, "name")));
        v.extend(new);
        change(&wid, json!(v));
    }, { let w = w.clone(); move |e| { let _ = w.class_list().remove_1("loading"); toast(&format!("⚠️ Upload failed: {e}")); } });
}
fn read_text(f: &web_sys::File, done: impl FnOnce(String) + 'static) {
    let cb = Closure::once_into_js(move |t: JsValue| done(t.as_string().unwrap_or_default()));
    let _ = js_then(&f.text(), cb.unchecked_ref(), &noop());
}
/// Parse an uploaded structure right here: formula and 3D view without Python.
fn local_text(f: &web_sys::File, fid: String, wid: String) {
    let name = f.name();
    read_text(f, move |t| {
        let Ok(fr) = umlip_core::parse(&name, &t) else { return };
        let info = format!("{} · {} atoms{}", fr[0].formula().replace(' ', ""), fr[0].z.len(), if fr.len() > 1 { format!(" · {} frames", fr.len()) } else { String::new() });
        render::PARSED.with(|p| p.borrow_mut().insert(fid.clone(), info));
        panels::TEXTS.with(|p| p.borrow_mut().insert(fid, (name, t)));
        if let Some(p) = props(&wid) { change_view_only(&wid, p["v"].clone()); }
    });
}

fn theme(t: &str) { let _ = doc().document_element().unwrap().set_attribute("data-theme", t); store_set("theme", t); redraw_all(); }
fn side_width(w: f64) { let _ = doc().document_element().unwrap().unchecked_into::<web_sys::HtmlElement>().style().set_property("--side", &format!("{}px", w.clamp(260.0, 720.0))); }
/// Replacing a focused field fires its events in the middle of a render; those
/// repeat what was already handled.
fn idle() -> bool { APP.with(|a| a.try_borrow_mut().is_ok()) }
fn target(e: &Event) -> Option<Element> { if !idle() { return None; } let n: web_sys::Node = e.target()?.dyn_into().ok()?; n.dyn_ref::<Element>().cloned().or_else(|| n.parent_element()) }
fn w_of(e: &Element) -> Option<(Element, String, String)> { let w = closest(e, "[data-w]")?; let (a, b) = (attr(&w, "data-w"), attr(&w, "data-k")); Some((w, a, b)) }
fn val(e: &Element) -> String { e.dyn_ref::<HtmlInputElement>().map(|i| i.value()).or_else(|| e.dyn_ref::<web_sys::HtmlTextAreaElement>().map(|t| t.value())).unwrap_or_default() }

/// Open the main tab whose name contains `name`.
fn tab(name: &str) {
    panels::toggle_jobs(Some(false));
    let Some(ts) = id("main").and_then(|m| q(&m, ":scope > .tabs")) else { return };
    if let Some(b) = all(&ts, ":scope > .tablist > button").into_iter().find(|b| attr(b, "data-label").contains(name)) { render::select_tab(&ts, attr(&b, "data-tab").parse().unwrap_or(0)); win().scroll_to_with_x_and_y(0.0, 0.0); }
}

/// Go on to the next main tab by itself, but only from where the user was left:
/// somebody who went elsewhere meanwhile is not disturbed. True when done.
pub fn follow(from: &[&str], to: &str) -> bool {
    let Some(ts) = id("main").and_then(|m| q(&m, ":scope > .tabs")) else { return false };
    let at = q(&ts, ":scope > .tablist > [aria-selected=true]").map(|b| attr(&b, "data-label")).unwrap_or_default();
    if !from.iter().any(|f| at.contains(f)) { return false; }
    let Some(b) = all(&ts, ":scope > .tablist > button").into_iter().find(|b| attr(b, "data-label").contains(to)) else { return false };
    render::select_tab(&ts, attr(&b, "data-tab").parse().unwrap_or(0));
    win().scroll_to_with_x_and_y(0.0, 0.0);
    true
}

fn click(t: &Element) {
    let has = |k: &str| closest(t, &format!("[{k}]"));
    if let Some(o) = has("data-pick") { return pick(attr(&o, "data-pick").parse().unwrap_or(0)); }
    // a click beside the jobs panel closes it, and still does what it was meant for
    if panels::is_open() && closest(t, "#drawer,#overlay,#pop,#toasts,#run,#tourcard,[data-ui=jobs]").is_none() { panels::toggle_jobs(Some(false)); }
    let in_pop = closest(t, "#pop").is_some();
    if let Some(c) = has("data-combo") { if let Some((w, wid, _)) = w_of(&c) { let open = id("pop").is_some_and(|p| attr(&p, "data-for") == wid); if open { close_pop() } else { open_pop(&w) } } return; }
    if !in_pop { close_pop(); }
    if envs::click(t) || panels::click(t) { return; }
    if let Some(b) = has("data-ui") {
        match attr(&b, "data-ui").as_str() {
            "side" => { let off = body().class_list().toggle("noside").unwrap_or(false); store_set("side", if off { "off" } else { "on" }); }
            "theme" => theme(if dark() { "light" } else { "dark" }),
            "run-stop" => if let Some(w) = run::stop() { press(&w) },
            "run-hide" => run::hide(),
            "run-log" => tab("Console"), "run-results" => { run::hide(); tab("Results") }
            "jobs" => panels::toggle_jobs(None), "view" => panels::open_viewer(), "find" => panels::open_search(), "envs" => envs::open(), "quit" => quit(), _ => {}
        }
    } else if let Some(b) = has("data-do") { if let (Some((_, sf)), "BUTTON") = (surface_of(&b), b.tag_name().as_str()) { sf.borrow_mut().action(&attr(&b, "data-do"), ""); } }
    else if let Some(b) = has("data-tab") { if let Some(ts) = closest(&b, ".tabs") { render::select_tab(&ts, attr(&b, "data-tab").parse().unwrap_or(0)); } }
    else if has("data-click").is_some() { if let Some((_, wid, _)) = w_of(t) { if wid == "k:_umlip_jobs_choose" { panels::place_dialog(); } else { press(&wid); } } }
    else if let Some(b) = has("data-step") { if let Some((w, wid, _)) = w_of(&b) { let txt = q(&w, "input").map(|i| val(&i)); let _ = w.remove_attribute("data-dirty"); number(&wid, txt, attr(&b, "data-step").parse().unwrap_or(0.0)); } }
    else if let Some(b) = has("data-drop") { if let Some((_, wid, _)) = w_of(&b) { if let Some(p) = props(&wid) { let i = json!(attr(&b, "data-drop").parse::<u64>().unwrap_or(0)); change(&wid, json!(p["v"].as_array().into_iter().flatten().filter(|x| **x != i).collect::<Vec<_>>())); } } }
    else if has("data-examples").is_some() { if let Some((w, ..)) = w_of(t) { examples(w); } }
    else if has("data-tour").is_some() { tour::start(); }
    else if let Some(b) = has("data-unfile") { if let Some((_, wid, _)) = w_of(&b) { if let Some(p) = props(&wid) { let i = attr(&b, "data-unfile"); change(&wid, json!(p["v"].as_array().into_iter().flatten().filter(|x| s(x, "id") != i).collect::<Vec<_>>())); } } }
    else if let Some(b) = has("data-copy") { if let Some(p) = closest(&b, ".code").and_then(|c| q(&c, ".src")) { let _ = win().navigator().clipboard().write_text(&p.text_content().unwrap_or_default()); b.set_text_content(Some("Copied")); later(1500, move || b.set_text_content(Some("Copy"))); } }
    else if let Some(h) = has("data-sort") { render::table_do(&h, "sort", attr(&h, "data-sort").parse().unwrap_or(0)); }
    else if has("data-more").is_some() { render::table_do(t, "more", 0); }
    else if has("data-csv").is_some() { render::table_do(t, "csv", 0); }
}

/// A control was changed (checkbox, radio, slider released, text committed).
fn commit(t: &Element) {
    if envs::change(t) { return; }
    let name = attr(t, "data-do");
    if !name.is_empty() { if let Some((_, sf)) = surface_of(t) { sf.borrow_mut().action(&name, &val(t)); } return; }
    if t.has_attribute("data-local") || t.has_attribute("data-find") || closest(t, "#pop,#overlay").is_some() {
        if t.has_attribute("data-local") { if let Some(f) = t.unchecked_ref::<HtmlInputElement>().files().and_then(|f| f.get(0)) { open_local(&f); } }
        return;
    }
    if t.id() == "env" { return environment(t); }
    let Some((w, wid, k)) = w_of(t) else { return };
    let _ = w.remove_attribute("data-dirty");
    let inp = t.dyn_ref::<HtmlInputElement>();
    match k.as_str() {
        "checkbox" => change(&wid, json!(inp.is_some_and(|i| i.checked()))),
        "radio" => change(&wid, json!(attr(t, "data-opt").parse::<u64>().unwrap_or(0))),
        "select_slider" => change(&wid, json!(val(t).parse::<u64>().unwrap_or(0))),
        "slider" => {
            let int = props(&wid).is_some_and(|p| flag(&p, "int"));
            let mut v: Vec<f64> = all(&w, "input").iter().filter_map(|i| val(i).parse().ok()).collect();
            v.sort_by(f64::total_cmp);
            let j: Vec<Value> = v.iter().map(|x| if int { json!(*x as i64) } else { json!(x) }).collect();
            change(&wid, if j.len() == 1 { j[0].clone() } else { json!(j) });
        }
        "number" => number(&wid, Some(val(t)), 0.0),
        "text_input" | "text_area" => if props(&wid).is_some_and(|p| p["v"] != json!(val(t))) { change(&wid, json!(val(t))) },
        "upload" => if let Some(f) = inp.and_then(|i| i.files()) { upload(&w, listed(&f)) },
        _ => {}
    }
}
fn open_local(f: &web_sys::File) { let n = f.name(); read_text(f, move |t| panels::show_text(&n, &t)); }
fn environment(t: &Element) {
    let sel: web_sys::HtmlSelectElement = t.clone().unchecked_into();
    let (new, old) = (sel.value(), attr(t, "data-cur"));
    let calc = body().class_list().contains("calc");
    let ask = format!("Restart Python in {}?\n\nLoaded structures and current settings are cleared{}", new, if calc { ", and the calculation running in the interface is ended." } else { ". Background jobs are not affected." });
    if !win().confirm_with_message(&ask).unwrap_or(false) { sel.set_value(&old); return; }
    let _ = t.set_attribute("data-cur", &new);
    busy(true);
    fetch("POST", "/api/env", Some(JsValue::from_str(&json!({"python": new}).to_string())), true, |_| {}, |e| toast(&format!("⚠️ {e}")));
}

fn input(t: &Element) {
    if closest(t, "#pop").is_some() {
        let (f, pop) = (val(t).to_lowercase(), id("pop").unwrap());
        let mut first = true;
        for o in all(&pop, "[data-pick]") { let hit = f.split_whitespace().all(|w| o.text_content().unwrap_or_default().to_lowercase().contains(w)); let _ = o.class_list().toggle_with_force("off", !hit); let _ = o.class_list().toggle_with_force("at", hit && first); if hit { first = false; } }
        return;
    }
    if t.has_attribute("data-find") { return find_code(t, false); }
    if attr(t, "data-do") == "frame" { return commit(t); }
    let Some((w, wid, k)) = w_of(t) else { return };
    match k.as_str() {
        "slider" | "select_slider" => if let (Some(o), Some(p)) = (q(&w, "output"), props(&wid)) {
            let _ = w.set_attribute("data-dirty", "");
            let v: Vec<f64> = all(&w, "input").iter().filter_map(|i| val(i).parse().ok()).collect();
            o.set_text_content(Some(&if k == "slider" { v.iter().map(|x| render::slide_text(&p, *x)).collect::<Vec<_>>().join(" – ") } else { p["opts"][v.first().copied().unwrap_or(0.0) as usize].as_str().unwrap_or("").into() }));
        },
        "number" | "text_input" | "text_area" => { let _ = w.set_attribute("data-dirty", ""); }
        _ => {}
    }
}
/// Find in a code box: select the next match, count them.
fn find_code(t: &Element, next: bool) {
    let Some(c) = closest(t, ".code") else { return };
    let (Some(src), Some(n), Some(bx)) = (q(&c, ".src"), q(&c, ".found"), q(&c, ".codebox")) else { return };
    let (text, w) = (src.text_content().unwrap_or_default().to_lowercase(), val(t).to_lowercase());
    if w.is_empty() { n.set_text_content(None); return; }
    let hits: Vec<usize> = text.match_indices(&w).map(|x| x.0).collect();
    let at = if next { (attr(t, "data-at").parse::<usize>().unwrap_or(0) + 1) % hits.len().max(1) } else { 0 };
    let _ = t.set_attribute("data-at", &at.to_string());
    n.set_text_content(Some(&if hits.is_empty() { "0".to_string() } else { format!("{}/{}", at + 1, hits.len()) }));
    if let Some(&h) = hits.get(at) {
        let line = text[..h].matches('\n').count() as f64;
        let total = text.matches('\n').count() as f64 + 1.0;
        bx.set_scroll_top((src.scroll_height() as f64 * line / total - bx.client_height() as f64 / 2.0).max(0.0) as i32);
        let m = q(&c, ".hit").unwrap_or_else(|| { let m = el("div", "hit"); let _ = bx.append_child(&m); m.unchecked_into() });
        let lh = src.client_height() as f64 / total;
        let _ = m.set_attribute("style", &format!("top:{}px;height:{lh}px", line * lh + src.offset_top() as f64));
    } else if let Some(m) = q(&c, ".hit") { m.remove(); }
}

fn pos(e: &MouseEvent, c: &Element) -> (f64, f64) { let r = c.get_bounding_client_rect(); (e.client_x() as f64 - r.left(), e.client_y() as f64 - r.top()) }

fn events() {
    let d = doc();
    on(&d, "click", |e: MouseEvent| if let Some(t) = target(&e) { click(&t) });
    on(&d, "change", |e: Event| if let Some(t) = target(&e) {
        if t.has_attribute("data-group") { panels::set_group(&t.unchecked_into::<web_sys::HtmlSelectElement>().value()); } else if t.id() == "joblimit" { panels::set_limit(&t.unchecked_into::<web_sys::HtmlSelectElement>().value()); } else { commit(&t) }
    });
    on(&d, "input", |e: Event| if let Some(t) = target(&e) { input(&t) });
    on(&d, "keydown", |e: KeyboardEvent| {
        let Some(t) = target(&e) else { return };
        let k = e.key();
        if (e.ctrl_key() || e.meta_key()) && k.eq_ignore_ascii_case("k") { e.prevent_default(); return panels::open_search(); }
        if k == "Escape" { if id("pop").is_some() { close_pop() } else if !panels::close_overlay() { panels::toggle_jobs(Some(false)) } return; }
        if let Some(pop) = closest(&t, "#pop") {
            let o: Vec<Element> = all(&pop, "[data-pick]:not(.off)");
            let at = o.iter().position(|x| x.class_list().contains("at")).unwrap_or(0);
            let go = match k.as_str() { "ArrowDown" => (at + 1).min(o.len().saturating_sub(1)), "ArrowUp" => at.saturating_sub(1), "Enter" => { e.prevent_default(); if let Some(x) = o.get(at) { pick(attr(x, "data-pick").parse().unwrap_or(0)); } return; } "Tab" => return close_pop(), _ => return };
            e.prevent_default();
            if let (Some(a), Some(b)) = (o.get(at), o.get(go)) { let _ = a.class_list().remove_1("at"); let _ = b.class_list().add_1("at"); near(b); }
            return;
        }
        if t.has_attribute("data-find") && k == "Enter" { return find_code(&t, true); }
        if attr(&t, "role") == "tab" && matches!(k.as_str(), "ArrowRight" | "ArrowLeft") { if let Some(n) = if k == "ArrowRight" { t.next_element_sibling() } else { t.previous_element_sibling() } { let n: web_sys::HtmlElement = n.unchecked_into(); n.click(); let _ = n.focus(); } return; }
        if let Some((w, wid, kind)) = w_of(&t) {
            match (kind.as_str(), k.as_str()) {
                ("number", "ArrowUp" | "ArrowDown") => { e.prevent_default(); let _ = w.remove_attribute("data-dirty"); number(&wid, Some(val(&t)), if k == "ArrowUp" { 1.0 } else { -1.0 } * if e.shift_key() { 10.0 } else { 1.0 }); }
                ("number" | "text_input", "Enter") => commit(&t),
                ("text_area", "Enter") if e.ctrl_key() => commit(&t),
                _ => {}
            }
        }
    });
    // plots and 3D views
    on(&d, "pointerdown", |e: PointerEvent| {
        let Some(t) = target(&e) else { return };
        if t.id() == "grip" { e.prevent_default(); let _ = t.set_pointer_capture(e.pointer_id()); let _ = body().class_list().add_1("sizing"); return; }
        if t.tag_name() != "CANVAS" || e.button() > 2 { return; }
        if let Some((h, sf)) = surface_of(&t) {
            let p = pos(&e, &t);
            let _ = t.set_pointer_capture(e.pointer_id());
            sf.borrow_mut().down(p.0, p.1);
            PRESS.with(|x| *x.borrow_mut() = Some((h, sf, t, e.button() != 0)));
        }
    });
    on(&d, "pointermove", |e: PointerEvent| {
        if body().class_list().contains("sizing") { side_width(e.client_x() as f64); return; }
        let cur = PRESS.with(|x| x.borrow().as_ref().map(|x| (x.1.clone(), x.2.clone(), x.3)));
        if let Some((sf, c, right)) = cur { let p = pos(&e, &c); sf.borrow_mut().drag(p.0, p.1, e.shift_key() || right); return; }
        if let Some(t) = target(&e).filter(|t| t.tag_name() == "CANVAS") { if let Some((_, sf)) = surface_of(&t) { let p = pos(&e, &t); sf.borrow_mut().hover(p.0, p.1); } }
    });
    for ev in ["pointerup", "pointercancel"] { on(&d, ev, |e: PointerEvent| {
        if body().class_list().contains("sizing") { let _ = body().class_list().remove_1("sizing"); store_set("sidew", &(e.client_x() as f64).to_string()); redraw_all(); return; }
        if let Some((_, sf, c, _)) = PRESS.with(|x| x.borrow_mut().take()) { let p = pos(&e, &c); sf.borrow_mut().up(p.0, p.1); }
    }); }
    on(&d, "pointerout", |e: PointerEvent| if let Some(t) = target(&e).filter(|t| t.tag_name() == "CANVAS") { if let Some((_, sf)) = surface_of(&t) { if let Ok(mut s) = sf.try_borrow_mut() { s.leave(); } } });
    on(&d, "dblclick", |e: MouseEvent| if let Some(t) = target(&e).filter(|t| t.tag_name() == "CANVAS") { if let Some((_, sf)) = surface_of(&t) { sf.borrow_mut().reset(); } });
    on(&d, "contextmenu", |e: MouseEvent| if target(&e).is_some_and(|t| t.tag_name() == "CANVAS") { e.prevent_default() });
    on(&d, "wheel", |e: web_sys::WheelEvent| if let Some(t) = target(&e).filter(|t| t.tag_name() == "CANVAS") { if let Some((_, sf)) = surface_of(&t) { if sf.borrow_mut().wheel(e.delta_y(), e.ctrl_key() || e.shift_key()) { e.prevent_default(); } } });
    // files dropped anywhere else must not navigate away
    on(&d, "dragover", |e: web_sys::DragEvent| { e.prevent_default(); let _ = body().class_list().add_1("dragging"); if let Some(x) = target(&e).and_then(|t| closest(&t, ".drop")) { let _ = x.class_list().add_1("over"); } });
    on(&d, "dragleave", |e: web_sys::DragEvent| { if e.related_target().is_none() { let _ = body().class_list().remove_1("dragging"); } if let Some(x) = target(&e).and_then(|t| closest(&t, ".drop")) { let _ = x.class_list().remove_1("over"); } });
    on(&d, "drop", |e: web_sys::DragEvent| {
        e.prevent_default();
        let _ = body().class_list().remove_1("dragging");
        let (Some(t), Some(f)) = (target(&e), e.data_transfer().and_then(|d| d.files())) else { return };
        if let Some(x) = closest(&t, ".drop") { let _ = x.class_list().remove_1("over"); }
        if closest(&t, "#overlay").is_some() { if let Some(f) = f.get(0) { open_local(&f); } return; }
        // a structure dropped anywhere goes to the structure uploader
        let w = w_of(&t).filter(|w| w.2 == "upload").map(|w| w.0).or_else(|| all(&body(), "[data-card=Structures] [data-k=upload]").into_iter().next());
        if let Some(w) = w { upload(&w, listed(&f)); }
    });
    // help bubbles
    let tip = |e: &Element| {
        hide_tip();
        let b = el("div", "bubble");
        b.set_id("bubble");
        b.set_inner_html(&md::render(&attr(e, "data-help"), false));
        let _ = body().append_child(&b);
        let (r, w) = (e.get_bounding_client_rect(), b.unchecked_ref::<web_sys::HtmlElement>());
        let vw = win().inner_width().ok().and_then(|x| x.as_f64()).unwrap_or(1200.0);
        let vh = win().inner_height().ok().and_then(|x| x.as_f64()).unwrap_or(800.0);
        let top = if r.bottom() + 8.0 + w.offset_height() as f64 > vh { (r.top() - 8.0 - w.offset_height() as f64).max(4.0) } else { r.bottom() + 8.0 };
        let _ = b.set_attribute("style", &format!("left:{}px;top:{top}px", (r.left() - 20.0).min(vw - w.offset_width() as f64 - 10.0).max(6.0)));
    };
    let tip = Rc::new(tip);
    for ev in ["mouseover", "focusin"] { let tip = tip.clone(); on(&d, ev, move |e: Event| match target(&e).and_then(|t| closest(&t, "[data-help]")) { Some(h) => tip(&h), None => hide_tip() }); }
    on(&win(), "pagehide", |_: Event| goodbye());
    on(&win(), "scroll", |_: Event| hide_tip());
    on(&win(), "resize", |_: Event| close_pop());
}
fn hide_tip() { if let Some(b) = id("bubble") { b.remove(); } }
