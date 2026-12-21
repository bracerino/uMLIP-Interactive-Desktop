//! Native renderer for the figures the Python side builds (Plotly JSON):
//! scatter, bar, heatmap, pie, 3D points/volumes, subplots, shapes, hover, zoom.
use crate::{dom::*, md::{general, printf, trim_num}, viewer::turn};
use serde_json::{json, Value};
use std::{cell::RefCell, collections::{BTreeMap, HashSet}, rc::Rc};
use wasm_bindgen::JsCast;
use web_sys::{CanvasRenderingContext2d as G, Element, HtmlCanvasElement, HtmlElement};

const CYCLE: [&str; 10] = ["#636efa", "#ef553b", "#00b894", "#ab63fa", "#ffa15a", "#19b5d8", "#ff6692", "#8bbf3f", "#e377c2", "#b8961f"];

/// Column of values: numbers (NaN = missing) and, for text, the labels.
#[derive(Clone, Default)]
struct Col { n: Vec<f64>, s: Option<Vec<String>> }

fn base64(t: &str) -> Vec<u8> {
    let d = |c: u8| match c { b'A'..=b'Z' => c - 65, b'a'..=b'z' => c - 71, b'0'..=b'9' => c + 4, b'+' => 62, b'/' => 63, _ => 255 } as u32;
    let mut o = Vec::with_capacity(t.len() / 4 * 3);
    let (mut acc, mut n) = (0u32, 0);
    for b in t.bytes() { let v = d(b); if v > 63 { continue; } acc = acc << 6 | v; n += 6; if n >= 8 { n -= 8; o.push((acc >> n) as u8); acc &= (1 << n) - 1; } }
    o
}
fn typed(v: &Value) -> Option<Vec<f64>> {
    let b = base64(v["bdata"].as_str()?);
    macro_rules! get { ($t:ty) => { b.chunks_exact(size_of::<$t>()).map(|c| <$t>::from_le_bytes(c.try_into().unwrap()) as f64).collect() } }
    Some(match v["dtype"].as_str()? { "f8" => get!(f64), "f4" => get!(f32), "i1" => get!(i8), "u1" => get!(u8), "i2" => get!(i16), "u2" => get!(u16), "i4" => get!(i32), "u4" => get!(u32), _ => return None })
}
fn f(v: &Value) -> Option<f64> { v.as_f64().or_else(|| v.as_bool().map(|b| b as u8 as f64)) }
fn text_of(v: &Value) -> String { match v { Value::String(s) => s.clone(), Value::Null => String::new(), v => f(v).map_or_else(|| v.to_string(), trim_num) } }
fn col(v: &Value) -> Col {
    if let Some(n) = typed(v) { return Col { n, s: None }; }
    let Some(a) = v.as_array() else { return Col::default() };
    if a.iter().any(|x| x.is_string()) {
        let s: Vec<String> = a.iter().map(text_of).collect();
        let n: Vec<f64> = s.iter().map(|x| x.parse().unwrap_or(f64::NAN)).collect();
        if n.iter().all(|x| x.is_finite()) { return Col { n, s: None }; }
        return Col { n: vec![f64::NAN; s.len()], s: Some(s) };
    }
    Col { n: a.iter().map(|x| f(x).unwrap_or(f64::NAN)).collect(), s: None }
}
fn grid(v: &Value) -> Vec<Vec<f64>> {
    if let Some(n) = typed(v) {
        let w = v["shape"].as_str().and_then(|s| s.split(',').nth(1)?.trim().parse().ok()).unwrap_or(n.len()).max(1);
        return n.chunks(w).map(|r| r.to_vec()).collect();
    }
    v.as_array().map_or(vec![], |a| a.iter().map(|r| col(r).n).collect())
}
fn idx<'a>(v: &'a Value, i: usize) -> &'a Value { if v.is_array() { &v[i] } else { v } }

#[derive(Clone, Copy)]
struct Rgba(f64, f64, f64, f64);
impl Rgba { fn css(self) -> String { format!("rgba({:.0},{:.0},{:.0},{:.3})", self.0, self.1, self.2, self.3) } }
fn colour(s: &str) -> Option<Rgba> {
    let s = s.trim();
    if let Some(h) = s.strip_prefix('#') {
        let h: String = if h.len() == 3 { h.chars().flat_map(|c| [c, c]).collect() } else { h.into() };
        let p = |i: usize| u8::from_str_radix(h.get(i..i + 2)?, 16).ok().map(|x| x as f64);
        return Some(Rgba(p(0)?, p(2)?, p(4)?, 1.0));
    }
    if let Some((_, r)) = s.split_once('(') {
        let v: Vec<f64> = r.trim_end_matches(')').split(',').filter_map(|x| x.trim().parse().ok()).collect();
        return (v.len() >= 3).then(|| Rgba(v[0], v[1], v[2], v.get(3).copied().unwrap_or(1.0)));
    }
    Some(match s { "black" => Rgba(0., 0., 0., 1.), "white" => Rgba(255., 255., 255., 1.), "red" => Rgba(255., 0., 0., 1.), "green" => Rgba(0., 128., 0., 1.), "blue" => Rgba(0., 0., 255., 1.), _ => return None })
}
/// Near-black on dark or near-white on light would vanish: use the theme colour.
fn visible(c: &str, dark: bool) -> String {
    match colour(c) {
        Some(k) => { let l = 0.3 * k.0 + 0.59 * k.1 + 0.11 * k.2; if dark && l < 60.0 { "#d7dee9".into() } else { c.into() } }
        None => c.into(),
    }
}
fn scale(cs: &Value, t: f64) -> Rgba {
    const VIRIDIS: [(f64, f64, f64); 5] = [(68., 1., 84.), (59., 82., 139.), (33., 145., 140.), (94., 201., 98.), (253., 231., 37.)];
    let t = if t.is_finite() { t.clamp(0.0, 1.0) } else { return Rgba(0., 0., 0., 0.) };
    let mix = |a: Rgba, b: Rgba, k: f64| Rgba(a.0 + (b.0 - a.0) * k, a.1 + (b.1 - a.1) * k, a.2 + (b.2 - a.2) * k, a.3 + (b.3 - a.3) * k);
    if let Some(a) = cs.as_array().filter(|a| a.len() > 1) {
        for w in a.windows(2) {
            let (p, q) = (f(&w[0][0]).unwrap_or(0.0), f(&w[1][0]).unwrap_or(1.0));
            if t <= q { if let (Some(x), Some(y)) = (w[0][1].as_str().and_then(colour), w[1][1].as_str().and_then(colour)) { return mix(x, y, ((t - p) / (q - p).max(1e-12)).clamp(0.0, 1.0)); } }
        }
        return a.last().and_then(|x| colour(x[1].as_str()?)).unwrap_or(Rgba(0., 0., 0., 1.));
    }
    let k = t * 4.0; let i = (k as usize).min(3); let (a, b) = (VIRIDIS[i], VIRIDIS[i + 1]);
    mix(Rgba(a.0, a.1, a.2, 1.0), Rgba(b.0, b.1, b.2, 1.0), k - i as f64)
}

/// `<br>`, `<b>`, `<sub>` … to plain lines.
pub fn lines(t: &str) -> Vec<String> {
    let t = t.replace("<br />", "<br>").replace("<br/>", "<br>");
    t.split("<br>").map(|l| {
        let (mut o, mut tag, mut mode) = (String::new(), None::<String>, 0);
        for c in l.chars() {
            match (&mut tag, c) {
                (None, '<') => tag = Some(String::new()),
                (Some(x), '>') => { mode = match x.as_str() { "sub" => 1, "sup" => 2, _ => 0 }; tag = None; }
                (Some(x), c) => x.push(c),
                (None, c) => {
                    let k = "0123456789+-=()".find(c).map(|i| "0123456789+-=()"[..i].chars().count());
                    o.push(match (mode, k) { (1, Some(k)) => "₀₁₂₃₄₅₆₇₈₉₊₋₌₍₎".chars().nth(k).unwrap(), (2, Some(k)) => "⁰¹²³⁴⁵⁶⁷⁸⁹⁺⁻⁼⁽⁾".chars().nth(k).unwrap(), _ => c });
                }
            }
        }
        o.replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&")
    }).collect()
}

struct Axis { key: String, horizontal: bool, a: f64, b: f64, lo: f64, hi: f64, log: bool, cats: Vec<String>, over: Option<String>, v: Value, side_far: bool }
impl Axis {
    fn px(&self, v: f64) -> f64 {
        let v = if self.log { if v > 0.0 { v.log10() } else { f64::NAN } } else { v };
        self.a + (v - self.lo) / (self.hi - self.lo) * (self.b - self.a)
    }
    fn val(&self, p: f64) -> f64 { self.lo + (p - self.a) / (self.b - self.a) * (self.hi - self.lo) }
    fn at(&self, c: &Col, i: usize) -> f64 {
        match &c.s { Some(s) => s.get(i).and_then(|x| self.cats.iter().position(|y| y == x)).map_or(f64::NAN, |x| x as f64), None if !self.cats.is_empty() => c.n.get(i).map(|x| trim_num(*x)).and_then(|x| self.cats.iter().position(|y| *y == x)).map_or(f64::NAN, |x| x as f64),
            None => c.n.get(i).copied().unwrap_or(f64::NAN) }
    }
    fn coord(&self, v: &Value) -> Option<f64> { match v.as_str() { Some(s) if !self.cats.is_empty() => self.cats.iter().position(|c| c == s).map(|i| i as f64), Some(s) => s.parse().ok(), None => f(v) } }
    fn ticks(&self, space: f64) -> Vec<(f64, String)> {
        let inside = |v: f64| { let (a, b) = (self.lo.min(self.hi), self.lo.max(self.hi)); let e = (b - a) * 1e-6; v >= a - e && v <= b + e };
        let tv = col(&self.v["tickvals"]);
        if !tv.n.is_empty() {
            let tt = self.v["ticktext"].as_array();
            return (0..tv.n.len()).filter_map(|i| { let v = self.at(&tv, i); inside(v).then(|| (v, tt.and_then(|t| t.get(i)).map_or_else(|| tv.s.as_ref().map_or_else(|| trim_num(v), |s| s[i].clone()), text_of))) }).collect();
        }
        if !self.cats.is_empty() { return (0..self.cats.len()).filter(|&i| inside(i as f64)).map(|i| (i as f64, self.cats[i].clone())).collect(); }
        let n = ((self.b - self.a).abs() / space).clamp(2.0, 12.0);
        let span = (self.hi - self.lo).abs();
        if self.log {
            let st = (span / n).ceil().max(1.0);
            let mut v = (self.lo.min(self.hi) / st).ceil() * st;
            let mut o = vec![];
            while inside(v) { let l = if v.abs() < 5.0 { trim_num(10f64.powf(v)) } else { lines(&format!("10<sup>{v:.0}</sup>"))[0].clone() }; o.push((v, l)); v += st; }
            return o;
        }
        let raw = span / n;
        let mag = 10f64.powf(raw.log10().floor());
        let st = f(&self.v["dtick"]).unwrap_or([1.0, 2.0, 5.0, 10.0].iter().map(|m| m * mag).find(|s| *s >= raw).unwrap_or(10.0 * mag));
        if !(st.is_finite() && st > 0.0 && span / st < 500.0) { return vec![]; }
        let dec = (-(st.log10() + 1e-9).floor()).max(0.0) as usize;
        let big = self.lo.abs().max(self.hi.abs());
        let mut k = (self.lo.min(self.hi) / st - 1e-9).ceil();
        let mut o = vec![];
        while inside(k * st) {
            let v = k * st;
            let l = if let Some(p) = self.v["tickformat"].as_str() { d3(p, v) } else if v == 0.0 { "0".into() } else if big >= 1e6 || big < 1e-4 { general(v, 4) } else { format!("{v:.dec$}") };
            o.push((v, l));
            k += 1.0;
        }
        o
    }
}
/// d3-format subset: `.3f`, `.2e`, `,.0f`, `+.2f`, `.1%`.
fn d3(p: &str, v: f64) -> String {
    let plus = p.contains('+') && v >= 0.0;
    let comma = p.contains(',');
    let q = p.trim_start_matches(['+', ',', '~', '$']);
    let mut s = match q.chars().last() {
        Some('%') => format!("{}%", printf(&format!("%{}f", &q[..q.len() - 1]), v * 100.0)),
        Some('f' | 'e' | 'g' | 'd') => printf(&format!("%{q}"), v),
        Some('r' | 's') => general(v, 6),
        _ => trim_num(v),
    };
    if comma {
        let cut = s.find('.').unwrap_or(s.len());
        let mut k = cut as i32 - 3;
        while k > s.starts_with('-') as i32 { s.insert(k as usize, ','); k -= 3; }
    }
    if plus { s.insert(0, '+'); }
    s
}

struct Hit { x: f64, y: f64, w: f64, h: f64, tr: usize, i: usize, j: usize }

pub struct Plot {
    h: u32, root: Element, canvas: HtmlCanvasElement, tip: HtmlElement,
    data: Vec<Value>, layout: Value, frames: Vec<Value>, frame: usize, playing: bool,
    hidden: HashSet<String>, zoom: BTreeMap<String, (f64, f64)>,
    axes: Vec<Axis>, hits: Vec<Hit>, legend: Vec<(f64, f64, f64, f64, String)>,
    drag: Option<(f64, f64, f64, f64)>, panning: bool,
    rot: (f64, f64), zoom3: f64, is3d: bool,
    pub on_click: Option<Box<dyn Fn(usize)>>,
}

pub fn height(fig: &Value) -> f64 { f(&fig["layout"]["height"]).unwrap_or(450.0) }
pub fn html(fig: &Value) -> String {
    let frames = fig["frames"].as_array().map_or(0, Vec::len);
    let b = |d: &str, t: &str, l: &str| format!("<button type=button data-do={d} title=\"{t}\">{l}</button>");
    let play = if frames > 1 { format!("<div class=vplay>{}<input type=range min=0 max={} value=0 data-do=frame aria-label=Frame><span class=vframe></span></div>", b("play", "Play or pause", "▶"), frames - 1) } else { String::new() };
    format!("<div class=plot style=\"height:{}px\"><canvas></canvas><div class=ptools>{}{}{}</div><div class=tip hidden></div></div>{play}",
        height(fig), b("reset", "Reset view (double-click)", "⟲"), b("png", "Save as PNG", "PNG"), b("csv", "Save the data as CSV", "CSV"))
}
fn merge(a: &mut Value, b: &Value) {
    match (a, b) { (Value::Object(a), Value::Object(b)) if !b.contains_key("bdata") => for (k, v) in b { merge(a.entry(k.clone()).or_insert(Value::Null), v); }, (a, b) => *a = b.clone() }
}

pub fn mount_plot(root: &Element, fig: &Value) -> (Handle, Rc<RefCell<Plot>>) {
    let h = new_id();
    let p = Rc::new(RefCell::new(Plot {
        h, root: root.clone(), canvas: q(root, "canvas").unwrap().unchecked_into(), tip: q(root, ".tip").unwrap(),
        data: vec![], layout: Value::Null, frames: vec![], frame: 0, playing: false, hidden: HashSet::new(), zoom: BTreeMap::new(),
        axes: vec![], hits: vec![], legend: vec![], drag: None, panning: false, rot: (-1.1, 0.6), zoom3: 1.0, is3d: false, on_click: None,
    }));
    p.borrow_mut().set(fig);
    LIVE.with(|l| { let mut l = l.borrow_mut(); l.retain(|(_, w)| w.strong_count() > 0); l.push((h, Rc::downgrade(&p))); });
    (mount(h, root, p.clone()), p)
}
thread_local! { static LIVE: RefCell<Vec<(u32, std::rc::Weak<RefCell<Plot>>)>> = const { RefCell::new(vec![]) }; }

impl Plot {
    /// New data, same view: zoom and hidden traces survive live updates.
    pub fn set(&mut self, fig: &Value) {
        self.data = fig["data"].as_array().cloned().unwrap_or_default();
        self.layout = fig["layout"].clone();
        self.frames = fig["frames"].as_array().cloned().unwrap_or_default();
        self.is3d = self.data.iter().any(|t| matches!(s(t, "type"), "scatter3d" | "volume"));
        if let Some(b) = q(&self.root, ".plot") { let _ = b.style().set_property("height", &format!("{}px", height(fig))); }
        redraw(self.h);
    }
    fn name(t: &Value, i: usize) -> String { t["name"].as_str().map_or(format!("trace {i}"), String::from) }
    fn shown(&self, i: usize) -> bool {
        let t = &self.data[i];
        t["visible"] != json!(false) && t["visible"] != json!("legendonly") && !self.hidden.contains(&self.group(i))
    }
    fn group(&self, i: usize) -> String { self.data[i]["legendgroup"].as_str().filter(|g| !g.is_empty()).map_or_else(|| Self::name(&self.data[i], i), String::from) }
    fn colour_of(&self, i: usize) -> String {
        let t = &self.data[i];
        for c in [&t["line"]["color"], &t["marker"]["color"]] { if let Some(c) = c.as_str() { return c.into(); } }
        let way = self.layout["colorway"].as_array();
        way.and_then(|w| w[i % w.len()].as_str()).unwrap_or(CYCLE[i % 10]).into()
    }
    fn size(&self, v: &Value, d: f64, w: f64) -> f64 {
        let s = f(v).or(f(&self.layout["font"]["size"])).unwrap_or(d);
        if w < 520.0 { s.min(12.0) } else if w < 900.0 { s.min(16.0) } else { s }
    }

    fn axis<'a>(&'a self, r: &str) -> Option<&'a Axis> { self.axes.iter().find(|a| a.key == r) }

    fn build_axes(&mut self, p: (f64, f64, f64, f64)) {
        let mut keys: Vec<String> = vec![];
        for (i, t) in self.data.iter().enumerate() {
            if matches!(s(t, "type"), "pie" | "scatter3d" | "volume") { continue; }
            let _ = i;
            for (k, d) in [("xaxis", "x"), ("yaxis", "y")] { let a = t[k].as_str().unwrap_or(d).to_string(); if !keys.contains(&a) { keys.push(a); } }
        }
        let lay = |k: &str| self.layout[format!("{}axis{}", &k[..1], &k[1..])].clone();
        let mut axes = vec![];
        for key in keys {
            let v = lay(&key);
            let hz = key.starts_with('x');
            let over = v["overlaying"].as_str().map(String::from);
            let dom = if let (Some(o), true) = (&over, v["domain"].is_null()) { lay(o)["domain"].clone() } else { v["domain"].clone() };
            let (d0, d1) = (f(&dom[0]).unwrap_or(0.0), f(&dom[1]).unwrap_or(1.0));
            let (a, b) = if hz { (p.0 + d0 * p.2, p.0 + d1 * p.2) } else { (p.1 + (1.0 - d0) * p.3, p.1 + (1.0 - d1) * p.3) };
            let mut cats: Vec<String> = vec![];
            let mut ax = Axis { side_far: s(&v, "side") == if hz { "top" } else { "right" }, log: s(&v, "type") == "log", key: key.clone(), horizontal: hz, a, b, lo: 0.0, hi: 1.0, cats: vec![], over, v };
            let mine: Vec<usize> = (0..self.data.len()).filter(|&i| self.data[i][if hz { "xaxis" } else { "yaxis" }].as_str().unwrap_or(if hz { "x" } else { "y" }) == key && !matches!(s(&self.data[i], "type"), "pie")).collect();
            let k = if hz { "x" } else { "y" };
            let as_cat = s(&ax.v, "type") == "category";
            for &i in &mine {
                let c = col(&self.data[i][k]);
                let l = c.s.or_else(|| as_cat.then(|| c.n.iter().map(|x| trim_num(*x)).collect()));
                for x in l.into_iter().flatten() { if !cats.contains(&x) { cats.push(x); } }
            }
            ax.cats = cats;
            let (mut lo, mut hi, mut pad, mut zero) = (f64::MAX, f64::MIN, 0.05f64, false);
            let mut add = |v: f64| if v.is_finite() { lo = lo.min(v); hi = hi.max(v); };
            let stacked = matches!(s(&self.layout, "barmode"), "stack" | "relative");
            let mut sums: BTreeMap<i64, (f64, f64)> = BTreeMap::new();
            for &i in mine.iter().filter(|&&i| self.shown(i)) {
                let t = &self.data[i];
                let c = col(&t[k]);
                let ty = s(t, "type");
                let bar_h = s(t, "orientation") == "h";
                let value = ty == "bar" && (bar_h == hz);
                let n = c.s.as_ref().map_or(c.n.len(), Vec::len).max(if ty == "heatmap" { grid(&t["z"]).first().map_or(0, |r| if hz { r.len() } else { grid(&t["z"]).len() }) } else { 0 });
                let implicit = t[k].is_null();
                for j in 0..n {
                    let x = if implicit { j as f64 } else { ax.at(&c, j) };
                    let x = if ax.log { if x > 0.0 { x.log10() } else { continue } } else { x };
                    if value && stacked { let e = sums.entry(j as i64).or_default(); if x > 0.0 { e.0 += x } else { e.1 += x } add(e.0); add(e.1); } else { add(x); }
                }
                if value { add(0.0); zero = true; }
                if ty == "heatmap" || (ty == "bar" && !value) {
                    let mut v: Vec<f64> = (0..n).map(|j| if implicit { j as f64 } else { ax.at(&c, j) }).collect();
                    v.sort_by(f64::total_cmp);
                    let st = v.windows(2).map(|w| w[1] - w[0]).filter(|d| *d > 0.0).fold(f64::MAX, f64::min);
                    let st = if st == f64::MAX { 1.0 } else { st };
                    if let (Some(a), Some(b)) = (v.first(), v.last()) { add(a - st / 2.0); add(b + st / 2.0); }
                    pad = 0.0;
                }
                if matches!(s(t, "fill"), "tozeroy") && !hz || s(t, "fill") == "tozerox" && hz { add(0.0); }
                if ty != "bar" && ty != "heatmap" && hz && !s(t, "mode").contains("markers") { pad = pad.min(0.0); }
            }
            if lo > hi { (lo, hi) = (0.0, 1.0); }
            if lo == hi { let d = if lo == 0.0 { 1.0 } else { lo.abs() * 0.05 }; lo -= d; hi += d; }
            let d = (hi - lo) * pad;
            if value_pad(zero, lo) { hi += (hi - lo) * 0.08; if lo < 0.0 { lo -= (hi - lo) * 0.08; } } else if ax.cats.is_empty() { lo -= d; hi += d; } else if pad > 0.0 { lo -= 0.5; hi += 0.5; }
            if let (Some(a), Some(b)) = (ax.coord(&ax.v["range"][0]), ax.coord(&ax.v["range"][1])) { (lo, hi) = (a, b); } else if s(&ax.v, "rangemode") == "tozero" { lo = lo.min(0.0); }
            if s(&ax.v, "autorange") == "reversed" { (lo, hi) = (hi, lo); }
            if let Some(&(a, b)) = self.zoom.get(&key) { (lo, hi) = (a, b); }
            (ax.lo, ax.hi) = (lo, hi);
            axes.push(ax);
        }
        // equal scales
        for i in 0..axes.len() {
            let Some(o) = axes[i].v["scaleanchor"].as_str().and_then(|k| axes.iter().position(|a| a.key == k)) else { continue };
            let per = |a: &Axis| (a.hi - a.lo).abs() / (a.b - a.a).abs();
            let r = f(&axes[i].v["scaleratio"]).unwrap_or(1.0);
            let (pi, po) = (per(&axes[i]) * r, per(&axes[o]));
            let (k, m) = if pi < po { (i, po / pi) } else { (o, pi / po) };
            let half = (axes[k].hi - axes[k].lo) / 2.0 * m;
            let c = (axes[k].hi + axes[k].lo) / 2.0;
            (axes[k].lo, axes[k].hi) = (c - half, c + half);
        }
        self.axes = axes;
    }

    fn paint(&mut self, g: &G, w: f64, h: f64) {
        let dk = dark();
        let (ink, soft, gridc) = if dk { ("#d7dee9", "#9aa7b8", "rgba(150,165,185,.20)") } else { ("#1f2937", "#5b6777", "rgba(90,110,140,.16)") };
        self.hits.clear();
        self.legend.clear();
        let font = |px: f64, bold: bool| format!("{}{px:.0}px Inter, system-ui, sans-serif", if bold { "600 " } else { "" });
        let wide = |g: &G, t: &str| g.measure_text(t).map_or(0.0, |m| m.width());
        let mut top = 12.0;
        let title = self.layout["title"]["text"].as_str().or(self.layout["title"].as_str()).unwrap_or("").to_string();
        if !title.is_empty() {
            let sz = self.size(&self.layout["title"]["font"]["size"], 18.0, w).min(24.0);
            g.set_font(&font(sz, true));
            g.set_fill_style_str(ink);
            g.set_text_align("left");
            for l in lines(&title) { top += sz; let _ = g.fill_text_with_max_width(&l, 12.0, top, w - 130.0); top += 4.0; }
            top += 10.0;
        } else { top += 14.0; }
        // legend
        let mut entries: Vec<(String, String, usize)> = vec![];
        let explicit = self.layout["showlegend"].as_bool();
        for (i, t) in self.data.iter().enumerate() {
            if s(t, "type") == "pie" { continue; }
            if t["showlegend"] == json!(false) || matches!(s(t, "type"), "heatmap" | "volume") || explicit == Some(false) { continue; }
            if self.data.len() == 1 && explicit != Some(true) && t["showlegend"] != json!(true) { continue; }
            let (n, k) = (Self::name(t, i), self.group(i));
            if t["name"].is_null() || entries.iter().any(|e| e.0 == n && e.1 == k) { continue; }
            entries.push((n, k, i));
        }
        let pie = self.data.iter().position(|t| s(t, "type") == "pie");
        if let Some(i) = pie.filter(|_| explicit != Some(false)) { for l in col(&self.data[i]["labels"]).s.unwrap_or_default() { entries.push((l.clone(), l, usize::MAX)); } }
        let lsz = self.size(&self.layout["legend"]["font"]["size"], 13.0, w).min(16.0);
        let (mut right, mut bottom) = (16.0, 8.0);
        let horizontal = s(&self.layout["legend"], "orientation") == "h" || w < 560.0;
        g.set_font(&font(lsz, false));
        let lw = entries.iter().map(|e| wide(g, &lines(&e.0)[0])).fold(0.0, f64::max).min(w * 0.3) + 34.0;
        let per = ((w - 40.0) / (lw + 8.0)).floor().max(1.0);
        let bars: Vec<usize> = (0..self.data.len()).filter(|&i| self.shown(i) && (s(&self.data[i], "type") == "heatmap" || self.data[i]["marker"]["colorbar"].is_object() || s(&self.data[i], "type") == "volume") && self.data[i]["showscale"] != json!(false)).collect();
        if !entries.is_empty() { if horizontal { bottom += (entries.len() as f64 / per).ceil() * (lsz + 8.0) + 6.0; } else { right += lw + 8.0; } }
        let single_bar = bars.len() == 1 && self.layout["xaxis2"].is_null();
        if single_bar { right += 86.0; }
        let pal: Vec<String> = pie.map_or(vec![], |i| self.data[i]["marker"]["colors"].as_array().map_or(CYCLE.map(String::from).to_vec(), |c| c.iter().map(text_of).collect()));
        let (bx, by) = if horizontal { (20.0, h - bottom + 8.0) } else { (w - lw - 8.0, top) };
        for (k, (n, grp, i)) in entries.iter().enumerate() {
            let (x, y) = if horizontal { (bx + (k as f64 % per) * (lw + 8.0), by + (k as f64 / per).floor() * (lsz + 8.0)) } else { (bx, by + k as f64 * (lsz + 8.0)) };
            if y + lsz > h { break; }
            let off = self.hidden.contains(grp);
            g.set_global_alpha(if off { 0.35 } else { 1.0 });
            let c = if *i == usize::MAX { pal[k % pal.len()].clone() } else { visible(&self.colour_of(*i), dk) };
            g.set_fill_style_str(&c); g.set_stroke_style_str(&c);
            let m = if *i == usize::MAX { "bar" } else if s(&self.data[*i], "type") == "bar" { "bar" } else { self.data[*i]["mode"].as_str().unwrap_or("lines") };
            let cy = y + lsz / 2.0;
            if m == "bar" { g.fill_rect(x + 4.0, cy - 5.0, 12.0, 10.0); }
            if m.contains("lines") { self.dash(g, &self.data[*i]["line"]); g.set_line_width(2.5); g.begin_path(); g.move_to(x, cy); g.line_to(x + 22.0, cy); g.stroke(); let _ = g.set_line_dash(&js_sys::Array::new()); }
            if m.contains("markers") { g.begin_path(); let _ = g.arc(x + 11.0, cy, 4.0, 0.0, 6.2832); g.fill(); }
            g.set_fill_style_str(ink);
            g.set_text_align("left");
            let _ = g.fill_text_with_max_width(&lines(n)[0], x + 28.0, y + lsz - 1.0, lw - 32.0);
            g.set_global_alpha(1.0);
            self.legend.push((x, y - 3.0, lw, lsz + 7.0, grp.clone()));
        }
        if let Some(i) = pie { self.pie(g, i, &pal, (12.0, top, w - right - 12.0, h - top - bottom), ink, &font); return; }
        if self.is3d { self.scene(g, (8.0, top, w - right - 8.0, h - top - bottom), ink, soft); for &i in &bars { self.colorbar(g, i, (w - right + 4.0, top + 20.0, 14.0, h - top - bottom - 40.0), soft, &font(12.0, false)); } return; }

        // margins from the tick labels
        let key_of = |t: &Value, k: &str, d: &str| t[k].as_str().unwrap_or(d).to_string();
        self.build_axes((0.0, 0.0, w, h));
        let ts = |a: &Axis, me: &Self| me.size(&a.v["tickfont"]["size"], 13.0, w).min(16.0);
        let ttl = |a: &Axis| a.v["title"]["text"].as_str().or(a.v["title"].as_str()).unwrap_or("").to_string();
        let tl = |a: &Axis, me: &Self| if ttl(a).is_empty() { 0.0 } else { me.size(&a.v["title"]["font"]["size"], 14.0, w).min(17.0) + 8.0 };
        let visible_ax = |a: &Axis| a.v["visible"] != json!(false);
        let (mut ml, mut mb, mut cell_l) = (12.0f64, 8.0f64, 0.0f64);
        let mut angled = BTreeMap::new();
        for a in &self.axes {
            if !visible_ax(a) { continue; }
            let sz = ts(a, self);
            g.set_font(&font(sz, false));
            let labels = if a.v["showticklabels"] == json!(false) { vec![] } else { a.ticks(if a.horizontal { 80.0 } else { 45.0 }) };
            let m = labels.iter().map(|t| wide(g, &t.1)).fold(0.0, f64::max).min(160.0);
            if a.horizontal {
                let room = (a.b - a.a).abs() * 0.8 / labels.len().max(1) as f64;
                let ang = f(&a.v["tickangle"]).unwrap_or(if m > room { 45.0 } else { 0.0 });
                let ang = if m < room * 0.9 && !a.cats.is_empty() { 0.0 } else { ang };
                angled.insert(a.key.clone(), ang);
                mb = mb.max(sz + 8.0 + m * ang.to_radians().sin().abs() + tl(a, self));
            } else if a.side_far { right += m + 10.0 + tl(a, self); }
            else { ml = ml.max(m + 12.0 + tl(a, self)); cell_l = cell_l.max(m + 12.0 + tl(a, self)); }
        }
        let has_sub = self.axes.iter().filter(|a| a.horizontal).count() > 1;
        if has_sub { top += 14.0; }
        let area = (ml, top, (w - ml - right).max(40.0), (h - top - bottom - mb).max(40.0));
        self.build_axes(area);
        if has_sub {
            // make room for the tick labels of inner columns and rows
            for a in self.axes.iter_mut() {
                if a.horizontal && f(&a.v["domain"][0]).unwrap_or(0.0) > 0.02 { a.a = (a.a + cell_l * 0.55).min(a.b - 30.0); }
                if !a.horizontal && f(&a.v["domain"][0]).unwrap_or(0.0) > 0.02 { a.a = (a.a - mb * 0.45).max(a.b + 30.0); }
            }
        }
        // panels
        let mut panels: Vec<(String, String)> = vec![];
        for t in &self.data { let p = (key_of(t, "xaxis", "x"), key_of(t, "yaxis", "y")); if !panels.contains(&p) { panels.push(p); } }
        let line = |g: &G, x0: f64, y0: f64, x1: f64, y1: f64| { g.begin_path(); g.move_to(x0, y0); g.line_to(x1, y1); g.stroke(); };
        for (xk, yk) in &panels {
            let (Some(x), Some(y)) = (self.axis(xk), self.axis(yk)) else { continue };
            if let (false, Some(bg)) = (dk, self.layout["plot_bgcolor"].as_str()) { g.set_fill_style_str(bg); g.fill_rect(x.a, y.b, x.b - x.a, y.a - y.b); }
            for a in [x, y] {
                if !visible_ax(a) { continue; }
                let sz = ts(a, self);
                g.set_line_width(1.0);
                let overlay = a.over.is_some();
                let labels = a.v["showticklabels"] != json!(false);
                let vis = |v: f64| if a.log { 10f64.powf(v) } else { v };
                for (v, l) in a.ticks(if a.horizontal { 80.0 } else { 45.0 }) {
                    let p = a.px(vis(v));
                    let is0 = v == 0.0 && !a.log && a.cats.is_empty() && a.v["zeroline"] != json!(false);
                    g.set_stroke_style_str(if is0 { if dk { "rgba(170,185,205,.5)" } else { "rgba(90,110,140,.45)" } } else { gridc });
                    if !overlay && a.v["showgrid"] != json!(false) { if a.horizontal { line(g, p, y.b, p, y.a) } else { line(g, x.a, p, x.b, p) } }
                    if !labels { continue; }
                    g.set_fill_style_str(soft);
                    g.set_font(&font(sz, false));
                    if a.horizontal {
                        let ang = angled.get(&a.key).copied().unwrap_or(0.0);
                        if ang == 0.0 { g.set_text_align("center"); let _ = g.fill_text(&l, p, y.a + sz + 5.0); } else {
                            g.save(); let _ = g.translate(p, y.a + 8.0 + sz * 0.4); let _ = g.rotate(ang.to_radians());
                            g.set_text_align(if ang > 0.0 { "left" } else { "right" }); let _ = g.fill_text_with_max_width(&l, 0.0, sz * 0.3, 160.0); g.restore();
                        }
                    } else if a.side_far { g.set_text_align("left"); let _ = g.fill_text(&l, x.b + 6.0, p + sz * 0.35); }
                    else { g.set_text_align("right"); let _ = g.fill_text_with_max_width(&l, x.a - 6.0, p + sz * 0.35, 160.0); }
                }
                let t = ttl(a);
                if !t.is_empty() {
                    let sz = self.size(&a.v["title"]["font"]["size"], 14.0, w).min(17.0);
                    g.set_font(&font(sz, true));
                    g.set_fill_style_str(ink);
                    g.set_text_align("center");
                    let t = lines(&t).join(" ");
                    if a.horizontal {
                        let tsz = ts(a, self);
                        g.set_font(&font(tsz, false));
                        let m = if labels { a.ticks(80.0).iter().map(|t| wide(g, &t.1)).fold(0.0, f64::max).min(160.0) } else { 0.0 };
                        g.set_font(&font(sz, true));
                        let ang = angled.get(&a.key).copied().unwrap_or(0.0);
                        let _ = g.fill_text_with_max_width(&t, (x.a + x.b) / 2.0, y.a + tsz + 10.0 + m * ang.to_radians().sin().abs() + sz, x.b - x.a);
                    } else {
                        let tsz = ts(a, self);
                        g.set_font(&font(tsz, false));
                        let m = a.ticks(45.0).iter().map(|t| wide(g, &t.1)).fold(0.0, f64::max).min(160.0);
                        g.set_font(&font(sz, true));
                        g.save();
                        let _ = g.translate(if a.side_far { x.b + m + 12.0 + sz } else { x.a - m - 14.0 }, (y.a + y.b) / 2.0);
                        let _ = g.rotate(-std::f64::consts::FRAC_PI_2);
                        let _ = g.fill_text_with_max_width(&t, 0.0, 0.0, y.a - y.b);
                        g.restore();
                    }
                }
            }
        }
        self.shapes(g, "below", dk);
        let mut hits = vec![];
        for (xk, yk) in &panels {
            let (Some(x), Some(y)) = (self.axis(xk), self.axis(yk)) else { continue };
            g.save();
            g.begin_path(); g.rect(x.a, y.b, x.b - x.a, y.a - y.b); g.clip();
            let mine: Vec<usize> = (0..self.data.len()).filter(|&i| self.shown(i) && key_of(&self.data[i], "xaxis", "x") == *xk && key_of(&self.data[i], "yaxis", "y") == *yk).collect();
            let barv: Vec<usize> = mine.iter().copied().filter(|&i| s(&self.data[i], "type") == "bar").collect();
            for &i in mine.iter().filter(|&&i| s(&self.data[i], "type") == "heatmap") { self.heat(g, i, x, y, &mut hits, &font, if has_sub { None } else { Some(()) }); }
            if !barv.is_empty() { self.bars(g, &barv, x, y, &mut hits, &font, ink, dk); }
            for &i in &mine { if matches!(s(&self.data[i], "type"), "" | "scatter" | "scattergl") { self.scatter(g, i, x, y, &mut hits, &font, ink, dk); } }
            g.restore();
        }
        self.hits = hits;
        self.shapes(g, "above", dk);
        for &i in &bars {
            let t = &self.data[i];
            let (Some(x), Some(y)) = (self.axis(&key_of(t, "xaxis", "x")), self.axis(&key_of(t, "yaxis", "y"))) else { continue };
            let at = if single_bar { x.b + 14.0 } else { x.b + 6.0 };
            self.colorbar(g, i, (at, y.b, 12.0, y.a - y.b), soft, &font(11.0, false));
        }
        self.annotations(g, area, dk, ink, w, &font);
        if let Some((a, b, c, d)) = self.drag.filter(|_| !self.panning) {
            g.set_fill_style_str("rgba(0,153,255,.15)"); g.set_stroke_style_str("#0099ff"); g.set_line_width(1.0);
            g.fill_rect(a, b, c - a, d - b); g.stroke_rect(a, b, c - a, d - b);
        }
    }

    fn dash(&self, g: &G, l: &Value) {
        let p: &[f64] = match s(l, "dash") { "dash" => &[8.0, 5.0], "dot" => &[2.0, 4.0], "dashdot" => &[8.0, 4.0, 2.0, 4.0], "longdash" => &[14.0, 6.0], _ => &[] };
        let _ = g.set_line_dash(&p.iter().map(|x| wasm_bindgen::JsValue::from_f64(*x)).collect::<js_sys::Array>());
    }

    fn scatter(&self, g: &G, i: usize, x: &Axis, y: &Axis, hits: &mut Vec<Hit>, font: &dyn Fn(f64, bool) -> String, ink: &str, dk: bool) {
        let t = &self.data[i];
        let (cx, cy) = (col(&t["x"]), col(&t["y"]));
        let n = cy.s.as_ref().map_or(cy.n.len(), Vec::len).max(cx.s.as_ref().map_or(cx.n.len(), Vec::len));
        let pts: Vec<(f64, f64)> = (0..n).map(|j| (x.px(if t["x"].is_null() { j as f64 } else { x.at(&cx, j) }), y.px(if t["y"].is_null() { j as f64 } else { y.at(&cy, j) }))).collect();
        let ok = |p: &(f64, f64)| p.0.is_finite() && p.1.is_finite();
        let mode = t["mode"].as_str().unwrap_or(if n < 20 { "lines+markers" } else { "lines" });
        let base = visible(&self.colour_of(i), dk);
        g.set_global_alpha(f(&t["opacity"]).unwrap_or(1.0));
        let fill = s(t, "fill");
        if matches!(fill, "tozeroy" | "tozerox" | "toself" | "tonexty") && n > 1 {
            let c = t["fillcolor"].as_str().map(String::from).unwrap_or_else(|| colour(&base).map_or("rgba(120,120,120,.3)".into(), |c| Rgba(c.0, c.1, c.2, 0.3).css()));
            g.set_fill_style_str(&c);
            let good: Vec<_> = pts.iter().copied().filter(ok).collect();
            if let (Some(a), Some(b)) = (good.first(), good.last()) {
                g.begin_path(); g.move_to(a.0, a.1);
                for p in &good { g.line_to(p.0, p.1); }
                match fill {
                    "tozeroy" => { let z = y.px(if y.log { 10f64.powf(y.lo) } else { 0.0 }); g.line_to(b.0, z); g.line_to(a.0, z); }
                    "tozerox" => { let z = x.px(0.0); g.line_to(z, b.1); g.line_to(z, a.1); }
                    "tonexty" if i > 0 => {
                        let (px, py) = (col(&self.data[i - 1]["x"]), col(&self.data[i - 1]["y"]));
                        for j in (0..py.n.len()).rev() { let p = (x.px(x.at(&px, j)), y.px(y.at(&py, j))); if ok(&p) { g.line_to(p.0, p.1); } }
                    }
                    _ => {}
                }
                g.close_path(); g.fill();
            }
        }
        if mode.contains("lines") {
            g.set_stroke_style_str(&base);
            g.set_line_width(f(&t["line"]["width"]).unwrap_or(2.0));
            g.set_line_join("round");
            self.dash(g, &t["line"]);
            let (gaps, hv) = (flag(t, "connectgaps"), s(&t["line"], "shape") == "hv");
            let mut pen = None::<(f64, f64)>;
            g.begin_path();
            for p in &pts {
                if !ok(p) { if !gaps { pen = None; } continue; }
                match pen { Some(q) => { if hv { g.line_to(p.0, q.1); } g.line_to(p.0, p.1) } None => g.move_to(p.0, p.1) }
                pen = Some(*p);
            }
            g.stroke();
            let _ = g.set_line_dash(&js_sys::Array::new());
        }
        if mode.contains("markers") {
            let m = &t["marker"];
            let cv = col(&m["color"]);
            let range = (!cv.n.is_empty() && cv.s.is_none()).then(|| self.crange(m, &cv.n));
            let edge = f(&m["line"]["width"]).unwrap_or(0.0);
            g.set_global_alpha(f(&m["opacity"]).or(f(&t["opacity"])).unwrap_or(1.0));
            g.set_fill_style_str(&base);
            for (j, p) in pts.iter().enumerate() {
                if !ok(p) { continue; }
                if let Some((a, b)) = range { g.set_fill_style_str(&scale(&m["colorscale"], (cv.n[j] - a) / (b - a)).css()); }
                else if let Some(c) = m["color"].as_array().and_then(|c| c.get(j)?.as_str()) { g.set_fill_style_str(&visible(c, dk)); }
                let r = f(idx(&m["size"], j)).unwrap_or(6.0) / 2.0;
                let r = r.max(1.2);
                g.begin_path();
                match idx(&m["symbol"], j).as_str().unwrap_or("circle") {
                    s if s.starts_with("square") => g.rect(p.0 - r, p.1 - r, 2.0 * r, 2.0 * r),
                    s if s.starts_with("diamond") => { let r = r * 1.3; g.move_to(p.0, p.1 - r); g.line_to(p.0 + r, p.1); g.line_to(p.0, p.1 + r); g.line_to(p.0 - r, p.1); g.close_path(); }
                    s if s.starts_with("triangle") => { let r = r * 1.2; g.move_to(p.0, p.1 - r); g.line_to(p.0 + r, p.1 + r * 0.8); g.line_to(p.0 - r, p.1 + r * 0.8); g.close_path(); }
                    s if s.starts_with("star") => { for k in 0..10 { let (a, q) = (k as f64 * 0.62832 - 1.5708, if k % 2 == 0 { r * 1.5 } else { r * 0.65 }); if k == 0 { g.move_to(p.0 + q * a.cos(), p.1 + q * a.sin()); } else { g.line_to(p.0 + q * a.cos(), p.1 + q * a.sin()); } } g.close_path(); }
                    s if s.starts_with('x') || s.starts_with("cross") => { let a = r * 0.45; for (u, v) in [(r, a), (a, r)] { g.rect(p.0 - u, p.1 - v, 2.0 * u, 2.0 * v); } }
                    _ => { let _ = g.arc(p.0, p.1, r, 0.0, 6.2832); }
                }
                g.fill();
                if edge > 0.0 { g.set_line_width(edge); g.set_stroke_style_str(&visible(m["line"]["color"].as_str().unwrap_or("#444"), dk)); g.stroke(); }
            }
        }
        g.set_global_alpha(1.0);
        if mode.contains("text") {
            let pos = t["textposition"].as_str().unwrap_or("middle center");
            g.set_font(&font(self.size(&t["textfont"]["size"], 12.0, 900.0).min(16.0), false));
            g.set_fill_style_str(&t["textfont"]["color"].as_str().map_or(ink.into(), |c| visible(c, dk)));
            g.set_text_align(if pos.contains("right") { "left" } else if pos.contains("left") { "right" } else { "center" });
            let dx = if pos.contains("right") { 8.0 } else if pos.contains("left") { -8.0 } else { 0.0 };
            let dy = if pos.contains("top") { -8.0 } else if pos.contains("bottom") { 16.0 } else { 4.0 };
            for (j, p) in pts.iter().enumerate() { if ok(p) { let _ = g.fill_text(&text_of(idx(&t["text"], j)), p.0 + dx, p.1 + dy); } }
        }
        if s(t, "hoverinfo") != "skip" { hits.extend(pts.iter().enumerate().filter(|(_, p)| ok(p)).map(|(j, p)| Hit { x: p.0, y: p.1, w: 0.0, h: 0.0, tr: i, i: j, j: 0 })); }
    }

    #[allow(clippy::too_many_arguments)]
    fn bars(&self, g: &G, list: &[usize], x: &Axis, y: &Axis, hits: &mut Vec<Hit>, font: &dyn Fn(f64, bool) -> String, ink: &str, dk: bool) {
        let mode = self.layout["barmode"].as_str().unwrap_or("group");
        let gap = f(&self.layout["bargap"]).unwrap_or(0.2);
        let mut base: BTreeMap<(i64, bool), f64> = BTreeMap::new();
        for (k, &i) in list.iter().enumerate() {
            let t = &self.data[i];
            let hz = s(t, "orientation") == "h";
            let (pa, va, pk, vk) = if hz { (y, x, "y", "x") } else { (x, y, "x", "y") };
            let (pc, vc) = (col(&t[pk]), col(&t[vk]));
            let n = vc.n.len();
            let pos: Vec<f64> = (0..n).map(|j| if t[pk].is_null() { j as f64 } else { pa.at(&pc, j) }).collect();
            let mut so = pos.clone();
            so.sort_by(f64::total_cmp);
            let st = so.windows(2).map(|w| w[1] - w[0]).filter(|d| *d > 0.0).fold(f64::MAX, f64::min);
            let st = if st == f64::MAX { 1.0 } else { st };
            let groups = if mode == "group" { list.len() as f64 } else { 1.0 };
            let full = st * (1.0 - gap);
            let cv = col(&t["marker"]["color"]);
            let range = (!cv.n.is_empty() && cv.s.is_none()).then(|| self.crange(&t["marker"], &cv.n));
            let alpha = f(&t["opacity"]).or(f(&t["marker"]["opacity"])).unwrap_or(1.0);
            for j in 0..n {
                let (p, v) = (pos[j], vc.n[j]);
                if !p.is_finite() || !v.is_finite() { continue; }
                let bw = f(idx(&t["width"], j)).unwrap_or(full / groups);
                let a = if mode == "group" && t["width"].is_null() { p - full / 2.0 + k as f64 * bw } else { p - bw / 2.0 };
                let b0 = if matches!(mode, "stack" | "relative") { let e = base.entry(((p * 1e6) as i64, v < 0.0)).or_default(); let o = *e; *e += v; o } else { f(idx(&t["base"], j)).unwrap_or(0.0) };
                let low = if va.log { 10f64.powf(va.lo.min(va.hi)) } else { b0 };
                let (p0, p1, v0, v1) = (pa.px(a), pa.px(a + bw), va.px(low), va.px(b0 + v));
                let (rx, ry, rw, rh) = if hz { (v0.min(v1), p0.min(p1), (v1 - v0).abs(), (p1 - p0).abs()) } else { (p0.min(p1), v0.min(v1), (p1 - p0).abs(), (v1 - v0).abs()) };
                let c = if let Some((a, b)) = range { scale(&t["marker"]["colorscale"], (cv.n[j] - a) / (b - a)).css() } else { t["marker"]["color"].as_array().and_then(|c| c.get(j)?.as_str()).map_or_else(|| self.colour_of(i), String::from) };
                g.set_global_alpha(alpha);
                g.set_fill_style_str(&visible(&c, dk));
                g.fill_rect(rx, ry, rw.max(0.5), rh.max(0.5));
                g.set_global_alpha(1.0);
                if f(&t["marker"]["line"]["width"]).unwrap_or(0.0) > 0.0 { g.set_stroke_style_str(&visible(t["marker"]["line"]["color"].as_str().unwrap_or("#333"), dk)); g.set_line_width(f(&t["marker"]["line"]["width"]).unwrap().min(1.5)); g.stroke_rect(rx, ry, rw, rh); }
                let tx = if let Some(tt) = t["texttemplate"].as_str() { self.template(tt, i, j, 0) } else { text_of(idx(&t["text"], j)) };
                if !tx.is_empty() && s(t, "textposition") != "none" {
                    let mut sz = self.size(&t["textfont"]["size"], 13.0, 900.0).min(16.0);
                    g.set_font(&font(sz, false));
                    let tw = g.measure_text(&tx).map_or(0.0, |m| m.width());
                    let outside = s(t, "textposition") == "outside" || if hz { tw + 8.0 > rw } else { sz + 6.0 > rh };
                    if !hz && tw > rw * 1.25 { sz = (sz * rw * 1.25 / tw).max(8.0); g.set_font(&font(sz, false)); if tw * sz / 16.0 > rw * 3.0 { continue; } }
                    let lum = colour(&c).map_or(0.0, |c| 0.3 * c.0 + 0.59 * c.1 + 0.11 * c.2);
                    g.set_fill_style_str(if outside { ink } else if lum > 150.0 { "#111" } else { "#fff" });
                    if hz { g.set_text_align(if outside == (v >= 0.0) { "left" } else { "right" }); let _ = g.fill_text(&tx, v1 + if outside == (v >= 0.0) { 4.0 } else { -4.0 }, ry + rh / 2.0 + sz * 0.35); }
                    else { g.set_text_align("center"); let up = v >= 0.0; let _ = g.fill_text(&tx, rx + rw / 2.0, if outside == up { v1 - 4.0 } else { v1 + sz + 2.0 }.max(y.b + sz)); }
                }
                hits.push(Hit { x: rx, y: ry, w: rw.max(1.0), h: rh.max(3.0), tr: i, i: j, j: 0 });
            }
        }
    }

    fn crange(&self, v: &Value, n: &[f64]) -> (f64, f64) {
        let (a, b) = n.iter().filter(|x| x.is_finite()).fold((f64::MAX, f64::MIN), |r, &x| (r.0.min(x), r.1.max(x)));
        let get = |p: &str, d: f64| f(&v[format!("c{p}")]).or(f(&v[format!("z{p}")])).unwrap_or(d);
        let iso = |p: &str, d: f64| f(&v[format!("iso{p}")]).unwrap_or(d);
        let (mut a, mut b) = (get("min", iso("min", a)), get("max", iso("max", b)));
        if let Some(m) = f(&v["zmid"]).or(f(&v["cmid"])) { let d = (b - m).abs().max((m - a).abs()); (a, b) = (m - d, m + d); }
        if a >= b { b = a + 1.0; }
        (a, b)
    }
    fn values(t: &Value) -> Vec<f64> {
        match s(t, "type") { "heatmap" => grid(&t["z"]).concat(), "volume" => col(&t["value"]).n, _ => col(&t["marker"]["color"]).n }
    }
    fn heat(&self, g: &G, i: usize, x: &Axis, y: &Axis, hits: &mut Vec<Hit>, font: &dyn Fn(f64, bool) -> String, text: Option<()>) {
        let t = &self.data[i];
        let z = grid(&t["z"]);
        let (cx, cy) = (col(&t["x"]), col(&t["y"]));
        let (lo, hi) = self.crange(t, &z.concat());
        let nx = z.first().map_or(0, Vec::len);
        let edges = |c: &Col, a: &Axis, n: usize, none: bool| -> Vec<f64> {
            let v: Vec<f64> = (0..n).map(|j| if none { j as f64 } else { a.at(c, j) }).collect();
            let mut e = vec![0.0; n + 1];
            for k in 0..=n { e[k] = if n == 1 { v[0] - 0.5 + k as f64 } else if k == 0 { v[0] - (v[1] - v[0]) / 2.0 } else if k == n { v[n - 1] + (v[n - 1] - v[n - 2]) / 2.0 } else { (v[k - 1] + v[k]) / 2.0 }; }
            e
        };
        if nx == 0 { return; }
        let (ex, ey) = (edges(&cx, x, nx, t["x"].is_null()), edges(&cy, y, z.len(), t["y"].is_null()));
        let gap = f(&t["xgap"]).unwrap_or(0.0);
        for (r, row) in z.iter().enumerate() { for (c, &v) in row.iter().enumerate() {
            if !v.is_finite() { continue; }
            let (x0, x1, y0, y1) = (x.px(ex[c]), x.px(ex[c + 1]), y.px(ey[r]), y.px(ey[r + 1]));
            let (rx, ry, rw, rh) = (x0.min(x1), y0.min(y1), (x1 - x0).abs(), (y1 - y0).abs());
            let k = scale(&t["colorscale"], (v - lo) / (hi - lo));
            g.set_fill_style_str(&k.css());
            g.fill_rect(rx + gap / 2.0, ry + gap / 2.0, rw - gap + 0.4, rh - gap + 0.4);
            let tt = s(t, "texttemplate");
            if !tt.is_empty() && rw > 18.0 && rh > 12.0 {
                let s = self.template(tt, i, r, c);
                g.set_font(&font((self.size(&t["textfont"]["size"], 12.0, 900.0)).min(rh * 0.5).min(rw / (s.chars().count() as f64 * 0.58).max(1.0)).clamp(7.0, 18.0), false));
                g.set_fill_style_str(if 0.3 * k.0 + 0.59 * k.1 + 0.11 * k.2 > 140.0 { "#111" } else { "#fff" });
                g.set_text_align("center");
                let _ = g.fill_text(&s, rx + rw / 2.0, ry + rh / 2.0 + 4.0);
            }
            hits.push(Hit { x: rx, y: ry, w: rw, h: rh, tr: i, i: r, j: c });
        } }
        let _ = text;
    }
    fn colorbar(&self, g: &G, i: usize, r: (f64, f64, f64, f64), soft: &str, font: &str) {
        let t = &self.data[i];
        let (src, cb) = if t["marker"]["colorbar"].is_object() { (&t["marker"], &t["marker"]["colorbar"]) } else { (t, &t["colorbar"]) };
        let (lo, hi) = self.crange(src, &Self::values(t));
        let n = r.3.max(1.0) as i32;
        for k in 0..n { g.set_fill_style_str(&scale(&src["colorscale"], 1.0 - k as f64 / n as f64).css()); g.fill_rect(r.0, r.1 + k as f64, r.2, 1.6); }
        let a = Axis { key: String::new(), horizontal: false, a: r.1 + r.3, b: r.1, lo, hi, log: false, cats: vec![], over: None, v: cb.clone(), side_far: true };
        g.set_font(font);
        g.set_fill_style_str(soft);
        g.set_text_align("left");
        for (v, l) in a.ticks(34.0) { let _ = g.fill_text(&l, r.0 + r.2 + 4.0, a.px(v) + 4.0); }
        if let Some(t) = cb["title"]["text"].as_str().or(cb["title"].as_str()) { let _ = g.fill_text_with_max_width(&lines(t).join(" "), r.0 - 4.0, r.1 - 7.0, 88.0); }
    }

    fn pie(&mut self, g: &G, i: usize, pal: &[String], r: (f64, f64, f64, f64), ink: &str, font: &dyn Fn(f64, bool) -> String) {
        let t = self.data[i].clone();
        let (l, v) = (col(&t["labels"]).s.unwrap_or_default(), col(&t["values"]).n);
        let on = |k: usize, me: &Self| !l.get(k).is_some_and(|n| me.hidden.contains(n));
        let sum: f64 = (0..v.len()).filter(|&k| on(k, self)).map(|k| v[k]).sum();
        let (cx, cy, rad) = (r.0 + r.2 / 2.0, r.1 + r.3 / 2.0, (r.2.min(r.3) / 2.0 - 30.0).max(20.0));
        let hole = f(&t["hole"]).unwrap_or(0.0) * rad;
        let mut a = -std::f64::consts::FRAC_PI_2;
        for k in 0..v.len() {
            if !on(k, self) || sum <= 0.0 { continue; }
            let d = v[k] / sum * std::f64::consts::TAU;
            g.set_fill_style_str(&pal[k % pal.len()]);
            g.begin_path();
            let _ = g.arc(cx, cy, rad, a, a + d);
            let _ = g.arc_with_anticlockwise(cx, cy, hole, a + d, a, true);
            g.close_path(); g.fill();
            g.set_stroke_style_str(if dark() { "#161b22" } else { "#fff" }); g.set_line_width(2.0); g.stroke();
            let m = a + d / 2.0;
            let info = t["textinfo"].as_str().unwrap_or("percent");
            let txt = [info.contains("label").then(|| l[k].clone()), info.contains("value").then(|| trim_num(v[k])), info.contains("percent").then(|| format!("{:.1}%", 100.0 * v[k] / sum))].into_iter().flatten().collect::<Vec<_>>().join(" ");
            let inside = d > 0.9;
            let q = if inside { rad * 0.65 } else { rad + 14.0 };
            g.set_font(&font(13.0, true));
            g.set_fill_style_str(if inside { "#fff" } else { ink });
            g.set_text_align(if inside { "center" } else if m.cos() > 0.0 { "left" } else { "right" });
            let _ = g.fill_text(&txt, cx + q * m.cos(), cy + q * m.sin() + 4.0);
            self.hits.push(Hit { x: cx + rad * 0.6 * m.cos(), y: cy + rad * 0.6 * m.sin(), w: 0.0, h: 0.0, tr: i, i: k, j: 0 });
            a += d;
        }
    }

    /// 3D points; a volume is drawn as translucent cells between isomin and isomax.
    fn scene(&mut self, g: &G, r: (f64, f64, f64, f64), ink: &str, soft: &str) {
        let m = turn(self.rot.0, 0.0);
        let (c, sn) = (self.rot.1.cos(), self.rot.1.sin());
        let tr: Vec<(usize, [Vec<f64>; 3])> = (0..self.data.len()).filter(|&i| self.shown(i)).map(|i| (i, ["x", "y", "z"].map(|k| col(&self.data[i][k]).n))).collect();
        let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
        for (_, v) in &tr { for k in 0..3 { for &x in v[k].iter().filter(|x| x.is_finite()) { lo[k] = lo[k].min(x); hi[k] = hi[k].max(x); } } }
        if lo[0] > hi[0] { return; }
        for k in 0..3 { if hi[k] - lo[k] < 1e-9 { hi[k] += 0.5; lo[k] -= 0.5; } }
        let cube = s(&self.layout["scene"], "aspectmode") == "cube";
        let big = (0..3).map(|k| hi[k] - lo[k]).fold(0.0, f64::max);
        let sc = r.2.min(r.3) * 0.52 * self.zoom3;
        let (cx, cy) = (r.0 + r.2 / 2.0, r.1 + r.3 / 2.0);
        let proj = |p: [f64; 3]| {
            let q: [f64; 3] = std::array::from_fn(|k| (p[k] - (lo[k] + hi[k]) / 2.0) / if cube { hi[k] - lo[k] } else { big });
            let q = [q[0] * c - q[1] * sn, q[0] * sn + q[1] * c, q[2]];
            let z = [q[0], m[1][1] * q[1] + m[1][2] * q[2], m[2][1] * q[1] + m[2][2] * q[2]];
            (cx + z[0] * sc, cy - z[1] * sc, z[2])
        };
        g.set_stroke_style_str(soft); g.set_line_width(0.8); g.set_font("12px system-ui"); g.set_text_align("center");
        for a in 0..3usize { for b in 0..4usize {
            let mut p = lo; let (u, v) = ((a + 1) % 3, (a + 2) % 3);
            if b & 1 == 1 { p[u] = hi[u]; } if b & 2 == 2 { p[v] = hi[v]; }
            let mut e = p; e[a] = hi[a];
            let (s0, s1) = (proj(p), proj(e));
            g.begin_path(); g.move_to(s0.0, s0.1); g.line_to(s1.0, s1.1); g.stroke();
            if b == 0 {
                let name = self.layout["scene"][["xaxis", "yaxis", "zaxis"][a]]["title"]["text"].as_str().unwrap_or(["x", "y", "z"][a]).to_string();
                g.set_fill_style_str(ink);
                let _ = g.fill_text(&name, (s0.0 + s1.0) / 2.0, (s0.1 + s1.1) / 2.0 + 24.0);
                g.set_fill_style_str(soft);
                for (v, s) in [(lo[a], s0), (hi[a], s1)] { let _ = g.fill_text(&general(v, 3), s.0, s.1 + 12.0); }
            }
        } }
        let mut pts: Vec<(f64, f64, f64, f64, String, usize, usize)> = vec![];
        for (i, v) in &tr {
            let t = &self.data[*i];
            let vol = s(t, "type") == "volume";
            let val = Self::values(t);
            let (a, b) = self.crange(if vol { t } else { &t["marker"] }, &val);
            let n = v[0].len();
            let (imin, imax) = (f(&t["isomin"]).unwrap_or(f64::MIN), f(&t["isomax"]).unwrap_or(f64::MAX));
            let size = if vol { sc / (n as f64).cbrt() * 0.95 } else { f(&t["marker"]["size"]).unwrap_or(5.0) * 1.7 * self.zoom3.sqrt() };
            let op = if vol { (f(&t["opacity"]).unwrap_or(0.1) * 1.2).min(1.0) } else { f(&t["marker"]["opacity"]).unwrap_or(1.0) };
            let cs = if vol { &t["colorscale"] } else { &t["marker"]["colorscale"] };
            for j in 0..n {
                let col = match val.get(j) { Some(&e) if vol && !(e >= imin && e <= imax) => continue, Some(&e) => scale(cs, (e - a) / (b - a)), None => colour(&self.colour_of(*i)).unwrap_or(Rgba(99., 110., 250., 1.)) };
                let p = proj([v[0][j], v[1][j], v[2][j]]);
                pts.push((p.2, p.0, p.1, size / 2.0, Rgba(col.0, col.1, col.2, op).css(), *i, j));
            }
        }
        pts.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (_, x, y, r, c, i, j) in &pts {
            g.set_fill_style_str(c);
            g.begin_path(); let _ = g.arc(*x, *y, r.max(0.8), 0.0, 6.2832); g.fill();
            if pts.len() < 60000 { self.hits.push(Hit { x: *x, y: *y, w: 0.0, h: 0.0, tr: *i, i: *j, j: 0 }); }
        }
    }

    /// Position of a shape or annotation coordinate.
    fn place(&self, r: &str, v: &Value, hz: bool, area: (f64, f64, f64, f64), shape: bool) -> Option<f64> {
        if r == "paper" { let t = f(v)?; return Some(if hz { area.0 + t * area.2 } else { area.1 + (1.0 - t) * area.3 }); }
        if let Some(k) = r.strip_suffix(" domain") { let a = self.axis(k)?; return Some(a.a + f(v)? * (a.b - a.a)); }
        let a = self.axis(r)?;
        let x = a.coord(v)?;
        Some(if a.log && !shape { a.a + (x - a.lo) / (a.hi - a.lo) * (a.b - a.a) } else { a.px(x) })
    }
    fn shapes(&self, g: &G, layer: &str, dk: bool) {
        for sh in self.layout["shapes"].as_array().into_iter().flatten() {
            if sh["layer"].as_str().unwrap_or("above") != layer { continue; }
            let (xr, yr) = (sh["xref"].as_str().unwrap_or("x"), sh["yref"].as_str().unwrap_or("y"));
            let full = (0.0, 0.0, self.canvas.client_width() as f64, self.canvas.client_height() as f64);
            let p = (self.place(xr, &sh["x0"], true, full, true), self.place(xr, &sh["x1"], true, full, true), self.place(yr, &sh["y0"], false, full, true), self.place(yr, &sh["y1"], false, full, true));
            let (Some(x0), Some(x1), Some(y0), Some(y1)) = p else { continue };
            let panel = |k: &str, hz: bool| self.axis(k.strip_suffix(" domain").unwrap_or(k)).filter(|a| a.horizontal == hz);
            g.save();
            if let (Some(a), Some(b)) = (panel(xr, true), panel(yr, false)) { g.begin_path(); g.rect(a.a - 1.0, b.b - 1.0, a.b - a.a + 2.0, b.a - b.b + 2.0); g.clip(); }
            g.set_global_alpha(f(&sh["opacity"]).unwrap_or(1.0));
            let lw = f(&sh["line"]["width"]).unwrap_or(2.0);
            g.set_stroke_style_str(&visible(sh["line"]["color"].as_str().unwrap_or("#444"), dk));
            g.set_line_width(lw);
            self.dash(g, &sh["line"]);
            if s(sh, "type") == "line" { if lw > 0.0 { g.begin_path(); g.move_to(x0, y0); g.line_to(x1, y1); g.stroke(); } }
            else {
                let r = (x0.min(x1), y0.min(y1), (x1 - x0).abs(), (y1 - y0).abs());
                if let Some(c) = sh["fillcolor"].as_str() { g.set_fill_style_str(c); g.fill_rect(r.0, r.1, r.2, r.3); }
                if lw > 0.0 && sh["line"].is_object() { g.stroke_rect(r.0, r.1, r.2, r.3); }
            }
            g.restore();
        }
    }
    fn annotations(&self, g: &G, area: (f64, f64, f64, f64), dk: bool, ink: &str, w: f64, font: &dyn Fn(f64, bool) -> String) {
        let xs: Vec<&Axis> = self.axes.iter().filter(|a| a.horizontal).collect();
        for an in self.layout["annotations"].as_array().into_iter().flatten() {
            let (xr, yr) = (an["xref"].as_str().unwrap_or("paper"), an["yref"].as_str().unwrap_or("paper"));
            let (Some(mut x), Some(mut y)) = (self.place(xr, &an["x"], true, area, false), self.place(yr, &an["y"], false, area, false)) else { continue };
            let out = |k: &str, p: f64| self.axis(k).is_some_and(|a| p < a.a.min(a.b) - 2.0 || p > a.a.max(a.b) + 2.0);
            if out(xr, x) || out(yr, y) { continue; }
            // subplot titles follow their (shifted) panel
            if xr == "paper" && yr == "paper" && xs.len() > 1 { if let Some(a) = xs.iter().min_by(|a, b| ((a.a + a.b) / 2.0 - x).abs().total_cmp(&((b.a + b.b) / 2.0 - x).abs())) { x = (a.a + a.b) / 2.0; y -= 2.0; } }
            let sz = self.size(&an["font"]["size"], 13.0, w).min(17.0);
            g.set_font(&font(sz, xr == "paper"));
            g.set_fill_style_str(&an["font"]["color"].as_str().map_or(ink.into(), |c| visible(c, dk)));
            let ls = lines(s(an, "text"));
            if flag(an, "showarrow") && an["showarrow"] != json!(false) { x += f(&an["ax"]).unwrap_or(0.0); y += f(&an["ay"]).unwrap_or(-30.0); }
            let wd = ls.iter().map(|l| g.measure_text(l).map_or(0.0, |m| m.width())).fold(0.0, f64::max);
            let mut left = match s(an, "xanchor") { "left" => x + 3.0, "right" => x - wd - 3.0, _ => x - wd / 2.0 };
            left = left.clamp(2.0, (w - wd - 2.0).max(2.0));
            let hh = ls.len() as f64 * (sz + 3.0);
            let y0 = match s(an, "yanchor") { "bottom" => y - hh + sz - 2.0, "top" => y + sz + 2.0, _ => y - hh / 2.0 + sz };
            g.set_text_align("left");
            for (k, l) in ls.iter().enumerate() { let _ = g.fill_text(l, left, (y0 + k as f64 * (sz + 3.0)).max(sz)); }
        }
    }

    fn raw(v: &Value, i: usize) -> String { if v.is_object() { col(v).n.get(i).map_or(String::new(), |x| trim_num(*x)) } else { text_of(idx(v, i)) } }
    fn lookup(&self, path: &str, tr: usize, i: usize, j: usize) -> Option<Value> {
        let t = &self.data[tr];
        let num = |v: f64| json!(v);
        let pick = |v: &Value, i: usize| -> Value { if v.is_object() { col(v).n.get(i).map_or(Value::Null, |x| num(*x)) } else if v.is_array() { v[i].clone() } else { Value::Null } };
        let heat = s(t, "type") == "heatmap";
        let (root, sub) = path.split_once('[').map_or((path, None), |(a, b)| (a, b.trim_end_matches(']').parse::<usize>().ok()));
        Some(match root {
            "x" => if heat { if t["x"].is_null() { num(j as f64) } else { pick(&t["x"], j) } } else { if t["x"].is_null() { num(i as f64) } else { pick(&t["x"], i) } },
            "y" => if t["y"].is_null() { num(i as f64) } else { pick(&t["y"], i) },
            "z" => if heat { grid(&t["z"]).get(i).and_then(|r| r.get(j)).map_or(Value::Null, |v| num(*v)) } else { pick(&t["z"], i) },
            "text" => if heat && t["text"].is_object() { grid(&t["text"]).get(i).and_then(|r| r.get(j)).map_or(Value::Null, |v| num(*v)) } else if heat { t["text"][i][j].clone() } else { pick(&t["text"], i) },
            "marker.color" => pick(&t["marker"]["color"], i),
            "label" => pick(&t["labels"], i), "value" => pick(if t["values"].is_null() { &t["value"] } else { &t["values"] }, i),
            "percent" => { let v = col(&t["values"]).n; num(v.get(i)? / v.iter().sum::<f64>()) }
            "customdata" => {
                let c = &t["customdata"];
                if c.is_object() { let g = grid(c); let r = g.get(i)?; num(*r.get(sub.unwrap_or(0))?) }
                else { let v = if heat { &c[i][j] } else { &c[i] }; match sub { Some(k) if v.is_array() => v[k].clone(), _ => v.clone() } }
            }
            _ => return None,
        })
    }
    fn template(&self, t: &str, tr: usize, i: usize, j: usize) -> String {
        let mut o = String::new();
        let mut rest = t;
        while let Some(a) = rest.find("%{") {
            o += &rest[..a];
            let Some(b) = rest[a..].find('}') else { break };
            let (p, fm) = rest[a + 2..a + b].split_once(':').map_or((&rest[a + 2..a + b], ""), |x| x);
            if let Some(v) = self.lookup(p, tr, i, j) {
                o += &match f(&v) { Some(n) if !fm.is_empty() => d3(fm, n), Some(n) if p == "percent" => format!("{:.1}%", n * 100.0), Some(n) => general(n, 6), None => text_of(&v) };
            }
            rest = &rest[a + b + 1..];
        }
        o + rest
    }
    fn hover_text(&self, h: &Hit) -> String {
        let t = &self.data[h.tr];
        let name = t["name"].as_str().unwrap_or("");
        let safe = |x: String| esc(&x).replace("&lt;br&gt;", "<br>").replace("&lt;b&gt;", "<b>").replace("&lt;/b&gt;", "</b>");
        if let Some(tt) = t["hovertemplate"].as_str() {
            let (main, extra) = tt.split_once("<extra>").map_or((tt, Some(name.to_string())), |(a, b)| (a, Some(b.trim_end_matches("</extra>").to_string()).filter(|x| !x.is_empty())));
            let m = safe(self.template(main, h.tr, h.i, h.j));
            return match extra { Some(e) if !e.is_empty() => format!("{m}<br><em>{}</em>", esc(&self.template(&e, h.tr, h.i, h.j))), _ => m };
        }
        let mut o = String::new();
        if !name.is_empty() { o += &format!("<b>{}</b><br>", esc(&lines(name)[0])); }
        let ks: &[&str] = match s(t, "type") { "pie" => &["label", "value", "percent"], "heatmap" | "scatter3d" => &["x", "y", "z"], _ => &["x", "y"] };
        for k in ks { if let Some(v) = self.lookup(k, h.tr, h.i, h.j) { o += &format!("{k}: {}<br>", esc(&if *k == "percent" { d3(".1%", f(&v).unwrap_or(0.0)) } else { f(&v).map_or_else(|| text_of(&v), |n| general(n, 6)) })); } }
        o
    }
    fn nearest(&self, x: f64, y: f64) -> Option<usize> {
        let mut best = (900.0, None);
        for (k, h) in self.hits.iter().enumerate() {
            if h.w > 0.0 { if x >= h.x && x <= h.x + h.w && y >= h.y && y <= h.y + h.h && best.0 > 60.0 { best = (60.0, Some(k)); } continue; }
            let d = (h.x - x).powi(2) + (h.y - y).powi(2);
            if d < best.0 { best = (d, Some(k)); }
        }
        // on a line the cursor rarely is near the point: take the closest in x
        if best.1.is_none() && !self.is3d { let mut b = 18.0; for (k, h) in self.hits.iter().enumerate().filter(|(_, h)| h.w == 0.0 && (h.y - y).abs() < 60.0) { let d = (h.x - x).abs() + (h.y - y).abs() * 0.15; if d < b { b = d; best.1 = Some(k); } } }
        best.1
    }
    fn panel_at(&self, x: f64, y: f64) -> Vec<usize> {
        let inside = |a: &Axis, v: f64| v >= a.a.min(a.b) && v <= a.a.max(a.b);
        let anchor = |a: &Axis| a.v["anchor"].as_str().and_then(|k| self.axis(k));
        (0..self.axes.len()).filter(|&i| { let a = &self.axes[i]; let (m, o) = if a.horizontal { (x, y) } else { (y, x) }; inside(a, m) && anchor(a).is_none_or(|b| b.horizontal == a.horizontal || inside(b, o)) }).collect()
    }
    fn zoom_about(&mut self, x: f64, y: f64, k: f64) {
        for i in self.panel_at(x, y) {
            let a = &self.axes[i];
            let c = a.val(if a.horizontal { x } else { y });
            self.zoom.insert(a.key.clone(), (c + (a.lo - c) * k, c + (a.hi - c) * k));
        }
    }
    fn csv(&self) -> String {
        let mut o = String::from("trace,x,y,z\n");
        let quote = |x: String| if x.contains([',', '"', '\n']) { format!("\"{}\"", x.replace('"', "\"\"")) } else { x };
        for (i, t) in self.data.iter().enumerate() {
            let n = quote(lines(&Self::name(t, i))[0].clone());
            if s(t, "type") == "heatmap" {
                for (r, row) in grid(&t["z"]).iter().enumerate() { for (c, v) in row.iter().enumerate() { o += &format!("{n},{},{},{v}\n", quote(if t["x"].is_null() { c.to_string() } else { Self::raw(&t["x"], c) }), quote(if t["y"].is_null() { r.to_string() } else { Self::raw(&t["y"], r) })); } }
                continue;
            }
            let (kx, ky, kz) = if s(t, "type") == "pie" { ("labels", "values", "") } else if s(t, "type") == "volume" { ("x", "y", "z") } else { ("x", "y", "z") };
            let c = [col(&t[kx]), col(&t[ky])];
            let m = c.iter().map(|c| c.n.len()).max().unwrap_or(0);
            for j in 0..m { o += &format!("{n},{},{},{}\n", quote(Self::raw(&t[kx], j)), quote(Self::raw(&t[ky], j)), if kz.is_empty() || t[kz].is_null() { String::new() } else { Self::raw(&t[kz], j) }); }
        }
        o
    }
    fn set_frame(&mut self, k: usize) {
        let Some(fr) = self.frames.get(k).cloned() else { return };
        self.frame = k;
        for (n, d) in fr["data"].as_array().into_iter().flatten().enumerate() {
            let at = fr["traces"][n].as_u64().unwrap_or(n as u64) as usize;
            if let Some(t) = self.data.get_mut(at) { merge(t, d); }
        }
        if let Some(e) = q(&self.root, ".vframe") { e.set_text_content(Some(&format!("{} ({}/{})", text_of(&fr["name"]), k + 1, self.frames.len()))); }
        if let Some(r) = q(&self.root, "[data-do=frame]") { r.unchecked_into::<web_sys::HtmlInputElement>().set_value(&k.to_string()); }
        redraw(self.h);
    }
    fn tick(me: std::rc::Weak<RefCell<Plot>>) {
        let Some(p) = me.upgrade() else { return };
        let ms = {
            let mut p = p.borrow_mut();
            if !p.playing { return; }
            let k = (p.frame + 1) % p.frames.len();
            p.set_frame(k);
            f(&p.layout["updatemenus"][0]["buttons"][0]["args"][1]["frame"]["duration"]).unwrap_or(200.0)
        };
        later(ms as i32, move || Self::tick(me));
    }
}
fn value_pad(zero: bool, _lo: f64) -> bool { zero }

impl Surface for Plot {
    fn draw(&mut self) { if let Some((g, w, h)) = fit(&self.canvas) { self.paint(&g, w, h); } }
    fn down(&mut self, x: f64, y: f64) {
        self.tip.set_hidden(true);
        if let Some(k) = self.legend.iter().find(|l| x >= l.0 && x <= l.0 + l.2 && y >= l.1 && y <= l.1 + l.3).map(|l| l.4.clone()) {
            if !self.hidden.remove(&k) { self.hidden.insert(k); }
            redraw(self.h);
            return;
        }
        self.drag = Some((x, y, x, y));
    }
    fn drag(&mut self, x: f64, y: f64, shift: bool) {
        let Some(d) = &mut self.drag else { return };
        let (px, py) = (d.2, d.3);
        (d.2, d.3) = (x, y);
        if self.is3d { self.rot.1 += (x - px) * 0.01; self.rot.0 = (self.rot.0 + (y - py) * 0.01).clamp(-3.14, 0.0); }
        else if shift {
            self.panning = true;
            for i in self.panel_at(x, y) { let a = &self.axes[i]; let k = if a.horizontal { a.val(px) - a.val(x) } else { a.val(py) - a.val(y) }; self.zoom.insert(a.key.clone(), (a.lo + k, a.hi + k)); }
        }
        redraw(self.h);
    }
    fn up(&mut self, x: f64, y: f64) {
        let Some((x0, y0, _, _)) = self.drag.take() else { return };
        let was = std::mem::take(&mut self.panning);
        if self.is3d || was { return redraw(self.h); }
        let (dx, dy) = ((x - x0).abs(), (y - y0).abs());
        if dx < 5.0 && dy < 5.0 { if let (Some(f), Some(k)) = (&self.on_click, self.nearest(x, y)) { f(self.hits[k].i); } return redraw(self.h); }
        for i in self.panel_at(x0, y0) {
            let a = &self.axes[i];
            if !a.cats.is_empty() && dx.min(dy) < 5.0 { continue; }
            let (p, q, d) = if a.horizontal { (x0, x, dx) } else { (y0, y, dy) };
            if d < 8.0 { continue; }
            let (lo, hi) = (a.a.min(a.b), a.a.max(a.b));
            let (u, v) = (a.val(p.clamp(lo, hi)), a.val(q.clamp(lo, hi)));
            self.zoom.insert(a.key.clone(), if (a.hi > a.lo) == (v > u) { (u, v) } else { (v, u) });
        }
        redraw(self.h);
    }
    fn hover(&mut self, x: f64, y: f64) {
        match self.nearest(x, y) {
            Some(k) => {
                let h = &self.hits[k];
                self.tip.set_inner_html(&self.hover_text(h));
                self.tip.set_hidden(false);
                let (w, tw, th) = (self.canvas.client_width() as f64, self.tip.offset_width() as f64, self.tip.offset_height() as f64);
                let (px, py) = if h.w > 0.0 { (x, y) } else { (h.x, h.y) };
                let left = if px + 14.0 + tw > w { (px - tw - 14.0).max(0.0) } else { px + 14.0 };
                let st = self.tip.style();
                let _ = st.set_property("left", &format!("{left}px"));
                let _ = st.set_property("top", &format!("{}px", (py - th / 2.0).max(0.0)));
            }
            None => self.tip.set_hidden(true),
        }
    }
    fn leave(&mut self) { self.tip.set_hidden(true); }
    fn wheel(&mut self, dy: f64, m: bool) -> bool {
        if !m { return false; }
        let k = (dy * 0.0015).exp();
        if self.is3d { self.zoom3 = (self.zoom3 / k).clamp(0.3, 10.0); } else {
            let c = self.axes.first().map_or((0.0, 0.0), |a| ((a.a + a.b) / 2.0, self.axes.iter().find(|b| !b.horizontal).map_or(0.0, |b| (b.a + b.b) / 2.0)));
            self.zoom_about(c.0, c.1, k);
        }
        redraw(self.h);
        true
    }
    fn reset(&mut self) { self.zoom.clear(); self.zoom3 = 1.0; redraw(self.h); }
    fn action(&mut self, name: &str, value: &str) {
        match name {
            "reset" => { self.hidden.clear(); self.reset(); }
            "png" => {
                let c: HtmlCanvasElement = el("canvas", "").unchecked_into();
                c.set_width(self.canvas.width()); c.set_height(self.canvas.height());
                let g: G = c.get_context("2d").unwrap().unwrap().unchecked_into();
                g.set_fill_style_str(if dark() { "#161b22" } else { "#fff" });
                g.fill_rect(0.0, 0.0, c.width() as f64, c.height() as f64);
                let _ = g.draw_image_with_html_canvas_element(&self.canvas, 0.0, 0.0);
                if let Ok(u) = c.to_data_url() { save_url("plot.png", &u); }
            }
            "csv" => save_text("plot_data.csv", &self.csv()),
            "frame" => { self.playing = false; self.set_frame(value.parse().unwrap_or(0)); }
            "play" => { self.playing = !self.playing; if self.playing { let h = self.h; later(0, move || { if let Some(w) = LIVE.with(|l| l.borrow().iter().find(|x| x.0 == h).map(|x| x.1.clone())) { Plot::tick(w); } }); } }
            _ => {}
        }
        if let Some(b) = q(&self.root, "[data-do=play]") { b.set_text_content(Some(if self.playing { "⏸" } else { "▶" })); }
    }
}
