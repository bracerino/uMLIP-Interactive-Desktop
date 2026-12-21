"""Generated scripts: this interface vs the Streamlit original.

  parity.py shim|streamlit <shard> <nshards> <out.json>    then    parity.py compare <dir>
"""
import glob, json, os, re, sys, tempfile, time
HERE = os.path.dirname(os.path.abspath(__file__)); sys.path.insert(0, HERE)
APP = os.path.join(os.path.dirname(HERE), "python/app/app.py"); DATA = os.path.join(HERE, "data")
FILES = ["TiN.vasp", "TiC.vasp"]
FAMS = [None, "SevenNet", "UPET / PET-MAD", "CHGNet", "MatterSim", "ORB", "Nequix", "Allegro / NequIP", "GRACE",
        "UMA (Meta FAIR) — script only", "DPA (DeePMD-kit)", "ALIGNN-FF", "Prophet (Kairos)", "HyFF (Tencent Hunyuan)",
        "NEP (GPUMD)", "Quantum ESPRESSO (DFT) (in testing)"]
CALCS = ['Energy Only', 'Geometry Optimization', 'Birch-Murnaghan EOS', 'Phonon Calculation', 'Elastic Properties',
         'Finite-T Elastic Properties', 'GA Structure Optimization', 'PET-MAD-DOS', 'Molecular Dynamics',
         'Virtual Tensile Test', 'Ion Implantation', 'Energy Grid Scan', 'NEB Calculation', 'Selected postprocessing scripts']
JOBS = [(None, c) for c in CALCS] + [(f, c) for f in FAMS[1:] for c in ("Geometry Optimization", "Molecular Dynamics", "Phonon Calculation")] + \
       [("NEP (GPUMD)", c) for c in ("Ion Implantation", "Virtual Tensile Test", "Finite-T Elastic Properties")]


def shim(jobs, out):
    from drive import Worker
    w = Worker(sys.executable, log=out + ".log"); w.open()
    up = w.find("upload", "Upload structure files")
    w.event({up["wid"]: [{"id": f, "name": f, "size": 1, "path": f"{DATA}/{f}"} for f in FILES]})
    res, fam0 = {}, "MACE"
    for fam, calc in jobs:
        key = f"{fam or 'MACE'} | {calc}"; r = res[key] = {"codes": {}, "errors": []}
        try:
            w.pick("select", "Model Family", fam or "MACE")
            n = w.find("radio", "Calculation Type")
            if calc not in n["opts"]: r["skip"] = 1; continue
            w.pick("radio", "Calculation Type", calc)
            r["errors"] += w.problems()
            r["labels"] = sorted({n["label"] for n in w.nodes() if "wid" in n and n["t"] not in ("button", "download")})
            for b in sorted({n["label"] for n in w.nodes("button") if "Generate" in n["label"] and not n.get("disabled")}):
                w.event(click=w.find("button", b)["wid"]); r["errors"] += w.problems()
                r["codes"][b] = [w.body(n) for n in w.nodes("code")]
        except Exception as e:
            r["errors"].append(repr(e))
            if "died" in repr(e): break
    json.dump(res, open(out, "w")); w.close()


def streamlit(jobs, out):
    os.chdir(tempfile.mkdtemp()); sys.path.insert(0, os.path.dirname(APP))
    from streamlit.testing.v1 import AppTest
    from ase.io import read
    from pymatgen.io.ase import AseAtomsAdaptor
    at = AppTest.from_file(APP, default_timeout=90)
    at.session_state["structures"] = {f: AseAtomsAdaptor.get_structure(read(f"{DATA}/{f}")) for f in FILES}
    at.session_state["structures_locked"] = True
    at.run(); res = {}
    by = lambda lst, l: [x for x in lst if x.label == l][0]
    for fam, calc in jobs:
        key = f"{fam or 'MACE'} | {calc}"; r = res[key] = {"codes": {}, "errors": []}
        try:
            by(at.selectbox, "Model Family").set_value(fam or "MACE").run()
            rd = by(at.radio, "Calculation Type")
            if calc not in rd.options: r["skip"] = 1; continue
            rd.set_value(calc).run(); r["errors"] += [e.message for e in at.exception]
            r["labels"] = sorted({x.label for k in ("selectbox", "radio", "checkbox", "number_input", "slider", "text_input", "text_area", "multiselect", "toggle", "select_slider") for x in at.get({"number_input": "number_input"}.get(k, k))} | {x.proto.label for x in at.get("file_uploader")})
            for b in sorted({x.label for x in at.button if "Generate" in x.label and not x.disabled}):
                by(at.button, b).click().run(); r["errors"] += [e.message for e in at.exception]
                r["codes"][b] = [c.value for c in at.code]
        except Exception as e:
            r["errors"].append(repr(e)[:300])
    json.dump(res, open(out, "w"))


def norm(codes):
    """Drop st.json blocks (recorded as code here) and the generation time."""
    return [re.sub(r"(Generated\s*(?:on)?\s*:) .*", r"\1", t.strip()) for t in codes if not t.lstrip().startswith("{")]


def compare(d):
    a, b = {}, {}
    for f in glob.glob(d + "/shim_*.json"): a.update(json.load(open(f)))
    for f in glob.glob(d + "/streamlit_*.json"): b.update(json.load(open(f)))
    same = diff = 0
    for f, c in JOBS:
        k = f"{f or 'MACE'} | {c}"; x, y = a.get(k), b.get(k)
        if x is None or y is None: print("MISSING", k, x is None, y is None); continue
        for s, r in (("shim", x), ("streamlit", y)):
            for e in r["errors"]: print("ERR", s, k, e[:200])
        if x.get("labels") != y.get("labels"):
            print("LABELS", k, "only shim", set(x.get("labels", [])) - set(y.get("labels", [])), "only st", set(y.get("labels", [])) - set(x.get("labels", [])))
        for g in sorted(set(x["codes"]) | set(y["codes"])):
            p, q = x["codes"].get(g), y["codes"].get(g)
            if p is None or q is None: print("BUTTON", k, g, p is None, q is None)
            elif norm(p) == norm(q): same += 1
            else:
                diff += 1; print("DIFF", k, g, len(p), len(q))
                for s, t in zip(p, q):
                    for l, m in zip(s.split("\n"), t.split("\n")):
                        if l != m: print("   -", l[:150], "\n   +", m[:150]); break
    print(f"{same} script sets identical, {diff} differ; jobs {len(a)}/{len(b)} of {len(JOBS)}")


if __name__ == "__main__":
    if sys.argv[1] == "compare": compare(sys.argv[2])
    else:
        i, n = int(sys.argv[2]), int(sys.argv[3]); globals()[sys.argv[1]](JOBS[i::n], os.path.abspath(sys.argv[4]))
