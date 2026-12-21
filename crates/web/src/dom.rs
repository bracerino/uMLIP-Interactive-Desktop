//! Thin helpers over web-sys.
use serde_json::Value;
use std::{cell::RefCell, collections::HashMap, rc::Rc};
use wasm_bindgen::{prelude::*, JsCast};
use web_sys::{Document, Element, HtmlElement, Window};

pub fn win() -> Window { web_sys::window().unwrap() }
pub fn doc() -> Document { win().document().unwrap() }
pub fn id(s: &str) -> Option<HtmlElement> { doc().get_element_by_id(s).and_then(|e| e.dyn_into().ok()) }
pub fn q(root: &Element, sel: &str) -> Option<HtmlElement> { root.query_selector(sel).ok().flatten().and_then(|e| e.dyn_into().ok()) }
pub fn all(root: &Element, sel: &str) -> Vec<Element> {
    let l = root.query_selector_all(sel).unwrap();
    (0..l.length()).filter_map(|i| l.get(i)?.dyn_into().ok()).collect()
}
pub fn body() -> Element { doc().body().unwrap().into() }
pub fn el(tag: &str, class: &str) -> Element {
    let e = doc().create_element(tag).unwrap();
    if !class.is_empty() { e.set_class_name(class); }
    e
}
pub fn attr(e: &Element, k: &str) -> String { e.get_attribute(k).unwrap_or_default() }
pub fn closest(e: &Element, sel: &str) -> Option<Element> { e.closest(sel).ok().flatten() }

pub fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 16);
    for c in s.chars() {
        match c { '&' => o += "&amp;", '<' => o += "&lt;", '>' => o += "&gt;", '"' => o += "&quot;", '\'' => o += "&#39;", c => o.push(c) }
    }
    o
}

pub fn later(ms: i32, f: impl FnOnce() + 'static) {
    let cb = Closure::once_into_js(f);
    let _ = win().set_timeout_with_callback_and_timeout_and_arguments_0(cb.unchecked_ref(), ms);
}
pub fn on<E: wasm_bindgen::convert::FromWasmAbi + 'static>(t: &web_sys::EventTarget, ev: &str, f: impl FnMut(E) + 'static) {
    let cb = Closure::<dyn FnMut(E)>::new(f);
    let o = web_sys::AddEventListenerOptions::new();
    o.set_passive(false);
    let _ = t.add_event_listener_with_callback_and_add_event_listener_options(ev, cb.as_ref().unchecked_ref(), &o);
    cb.forget();
}

/// fetch(); `ok` gets the body text, `bad` a readable error.
pub fn fetch(method: &str, url: &str, data: Option<JsValue>, json: bool, ok: impl FnOnce(String) + 'static, bad: impl FnOnce(String) + 'static) {
    let init = web_sys::RequestInit::new();
    init.set_method(method);
    if json {
        let h = web_sys::Headers::new().unwrap();
        let _ = h.set("content-type", "application/json");
        init.set_headers(&h);
    }
    if let Some(d) = data { init.set_body(&d); }
    let bad = Rc::new(RefCell::new(Some(bad)));
    let bad2 = bad.clone();
    let p = win().fetch_with_str_and_init(url, &init);
    let then = Closure::once_into_js(move |r: JsValue| {
        let r: web_sys::Response = r.unchecked_into();
        let good = r.ok();
        let cb = Closure::once_into_js(move |t: JsValue| {
            let t = t.as_string().unwrap_or_default();
            if good { ok(t) } else if let Some(b) = bad.borrow_mut().take() { b(t) }
        });
        let _ = js_then(&r.text().unwrap(), cb.unchecked_ref(), &noop());
    });
    let fail = Closure::once_into_js(move |_: JsValue| { if let Some(b) = bad2.borrow_mut().take() { b("the server does not answer".into()) } });
    let _ = js_then(&p, then.unchecked_ref(), fail.unchecked_ref());
}

#[wasm_bindgen(inline_js = "export function js_then(p,a,b){return p.then(a,b)} export function noop(){return ()=>{}}")]
extern "C" {
    #[wasm_bindgen(catch)]
    pub fn js_then(p: &js_sys::Promise, a: &js_sys::Function, b: &js_sys::Function) -> Result<js_sys::Promise, JsValue>;
    pub fn noop() -> js_sys::Function;
}

/// Save text/bytes made in the browser.
pub fn save_blob(name: &str, parts: &js_sys::Array, mime: &str) {
    let o = web_sys::BlobPropertyBag::new();
    o.set_type(mime);
    let b = web_sys::Blob::new_with_blob_sequence_and_options(parts, &o).unwrap();
    let url = web_sys::Url::create_object_url_with_blob(&b).unwrap();
    save_url(name, &url);
    later(5000, move || { let _ = web_sys::Url::revoke_object_url(&url); });
}
pub fn save_url(name: &str, url: &str) {
    let a: web_sys::HtmlAnchorElement = el("a", "").unchecked_into();
    a.set_href(url);
    a.set_download(name);
    a.click();
}
pub fn save_text(name: &str, text: &str) { save_blob(name, &js_sys::Array::of1(&text.into()), "text/plain"); }

pub fn store_get(k: &str) -> Option<String> { win().local_storage().ok().flatten()?.get_item(k).ok().flatten() }
pub fn store_set(k: &str, v: &str) { if let Ok(Some(s)) = win().local_storage() { let _ = s.set_item(k, v); } }

pub fn toast(text: &str) {
    let t = el("div", "toast");
    t.set_inner_html(&crate::md::inline(text, false));
    if let Some(b) = id("toasts") { let _ = b.append_child(&t); }
    later(5000, move || t.remove());
}

// ---- canvas widgets (plots, 3D views) ------------------------------------
pub trait Surface {
    fn draw(&mut self);
    /// Pointer pressed / dragged / released, CSS pixels relative to the canvas.
    fn down(&mut self, _x: f64, _y: f64) {}
    fn drag(&mut self, _x: f64, _y: f64, _shift: bool) {}
    fn up(&mut self, _x: f64, _y: f64) {}
    fn hover(&mut self, _x: f64, _y: f64) {}
    fn leave(&mut self) {}
    fn wheel(&mut self, _dy: f64, _modifier: bool) -> bool { false }
    fn reset(&mut self) {}
    /// Toolbar and control events (`data-do`).
    fn action(&mut self, _name: &str, _value: &str) {}
}
pub type Shared = Rc<RefCell<dyn Surface>>;
thread_local! {
    static SURFACES: RefCell<HashMap<u32, Shared>> = Default::default();
    static NEXT: RefCell<u32> = const { RefCell::new(1) };
    static DIRTY: RefCell<Vec<u32>> = const { RefCell::new(vec![]) };
    static RESIZE: web_sys::ResizeObserver = {
        let cb = Closure::<dyn FnMut(js_sys::Array)>::new(|es: js_sys::Array| for e in es.iter() {
            let e: web_sys::ResizeObserverEntry = e.unchecked_into();
            if let Ok(h) = attr(&e.target(), "data-h").parse() { redraw(h); }
        });
        let r = web_sys::ResizeObserver::new(cb.as_ref().unchecked_ref()).unwrap();
        cb.forget();
        r
    };
}
/// Handle id owned by the element's virtual node; dropping it frees the surface.
pub struct Handle(pub u32);
impl Drop for Handle { fn drop(&mut self) { let s = SURFACES.with(|m| m.borrow_mut().remove(&self.0)); drop(s); } }
pub fn new_id() -> u32 { NEXT.with(|n| { let mut n = n.borrow_mut(); *n += 1; *n }) }
pub fn mount(h: u32, root: &Element, s: Shared) -> Handle {
    SURFACES.with(|m| m.borrow_mut().insert(h, s));
    let _ = root.set_attribute("data-h", &h.to_string());
    RESIZE.with(|r| r.observe(root));
    redraw(h);
    Handle(h)
}
pub fn surface(h: u32) -> Option<Shared> { SURFACES.with(|m| m.borrow().get(&h).cloned()) }
pub fn surface_of(e: &Element) -> Option<(u32, Shared)> {
    let h = attr(&closest(e, "[data-h]")?, "data-h").parse().ok()?;
    Some((h, surface(h)?))
}
pub fn redraw(h: u32) {
    let first = DIRTY.with(|d| { let mut d = d.borrow_mut(); if !d.contains(&h) { d.push(h); } d.len() == 1 });
    if first {
        let cb = Closure::once_into_js(|| for h in DIRTY.with(|d| std::mem::take(&mut *d.borrow_mut())) {
            if let Some(s) = surface(h) { if let Ok(mut s) = s.try_borrow_mut() { s.draw(); } }
        });
        let _ = win().request_animation_frame(cb.unchecked_ref());
    }
}
pub fn redraw_all() { for h in SURFACES.with(|m| m.borrow().keys().copied().collect::<Vec<_>>()) { redraw(h); } }

/// Size the canvas to its box; None while it is hidden.
pub fn fit(c: &web_sys::HtmlCanvasElement) -> Option<(web_sys::CanvasRenderingContext2d, f64, f64)> {
    let (w, h) = (c.client_width() as f64, c.client_height() as f64);
    if w < 20.0 || h < 20.0 { return None; }
    let r = win().device_pixel_ratio().clamp(1.0, 3.0);
    let (pw, ph) = ((w * r) as u32, (h * r) as u32);
    if c.width() != pw { c.set_width(pw); }
    if c.height() != ph { c.set_height(ph); }
    let g: web_sys::CanvasRenderingContext2d = c.get_context("2d").ok()??.unchecked_into();
    let _ = g.set_transform(r, 0.0, 0.0, r, 0.0, 0.0);
    g.clear_rect(0.0, 0.0, w, h);
    Some((g, w, h))
}
pub fn dark() -> bool { doc().document_element().is_some_and(|e| attr(&e, "data-theme") == "dark") }

pub fn s<'a>(v: &'a Value, k: &str) -> &'a str { v[k].as_str().unwrap_or("") }
pub fn flag(v: &Value, k: &str) -> bool { v[k].as_bool().unwrap_or(false) }
