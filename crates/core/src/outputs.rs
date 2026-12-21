//! Which structure an output file belongs to, and what it is. The generated
//! scripts put the name of the structure somewhere in the path.

/// Letters and digits; everything else counts as one separator.
fn plain(t: &str) -> String {
    let mut o = String::from("_");
    for c in t.chars() { if c.is_alphanumeric() { o.push(c); } else if !o.ends_with('_') { o.push('_'); } }
    if !o.ends_with('_') { o.push('_'); }
    o
}
/// The name used by the scripts: no extension, no POSCAR_ in front.
pub fn stem(file: &str) -> &str {
    let s = file.rsplit_once('.').map_or(file, |x| x.0);
    s.strip_prefix("POSCAR_").filter(|x| !x.is_empty()).unwrap_or(s)
}
/// Index of the structure `path` belongs to; the longest name wins (TiN_2 before TiN).
pub fn owner(path: &str, structures: &[String]) -> Option<usize> {
    let p = plain(path);
    structures.iter().enumerate().map(|(i, s)| (i, plain(stem(s)))).filter(|(_, s)| s.len() > 2 && p.contains(s.as_str()))
        .max_by_key(|(i, s)| (s.len(), usize::MAX - i)).map(|x| x.0)
}
pub const KINDS: [&str; 6] = ["Plots", "Data", "Trajectories", "Structures", "Logs and scripts", "Other"];
/// Index into KINDS.
pub fn kind(path: &str) -> usize {
    let low = path.to_lowercase();
    let name = low.rsplit('/').next().unwrap_or("");
    let is = |l: &[&str]| l.iter().any(|e| name.ends_with(e));
    if is(&[".png", ".jpg", ".svg", ".pdf", ".html"]) { 0 }
    else if is(&[".traj"]) || is(&["xyz"]) && ["traj", "md_", "deformation", "dump", "movie", "volumes"].iter().any(|w| name.contains(w)) { 2 }
    else if is(&[".log", ".py", ".sh", ".in", ".job", "run.in"]) { 4 }
    else if is(&[".cif", ".vasp", ".poscar", "xyz", ".lmp", ".data", ".xsf"]) || name.starts_with("poscar") || name.starts_with("contcar") { 3 }
    else if is(&[".csv", ".txt", ".json", ".dat", ".yaml", ".yml", ".out", ".npz", ".npy", ".tsv", ".lattice"]) { 1 }
    else { 5 }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn groups() {
        let s: Vec<String> = ["TiN.vasp", "TiN_2.cif", "beta-Ti - Copy (2).cif", "POSCAR_A", "Ti.cif"].map(String::from).to_vec();
        for (p, o) in [("optimized_structures/1_TiN.xyz", Some(0)), ("md_results/md_TiN_2_final.vasp", Some(1)), ("phonon_data_beta_Ti_Copy_2.json", Some(2)),
                       ("results/A_energy.xyz", Some(3)), ("optimized_structures/trajectory_TiNb.xyz", None), ("results/energy_results.csv", None), ("eos_results/TiN/fit.png", Some(0)), ("Ti.cif", Some(4))] {
            assert_eq!(owner(p, &s), o, "{p}");
        }
        for (p, k) in [("a/x.png", 0), ("r.csv", 1), ("optimized_structures/trajectory_A.xyz", 2), ("A.vasp", 3), ("job.log", 4), ("gpumd_A/run.in", 4), ("POSCAR", 3), ("thermo.out", 1), ("x.model", 5)] { assert_eq!(kind(p), k, "{p}"); }
    }
}
