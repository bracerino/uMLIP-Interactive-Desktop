#!/usr/bin/env python3
"""Pinned package lists of the installable environments: envs/lock/<id>-<system>-<gpu|cpu>.txt

  lock.py <folder with requirements.txt and requirements/> [id ...]      needs `uv` in PATH

Differences to the requirements files: no Streamlit (not used here), packages on
GitHub as archives (no git needed), and nothing that needs a compiler.
"""
import json, os, re, subprocess, sys, tempfile
from concurrent.futures import ThreadPoolExecutor
HERE = os.path.dirname(os.path.abspath(__file__))
SRC = sys.argv[1]
GIT = {"pynanoflann": None,      # needs a compiler, used by no code
       "sevenn": "sevenn @ https://github.com/MDIL-SNU/SevenNet/archive/d44db6a0a7c56321a4589adc470ea555b9e8739d.zip",
       "prophet-mlip": "prophet-mlip @ https://github.com/kairosmaterial/prophet/archive/62bc2769fa83214fd564c7df263ee254e73fc6e9.zip",
       "hyff": "hyff[ase] @ https://github.com/Tencent-Hunyuan/Hyra-results/archive/c418ac717723e5d85bbfc80aa9e24d126dfe947a.zip#subdirectory=AI4Science/hyff"}
DROP = {"streamlit", "openequivariance"}                 # openequivariance: compiler
CUDA = {"cuequivariance-ops-torch-cu12"}                 # Linux with an NVIDIA GPU only
CHANNEL = {"uma": "cu130"}                               # PyTorch build; others cu128

TORCH = {"mattersim": "2.8.0", "prophet": "2.8.0", "upet": "2.10.0", "uma": "2.13.0"}   # not fixed in the requirements; 2.16 breaks MatterSim


def wanted(fam, system, kind):
    f = "requirements.txt" if fam == "mace" else f"requirements/requirements-{fam}.txt"
    out = ["setuptools<81", "matplotlib", "pandas"]      # GPUtil needs distutils
    for line in open(os.path.join(SRC, f)):
        line = line.split(" #")[0].strip()
        name = re.split(r"[\s=<>\[@~!]", line.lower())[0]
        if not line or line[0] in "#-" or name in DROP: continue
        if name in CUDA and (system == "windows" or kind == "cpu"): continue
        if name == "torch":
            if fam in TORCH: continue
            line = line.replace("+cpu", "")
        if name == "phonopy": line = "phonopy==2.41.0"   # 2.40 has no ready-made packages
        if name == "setuptools": continue
        if name in GIT:
            if not GIT[name]: continue
            line = GIT[name]
        out.append(line)
    if fam in TORCH: out.append(f"torch=={TORCH[fam]}")
    return out


def lock(job):
    fam, system, kind = job
    out = f"{HERE}/lock/{fam}-{system}-{kind}.txt"
    with tempfile.NamedTemporaryFile("w", suffix=".txt", delete=False) as f: f.write("\n".join(wanted(*job)) + "\n")
    backend = "cpu" if kind == "cpu" or fam == "nequix" else CHANNEL.get(fam, "cu128")
    r = subprocess.run(["uv", "pip", "compile", f.name, "--python-version", "3.12", "--python-platform", system, "--torch-backend", backend,
                        "--emit-index-url", "--no-header", "--no-annotate", "-q", "-o", out + ".new"], capture_output=True, text=True)
    os.unlink(f.name)
    if r.returncode: return f"FAIL {fam}-{system}-{kind}: " + " ".join(r.stderr.split())[:400]
    body = open(out + ".new").read(); os.unlink(out + ".new")
    with open(out, "w") as g: g.write(f"# torch-backend: {backend}\n" + body)
    return f"ok   {fam}-{system}-{kind} {len(body.splitlines())}"


fams = sys.argv[2:] or [x["id"] for x in json.load(open(f"{HERE}/families.json"))]
os.makedirs(f"{HERE}/lock", exist_ok=True)
jobs = [(f, s, k) for f in fams for s in ("linux", "windows") for k in ("gpu", "cpu") if not (f in ("hyff",) and (s == "windows" or k == "cpu")) and not (f == "nep" and k == "gpu")]
with ThreadPoolExecutor(6) as ex:
    for r in ex.map(lock, jobs): print(r)
