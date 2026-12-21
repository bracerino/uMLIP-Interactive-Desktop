//! 3D structure and trajectory view on a 2D canvas: shaded sprites, depth
//! sorted. No WebGL context limits, tens of thousands of atoms stay smooth.
use crate::dom::*;
use std::{cell::RefCell, collections::HashMap, rc::Rc};
use umlip_core::{elements::ELEMENTS, structure::{to_cart, Frame, V3}};
use wasm_bindgen::JsCast;
use web_sys::{CanvasRenderingContext2d, Element, HtmlCanvasElement};

pub struct Viewer {
    h: u32, root: Element, canvas: HtmlCanvasElement,
    pub frames: Rc<Vec<Frame>>, pub at: usize,
    rot: [[f64; 3]; 3], zoom: f64, pan: (f64, f64), last: (f64, f64),
    active: bool, bonds: bool, cell: bool, big: bool, rep: [i32; 3],
    playing: bool, fps: f64,
    sprites: HashMap<u8, HtmlCanvasElement>,
    bond_cache: Option<(usize, [i32; 3], Vec<(u32, u32)>)>,
    pub on_frame: Option<Box<dyn Fn(usize)>>,
}

fn mul(a: &[[f64; 3]; 3], b: &[[f64; 3]; 3]) -> [[f64; 3]; 3] { std::array::from_fn(|i| std::array::from_fn(|j| (0..3).map(|k| a[i][k] * b[k][j]).sum())) }
fn app(m: &[[f64; 3]; 3], p: V3) -> V3 { std::array::from_fn(|i| m[i][0] * p[0] + m[i][1] * p[1] + m[i][2] * p[2]) }
pub fn turn(rx: f64, ry: f64) -> [[f64; 3]; 3] {
    let (a, b, c, d) = (rx.cos(), rx.sin(), ry.cos(), ry.sin());
    mul(&[[1.0, 0.0, 0.0], [0.0, a, -b], [0.0, b, a]], &[[c, 0.0, d], [0.0, 1.0, 0.0], [-d, 0.0, c]])
}
/// c axis up, slightly turned.
fn start_rot() -> [[f64; 3]; 3] { mul(&turn(0.25, 0.0), &mul(&[[1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]], &[[0.94, 0.34, 0.0], [-0.34, 0.94, 0.0], [0.0, 0.0, 1.0]])) }

pub fn html(full: bool, frames: &[Frame]) -> String {
    let b = |d: &str, t: &str, l: &str| format!("<button type=button data-do={d} title=\"{t}\">{l}</button>");
    let tools = format!("<div class=vtools>{}{}{}{}<span class=vsep></span>{}{}{}{}{}</div>",
        b("x", "View along a", "a"), b("y", "View along b", "b"), b("z", "View along c", "c"), b("reset", "Reset view", "⟲"),
        b("bonds", "Show or hide bonds", "Bonds"), b("cell", "Show or hide the cell", "Cell"), b("big", "Large spheres / ball and stick", "Size"), b("rep", "Repeat the cell: 1×, 2×, 3×", "Repeat"), b("png", "Save as PNG", "PNG"));
    let play = if frames.len() > 1 {
        format!("<div class=vplay>{}<input type=range min=0 max={} value=0 data-do=frame aria-label=Frame><span class=vframe></span><label>fps <input type=number data-do=fps min=1 max=60 value=15></label></div>", b("play", "Play or pause", "▶"), frames.len() - 1)
    } else { String::new() };
    format!("<div class=\"viewer {}\"><canvas tabindex=0></canvas>{tools}<div class=vlegend></div>{play}</div>", if full { "full" } else { "" })
}

pub fn mount_view(root: &Element, frames: Vec<Frame>) -> (Handle, Rc<RefCell<Viewer>>) {
    let h = new_id();
    let n = frames.first().map_or(0, |f| f.z.len());
    let v = Rc::new(RefCell::new(Viewer {
        h, root: root.clone(), canvas: q(root, "canvas").unwrap().unchecked_into(), frames: Rc::new(frames), at: 0,
        rot: start_rot(), zoom: 1.0, pan: (0.0, 0.0), last: (0.0, 0.0), active: false, bonds: n < 1500, cell: true, big: n >= 1500,
        rep: [1; 3], playing: false, fps: 15.0, sprites: HashMap::new(), bond_cache: None, on_frame: None,
    }));
    v.borrow().legend();
    v.borrow().label();
    (mount(h, root, v.clone()), v)
}

impl Viewer {
    fn legend(&self) {
        let Some(l) = q(&self.root, ".vlegend") else { return };
        let mut seen: Vec<u8> = vec![];
        for &z in &self.frames[self.at].z { if !seen.contains(&z) { seen.push(z); } }
        l.set_inner_html(&seen.iter().map(|&z| { let (s, _, _, c) = ELEMENTS[z as usize]; format!("<span><i style=\"background:rgb({},{},{})\"></i>{s}</span>", c[0], c[1], c[2]) }).collect::<String>());
    }
    fn label(&self) {
        let f = &self.frames[self.at];
        if let Some(e) = q(&self.root, ".vframe") {
            let en = f.get("energy").and_then(|e| e.parse::<f64>().ok()).map_or(String::new(), |e| format!(" · {e:.4} eV"));
            e.set_text_content(Some(&format!("{} / {}{en}", self.at + 1, self.frames.len())));
        }
    }
    pub fn show(&mut self, i: usize) {
        let i = i.min(self.frames.len() - 1);
        let same = self.frames[i].z == self.frames[self.at].z;
        self.at = i;
        if !same { self.legend(); }
        self.label();
        if let Some(r) = q(&self.root, "[data-do=frame]") { r.unchecked_into::<web_sys::HtmlInputElement>().set_value(&i.to_string()); }
        if let Some(f) = &self.on_frame { f(i); }
        redraw(self.h);
    }
    fn tick(h: u32, me: std::rc::Weak<RefCell<Viewer>>) {
        let Some(v) = me.upgrade() else { return };
        let wait = {
            let mut v = v.borrow_mut();
            if !v.playing { return; }
            let n = (v.at + 1) % v.frames.len();
            v.show(n);
            (1000.0 / v.fps) as i32
        };
        later(wait, move || Self::tick(h, me));
    }
    fn sprite(&mut self, z: u8) -> HtmlCanvasElement {
        self.sprites.entry(z).or_insert_with(|| {
            let c: HtmlCanvasElement = el("canvas", "").unchecked_into();
            c.set_width(96);
            c.set_height(96);
            let g: CanvasRenderingContext2d = c.get_context("2d").unwrap().unwrap().unchecked_into();
            let k = ELEMENTS[z as usize].3;
            let m = |f: f64, w: f64| format!("rgb({},{},{})", (k[0] as f64 * f + 255.0 * w).min(255.0) as u8, (k[1] as f64 * f + 255.0 * w).min(255.0) as u8, (k[2] as f64 * f + 255.0 * w).min(255.0) as u8);
            let gr = g.create_radial_gradient(36.0, 34.0, 3.0, 48.0, 48.0, 47.0).unwrap();
            for (o, f, w) in [(0.0, 0.45, 0.55), (0.35, 0.95, 0.05), (0.8, 0.72, 0.0), (1.0, 0.42, 0.0)] { let _ = gr.add_color_stop(o, &m(f, w)); }
            g.set_fill_style_canvas_gradient(&gr);
            g.begin_path();
            let _ = g.arc(48.0, 48.0, 46.0, 0.0, 6.2832);
            g.fill();
            g.set_stroke_style_str("rgba(0,0,0,.45)");
            g.set_line_width(1.5);
            g.stroke();
            c
        }).clone()
    }
    fn atoms(&self) -> (Vec<u8>, Vec<V3>) {
        let f = &self.frames[self.at];
        let (Some(c), true) = (f.cell, self.rep != [1; 3]) else { return (f.z.clone(), f.pos.clone()) };
        let (mut z, mut p) = (vec![], vec![]);
        for i in 0..self.rep[0] { for j in 0..self.rep[1] { for k in 0..self.rep[2] {
            let t = to_cart(&c, [i as f64, j as f64, k as f64]);
            z.extend(&f.z);
            p.extend(f.pos.iter().map(|q| [q[0] + t[0], q[1] + t[1], q[2] + t[2]]));
        } } }
        (z, p)
    }
    fn find_bonds(z: &[u8], p: &[V3]) -> Vec<(u32, u32)> {
        let r = |z: u8| ELEMENTS[z as usize].1 as f64;
        // in compounds, metal-metal contacts only hide the real bonds
        let light = |z: u8| matches!(z, 1 | 2 | 5..=10 | 14..=18 | 33..=36 | 52..=54);
        let mixed = z.iter().any(|&z| light(z));
        let cut = 2.0 * z.iter().map(|&z| r(z)).fold(0.0, f64::max) * 1.15;
        let key = |q: &V3| q.map(|x| (x / cut).floor() as i32);
        let mut grid: HashMap<[i32; 3], Vec<u32>> = HashMap::new();
        for (i, q) in p.iter().enumerate() { grid.entry(key(q)).or_default().push(i as u32); }
        let mut out = vec![];
        for (i, q) in p.iter().enumerate() {
            let k = key(q);
            for d in 0..27 {
                let Some(l) = grid.get(&[k[0] + d % 3 - 1, k[1] + d / 3 % 3 - 1, k[2] + d / 9 - 1]) else { continue };
                for &j in l.iter().filter(|&&j| j as usize > i) {
                    if mixed && !light(z[i]) && !light(z[j as usize]) { continue; }
                    let w = p[j as usize];
                    let d2: f64 = (0..3).map(|a| (q[a] - w[a]).powi(2)).sum();
                    if d2 < (1.15 * (r(z[i]) + r(z[j as usize]))).powi(2) && d2 > 0.1 { out.push((i as u32, j)); }
                }
            }
        }
        out
    }
}

impl Surface for Viewer {
    fn draw(&mut self) {
        let Some((g, w, h)) = fit(&self.canvas) else { return };
        let (z, p) = self.atoms();
        let cell = self.frames[self.at].cell.map(|c| -> [V3; 3] { std::array::from_fn(|i| c[i].map(|x| x * self.rep[i] as f64)) });
        // centre and size from the cell when there is one, so playback is steady
        let corners: Vec<V3> = match cell { Some(c) => (0..8).map(|i| to_cart(&c, [(i & 1) as f64, (i >> 1 & 1) as f64, (i >> 2) as f64])).collect(), None => p.clone() };
        let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
        for q in &corners { for k in 0..3 { lo[k] = lo[k].min(q[k]); hi[k] = hi[k].max(q[k]); } }
        let mid: V3 = std::array::from_fn(|k| (lo[k] + hi[k]) / 2.0);
        let rad = corners.iter().map(|q| (0..3).map(|k| (q[k] - mid[k]).powi(2)).sum::<f64>().sqrt()).fold(1.0, f64::max) + 1.0;
        let sc = (w.min(h) / 2.0 - 8.0) / rad * self.zoom;
        let dist = rad * 5.0;
        let (cx, cy, rot) = (w / 2.0 + self.pan.0, h / 2.0 + self.pan.1, self.rot);
        let proj = |q: V3| { let t = app(&rot, [q[0] - mid[0], q[1] - mid[1], q[2] - mid[2]]); let f = dist / (dist - t[2]); (cx + t[0] * sc * f, cy - t[1] * sc * f, t[2], f) };
        let line = g.clone();
        if let (Some(c), true) = (cell, self.cell) {
            g.set_line_width(1.2);
            for i in 0..8usize { for a in 0..3 { if i >> a & 1 == 0 {
                let at = |i: usize| proj(to_cart(&c, [(i & 1) as f64, (i >> 1 & 1) as f64, (i >> 2) as f64]));
                let (p0, p1) = (at(i), at(i | 1 << a));
                line.set_stroke_style_str(if i == 0 { ["#e5484d", "#30a46c", "#3e63dd"][a] } else if dark() { "#6b7688" } else { "#9aa4b2" });
                g.begin_path(); g.move_to(p0.0, p0.1); g.line_to(p1.0, p1.1); g.stroke();
                if i == 0 { g.set_font("600 13px system-ui"); g.set_fill_style_str(["#e5484d", "#30a46c", "#3e63dd"][a]); let _ = g.fill_text(["a", "b", "c"][a], p1.0 + 4.0, p1.1 - 4.0); }
            } } }
        }
        let q: Vec<_> = p.iter().map(|&x| proj(x)).collect();
        let mut items: Vec<(f64, u32, u32)> = (0..q.len()).map(|i| (q[i].2, i as u32, u32::MAX)).collect();
        if self.bonds && p.len() < 12000 {
            if self.bond_cache.as_ref().is_none_or(|b| b.0 != self.at || b.1 != self.rep) { self.bond_cache = Some((self.at, self.rep, Self::find_bonds(&z, &p))); }
            items.extend(self.bond_cache.as_ref().unwrap().2.iter().map(|&(i, j)| ((q[i as usize].2 + q[j as usize].2) / 2.0 - 0.3, i, j)));
        }
        items.sort_by(|a, b| a.0.total_cmp(&b.0));
        let size = if self.big { 0.95 } else { 0.45 };
        for (_, i, j) in items {
            let a = q[i as usize];
            if j != u32::MAX {
                let b = q[j as usize];
                let m = ((a.0 + b.0) / 2.0, (a.1 + b.1) / 2.0);
                g.set_line_width((0.16 * sc * a.3).clamp(1.0, 14.0));
                for (e, z) in [(a, z[i as usize]), (b, z[j as usize])] {
                    let c = ELEMENTS[z as usize].3.map(|c| (c as f64 * 0.8) as u8);
                    g.set_stroke_style_str(&format!("rgb({},{},{})", c[0], c[1], c[2]));
                    g.begin_path(); g.move_to(e.0, e.1); g.line_to(m.0, m.1); g.stroke();
                }
                continue;
            }
            let r = (ELEMENTS[z[i as usize] as usize].1 as f64 * size * sc * a.3).max(1.2);
            if a.0 < -r || a.0 > w + r || a.1 < -r || a.1 > h + r { continue; }
            let s = self.sprite(z[i as usize]);
            let _ = g.draw_image_with_html_canvas_element_and_dw_and_dh(&s, a.0 - r, a.1 - r, 2.0 * r, 2.0 * r);
        }
    }
    fn down(&mut self, x: f64, y: f64) { self.last = (x, y); self.active = true; }
    fn drag(&mut self, x: f64, y: f64, shift: bool) {
        let d = (x - self.last.0, y - self.last.1);
        self.last = (x, y);
        if shift { self.pan.0 += d.0; self.pan.1 += d.1; } else { self.rot = mul(&turn(d.1 * 0.01, d.0 * 0.01), &self.rot); }
        redraw(self.h);
    }
    fn leave(&mut self) { self.active = false; }
    fn wheel(&mut self, dy: f64, m: bool) -> bool {
        // an inline preview must not swallow page scrolling until it is used
        if !(self.active || m || closest(&self.root, ".overlay").is_some()) { return false; }
        self.zoom = (self.zoom * (-dy * 0.0015).exp()).clamp(0.2, 40.0);
        redraw(self.h);
        true
    }
    fn reset(&mut self) { self.rot = start_rot(); self.zoom = 1.0; self.pan = (0.0, 0.0); redraw(self.h); }
    fn action(&mut self, name: &str, value: &str) {
        match name {
            "reset" => self.reset(),
            "x" => self.rot = [[0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]],
            "y" => self.rot = [[-1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0]],
            "z" => self.rot = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            "bonds" => self.bonds = !self.bonds,
            "cell" => self.cell = !self.cell,
            "big" => self.big = !self.big,
            "rep" => self.rep = [self.rep[0] % 3 + 1; 3],
            "frame" => { self.playing = false; self.show(value.parse().unwrap_or(0)); }
            "fps" => self.fps = value.parse().unwrap_or(15.0f64).clamp(1.0, 60.0),
            "play" => {
                self.playing = !self.playing;
                if self.playing {
                    let h = self.h;
                    later(0, move || PLAY.with(|p| if let Some(v) = p.borrow().get(&h) { Viewer::tick(h, v.clone()); }));
                }
            }
            "png" => { self.draw(); if let Ok(u) = self.canvas.to_data_url() { save_url("structure.png", &u); } }
            _ => {}
        }
        if let Some(b) = q(&self.root, "[data-do=play]") { b.set_text_content(Some(if self.playing { "⏸" } else { "▶" })); }
        redraw(self.h);
    }
}
thread_local! { static PLAY: RefCell<HashMap<u32, std::rc::Weak<RefCell<Viewer>>>> = Default::default(); }
/// Let the play button find its own viewer again.
pub fn playable(h: &Handle, v: &Rc<RefCell<Viewer>>) { PLAY.with(|p| { let mut p = p.borrow_mut(); p.retain(|_, w| w.strong_count() > 0); p.insert(h.0, Rc::downgrade(v)); }); }
