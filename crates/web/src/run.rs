//! Progress of a calculation in the interface: one bar at the bottom of the
//! window, visible from every tab, updated in place.
use crate::dom::*;
use serde_json::Value;
use std::cell::{Cell, RefCell};

thread_local! {
    static START: Cell<f64> = const { Cell::new(0.0) };
    static ON: Cell<bool> = const { Cell::new(false) };
    static STOP: Cell<bool> = const { Cell::new(false) };
    static LEFT: RefCell<Option<(f64, f64)>> = const { RefCell::new(None) };
}
fn now() -> f64 { js_sys::Date::now() / 1000.0 }
fn span(t: f64) -> String { let t = t.max(0.0) as u64; if t < 60 { format!("{t} s") } else if t < 3600 { format!("{}:{:02} min", t / 60, t % 60) } else { format!("{}:{:02} h", t / 3600, t / 60 % 60) } }
fn put(sel: &str, t: &str) { if let Some(e) = id("run").and_then(|r| q(&r, sel)) { if e.text_content().as_deref() != Some(t) { e.set_text_content(Some(t)); } } }

fn tick() {
    if !ON.get() { return; }
    let left = LEFT.with(|l| l.borrow().map(|(t, at)| t - (now() - at))).filter(|t| *t > 0.5);
    put(".rtime", &format!("{}{}", span(now() - START.get()), left.map_or(String::new(), |t| format!(" · about {} left", span(t)))));
    later(1000, tick);
}

pub fn update(r: &Value, running: bool) {
    let Some(box_) = id("run") else { return };
    if !running {
        if ON.replace(false) {
            let good = flag(r, "ok");
            let _ = box_.set_attribute("data-state", "end");
            let _ = box_.set_attribute("data-ok", if good && !STOP.get() { "1" } else { "0" });
            put(".rtitle", if STOP.get() { "Calculation stopped" } else if good { "Calculation finished" } else { "Calculation ended without a result, see the log" });
            put(".rtext", "");
            put(".rpct", "");
            put(".rtime", &span(now() - START.get()));
            if good && !STOP.get() && crate::follow(&["Console"], "Results") {
                toast(&format!("✅ Calculation finished in {}", span(now() - START.get())));
                hide();
            }
        }
        return;
    }
    let first = !ON.replace(true);
    if first { STOP.set(false); START.set(r["start"].as_f64().unwrap_or_else(now)); box_.set_hidden(false); let _ = box_.set_attribute("data-state", "run"); }
    if let Some(t) = r["start"].as_f64() { if t > START.get() - 86400.0 * 30.0 { START.set(t); } }
    LEFT.with(|l| { let new = r["left"].as_f64(); let mut l = l.borrow_mut(); if new != l.map(|x| x.0) { *l = new.map(|t| (t, now())); } });
    let many = r["items"].as_u64().unwrap_or(0) > 1;
    put(".rtitle", &format!("{}{}", s(r, "title"), if many { format!("  ·  {} of {}", r["item"], r["items"]) } else { String::new() }));
    put(".rtext", if STOP.get() { "Stopping after the current structure…" } else { s(r, "text") });
    let known = flag(r, "known");
    let _ = box_.class_list().toggle_with_force("guess", !known);
    let p = r["frac"].as_f64().unwrap_or(0.0) * 100.0;
    put(".rpct", &if known { format!("{p:.0}%") } else { String::new() });
    if let Some(b) = q(&box_, ".rbar i") { let _ = b.style().set_property("width", &if known { format!("{p:.2}%") } else { "100%".into() }); }
    if first { tick(); crate::follow(&["Start Calc"], "Console"); }
}
/// The app's own stop button, pressed from the bar.
pub fn stop() -> Option<String> {
    let w = all(&body(), "[data-k=button]").into_iter().find(|e| attr(e, "data-label").starts_with("Stop after the current"))?;
    STOP.set(true);
    put(".rtext", "Stopping after the current structure…");
    Some(attr(&w, "data-w"))
}
pub fn hide() { if let Some(b) = id("run") { b.set_hidden(true); } }
