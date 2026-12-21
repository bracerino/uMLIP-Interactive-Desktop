//! CIF, POSCAR/CONTCAR, (extended) XYZ trajectories and LAMMPS data files.
use crate::elements::{by_mass, number, ELEMENTS};
use std::collections::BTreeMap;

pub type V3 = [f64; 3];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Frame {
    pub z: Vec<u8>,
    pub pos: Vec<V3>,
    pub cell: Option<[V3; 3]>,
    /// `key=value` pairs of an extended-XYZ comment line (energy, step, …).
    pub info: Vec<(String, String)>,
}

pub fn dot(a: V3, b: V3) -> f64 { a[0] * b[0] + a[1] * b[1] + a[2] * b[2] }
pub fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
pub fn norm(a: V3) -> f64 { dot(a, a).sqrt() }
pub fn to_cart(c: &[V3; 3], f: V3) -> V3 {
    std::array::from_fn(|k| f[0] * c[0][k] + f[1] * c[1][k] + f[2] * c[2][k])
}

impl Frame {
    /// Hill-like formula with counts, metals/other elements in order of appearance.
    pub fn formula(&self) -> String {
        let mut order: Vec<(u8, usize)> = vec![];
        for &z in &self.z {
            match order.iter_mut().find(|e| e.0 == z) { Some(e) => e.1 += 1, None => order.push((z, 1)) }
        }
        order.iter().map(|&(z, n)| {
            let s = if z == 0 { "X" } else { ELEMENTS[z as usize].0 };
            if n == 1 { s.to_string() } else { format!("{s}{n}") }
        }).collect::<Vec<_>>().join(" ")
    }

    /// (a, b, c, alpha, beta, gamma)
    pub fn lattice(&self) -> Option<[f64; 6]> {
        let c = self.cell?;
        let l = [norm(c[0]), norm(c[1]), norm(c[2])];
        let ang = |i: usize, j: usize| (dot(c[i], c[j]) / (l[i] * l[j])).clamp(-1.0, 1.0).acos().to_degrees();
        Some([l[0], l[1], l[2], ang(1, 2), ang(0, 2), ang(0, 1)])
    }

    pub fn volume(&self) -> Option<f64> { self.cell.map(|c| dot(c[0], cross(c[1], c[2])).abs()) }

    pub fn density(&self) -> Option<f64> {
        let m: f64 = self.z.iter().map(|&z| ELEMENTS[z as usize].2 as f64).sum();
        self.volume().filter(|v| *v > 0.0).map(|v| m * 1.660_539_07 / v)
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.info.iter().find(|(k, _)| k.eq_ignore_ascii_case(key)).map(|(_, v)| v.as_str())
    }
}

/// Parse `text`; the format comes from the file name, or from the content.
pub fn parse(name: &str, text: &str) -> Result<Vec<Frame>, String> {
    let n = name.rsplit(['/', '\\']).next().unwrap_or("").to_ascii_lowercase();
    let frames = if n.ends_with(".cif") || text.contains("_cell_length_a") {
        cif(text).map(|f| vec![f])
    } else if n.ends_with(".xyz") || n.ends_with(".extxyz") || first_is_count(text) {
        xyz(text)
    } else if n.ends_with(".lmp") || n.ends_with(".data") || text.contains("xlo xhi") {
        lammps(text).map(|f| vec![f])
    } else {
        poscar(text).map(|f| vec![f])
    }?;
    if frames.is_empty() || frames[0].z.is_empty() { return Err("no atoms found".into()); }
    Ok(frames)
}

fn first_is_count(text: &str) -> bool {
    let mut l = text.lines();
    l.next().is_some_and(|x| x.trim().parse::<usize>().is_ok())
        && l.nth(1).is_some_and(|x| { let p: Vec<_> = x.split_whitespace().collect(); p.len() >= 4 && number(p[0]) > 0 })
}

fn num(s: &str) -> Option<f64> {
    let s = s.split('(').next().unwrap_or(s);
    s.parse().ok().or_else(|| {
        let (a, b) = s.split_once('/')?;
        Some(a.parse::<f64>().ok()? / b.parse::<f64>().ok()?)
    })
}
fn three<'a>(mut it: impl Iterator<Item = &'a str>) -> Option<V3> { Some([num(it.next()?)?, num(it.next()?)?, num(it.next()?)?]) }

fn poscar(text: &str) -> Result<Frame, String> {
    let l: Vec<&str> = text.lines().collect();
    let bad = |what: &str| format!("not a readable POSCAR ({what})");
    if l.len() < 8 { return Err(bad("too short")); }
    let scale = num(l[1].trim()).ok_or_else(|| bad("scale"))?;
    let mut cell = [[0.0; 3]; 3];
    for i in 0..3 { cell[i] = three(l[2 + i].split_whitespace()).ok_or_else(|| bad("lattice"))?; }
    let s = if scale < 0.0 { (-scale / dot(cell[0], cross(cell[1], cell[2])).abs()).cbrt() } else { scale };
    cell.iter_mut().flatten().for_each(|x| *x *= s);
    let mut i = 5;
    let names: Vec<&str> = if l[5].split_whitespace().all(|x| x.parse::<usize>().is_ok()) {
        l[0].split_whitespace().collect()
    } else { i = 6; l[5].split_whitespace().collect() };
    let counts: Vec<usize> = l[i].split_whitespace().map_while(|x| x.parse().ok()).collect();
    i += 1;
    if l.get(i).is_some_and(|x| x.trim_start().starts_with(['S', 's'])) { i += 1; }
    let cart = l.get(i).is_some_and(|x| x.trim_start().starts_with(['C', 'c', 'K', 'k']));
    i += 1;
    let mut f = Frame { cell: Some(cell), ..Default::default() };
    for (k, &n) in counts.iter().enumerate() {
        let z = names.get(k).map_or(0, |x| number(x));
        for _ in 0..n {
            let p = l.get(i).and_then(|x| three(x.split_whitespace())).ok_or_else(|| bad("positions"))?;
            f.pos.push(if cart { p.map(|x| x * s) } else { to_cart(&cell, p) });
            f.z.push(z);
            i += 1;
        }
    }
    Ok(f)
}

/// `key=value key="a b" flag` pairs.
fn pairs(line: &str) -> Vec<(String, String)> {
    let mut out = vec![];
    let mut it = line.chars().peekable();
    while it.peek().is_some() {
        while it.next_if(|c| c.is_whitespace()).is_some() {}
        let mut key = String::new();
        while let Some(c) = it.next_if(|c| !c.is_whitespace() && *c != '=') { key.push(c); }
        if it.next_if_eq(&'=').is_none() { continue; }
        let mut val = String::new();
        match it.next_if(|c| matches!(c, '"' | '\'')) {
            Some(q) => for c in it.by_ref() { if c == q { break; } val.push(c); },
            None => while let Some(c) = it.next_if(|c| !c.is_whitespace()) { val.push(c); },
        }
        if !key.is_empty() { out.push((key, val)); }
    }
    out
}

fn xyz(text: &str) -> Result<Vec<Frame>, String> {
    let mut frames = vec![];
    let mut lines = text.lines();
    while let Some(head) = lines.next() {
        if head.trim().is_empty() { continue; }
        let n: usize = head.trim().parse().map_err(|_| format!("expected an atom count, found “{}”", head.trim()))?;
        let mut f = Frame { info: pairs(lines.next().unwrap_or("")), ..Default::default() };
        if let Some(v) = f.get("Lattice") {
            let v: Vec<f64> = v.split_whitespace().filter_map(num).collect();
            if v.len() == 9 { f.cell = Some([[v[0], v[1], v[2]], [v[3], v[4], v[5]], [v[6], v[7], v[8]]]); }
        }
        let (mut sc, mut pc) = (0, 1);
        if let Some(p) = f.get("Properties") {
            let (p, mut col) = (p.split(':').collect::<Vec<_>>(), 0);
            for c in p.chunks(3).filter(|c| c.len() == 3) {
                match c[0] { "species" => sc = col, "pos" => pc = col, _ => {} }
                col += c[2].parse::<usize>().unwrap_or(1);
            }
        }
        f.info.retain(|(k, _)| k != "Lattice" && k != "Properties" && k != "pbc");
        f.z.reserve(n);
        f.pos.reserve(n);
        for _ in 0..n {
            let Some(line) = lines.next() else { // file still being written
                if frames.is_empty() { return Err("truncated XYZ file".into()); }
                return Ok(frames);
            };
            let species = line.split_whitespace().nth(sc).unwrap_or("");
            let Some(p) = three(line.split_whitespace().skip(pc)) else { return Err(format!("bad XYZ line “{line}”")); };
            f.z.push(species.parse::<u8>().ok().filter(|z| (*z as usize) < ELEMENTS.len()).unwrap_or_else(|| number(species)));
            f.pos.push(p);
        }
        frames.push(f);
    }
    Ok(frames)
}

fn lammps(text: &str) -> Result<Frame, String> {
    let (mut lo, mut hi, mut tilt) = ([0.0; 3], [1.0; 3], [0.0; 3]);
    let (mut section, mut style) = (String::new(), String::new());
    let mut types: BTreeMap<usize, u8> = BTreeMap::new();
    let mut atoms: Vec<(usize, V3)> = vec![];
    for raw in text.lines().skip(1) {
        let (line, comment) = raw.split_once('#').unwrap_or((raw, ""));
        let p: Vec<&str> = line.split_whitespace().collect();
        if p.is_empty() { continue; }
        if let Some(k) = ["xhi", "yhi", "zhi"].iter().position(|k| p.last() == Some(k)) {
            (lo[k], hi[k]) = (num(p[0]).unwrap_or(0.0), num(p[1]).unwrap_or(1.0));
        } else if p.last() == Some(&"yz") && p.len() >= 6 {
            tilt = three(p.iter().copied()).unwrap_or_default();
        } else if p[0].chars().next().is_some_and(|c| c.is_alphabetic()) {
            section = p[0].into();
            if section == "Atoms" { style = comment.trim().into(); }
        } else if section == "Masses" && p.len() >= 2 {
            let z = number(comment);
            types.insert(p[0].parse().unwrap_or(0), if z > 0 { z } else { by_mass(num(p[1]).unwrap_or(0.0)) });
        } else if section == "Atoms" && p.len() >= 5 {
            // atomic: id type x y z | charge: id type q x y z | full: id mol type q x y z
            let (t, x) = match (style.as_str(), p.len()) {
                ("charge", _) => (1, 3), ("full", _) => (2, 4), ("molecular" | "bond" | "angle", _) => (2, 3),
                ("atomic", _) | (_, 5 | 8) => (1, 2), (_, 7 | 10) => (2, 4), _ => (1, 3),
            };
            let pos = three(p.iter().skip(x).copied()).ok_or("bad line in the Atoms section")?;
            atoms.push((p[t].parse().unwrap_or(0), std::array::from_fn(|k| pos[k] - lo[k])));
        }
    }
    Ok(Frame {
        z: atoms.iter().map(|a| types.get(&a.0).copied().unwrap_or(0)).collect(),
        pos: atoms.into_iter().map(|a| a.1).collect(),
        cell: Some([[hi[0] - lo[0], 0.0, 0.0], [tilt[0], hi[1] - lo[1], 0.0], [tilt[1], tilt[2], hi[2] - lo[2]]]),
        info: vec![],
    })
}

/// CIF tokens; quoted strings keep their blanks.
fn tokens(line: &str) -> Vec<String> {
    let (mut out, mut cur, mut quote) = (vec![], String::new(), None);
    let c: Vec<char> = line.chars().collect();
    for i in 0..c.len() {
        match quote {
            Some(q) if c[i] == q && c.get(i + 1).is_none_or(|x| x.is_whitespace()) => { out.push(std::mem::take(&mut cur)); quote = None; }
            Some(_) => cur.push(c[i]),
            None if matches!(c[i], '\'' | '"') && cur.is_empty() => quote = Some(c[i]),
            None if c[i] == '#' && cur.is_empty() => break,
            None if c[i].is_whitespace() => if !cur.is_empty() { out.push(std::mem::take(&mut cur)) },
            None => cur.push(c[i]),
        }
    }
    if !cur.is_empty() { out.push(cur); }
    out
}

/// One `x-y+1/4`-style coordinate: coefficients of x, y, z and the shift.
fn symop(s: &str) -> Option<[f64; 4]> {
    let (mut r, mut sign, mut digits) = ([0.0; 4], 1.0, String::new());
    let flush = |d: &mut String, sign: f64, r: &mut [f64; 4]| { if let Some(v) = num(d) { r[3] += sign * v; } d.clear(); };
    for c in s.to_ascii_lowercase().chars() {
        match c {
            '+' | '-' => { flush(&mut digits, sign, &mut r); sign = if c == '-' { -1.0 } else { 1.0 }; }
            'x' | 'y' | 'z' => {
                r[c as usize - 'x' as usize] += sign * num(digits.trim_end_matches('*')).unwrap_or(1.0);
                digits.clear();
            }
            c if c.is_whitespace() => {}
            c => digits.push(c),
        }
    }
    flush(&mut digits, sign, &mut r);
    Some(r)
}

fn cif(text: &str) -> Result<Frame, String> {
    let mut tags: BTreeMap<String, String> = BTreeMap::new();
    let mut loops: Vec<(Vec<String>, Vec<String>)> = vec![];
    let (mut in_loop, mut in_text) = (false, false);
    for line in text.lines() {
        if line.starts_with(';') { in_text = !in_text; continue; }
        if in_text { continue; }
        let t = tokens(line);
        let Some(first) = t.first() else { continue };
        let low = first.to_ascii_lowercase();
        if low == "loop_" { loops.push(Default::default()); in_loop = true; }
        else if low.starts_with("data_") { if !loops.is_empty() && tags.contains_key("_cell_length_a") && loops.iter().any(|l| l.0.iter().any(|h| h == "_atom_site_fract_x")) { break; } in_loop = false; }
        else if low.starts_with('_') {
            if in_loop && t.len() == 1 && loops.last().unwrap().1.is_empty() { loops.last_mut().unwrap().0.push(low); }
            else { in_loop = false; if let Some(v) = t.get(1) { tags.insert(low, v.clone()); } }
        } else if in_loop { loops.last_mut().unwrap().1.extend(t); }
    }
    let g = |k: &str| tags.get(k).and_then(|v| num(v)).ok_or(format!("{k} is missing"));
    let (a, b, c) = (g("_cell_length_a")?, g("_cell_length_b")?, g("_cell_length_c")?);
    let ang = |k| g(k).unwrap_or(90.0).to_radians();
    let (al, be, ga) = (ang("_cell_angle_alpha"), ang("_cell_angle_beta"), ang("_cell_angle_gamma"));
    let cy = (al.cos() - be.cos() * ga.cos()) / ga.sin();
    let cell = [[a, 0.0, 0.0], [b * ga.cos(), b * ga.sin(), 0.0],
                [c * be.cos(), c * cy, c * (1.0 - be.cos().powi(2) - cy * cy).max(0.0).sqrt()]];
    let mut ops: Vec<[[f64; 4]; 3]> = vec![];
    let mut sites: Vec<(u8, V3)> = vec![];
    for (heads, vals) in &loops {
        let col = |names: &[&str]| names.iter().find_map(|n| heads.iter().position(|h| h == n));
        if let Some(k) = col(&["_symmetry_equiv_pos_as_xyz", "_space_group_symop_operation_xyz"]) {
            for row in vals.chunks(heads.len()).filter(|r| r.len() == heads.len()) {
                let p: Vec<_> = row[k].split(',').filter_map(symop).collect();
                if let [x, y, z] = p[..] { ops.push([x, y, z]); }
            }
        }
        if let (Some(x), Some(s)) = (col(&["_atom_site_fract_x"]), col(&["_atom_site_type_symbol", "_atom_site_label"])) {
            let (y, z) = (col(&["_atom_site_fract_y"]).unwrap_or(x + 1), col(&["_atom_site_fract_z"]).unwrap_or(x + 2));
            for row in vals.chunks(heads.len()).filter(|r| r.len() == heads.len()) {
                let p = [num(&row[x]), num(&row[y]), num(&row[z])].map(|v| v.unwrap_or(0.0));
                sites.push((number(&row[s]), p));
            }
        }
    }
    if ops.is_empty() { ops.push([[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]]); }
    let mut f = Frame { cell: Some(cell), ..Default::default() };
    for (z, p) in sites {
        let mut seen: Vec<V3> = vec![];
        for op in &ops {
            let q: V3 = std::array::from_fn(|i| (op[i][0] * p[0] + op[i][1] * p[1] + op[i][2] * p[2] + op[i][3]).rem_euclid(1.0));
            let near = |s: &V3| (0..3).all(|k| { let d = (s[k] - q[k]).abs(); d.min(1.0 - d) < 1e-3 });
            if ops.len() > 1 && seen.iter().any(near) { continue; }
            seen.push(q);
            f.z.push(z);
            f.pos.push(to_cart(&cell, if ops.len() == 1 { p } else { q }));
        }
    }
    Ok(f)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn poscar_direct() {
        let f = &parse("TiN.vasp", include_str!("../../../tests/data/TiN.vasp")).unwrap()[0];
        assert_eq!(f.formula(), "Ti4 N4");
        assert!((f.pos[1][1] - 2.12).abs() < 1e-9 && (f.density().unwrap() - 5.39).abs() < 0.05);
    }

    #[test]
    fn cif_symmetry() {
        let t = "data_x\n_cell_length_a 4.0(1)\n_cell_length_b 4.0\n_cell_length_c 4.0\n_cell_angle_alpha 90\n_cell_angle_beta 90\n_cell_angle_gamma 90\nloop_\n_symmetry_equiv_pos_as_xyz\n 'x, y, z'\n 'x+1/2, y+1/2, z'\n 'x+1/2, y, z+1/2'\n 'x, 1/2+y, z+1/2'\nloop_\n_atom_site_label\n_atom_site_type_symbol\n_atom_site_fract_x\n_atom_site_fract_y\n_atom_site_fract_z\nAl1 Al3+ 0 0 0\n";
        let f = &parse("a.cif", t).unwrap()[0];
        assert_eq!((f.z.clone(), f.z.len()), (vec![13; 4], 4));
    }

    #[test]
    fn xyz_trajectory() {
        let t = "1\nLattice=\"2 0 0 0 2 0 0 0 2\" Properties=id:I:1:species:S:1:pos:R:3 energy=-1.5 pbc=\"T T T\"\n1 Fe 0 0 1\n1\nstep=2\nFe 0 0 1.5\n";
        let f = parse("t.xyz", t).unwrap();
        assert_eq!((f.len(), f[0].get("energy"), f[1].pos[0][2]), (2, Some("-1.5"), 1.5));
    }

    #[test]
    fn lammps_data() {
        let t = "c\n\n2 atoms\n1 atom types\n0.0 3.0 xlo xhi\n0 3 ylo yhi\n-1 2 zlo zhi\n0.5 0 0 xy xz yz\n\nMasses\n\n1 55.845\n\nAtoms # atomic\n\n1 1 0 0 0\n2 1 1 1 1\n";
        let f = &parse("a.lmp", t).unwrap()[0];
        assert_eq!((f.z[0], f.pos[0][2], f.cell.unwrap()[1][0]), (26, 1.0, 0.5));
    }
}
