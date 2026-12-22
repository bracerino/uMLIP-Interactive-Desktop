//! Element tree -> DOM. Unchanged nodes are not touched; changed ones are
//! patched in place, so focus, scrolling, open sections and zoom survive.
use crate::{dom::*, md, plot, viewer};
use serde_json::{json, Value};
use std::{cell::RefCell, collections::HashMap, rc::Rc};
use wasm_bindgen::JsCast;
use web_sys::Element;

/// Parsed element: own properties and children.
pub struct Spec { pub v: Value, pub c: Option<Vec<Spec>> }
impl Spec {
    pub fn from(mut v: Value) -> Spec {
        let c = v.as_object_mut().and_then(|o| o.shift_remove("c")).map(|c| match c { Value::Array(a) => a.into_iter().map(Spec::from).collect(), _ => vec![] });
        Spec { v, c }
    }
    fn t(&self) -> &str { s(&self.v, "t") }
    /// Same key = same element, possibly with new content.
    fn key(&self) -> String {
        let l = |k: &str| s(&self.v, k).chars().filter(|c| !c.is_ascii_digit()).collect::<String>();
        match self.t() { t @ ("expander" | "metric") => format!("{t}|{}", l("label")), "heading" => format!("h|{}", l("body")), "cols" => format!("cols{}", self.c.as_ref().map_or(0, Vec::len)), t => format!("{t}|{}", s(&self.v, "wid")) }
    }
    fn signature(&self, h: &mut u64) {
        for b in self.t().bytes().chain(s(&self.v, "wid").bytes()).chain(s(&self.v, "label").bytes()) { *h = (*h ^ b as u64).wrapping_mul(0x100000001b3); }
        for c in self.c.iter().flatten() { c.signature(h); }
    }
    fn sig(&self) -> u64 { let mut h = 0xcbf29ce484222325; self.signature(&mut h); h }
}

enum Live { None, Plot(Rc<RefCell<plot::Plot>>), Table }
pub struct Node { v: Value, key: String, sig: u64, el: Element, kids: Option<(Element, Vec<Node>)>, live: Live, _h: Option<Handle> }

thread_local! {
    static BLOBS: RefCell<HashMap<String, Rc<Value>>> = Default::default();
    /// Values chosen here and not yet confirmed by Python: wid -> (seq, value).
    pub static LOCAL: RefCell<HashMap<String, (u64, Value)>> = Default::default();
    static TABLES: RefCell<HashMap<u32, (Rc<Value>, Option<(usize, bool)>, usize)>> = Default::default();
    /// Formula and size of uploaded structures, parsed in the browser.
    pub static PARSED: RefCell<HashMap<String, String>> = Default::default();
}
pub fn store_blobs(v: Value) { if let Value::Object(o) = v { BLOBS.with(|b| b.borrow_mut().extend(o.into_iter().map(|(k, v)| (k, Rc::new(v))))); } }
pub fn blob(v: &Value) -> Rc<Value> {
    match v["$b"].as_str() { Some(k) => BLOBS.with(|b| b.borrow().get(k).cloned()).unwrap_or_default(), None => Rc::new(v.clone()) }
}
/// Drop large contents no element refers to any more.
pub fn prune(roots: &[&Node]) {
    let mut used = std::collections::HashSet::new();
    fn walk(n: &Node, u: &mut std::collections::HashSet<String>) {
        for k in ["body", "data"] { if let Some(b) = n.v[k]["$b"].as_str() { u.insert(b.into()); } }
        for f in n.v["v"].as_array().into_iter().flatten() { if let Some(b) = f["data"]["$b"].as_str() { u.insert(b.into()); } }
        for c in n.kids.iter().flat_map(|k| &k.1) { walk(c, u); }
    }
    for r in roots { walk(r, &mut used); }
    BLOBS.with(|b| b.borrow_mut().retain(|k, _| used.contains(k)));
}
pub fn body_text(v: &Value) -> String { let b = blob(&v["body"]); b.as_str().unwrap_or("").into() }

fn create(sp: Spec, done: bool) -> Node {
    let (key, sig) = (sp.key(), sp.sig());
    let t = sp.t().to_string();
    let mut n = Node { key, sig, el: shell(&t, &sp.v), kids: None, live: Live::None, _h: None, v: sp.v };
    if let Some(c) = sp.c {
        let inner = q(&n.el, ":scope > .in").map_or(n.el.clone(), |e| e.into());
        let mut kids = vec![];
        reconcile(&inner, &mut kids, c, done);
        n.kids = Some((inner, kids));
        if t == "tabs" { select_tab(&n.el, 0); }
        if t == "cols" { widths(&n); }
    } else { fill(&mut n); }
    n
}

/// Outer element of a node.
fn shell(t: &str, v: &Value) -> Element {
    let e = match t {
        "expander" => {
            let d = el("details", "expander");
            if flag(v, "expanded") { let _ = d.set_attribute("open", ""); }
            d.set_inner_html("<summary></summary><div class=in></div>");
            d
        }
        "tabs" => { let d = el("div", "tabs"); d.set_inner_html("<div class=tablist role=tablist></div><div class=in></div>"); d }
        "spinner" => { let d = el("div", "spin"); d.set_inner_html("<div class=spinhead></div><div class=in></div>"); d }
        _ => el("div", &format!("n {t}")),
    };
    dress(&e, t, v);
    e
}
/// Properties of containers.
fn dress(e: &Element, t: &str, v: &Value) {
    match t {
        "expander" => if let Some(x) = q(e, ":scope > summary") { x.set_inner_html(&md::inline(s(v, "label"), false)); },
        "spinner" => if let Some(x) = q(e, ":scope > .spinhead") { x.set_inner_html(&format!("<i class=wheel></i>{}", md::inline(s(v, "text"), false))); },
        "tabs" => if let Some(x) = q(e, ":scope > .tablist") {
            let l: String = v["labels"].as_array().into_iter().flatten().enumerate().map(|(i, l)| { let l = l.as_str().unwrap_or(""); format!("<button type=button role=tab data-tab={i} data-label=\"{}\">{}</button>", esc(l), md::inline(l, false)) }).collect();
            x.set_inner_html(&l);
        },
        "box" => {
            let card = s(v, "card");
            e.set_class_name(if !card.is_empty() { "n box card" } else if flag(v, "border") { "n box border" } else { "n box" });
            if !card.is_empty() { let _ = e.set_attribute("data-card", card); let _ = e.set_attribute("role", "group"); let _ = e.set_attribute("aria-label", card); }
            let h = v["height"].as_f64().map_or(String::new(), |h| format!("height:{h}px;overflow:auto"));
            if h.is_empty() { let _ = e.remove_attribute("style"); } else { let _ = e.set_attribute("style", &h); }
        }
        _ => {}
    }
}
fn widths(n: &Node) {
    let w = n.v["w"].as_array();
    let t: Vec<String> = w.into_iter().flatten().map(|w| format!("minmax(0,{}fr)", w.as_f64().unwrap_or(1.0))).collect();
    let _ = n.el.set_attribute("style", &format!("grid-template-columns:{};{}", t.join(" "), match s(&n.v, "align") { "bottom" => "align-items:end", "center" => "align-items:center", _ => "" }));
    let _ = n.el.set_attribute("data-n", &t.len().to_string());
}

pub fn select_tab(tabs: &Element, i: usize) {
    let _ = tabs.set_attribute("data-at", &i.to_string());
    for (k, b) in all(tabs, ":scope > .tablist > button").iter().enumerate() { let _ = b.set_attribute("aria-selected", if k == i { "true" } else { "false" }); let _ = b.set_attribute("tabindex", if k == i { "0" } else { "-1" }); }
    for (k, p) in all(tabs, ":scope > .in > .tab").iter().enumerate() { let _ = p.class_list().toggle_with_force("off", k != i); }
}

fn patch(n: &mut Node, sp: Spec, done: bool) {
    n.sig = sp.sig();
    let t = sp.t().to_string();
    if let Some(c) = sp.c {
        if n.v != sp.v {
            let keep = (t == "tabs").then(|| { let i = attr(&n.el, "data-at"); q(&n.el, &format!(":scope > .tablist > [data-tab='{i}']")).map(|b| attr(&b, "data-label")).unwrap_or_default() });
            dress(&n.el, &t, &sp.v);
            let labels = sp.v["labels"].as_array().cloned().unwrap_or_default();
            n.v = sp.v;
            if let Some((inner, kids)) = &mut n.kids { reconcile(inner, kids, c, done); }
            if let Some(l) = keep { select_tab(&n.el, labels.iter().position(|x| x.as_str() == Some(&l)).unwrap_or(0)); }
            if t == "cols" { widths(n); }
            return;
        }
        if let Some((inner, kids)) = &mut n.kids { reconcile(inner, kids, c, done); }
        if t == "tabs" { let i = attr(&n.el, "data-at").parse().unwrap_or(0); select_tab(&n.el, i); }
        return;
    }
    if t == "log" && n.v != sp.v { n.v = sp.v; log(&n.el, &n.v); return; }
    if t == "progress" && n.v != sp.v && s(&n.v, "text").is_empty() == s(&sp.v, "text").is_empty() { n.v = sp.v; progress(&n.el, &n.v); return; }
    let touched = n.el.has_attribute("data-touched");
    if n.v == sp.v && !touched { return; }
    if n.el.has_attribute("data-dirty") || pending(s(&sp.v, "wid")) { n.v = sp.v; let _ = n.el.set_attribute("data-touched", ""); return; }
    n.v = sp.v;
    if let (Live::Plot(p), "plot") = (&n.live, t.as_str()) {
        let fig = blob(&n.v["data"]);
        if fig["frames"].is_null() || fig["frames"].as_array().is_some_and(|f| f.is_empty()) { p.borrow_mut().set(&fig); return; }
    }
    // keep the caret when the focused control is rebuilt
    let active = doc().active_element().filter(|a| n.el.contains(Some(a)));
    let (mark, caret) = active.as_ref().map_or((None, None), |a| {
        let sel = if a.has_attribute("data-opt") { format!("[data-opt='{}']", attr(a, "data-opt")) } else if a.has_attribute("data-step") { format!("[data-step='{}']", attr(a, "data-step")) } else { a.tag_name().to_lowercase() };
        (Some(sel), a.dyn_ref::<web_sys::HtmlInputElement>().and_then(|i| i.selection_start().ok().flatten()))
    });
    n.live = Live::None;
    n._h = None;
    fill(n);
    if let Some(e) = mark.and_then(|m| q(&n.el, &m)) {
        let _ = e.focus();
        if let (Some(c), Some(i)) = (caret, e.dyn_ref::<web_sys::HtmlInputElement>()) { let _ = i.set_selection_range(c, c); }
    }
}

/// Match new children to existing ones (longest common subsequence on keys).
pub fn reconcile(parent: &Element, old: &mut Vec<Node>, new: Vec<Spec>, done: bool) {
    let keys: Vec<(String, u64)> = new.iter().map(|s| (s.key(), s.sig())).collect();
    let (n, m) = (old.len(), new.len());
    let eq = |i: usize, j: usize| old[i].key == keys[j].0;
    let score = |i: usize, j: usize| if !eq(i, j) { 0u32 } else if old[i].sig == keys[j].1 { 3 } else { 1 };
    let mut pre = 0;
    while pre < n.min(m) && score(pre, pre) == 3 { pre += 1; }
    let (a, b) = (n - pre, m - pre);
    let mut tab = vec![0u32; (a + 1) * (b + 1)];
    for i in (0..a).rev() { for j in (0..b).rev() {
        let sc = score(pre + i, pre + j);
        let d = if sc > 0 { tab[(i + 1) * (b + 1) + j + 1] + sc } else { 0 };
        tab[i * (b + 1) + j] = d.max(tab[(i + 1) * (b + 1) + j]).max(tab[i * (b + 1) + j + 1]);
    } }
    let mut pair: Vec<Option<usize>> = (0..pre).map(Some).chain((0..b).map(|_| None)).collect();
    let (mut i, mut j) = (0, 0);
    while i < a && j < b {
        let sc = score(pre + i, pre + j);
        if sc > 0 && tab[i * (b + 1) + j] == tab[(i + 1) * (b + 1) + j + 1] + sc { pair[pre + j] = Some(pre + i); i += 1; j += 1; }
        else if tab[(i + 1) * (b + 1) + j] >= tab[i * (b + 1) + j + 1] { i += 1 } else { j += 1 }
    }
    let mut pool: Vec<Option<Node>> = std::mem::take(old).into_iter().map(Some).collect();
    let mut at = 0;
    for (sp, p) in new.into_iter().zip(pair) {
        match p {
            Some(i) => {
                for o in &mut pool[at..i] { if let Some(x) = o.take() { x.el.remove(); } }
                at = i + 1;
                let mut x = pool[i].take().unwrap();
                patch(&mut x, sp, done);
                old.push(x);
            }
            None => {
                let x = create(sp, done);
                let next = pool[at..].iter().flatten().next().map(|o| o.el.clone());
                let _ = parent.insert_before(&x.el, next.as_ref().map(|e| e.as_ref()));
                old.push(x);
            }
        }
    }
    // a page still being built keeps what comes later; a finished one does not
    for o in pool.drain(at..).flatten() { if done { o.el.remove(); } else { old.push(o); } }
}

pub fn root(el: &Element) -> Node { Node { v: json!({"t": "box"}), key: String::new(), sig: 0, el: el.clone(), kids: Some((el.clone(), vec![])), live: Live::None, _h: None } }
pub fn update_root(n: &mut Node, tree: Value, done: bool) { let sp = Spec::from(tree); if let Some((inner, kids)) = &mut n.kids { reconcile(inner, kids, sp.c.unwrap_or_default(), done); } }

// ---- leaves ---------------------------------------------------------------
pub fn pending(wid: &str) -> bool { !wid.is_empty() && LOCAL.with(|l| l.borrow().contains_key(wid)) }

fn help(v: &Value) -> String {
    let h = s(v, "help");
    if h.is_empty() { String::new() } else { format!("<span class=help tabindex=0 data-help=\"{}\" aria-label=Help>?</span>", esc(h)) }
}
fn label(v: &Value) -> String {
    if flag(v, "hide_label") || s(v, "label").is_empty() { return if v["help"].is_null() { String::new() } else { help(v) }; }
    format!("<div class=label><span>{}</span>{}</div>", md::inline(s(v, "label"), false), help(v))
}
pub fn number_text(v: &Value) -> String { v["v"].as_f64().map_or(String::new(), |x| md::printf(v["fmt"].as_str().unwrap_or("%g"), x)) }
fn opts(v: &Value) -> Vec<String> { v["opts"].as_array().into_iter().flatten().map(|o| o.as_str().unwrap_or("").to_string()).collect() }
pub fn size_text(b: f64) -> String { if b < 1024.0 { format!("{b:.0} B") } else if b < 1048576.0 { format!("{:.1} kB", b / 1024.0) } else { format!("{:.1} MB", b / 1048576.0) } }

/// Progress in place, so that the bar moves instead of being redrawn.
fn progress(e: &Element, v: &Value) {
    let p = v["value"].as_f64().unwrap_or(0.0) * 100.0;
    if let Some(i) = q(e, ".bar i") { let _ = i.style().set_property("width", &format!("{p:.2}%")); }
    if let Some(b) = q(e, ".bar") { let _ = b.set_attribute("aria-valuenow", &format!("{p:.0}")); }
    if let Some(l) = q(e, ".label") { l.set_inner_html(&md::inline(s(v, "text"), false)); }
}
/// Log in place: new lines are appended, and the view follows only when it is
/// already at the end (so it can be read and selected while it grows).
fn log(e: &Element, v: &Value) {
    let Some(p) = q(e, ".livelog") else { return };
    let (old, new) = (p.text_content().unwrap_or_default(), body_text(v));
    let new = new.as_str();
    if old != new {
        let end = p.scroll_top() + p.client_height() + 30 >= p.scroll_height();
        match new.strip_prefix(old.as_str()).filter(|_| !old.is_empty()) { Some(add) => { let _ = p.append_child(&web_sys::Text::new_with_data(add).unwrap()); } None => p.set_text_content(Some(new)) }
        if end { p.set_scroll_top(p.scroll_height()); }
    }
    if let Some(c) = q(e, ".logcut") { let n = v["cut"].as_u64().unwrap_or(0); c.set_text_content(Some(&if n > 0 { format!("{n} earlier lines not shown") } else { String::new() })); }
}
/// Menu entry "name<em space>date": the date goes to the right, muted.
pub fn dated(t: &str) -> String { match t.split_once('\u{2003}') { Some((n, d)) => format!("<span class=nm>{}</span><small class=when>{}</small>", esc(n), esc(d)), None => esc(t) } }
/// Buttons that end or remove something.
fn danger(label: &str) -> &'static str {
    let l = label.to_lowercase();
    if ["stop ", "clear all", "clear report", "delete", "remove", "stop calc"].iter().any(|w| l.contains(w)) { " danger" } else { "" }
}

fn fill(n: &mut Node) {
    let v = n.v.clone();
    let e = n.el.clone();
    let _ = e.remove_attribute("data-touched");
    let t = s(&v, "t").to_string();
    let wid = s(&v, "wid");
    if !wid.is_empty() { let _ = e.set_attribute("data-w", wid); let _ = e.set_attribute("data-k", &t); let _ = e.set_attribute("data-label", &md::plain(s(&v, "label"))); }
    let _ = e.class_list().toggle_with_force("disabled", flag(&v, "disabled"));
    let dis = if flag(&v, "disabled") { " disabled" } else { "" };
    let name = esc(&md::plain(s(&v, "label")));
    let html = match t.as_str() {
        "md" | "caption" => {
            let b = md::render(&body_text(&v), flag(&v, "html"));
            let only_style = b.trim_start().starts_with("<style") && b.trim_end().ends_with("</style>");
            let _ = e.class_list().toggle_with_force("ghost", only_style);
            b + &help(&v)
        }
        "text" => format!("<pre class=plain>{}</pre>", esc(&body_text(&v))),
        "heading" => { let l = v["level"].as_u64().unwrap_or(3); format!("<h{l}>{}{}</h{l}>", md::inline(&body_text(&v), false), help(&v)) }
        "alert" => { e.set_class_name(&format!("n alert {}", s(&v, "kind"))); let _ = e.set_attribute("role", if s(&v, "kind") == "error" { "alert" } else { "note" }); md::render(&body_text(&v), false) }
        "exception" => format!("<b>{}</b><details><summary>Details</summary><pre>{}</pre></details>", esc(s(&v, "head")), esc(&body_text(&v))),
        "hr" => "<hr>".into(),
        "log" => { e.set_inner_html("<pre class=livelog tabindex=0 aria-label=Log></pre><div class=\"caption logcut\"></div>"); log(&e, &v); if let Some(p) = q(&e, ".livelog") { p.set_scroll_top(p.scroll_height()); } return; }
        "code" => {
            let code = body_text(&v);
            let lines = code.matches('\n').count() + 1;
            let lang = s(&v, "lang");
            let tools = format!("<div class=codetools><span>{} · {lines} line{}</span><input type=search placeholder=\"Find in code\" data-find aria-label=\"Find in code\"><span class=found></span><button type=button data-copy>Copy</button></div>", esc(lang), if lines == 1 { "" } else { "s" });
            let nums: String = (1..=lines).map(|i| format!("{i}\n")).collect();
            format!("{}<div class=codebox><pre class=nums aria-hidden=true>{}</pre><pre class=src tabindex=0>{}</pre></div>", if lines > 3 { tools } else { String::new() }, if lines > 3 { nums } else { String::new() }, md::highlight(&code, lang))
        }
        "metric" => {
            let d = s(&v, "delta");
            let cls = if s(&v, "delta_color") == "off" || !d.trim_start_matches(['-', '+']).chars().next().is_some_and(|c| c.is_ascii_digit()) || d.contains('/') { "" } else { let up = !d.starts_with('-'); if up == (s(&v, "delta_color") != "inverse") { "up" } else { "down" } };
            let arrow = match (cls, d.starts_with('-')) { ("", _) => "", (_, true) => "↓ ", _ => "↑ " };
            format!("<div class=label><span>{}</span>{}</div><div class=mval>{}</div>{}", md::inline(s(&v, "label"), false), help(&v), md::inline(s(&v, "value"), false), if d.is_empty() { String::new() } else { format!("<div class=\"delta {cls}\">{arrow}{}</div>", esc(d.trim_start_matches('-'))) })
        }
        "progress" => { let p = v["value"].as_f64().unwrap_or(0.0) * 100.0; format!("{}<div class=bar role=progressbar aria-valuenow={p:.0}><i style=\"width:{p:.2}%\"></i></div>", if s(&v, "text").is_empty() { String::new() } else { format!("<div class=label>{}</div>", md::inline(s(&v, "text"), false)) }) }
        "image" => format!("<img src=\"{}\" alt=\"{1}\"><div class=cap>{1}</div>", esc(&body_text(&v)), esc(s(&v, "caption"))),
        "video" => {
            let u = s(&v, "url");
            let id: String = u.split_once("v=").map(|x| x.1).or(u.split_once("youtu.be/").map(|x| x.1)).unwrap_or("").chars().take_while(|c| c.is_ascii_alphanumeric() || "_-".contains(*c)).collect();
            if id.is_empty() { format!("<video controls src=\"{}\"></video>", esc(u)) } else { format!("<iframe class=yt src=\"https://www.youtube-nocookie.com/embed/{id}\" allow=\"fullscreen; encrypted-media\" allowfullscreen title=Video></iframe>") }
        }
        "iframe" => { let h = v["height"].as_f64().unwrap_or(200.0); let b = body_text(&v); if flag(&v, "url") { format!("<iframe src=\"{}\" style=\"height:{h}px\"></iframe>", esc(&b)) } else { format!("<iframe sandbox style=\"height:{h}px\" srcdoc=\"{}\"></iframe>", esc(&b)) } }
        "table" => String::new(),
        "plot" => plot::html(&blob(&v["data"])),
        "structure" => {
            let d = blob(&v["data"]);
            match umlip_core::parse(&format!("x.{}", s(&d, "format")), s(&d, "text")) {
                Ok(f) => {
                    e.set_inner_html(&viewer::html(false, &f));
                    let root = q(&e, ".viewer").unwrap();
                    let _ = root.style().set_property("height", &format!("{}px", v["height"].as_f64().unwrap_or(300.0).max(260.0)));
                    let (h, w) = viewer::mount_view(&root, f);
                    viewer::playable(&h, &w);
                    n._h = Some(h);
                    return;
                }
                Err(e) => format!("<div class=muted>Structure preview unavailable: {}</div>", esc(&e)),
            }
        }
        "button" => format!("<button type=button class=\"btn {}{}\" data-click{dis}>{}</button>{}", if s(&v, "label").contains("Preview") { "secondary" } else { s(&v, "type") }, danger(s(&v, "label")), md::inline(s(&v, "label"), false), help(&v)),
        "download" => {
            let (f, u) = (s(&v, "file"), s(&v, "url"));
            let run = if f.ends_with(".py") && !crate::online() { format!("<button type=button class=\"btn run\" data-run=\"{u}\" data-file=\"{0}\" title=\"Put this script in the job queue, with the loaded structures, and follow it here\">▶ Run as job</button><button type=button class=\"btn run\" data-runin=\"{u}\" data-file=\"{0}\" title=\"Run this script on the structures in a folder of yours; results are saved there\">📂 Run in folder…</button>", esc(f)) } else { String::new() };
            let href = format!("/media/{u}/{}", String::from(js_sys::encode_uri_component(f)));
            // structures and trajectories also open in the viewer window, below their download
            let low = f.to_ascii_lowercase();
            let see = if [".xyz", ".extxyz"].iter().any(|e| low.ends_with(e)) && v["size"].as_f64().unwrap_or(0.0) < 2e8 {
                format!("<button type=button class=\"btn secondary seetraj\" data-open=\"{href}\" data-name=\"{}\" title=\"Show it in the viewer window: play the steps, energy per step\">🔍 View trajectory</button>", esc(f))
            } else { String::new() };
            format!("<a class=\"btn {}\" href=\"{href}\" download=\"{}\">{}<small>{}</small></a>{see}{run}{}", s(&v, "type"), esc(f), md::inline(s(&v, "label"), false), size_text(v["size"].as_f64().unwrap_or(0.0)), help(&v))
        }
        "checkbox" => format!("<label class=check><input type=checkbox {}{dis}><span>{}</span></label>{}", if flag(&v, "v") { "checked" } else { "" }, md::inline(s(&v, "label"), false), help(&v)),
        "radio" => {
            let at = v["v"].as_u64();
            let o: String = opts(&v).iter().enumerate().map(|(i, o)| format!("<label class=opt><input type=radio name=\"{}\" data-opt={i} {}{dis}><span>{}</span></label>", esc(wid), if at == Some(i as u64) { "checked" } else { "" }, md::inline(o, false))).collect();
            format!("{}<div class=\"opts {}\" role=radiogroup aria-label=\"{name}\">{o}</div>", label(&v), if flag(&v, "horizontal") { "row" } else { "" })
        }
        "select" => {
            let o = opts(&v);
            let cur = v["v"].as_u64().and_then(|i| o.get(i as usize));
            format!("{}<button type=button class=combo data-combo aria-haspopup=listbox aria-label=\"{name}\"{dis}><span class=\"{}\">{}</span><i>▾</i></button>", label(&v), if cur.is_none() { "ph" } else { "" }, cur.map_or_else(|| esc(v["placeholder"].as_str().unwrap_or("Choose an option")), |c| dated(c)))
        }
        "multiselect" => {
            let o = opts(&v);
            let chips: String = v["v"].as_array().into_iter().flatten().filter_map(|i| { let i = i.as_u64()? as usize; Some(format!("<span class=chip>{}<button type=button data-drop={i} aria-label=Remove{dis}>×</button></span>", esc(o.get(i)?))) }).collect();
            format!("{}<div class=\"combo multi\"><span class=chips>{}</span><button type=button data-combo aria-haspopup=listbox aria-label=\"{name}\"{dis}>▾</button></div>", label(&v), if chips.is_empty() { format!("<em class=ph>{}</em>", esc(v["placeholder"].as_str().unwrap_or("Choose options"))) } else { chips })
        }
        "number" => format!("{}<div class=num><input type=text inputmode=decimal value=\"{}\" placeholder=\"{}\" aria-label=\"{name}\" autocomplete=off{dis}><button type=button data-step=-1 tabindex=-1 aria-label=Decrease{dis}>−</button><button type=button data-step=1 tabindex=-1 aria-label=Increase{dis}>+</button></div>", label(&v), esc(&number_text(&v)), esc(s(&v, "placeholder"))),
        "slider" => {
            let (lo, hi, st) = (v["min"].as_f64().unwrap_or(0.0), v["max"].as_f64().unwrap_or(1.0), v["step"].as_f64().unwrap_or(1.0));
            let vals: Vec<f64> = match &v["v"] { Value::Array(a) => a.iter().filter_map(Value::as_f64).collect(), x => vec![x.as_f64().unwrap_or(lo)] };
            let r: String = vals.iter().map(|x| format!("<input type=range min={lo} max={hi} step={st} value={x} aria-label=\"{name}\"{dis}>")).collect();
            format!("{}<div class=slide>{r}<output>{}</output></div><div class=ends><span>{}</span><span>{}</span></div>", label(&v), vals.iter().map(|x| slide_text(&v, *x)).collect::<Vec<_>>().join(" – "), slide_text(&v, lo), slide_text(&v, hi))
        }
        "select_slider" => { let o = opts(&v); let i = v["v"].as_u64().unwrap_or(0); format!("{}<div class=slide><input type=range min=0 max={} value={i} aria-label=\"{name}\"{dis}><output>{}</output></div>", label(&v), o.len().saturating_sub(1), esc(o.get(i as usize).map_or("", String::as_str))) }
        "text_input" => format!("{}<input class=txt type={} value=\"{}\" placeholder=\"{}\" aria-label=\"{name}\" autocomplete=off spellcheck=false{dis}>", label(&v), if flag(&v, "password") { "password" } else { "text" }, esc(s(&v, "v")), esc(s(&v, "placeholder"))),
        "text_area" => format!("{}<textarea class=txt style=\"height:{}px\" placeholder=\"{}\" aria-label=\"{name}\" spellcheck=false{dis}>{}</textarea>", label(&v), v["height"].as_f64().unwrap_or(120.0), esc(s(&v, "placeholder")), esc(s(&v, "v"))),
        "upload" => {
            let acc: Vec<String> = v["types"].as_array().into_iter().flatten().filter_map(|t| t.as_str()).map(|t| format!(".{}", t.trim_start_matches('.'))).collect();
            let files: String = v["v"].as_array().into_iter().flatten().map(|f| {
                let (id, nm) = (s(f, "id"), s(f, "name"));
                let info = PARSED.with(|p| p.borrow().get(id).cloned()).or_else(|| Some(s(f, "info").to_string()).filter(|i| !i.is_empty()));
                let see = PARSED.with(|p| p.borrow().contains_key(id)) || !f["data"].is_null();
                format!("<li class=\"{5}\"><span class=fname><b title=\"{0}\">{0}</b><small>{1}</small></span>{2}<button type=button data-unfile=\"{3}\" aria-label=\"Remove {0}\"{4}>×</button></li>", esc(nm), info.as_deref().map_or_else(|| size_text(f["size"].as_f64().unwrap_or(0.0)), esc), if see { format!("<button type=button class=see data-see=\"{}\" title=\"View the structure in 3D\"><svg viewBox=\"0 0 24 24\" aria-hidden=true><path d=\"M12 3 4 7.5v9L12 21l8-4.5v-9zM4 7.5l8 4.5 8-4.5M12 12v9\"/></svg>View 3D</button>", esc(id)) } else { String::new() }, esc(id), dis, if flag(f, "bad") { "bad" } else { "" })
            }).collect();
            format!("{}<label class=drop><input type=file {} accept=\"{}\" hidden{dis}><svg viewBox=\"0 0 24 24\" aria-hidden=true><path d=\"M12 16V5M7.5 9.5 12 5l4.5 4.5M5 16v3h14v-3\"/></svg><span><b>Drop files here</b> or <u>browse</u></span><span class=wait>Reading files…</span></label>{}<ul class=files>{files}</ul>", label(&v), if flag(&v, "multiple") { "multiple" } else { "" }, esc(&acc.join(",")), if flag(&v, "examples") { format!("<button type=button class=\"btn examples\" data-examples{dis}>Load 3 examples: α-Ti, β-Ti, cubic SrTiO₃</button><button type=button class=\"btn tour\" data-tour>🎓 Quick tutorial</button>") } else { String::new() })
        }
        x => format!("<div class=muted>{}</div>", esc(x)),
    };
    if t == "table" {
        let h = new_id();
        TABLES.with(|m| m.borrow_mut().insert(h, (blob(&v["data"]), None, 200)));
        let _ = e.set_attribute("data-table", &h.to_string());
        if let Some(x) = v["height"].as_f64() { let _ = e.set_attribute("style", &format!("--th:{x}px")); }
        draw_table(&e);
        n.live = Live::Table;
        return;
    }
    e.set_inner_html(&html);
    if t == "plot" {
        let (h, p) = plot::mount_plot(&e, &blob(&v["data"]));
        (n._h, n.live) = (Some(h), Live::Plot(p));
    }
}
impl Drop for Node { fn drop(&mut self) { if let Live::Table = self.live { if let Ok(h) = attr(&self.el, "data-table").parse::<u32>() { TABLES.with(|t| t.borrow_mut().remove(&h)); } } } }
pub fn slide_text(v: &Value, x: f64) -> String { match v["fmt"].as_str() { Some(f) => md::printf(f, x), None if flag(v, "int") => format!("{x:.0}"), None => { let st = v["step"].as_f64().unwrap_or(0.01); format!("{x:.*}", (-(st.log10() + 1e-9).floor()).clamp(0.0, 8.0) as usize) } } }

fn cell(d: &Value, r: usize, c: usize) -> String {
    if let Some(f) = d["fmt"][r][c].as_str() { return f.into(); }
    match &d["rows"][r][c] { Value::Null => "—".into(), Value::Bool(b) => if *b { "✓".into() } else { "✗".into() }, Value::String(s) => s.clone(), x => x.as_f64().map_or(String::new(), |f| if x.is_i64() || x.is_u64() { x.to_string() } else { md::general(f, 7) }) }
}
fn order(d: &Value, sort: Option<(usize, bool)>) -> Vec<usize> {
    let mut o: Vec<usize> = (0..d["rows"].as_array().map_or(0, Vec::len)).collect();
    if let Some((c, down)) = sort {
        o.sort_by(|&a, &b| {
            let (x, y) = (&d["rows"][a][c], &d["rows"][b][c]);
            let r = match (x.as_f64(), y.as_f64()) { (Some(x), Some(y)) => x.total_cmp(&y), (Some(_), _) => std::cmp::Ordering::Less, (_, Some(_)) => std::cmp::Ordering::Greater, _ => cell(d, a, c).cmp(&cell(d, b, c)) };
            if down { r.reverse() } else { r }
        });
    }
    o
}
fn draw_table(e: &Element) {
    let Ok(h) = attr(e, "data-table").parse::<u32>() else { return };
    let Some((d, sort, lim)) = TABLES.with(|t| t.borrow().get(&h).cloned()) else { return };
    let cols: Vec<String> = d["cols"].as_array().into_iter().flatten().map(|c| c.as_str().unwrap_or("").into()).collect();
    let o = order(&d, sort);
    let has_ix = d["index"].is_array();
    let mut t = String::from("<div class=tbox><table><thead><tr>");
    if has_ix { t += "<th></th>"; }
    for (i, c) in cols.iter().enumerate() { let m = match sort { Some((k, dn)) if k == i => if dn { " ▾" } else { " ▴" }, _ => "" }; t += &format!("<th data-sort={i} tabindex=0 title=\"Click to sort\">{}{m}</th>", esc(c)); }
    t += "</tr></thead><tbody>";
    for &r in o.iter().take(lim) {
        t += "<tr>";
        if has_ix { t += &format!("<th>{}</th>", esc(d["index"][r].as_str().unwrap_or(""))); }
        for c in 0..cols.len() { t += &format!("<td{}>{}</td>", if d["rows"][r][c].is_number() { " class=r" } else { "" }, esc(&cell(&d, r, c))); }
        t += "</tr>";
    }
    t += "</tbody></table></div><div class=tfoot>";
    if o.len() > lim { t += &format!("<button type=button data-more>Show all {} rows</button>", o.len()); }
    if o.len() > 1 { t += "<button type=button data-csv>CSV</button>"; }
    e.set_inner_html(&(t + "</div>"));
}
pub fn table_do(e: &Element, what: &str, col: usize) {
    let Some(t) = closest(e, "[data-table]") else { return };
    let Ok(h) = attr(&t, "data-table").parse::<u32>() else { return };
    if what == "csv" {
        let Some((d, sort, _)) = TABLES.with(|m| m.borrow().get(&h).cloned()) else { return };
        let qt = |s: String| if s.contains([',', '"', '\n']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s };
        let ix = d["index"].as_array();
        let raw = |v: &Value| match v { Value::Null => String::new(), Value::String(s) => s.clone(), v => v.to_string() };
        let mut o = d["cols"].as_array().into_iter().flatten().map(|c| qt(raw(c))).collect::<Vec<_>>().join(",");
        if ix.is_some() { o.insert(0, ','); }
        for r in order(&d, sort) { o += "\n"; if let Some(i) = ix { o += &qt(raw(&i[r])); o += ","; } o += &d["rows"][r].as_array().into_iter().flatten().map(|c| qt(raw(c))).collect::<Vec<_>>().join(","); }
        return save_text("table.csv", &o);
    }
    TABLES.with(|m| if let Some(x) = m.borrow_mut().get_mut(&h) { if what == "more" { x.2 = usize::MAX } else { x.1 = match x.1 { Some((c, false)) if c == col => Some((c, true)), Some((c, true)) if c == col => None, _ => Some((col, false)) } } });
    draw_table(&t);
}

/// Properties of a widget by id, for the event handlers.
pub fn find(n: &Node, wid: &str) -> Option<Value> {
    if n.v["wid"].as_str() == Some(wid) { return Some(n.v.clone()); }
    n.kids.iter().flat_map(|k| &k.1).find_map(|c| find(c, wid))
}
/// Show a value chosen here at once, without waiting for Python.
pub fn set_local(n: &mut Node, wid: &str, v: &Value) -> bool {
    if n.v["wid"].as_str() == Some(wid) {
        n.v["v"] = v.clone();
        let _ = n.el.set_attribute("data-touched", "");
        if matches!(s(&n.v, "t"), "select" | "multiselect" | "upload" | "number") { fill(n); let _ = n.el.set_attribute("data-touched", ""); }
        return true;
    }
    n.kids.iter_mut().flat_map(|k| &mut k.1).any(|c| set_local(c, wid, v))
}
