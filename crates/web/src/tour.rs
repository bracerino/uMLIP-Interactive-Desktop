//! Quick tutorial: highlights one control at a time, dims the rest, and moves on when the user uses it.
use crate::dom::*;
use std::cell::RefCell;
use wasm_bindgen::{prelude::*, JsCast};
use web_sys::{Element, HtmlElement, KeyboardEvent, MouseEvent};

#[derive(Clone, Copy, PartialEq)]
enum How { Change, Click, Finish, Next, Wait }
struct Step { find: fn() -> Vec<Element>, tab: Option<usize>, how: How, text: &'static str }

#[derive(Default)]
struct State { at: usize, sig: Option<String>, since: f64, seen: bool, tabbed: bool, touched: bool, ran: bool, failed: bool, opened: bool, next_at: Option<f64> }
thread_local! {
    static TOUR: RefCell<Option<State>> = const { RefCell::new(None) };
    static READY: RefCell<bool> = const { RefCell::new(false) };
    /// The tutorial's folders on this computer: example structures, and a place for jobs.
    static PLACES: RefCell<Option<(String, String)>> = const { RefCell::new(None) };
}

fn now() -> f64 { js_sys::Date::now() }
fn shown(e: &Element) -> bool { e.get_client_rects().length() > 0 }
/// The control with this label, in the sidebar or the page.
fn w(root: &str, label: &str) -> Vec<Element> {
    let Some(r) = id(root) else { return vec![] };
    all(&r, "[data-k]").into_iter().filter(|e| attr(e, "data-label").starts_with(label) && shown(e)).take(1).collect()
}
fn span(root: &str, from: &str, to: &str) -> Vec<Element> { let mut v = w(root, from); if !v.is_empty() { v.extend(w(root, to)); } v }
fn tab_button(i: usize) -> Option<Element> { id("main").and_then(|m| all(&m, ":scope > .tabs > .tablist > button").into_iter().nth(i)) }

fn steps() -> &'static [Step] {
    &[
        Step { find: || w("side", "Model Family"), tab: None, how: How::Change,
               text: "**Choose the model family**, i.e. the architecture of the potential: MACE, ORB, SevenNet, MatterSim, NequIP, … Each is a different machine-learning approach with its own Python environment. Families not installed yet are added in **Models** in the top bar." },
        Step { find: || { let s: Vec<Element> = id("side").map(|r| all(&r, "[data-k=select]")).unwrap_or_default().into_iter().filter(shown).collect();
                          s.iter().position(|e| attr(e, "data-label") == "Model Family").and_then(|i| s.get(i + 1).cloned()).filter(|e| attr(e, "data-label").starts_with("Select")).into_iter().collect() },
               tab: None, how: How::Change,
               text: "**Choose the specific model**, i.e. one trained set of weights of that architecture. Models of one family differ in their training data (e.g. MPtrj, OMat24) and size: larger ones are usually more accurate, smaller ones faster. *Sort models by* above orders them by release date or benchmark accuracy." },
        Step { find: || span("side", "Compute Device", "Precision"), tab: None, how: How::Change,
               text: "**Choose where to calculate.** *GPU (CUDA)* is much faster with an NVIDIA card. *Float32* is fast and enough for most properties; *Float64* is slower and more precise." },
        Step { find: || w("main", "Upload structure"), tab: Some(0), how: How::Change,
               text: "**Add your structures**: drop CIF, POSCAR, LAMMPS or XYZ files, or load the 3 examples. Every structure in the list is calculated." },
        Step { find: || w("main", "Calculation Type"), tab: Some(0), how: How::Change,
               text: "**Choose what to calculate.** Try, for example, **Phonon Calculation**." },
        Step { find: settings, tab: Some(0), how: How::Next, text: "" },
        Step { find: || tab_button(1).into_iter().collect(), tab: None, how: How::Click,
               text: "**Open Start Calculations.**" },
        Step { find: || w("main", "▶️ Start Batch"), tab: Some(1), how: How::Click,
               text: "**Run it here in the interface**: click *Start Batch Calculation*. With the 3 examples and phonons it takes some seconds on a GPU, longer on a CPU." },
        Step { find: || console().into_iter().collect(), tab: Some(2), how: How::Wait,
               text: "**It runs in the interface**, and *Calculation Console* shows its live output. The bar at the bottom shows the progress and the remaining time; *Stop* ends the run after the current structure. The tutorial goes on when it has finished." },
        Step { find: || id("main").and_then(|m| all(&m, ":scope > .tabs > .in > .tab").into_iter().nth(3)).filter(shown).into_iter().collect(), tab: Some(3), how: How::Next,
               text: "**The results**: tables and plots, with a tab for each kind; the one of your calculation is open (for phonons the dispersion and the density of states). The buttons above each plot save it as PNG or its data as CSV." },
        Step { find: || span("main", "Run as job saves to", "📁 Change"), tab: Some(1), how: How::Change,
               text: "**Choose where jobs save their results**; each job gets its own dated subfolder there. Type a folder, pick one with *Change…*, or use the tutorial's folder (*Tutorial folder* below)." },
        Step { find: || w("main", "▶ Run as job"), tab: Some(1), how: How::Click,
               text: "**Send the calculation as a job**: click *Run as job*. It runs in the background, so you can go on working and even start more jobs." },
        Step { find: || id("drawer").filter(|d| d.class_list().contains("open")).map(|d| d.unchecked_into::<Element>()).into_iter().collect(), tab: None, how: How::Next,
               text: "**The Jobs window** lists every job with its state: the log while it runs, then its plots and files to view or save. *Run at once* sets how many jobs run together, the others wait in the queue. **Jobs** in the top bar opens it again." },
        Step { find: || w("main", "📂 Run in folder"), tab: Some(1), how: How::Click,
               text: "**Run on structures already in a folder**: the script calculates every structure file there and saves its results, its log and itself next to them. Click *Run in folder…*; the tutorial suggests a folder with 3 example structures." },
        Step { find: || id("folderpath").and_then(|p| closest(&p, ".sheet")).filter(|_| id("folderinfo").is_some()).into_iter().collect(), tab: None, how: How::Click,
               text: "**Start it.** The example folder is filled in and the structures found there are listed (*↑ Up* and the folder buttons browse). Click *▶ Run here*: the job appears in the Jobs window and writes its results into that folder." },
        Step { find: || span("main", "📝 Generate Python Script", "📂 Generate Python Script"), tab: Some(1), how: How::Finish,
               text: "**Or take the calculation elsewhere**: *Generate Python Script* makes a standalone script with all these settings, to run on another computer or a cluster. *Preview Core Code* shows its essential part." },
    ]
}

const SETTINGS: usize = 5;
fn chosen() -> String {
    // also while its tab is hidden (the results tab opens the matching inner tab)
    id("main").and_then(|m| all(&m, "[data-k=radio]").into_iter().find(|e| attr(e, "data-label") == "Calculation Type")).and_then(|e| q(&e, "input:checked")).and_then(|i| i.parent_element()).and_then(|l| l.text_content()).map(|t| t.trim().to_string()).unwrap_or_default()
}
/// The first settings of whichever calculation is chosen: they follow the structures card.
fn settings() -> Vec<Element> {
    let (Some(up), Some(m)) = (w("main", "Upload structure").pop(), id("main")) else { return vec![] };
    let after: Vec<Element> = all(&m, "[data-k], h2, h3").into_iter()
        .filter(|e| shown(e) && up.compare_document_position(e) & 4 != 0 && closest(e, ".card").is_none() && closest(e, ".tab") == closest(&up, ".tab")).collect();
    if after.is_empty() { return w("main", "Calculate Formation Energy"); }
    let top = after[0].get_bounding_client_rect().top();
    let mut out = vec![];
    for e in after {
        if out.iter().filter(|x: &&Element| x.has_attribute("data-k")).count() >= 5 || e.get_bounding_client_rect().bottom() - top > 420.0 { break; }
        out.push(e);
    }
    out
}
fn settings_text() -> String {
    let t = chosen();
    let more = match t.as_str() {
        "Energy Only" => return "**Energy Only** needs no further settings; you can also let it calculate the formation energy.".into(),
        "Phonon Calculation" => " For phonons: the supercell size (estimated automatically), the displacement distance and the temperature for the thermodynamic properties; further down the k-path, the DOS mesh and an optional pre-optimisation.",
        "Geometry Optimization" => " Here: the optimizer, the convergence thresholds and the maximum number of steps.",
        "Molecular Dynamics" => " Here: the ensemble, the number of steps, the timestep and the temperature.",
        "Birch-Murnaghan EOS" => " Here: the range and step of the volumes.",
        "Elastic Properties" => " Here: the strain magnitude and an optional pre-optimisation.",
        _ => "",
    };
    format!("**Set the parameters** of *{}* below the structures.{more} The defaults are a good start; the **?** next to each field explains it.", if t.is_empty() { "the calculation".into() } else { t })
}

const UPLOAD_STEP: usize = 3;
const TYPE_STEP: usize = 4;
const TAB_STEP: usize = 6;
const RUN_STEP: usize = 7;
const RESULTS_STEP: usize = 9;
/// A click for the user; a moment later, as it may be asked from inside a click handler.
fn press(e: Option<Element>) -> bool {
    let Some(b) = e.and_then(|e| e.dyn_into::<HtmlElement>().ok()) else { return false };
    later(0, move || b.click());
    true
}
/// What Next does when the user left the step alone; true when it did something (then the page needs a moment).
fn do_step(at: usize, touched: bool) -> bool {
    match at {
        UPLOAD_STEP => {
            let empty = w("main", "Upload structure").first().is_none_or(|u| all(u, ".files li").is_empty());
            empty && press(q(&body(), "[data-examples]").map(Into::into))
        }
        TYPE_STEP if !touched && chosen() != "Phonon Calculation" =>
            press(w("main", "Calculation Type").first().and_then(|r| all(r, "label").into_iter().find(|l| l.text_content().is_some_and(|t| t.trim() == "Phonon Calculation")))),
        TAB_STEP => press(tab_button(1)),
        RUN_STEP => press(w("main", "▶️ Start Batch").first().and_then(|w| q(w, "button")).map(Into::into)),
        _ => false,
    }
}
/// The results tab of the calculation that ran (e.g. Phonons), opened once.
fn open_results_tab() {
    if TOUR.with(|t| t.borrow().as_ref().is_none_or(|s| s.opened)) { return; }
    let Some(panel) = id("main").and_then(|m| all(&m, ":scope > .tabs > .in > .tab").into_iter().nth(3)).filter(shown) else { return };
    let word = chosen().split_whitespace().next().unwrap_or("").to_lowercase();
    if word.is_empty() { return; }
    let tab = all(&panel, ".tablist button").into_iter().find(|b| b.text_content().is_some_and(|t| t.to_lowercase().contains(&word)));
    if press(tab) { TOUR.with(|t| if let Some(s) = t.borrow_mut().as_mut() { s.opened = true; }); }
}
const PLACE_STEP: usize = 10;
fn console() -> Option<Element> { id("main").and_then(|m| all(&m, ":scope > .tabs > .in > .tab").into_iter().nth(2)).filter(shown) }
/// The last line of the console that reports a failure.
fn console_error() -> Option<String> {
    let t = console()?.text_content().unwrap_or_default();
    t.lines().rev().map(str::trim).find(|l| ["✗", "❌", "Error", "error:", "failed", "Traceback", "not installed", "No module named"].iter().any(|k| l.contains(k))).map(|l| l.chars().take(220).collect())
}
/// The run failed: say so in the card, with the usual causes, instead of going on to empty results.
fn show_failure() {
    TOUR.with(|t| if let Some(s) = t.borrow_mut().as_mut() { s.failed = true; });
    let line = console_error().map(|l| format!("<pre class=terrline>{}</pre>", esc(&l))).unwrap_or_default();
    let Some(c) = id("tourcard") else { return };
    c.set_inner_html(&format!("<div class=tstep>Quick tutorial · the run failed</div><p>⚠️ <b>The calculation ended without a result.</b> The console shows why:</p>{line}\
        <p class=thint>Usual causes: the model belongs to another <b>Environment</b> (top bar; families not installed yet are added in <b>Models</b>), \
        not enough GPU memory (choose a smaller model or the CPU), or elements the model was not trained on.</p>\
        <div class=tbtns><button type=button data-tact=end class=tend>End</button><span></span><button type=button data-tact=skip>Skip</button><button type=button data-tact=model>Change model</button><button type=button data-tact=again class=tnext>Run again</button></div>"));
}
const FOLDER_STEP: usize = 13;
const LAST: usize = 15;

pub fn start() {
    if PLACES.with(|p| p.borrow().is_none()) && !crate::online() {
        fetch("POST", "/api/tutorial", None, false, |r| {
            let v: serde_json::Value = serde_json::from_str(&r).unwrap_or_default();
            PLACES.with(|p| *p.borrow_mut() = Some((s(&v, "structures").to_string(), s(&v, "jobs").to_string())));
        }, |_| {});
    }
    setup();
    TOUR.with(|t| *t.borrow_mut() = Some(State::default()));
    enter(0);
}

fn setup() {
    if READY.with(|r| r.replace(true)) { return; }
    let spot = el("div", ""); spot.set_id("tourspot");
    let card = el("div", ""); card.set_id("tourcard");
    let _ = body().append_child(&spot); let _ = body().append_child(&card);
    // capture: the page's own handlers may re-render the control that was clicked
    let opts = web_sys::AddEventListenerOptions::new(); opts.set_capture(true);
    let cb = Closure::<dyn FnMut(MouseEvent)>::new(clicked);
    let _ = doc().add_event_listener_with_callback_and_add_event_listener_options("click", cb.as_ref().unchecked_ref(), &opts);
    cb.forget();
    on(&doc(), "keydown", |e: KeyboardEvent| {
        if e.key() == "Escape" && active() && id("pop").is_none() { return end(false); }
        if let Some(t) = e.target().and_then(|t| t.dyn_into::<Element>().ok()) { touch(&t); }
    });
    for ev in ["drop", "change"] { let cb = Closure::<dyn FnMut(web_sys::Event)>::new(|e: web_sys::Event| if let Some(t) = e.target().and_then(|t| t.dyn_into::<Element>().ok()) { touch(&t) });
        let _ = doc().add_event_listener_with_callback_and_add_event_listener_options(ev, cb.as_ref().unchecked_ref(), &opts); cb.forget(); }
    let tick = Closure::<dyn FnMut()>::new(tick);
    let _ = win().set_interval_with_callback_and_timeout_and_arguments_0(tick.as_ref().unchecked_ref(), 150);
    tick.forget();
}

fn active() -> bool { TOUR.with(|t| t.borrow().is_some()) }

fn enter(i: usize) {
    if i >= steps().len() { return end(true); }
    TOUR.with(|t| if let Some(s) = t.borrow_mut().as_mut() { *s = State { at: i, since: now(), ..Default::default() }; });
    let st = &steps()[i];
    let hint = match i {
        UPLOAD_STEP => "<i>Add files, or press Next to load the 3 examples (if nothing is loaded yet).</i>",
        TYPE_STEP => "<i>Choose one, or press Next to take Phonon Calculation.</i>",
        RUN_STEP => "<i>Click it, or press Next to start it.</i>",
        11 | 13 | 14 => "<i>Click it, or press Next to skip it.</i>",
        _ => "",
    };
    let hint = if !hint.is_empty() { hint } else { match st.how { How::Change => "<i>Make your choice, or press Next to keep the current one.</i>", How::Click | How::Finish => "<i>Click it, or press Next.</i>", How::Next | How::Wait => "" } };
    let last = i + 1 == steps().len();
    // the last step's buttons may be under the jobs window
    if i == LAST { crate::panels::toggle_jobs(Some(false)); }
    if let Some(c) = id("tourcard") {
        c.set_inner_html(&format!("<div class=tstep>Quick tutorial · {} of {}</div><p>{}</p>{}<div class=tbtns><button type=button data-tact=end class=tend>End</button><span></span>{}<button type=button data-tact=next class=tnext>{}</button></div>",
            i + 1, steps().len(), crate::md::inline(&if i == SETTINGS { settings_text() } else { st.text.to_string() }, false), if hint.is_empty() { String::new() } else { format!("<p class=thint>{hint}</p>") },
            format!("{}{}", if i == PLACE_STEP { PLACES.with(|p| p.borrow().as_ref().map(|(_, j)| format!("<button type=button data-tact=place title=\"{}\">Tutorial folder</button>", esc(j)))).unwrap_or_default() } else { String::new() },
                if i > 0 { "<button type=button data-tact=back>Back</button>" } else { "" }), if last { "Finish" } else { "Next" }));
        let _ = c.class_list().add_1("on");
    }
    let _ = body().class_list().add_1("touring");
    tick();
}

fn end(done: bool) {
    TOUR.with(|t| *t.borrow_mut() = None);
    for i in ["tourspot", "tourcard"] { if let Some(e) = id(i) { let _ = e.class_list().remove_1("on"); } }
    let _ = body().class_list().remove_1("touring");
    if done { toast("🎓 That's the whole workflow. Restart the tutorial any time below *Load 3 examples*."); }
}

fn sig(els: &[Element]) -> String {
    let mut s = String::new();
    for e in els {
        s += &e.text_content().unwrap_or_default();
        s += &attr(e, "aria-selected");
        for i in all(e, "input") { let i: web_sys::HtmlInputElement = i.unchecked_into(); s += if i.checked() { "1" } else { "0" }; s += &i.value(); }
    }
    s
}

fn clicked(e: MouseEvent) {
    let Some(t) = e.target().and_then(|t| t.dyn_into::<Element>().ok()) else { return };
    let Some(at) = TOUR.with(|t| t.borrow().as_ref().map(|s| s.at)) else { return };
    if let Some(b) = closest(&t, "#tourcard [data-tact]") {
        match attr(&b, "data-tact").as_str() {
            "end" => end(false), "back" => enter(at.saturating_sub(1)),
            // change what caused it (the model, the environment…), then run again
            "model" => enter(0), "again" => enter(RUN_STEP), "skip" => enter(at + 2),
            "place" => if let Some((_, j)) = PLACES.with(|p| p.borrow().clone()) {
                // goes on also when the field had this folder already
                TOUR.with(|t| if let Some(s) = t.borrow_mut().as_mut() { s.next_at = Some(now() + 700.0); });
                crate::change("k:_umlip_jobs_in", serde_json::json!(j));
            },
            _ => {
                let touched = TOUR.with(|t| t.borrow().as_ref().is_some_and(|s| s.touched));
                if do_step(at, touched) { TOUR.with(|t| if let Some(s) = t.borrow_mut().as_mut() { s.next_at = Some(now() + 900.0); }); } else { enter(at + 1) }
            }
        }
        return;
    }
    touch(&t);
    let st = &steps()[at];
    if !matches!(st.how, How::Click | How::Finish) || !(st.find)().iter().any(|x| x.contains(Some(&t))) { return; }
    // the folder dialog that opens starts at the example structures
    if at == FOLDER_STEP { if let (Some((f, _)), Ok(Some(l))) = (PLACES.with(|p| p.borrow().clone()), win().local_storage()) { let _ = l.set_item("umlip-folder", &f); } }
    // in the folder dialog only its start button goes on
    if at == FOLDER_STEP + 1 && closest(&t, "[data-start]").is_none() { return; }
    if st.how == How::Finish { later(300, || end(true)); } else { TOUR.with(|t| if let Some(s) = t.borrow_mut().as_mut() { s.next_at = Some(now() + 350.0); }); }
}

/// The user worked in the highlighted control (or in the list it opened): its next change counts as a choice.
fn touch(t: &Element) {
    let Some(at) = TOUR.with(|t| t.borrow().as_ref().map(|s| s.at)) else { return };
    let els = (steps()[at].find)();
    let wids: Vec<String> = els.iter().map(|e| attr(e, "data-w")).collect();
    let in_pop = closest(t, "#pop").is_some_and(|_| id("pop").is_some_and(|p| wids.contains(&attr(&p, "data-for"))));
    if in_pop || els.iter().any(|e| e.contains(Some(t))) { TOUR.with(|s| if let Some(s) = s.borrow_mut().as_mut() { s.touched = true; }); }
}

fn tick() {
    let Some((at, since, next_at)) = TOUR.with(|t| t.borrow().as_ref().map(|s| (s.at, s.since, s.next_at))) else { return };
    if next_at.is_some_and(|n| now() >= n) { return enter(at + 1); }
    let st = &steps()[at];
    let els = (st.find)();
    if els.is_empty() {
        // first bring up the tab the control is on, then skip what is not there (e.g. no phonons chosen)
        if let Some(tab) = st.tab { if !TOUR.with(|t| t.borrow_mut().as_mut().map(|s| std::mem::replace(&mut s.tabbed, true)).unwrap_or(true)) {
            later(0, move || if let Some(b) = tab_button(tab).and_then(|b| b.dyn_into::<HtmlElement>().ok()) { b.click(); });
            TOUR.with(|t| if let Some(s) = t.borrow_mut().as_mut() { s.since = now(); });
            return;
        } }
        // the page may still be re-running after the last choice
        if body().class_list().contains("busy") { TOUR.with(|t| if let Some(s) = t.borrow_mut().as_mut() { s.since = now(); }); }
        else if now() - since > 1800.0 { return enter(at + 1); }
        if let Some(s) = id("tourspot") { let _ = s.class_list().remove_1("on"); }
        return place_card(None);
    }
    if at == RESULTS_STEP { open_results_tab(); }
    if els.iter().any(|e| e.closest("#side").ok().flatten().is_some()) && body().class_list().contains("noside") { let _ = body().class_list().remove_1("noside"); }
    if st.how == How::Wait && !TOUR.with(|t| t.borrow().as_ref().is_some_and(|s| s.failed)) {
        // an earlier run leaves its bar at "end": count only an end after this run was seen
        let state = id("run").map(|r| if r.hidden() { "end".to_string() } else { attr(&r, "data-state") }).unwrap_or_default();
        if state == "run" { TOUR.with(|t| if let Some(s) = t.borrow_mut().as_mut() { s.ran = true; }); }
        let busy = body().class_list().contains("busy");
        let ran = TOUR.with(|t| t.borrow().as_ref().is_some_and(|s| s.ran));
        let end = state == "end" && ran;
        // a run that failed at once may never show its bar
        let never = !ran && !busy && now() - since > 6000.0 && console_error().is_some();
        let good = id("run").is_some_and(|r| attr(&r, "data-ok") != "0");
        if never || (end && (!good || console_error().is_some_and(|l| l.contains('✗') || l.contains('❌') || l.contains("Traceback")))) { return show_failure(); }
        if end && TOUR.with(|t| t.borrow().as_ref().is_some_and(|s| s.next_at.is_none())) { TOUR.with(|t| if let Some(s) = t.borrow_mut().as_mut() { s.next_at = Some(now() + 900.0); }); }
    }
    let first_view = TOUR.with(|t| t.borrow_mut().as_mut().map(|s| !std::mem::replace(&mut s.seen, true)).unwrap_or(false));
    if first_view {
        let o = web_sys::ScrollIntoViewOptions::new(); o.set_block(web_sys::ScrollLogicalPosition::Center); o.set_behavior(web_sys::ScrollBehavior::Smooth);
        els[0].scroll_into_view_with_scroll_into_view_options(&o);
    }
    // a choice was made: the control changed after the user worked in it (other changes come from re-runs)
    if st.how == How::Change {
        let now_sig = sig(&els);
        let changed = TOUR.with(|t| {
            let mut t = t.borrow_mut(); let s = t.as_mut().unwrap();
            match &s.sig { Some(old) if s.touched && *old != now_sig && s.next_at.is_none() => true, _ => { if !s.touched || s.sig.is_none() { s.sig = Some(now_sig); } false } }
        });
        if changed { TOUR.with(|t| if let Some(s) = t.borrow_mut().as_mut() { s.next_at = Some(now() + 700.0); }); }
    }
    let (mut l, mut tp, mut r, mut b) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    for e in &els { let x = e.get_bounding_client_rect(); l = l.min(x.left()); tp = tp.min(x.top()); r = r.max(x.right()); b = b.max(x.bottom()); }
    let pad = 7.0;
    let (vw, vh) = (win().inner_width().ok().and_then(|v| v.as_f64()).unwrap_or(1200.0), win().inner_height().ok().and_then(|v| v.as_f64()).unwrap_or(800.0));
    let (l, tp, r, b) = ((l - pad).max(2.0), (tp - pad).max(50.0), (r + pad).min(vw - 2.0), (b + pad).min(vh - 2.0));
    if let Some(s) = id("tourspot") {
        let _ = s.style().set_property("left", &format!("{l}px")); let _ = s.style().set_property("top", &format!("{tp}px"));
        let _ = s.style().set_property("width", &format!("{}px", r - l)); let _ = s.style().set_property("height", &format!("{}px", b - tp));
        let _ = s.class_list().toggle_with_force("ok", TOUR.with(|t| t.borrow().as_ref().is_some_and(|s| s.next_at.is_some())));
        let _ = s.class_list().toggle_with_force("high", els[0].closest(".overlay").ok().flatten().is_some());
        let _ = s.class_list().add_1("on");
    }
    if !TOUR.with(|t| t.borrow().as_ref().is_some_and(|s| s.failed)) { page_error(); }
    place_card(Some((l, tp, r, b, els[0].closest("#side").ok().flatten().is_some())));
}

/// An error the page shows (e.g. after a choice), repeated in the card so it is not missed under the dimming.
fn page_error() {
    let Some(c) = id("tourcard") else { return };
    let err = ["main", "side"].iter().filter_map(|r| id(r)).flat_map(|r| all(&r, ".alert.error")).find(|e| shown(e))
        .and_then(|e| e.text_content()).map(|t| t.trim().chars().take(200).collect::<String>()).filter(|t| !t.is_empty());
    let old = q(&c, ".terr");
    match (err, old) {
        (Some(t), Some(o)) => { let t = format!("⚠️ The page reports a problem: {t}"); if o.text_content().as_deref() != Some(&t) { o.set_text_content(Some(&t)); } }
        (Some(t), None) => { let p = el("p", "terr"); p.set_text_content(Some(&format!("⚠️ The page reports a problem: {t}"))); if let Some(b) = q(&c, ".tbtns") { let _ = c.insert_before(&p, Some(&b)); } }
        (None, Some(o)) => o.remove(),
        _ => {}
    }
}

fn place_card(at: Option<(f64, f64, f64, f64, bool)>) {
    let Some(c) = id("tourcard") else { return };
    let (vw, vh) = (win().inner_width().ok().and_then(|v| v.as_f64()).unwrap_or(1200.0), win().inner_height().ok().and_then(|v| v.as_f64()).unwrap_or(800.0));
    let (cw, ch) = (c.offset_width() as f64, c.offset_height() as f64);
    let (x, y) = match at {
        None => ((vw - cw) / 2.0, (vh - ch) / 2.0),
        Some((l, t, r, b, side)) => {
            if side || (b - t > vh * 0.45 && r + cw + 24.0 < vw) { (r + 14.0, t) }
            else if b + ch + 14.0 < vh { (l, b + 12.0) }
            else if t - ch - 14.0 > 56.0 { (l, t - ch - 12.0) }
            else { (vw - cw - 16.0, 60.0) }
        }
    };
    let (x, y) = (x.clamp(8.0, (vw - cw - 8.0).max(8.0)), y.clamp(56.0, (vh - ch - 8.0).max(56.0)));
    let _ = c.style().set_property("left", &format!("{x}px"));
    let _ = c.style().set_property("top", &format!("{y}px"));
}
