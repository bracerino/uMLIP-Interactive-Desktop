#!/usr/bin/env python3
"""Compile GPUMD (https://gpumd.org) for the graphics card of this computer.

  build.py <folder> [--fresh]        result: <folder>/gpumd(.exe) with its libraries

A C++ compiler and the CUDA toolkit are used when they are installed and fit.
What is missing is downloaded from Microsoft and NVIDIA into <folder>/b, needs no
administrator rights, and is deleted at the end. --fresh: use only downloads.
Progress goes to stderr: "@step text", "@part 0..1", everything else is log.
"""
import glob, hashlib, io, json, os, re, shutil, subprocess, sys, threading, time, urllib.request, zipfile
from concurrent.futures import ThreadPoolExecutor

COMMIT = "099c690efd18eb7f262bf00ae449f57a774bb6a0"          # the version the generated input was tested with
SOURCE = f"https://github.com/brucefan1983/GPUMD/archive/{COMMIT}.zip"
CUDA = "https://developer.download.nvidia.com/compute/cuda/redist/"
CUDA_VERSION = "12.8.1"
PARTS = ["cuda_nvcc", "cuda_cudart", "cuda_cccl", "libcurand", "libcublas", "libcufft", "libcusolver", "libcusparse", "libnvjitlink"]
CHANNEL = "https://aka.ms/vs/17/release/channel"
WIN = os.name == "nt"
OUT = os.path.abspath(sys.argv[1]); B = os.path.join(OUT, "b"); FRESH = "--fresh" in sys.argv
EXE = "gpumd.exe" if WIN else "gpumd"
HIDE = {"creationflags": 0x08000000} if WIN else {}


def log(t): print(t, file=sys.stderr, flush=True)
def step(t): log("@step " + t)
def part(x): log(f"@part {x:.3f}")
def stop(t): log(t); sys.exit(1)


def get(url, sha=None, tick=None):
    """The content of a file, checked; tries again when the connection breaks."""
    for n in range(4):
        try:
            h, out = hashlib.sha256(), io.BytesIO()
            with urllib.request.urlopen(urllib.request.Request(url, headers={"User-Agent": "gpumd-build"}), timeout=60) as r:
                while chunk := r.read(1 << 20):
                    out.write(chunk); h.update(chunk)
                    if tick: tick(len(chunk))
            if sha and h.hexdigest() != sha.lower(): raise OSError("the checksum does not match")
            out.seek(0)
            return out
        except OSError as e:
            if n == 3: stop(f"{url} could not be downloaded: {e}")
            if tick: tick(-len(out.getbuffer()))
            time.sleep(3 * (n + 1))


def download(items, a, b):
    """items: (url, sha256, size, what to do with the content). Progress from a to b."""
    total, done, lock = sum(i[2] for i in items) or 1, [0, 0.0], threading.Lock()
    def tick(n):
        with lock:
            done[0] += n
            if time.time() - done[1] > 1: done[1] = time.time(); part(a + (b - a) * min(1, done[0] / total))
    def one(i): i[3](get(i[0], i[1], tick))
    with ThreadPoolExecutor(4) as ex: list(ex.map(one, items))
    part(b)


def unpack(data, to, rename):
    with zipfile.ZipFile(data) as z:
        for m in z.infolist():
            name = None if m.is_dir() else rename(urllib.request.unquote(m.filename))
            if not name or ".." in name.split("/"): continue
            p = os.path.join(to, *name.split("/"))
            os.makedirs(os.path.dirname(p), exist_ok=True)
            with z.open(m) as s, open(p, "wb") as d: shutil.copyfileobj(s, d)
            if not WIN and m.external_attr >> 16 & 0o111: os.chmod(p, 0o755)


def run(cmd, **k): return subprocess.run(cmd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL, text=True, errors="replace", **HIDE, **k)


# ---- what is there ---------------------------------------------------------
def card():
    try: r = run(["nvidia-smi", "--query-gpu=compute_cap,name,driver_version", "--format=csv,noheader"])
    except OSError: stop("No NVIDIA graphics card or driver was found. GPUMD needs one.")
    rows = [l.split(", ") for l in r.stdout.splitlines() if re.match(r"\d+\.\d+, ", l)]
    if r.returncode or not rows: stop("The NVIDIA driver does not answer: " + r.stdout.strip()[:300])
    log("Graphics card: " + "; ".join(f"{n} (driver {d})" for _, n, d in rows))
    if int(rows[0][2].split(".")[0]) < 528: stop("The NVIDIA driver is too old; version 528 or newer is needed.")
    return sorted({c.replace(".", "") for c, _, _ in rows})


def installed_cuda(archs):
    places = sorted(glob.glob(r"C:\Program Files\NVIDIA GPU Computing Toolkit\CUDA\v*\bin\nvcc.exe"), reverse=True) if WIN else ["/usr/local/cuda/bin/nvcc"]
    for p in [shutil.which("nvcc")] + places:
        if not p or not os.path.exists(p): continue
        v = re.search(r"release (\d+)\.(\d+)", run([p, "--version"]).stdout)
        v = tuple(map(int, v.groups())) if v else (0, 0)
        help_ = run([p, "--help"]).stdout
        # Visual Studio 2022 needs 12.4; CUDA 13 has other library names but works the same
        if v >= ((12, 4) if WIN else (11, 5)) and all(f"sm_{a}" in help_ for a in archs): log(f"CUDA toolkit {v[0]}.{v[1]}: installed ({p})"); return p
        log(f"CUDA toolkit {v[0]}.{v[1]} in {p} does not fit this card or compiler.")


def vs_environment():
    """Variables of an installed Visual Studio 2022 with the C++ tools."""
    w = os.path.join(os.environ.get("ProgramFiles(x86)", ""), "Microsoft Visual Studio", "Installer", "vswhere.exe")
    if not os.path.exists(w): return None
    r = subprocess.run([w, "-products", "*", "-version", "[17.0,18.0)", "-latest", "-requires", "Microsoft.VisualStudio.Component.VC.Tools.x86.x64", "-property", "installationPath"], capture_output=True, text=True, **HIDE)
    bat = os.path.join(r.stdout.strip(), "VC", "Auxiliary", "Build", "vcvars64.bat")
    if not r.stdout.strip() or not os.path.exists(bat): return None
    t = subprocess.run(f'cmd /d /s /c ""{bat}" >nul 2>&1 && set"', capture_output=True, text=True, errors="replace", **HIDE).stdout
    env = dict(l.split("=", 1) for l in t.splitlines() if "=" in l and not l.startswith("="))
    path = next((v for k, v in env.items() if k.upper() == "PATH"), "")
    inc = env.get("INCLUDE", "")
    if not shutil.which("cl.exe", path=path) or not any(os.path.exists(os.path.join(d, "corecrt.h")) for d in inc.split(";")): return None   # no Windows SDK
    return env


# ---- downloads -------------------------------------------------------------
def compiler_items():
    """Microsoft's C++ compiler and Windows SDK, from the packages of the Build Tools."""
    ch = json.load(get(CHANNEL))
    item = next(i for i in ch["channelItems"] if i["id"] == "Microsoft.VisualStudio.Manifests.VisualStudio")["payloads"][0]
    packages = {}
    for p in json.load(get(item["url"]))["packages"]: packages.setdefault(p["id"].lower(), []).append(p)
    def one(k): return next(p for p in packages[k.lower()] if p.get("language") in (None, "en-US", "neutral"))
    v = max((m.group(1) for k in packages if (m := re.fullmatch(r"microsoft\.vc\.(14\.[\d.]+)\.tools\.hostx64\.targetx64\.base", k))), key=lambda s: [int(x) for x in s.split(".")])
    vc, sdk, msi = os.path.join(B, "vc"), os.path.join(B, "sdk"), os.path.join(B, "msi")
    items = []
    cut = lambda n: n[9:] if n.startswith("Contents/") else None
    for k in ("Tools.HostX64.TargetX64.base", "Tools.HostX64.TargetX64.Res.base", "CRT.Headers.base", "CRT.x64.Desktop.base", "CRT.x64.Store.base"):
        for f in one(f"Microsoft.VC.{v}.{k}")["payloads"]: items.append((f["url"], f["sha256"], f["size"], lambda d: unpack(d, vc, cut)))
    key = max(k for k in packages if re.fullmatch(r"win1[01]sdk_10\.0\.\d+", k))
    want = [f"Installers\\{n}-x86_en-us.msi" for n in ("Windows SDK for Windows Store Apps Tools", "Windows SDK for Windows Store Apps Headers", "Windows SDK for Windows Store Apps Headers OnecoreUap", "Windows SDK for Windows Store Apps Libs",
            "Windows SDK Desktop Headers x64", "Windows SDK Desktop Headers x86", "Windows SDK OnecoreUap Headers x64", "Windows SDK OnecoreUap Headers x86", "Windows SDK Desktop Libs x64", "Universal CRT Headers Libraries and Sources")]
    files = {f["fileName"].replace("/", "\\").lower(): f for f in one(key)["payloads"]}
    msis, cabs = [files[n.lower()] for n in want if n.lower() in files], set()
    if len(msis) < 6: stop("Microsoft's Windows SDK packages have changed and were not recognised.\nInstall the Visual Studio 2022 Build Tools with \"Desktop development with C++\" and try again.")
    os.makedirs(msi, exist_ok=True)
    def keep(f):
        def put(d):
            with open(os.path.join(msi, f["fileName"].replace("/", "\\").split("\\")[-1]), "wb") as h: h.write(d.getvalue())
        return put
    for f in msis:
        d = get(f["url"], f["sha256"]); keep(f)(d)
        cabs |= {c.decode() for c in re.findall(rb"[0-9a-f]{32}\.cab", d.getvalue())}
    for c in cabs:
        f = files["installers\\" + c]; items.append((f["url"], f["sha256"], f["size"], keep(f)))
    def finish():
        for f in msis:
            p = os.path.join(msi, f["fileName"].replace("/", "\\").split("\\")[-1])
            r = subprocess.run(f'msiexec.exe /a "{p}" /quiet /qn TARGETDIR="{sdk}"', **HIDE)
            if r.returncode: stop(f"The Windows SDK could not be unpacked ({os.path.basename(p)}: {r.returncode}).")
        shutil.rmtree(msi, ignore_errors=True)
        # nvcc takes a compiler only where it finds these files of Visual Studio;
        # the variables they would set are given below
        bats = os.path.join(vc, "VC", "Auxiliary", "Build"); os.makedirs(bats, exist_ok=True)
        for n in ("vcvarsall.bat", "vcvars64.bat"):
            with open(os.path.join(bats, n), "w") as h: h.write("@echo off\nexit /b 0\n")
        return downloaded_compiler()
    return items, finish


def downloaded_compiler():
    """The variables for it."""
    vc, sdk = os.path.join(B, "vc"), os.path.join(B, "sdk")
    tools, kit = glob.glob(os.path.join(vc, "VC", "Tools", "MSVC", "*"))[0], os.path.join(sdk, "Windows Kits", "10")
    n = sorted(os.listdir(os.path.join(kit, "Include")))[-1]
    env = dict(os.environ)
    env["INCLUDE"] = ";".join([os.path.join(tools, "include")] + [os.path.join(kit, "Include", n, d) for d in ("ucrt", "shared", "um", "winrt", "cppwinrt")])
    env["LIB"] = ";".join([os.path.join(tools, "lib", "x64")] + [os.path.join(kit, "Lib", n, d, "x64") for d in ("ucrt", "um")])
    path = next((k for k in env if k.upper() == "PATH"), "PATH")
    env[path] = ";".join([os.path.join(tools, "bin", "Hostx64", "x64"), os.path.join(kit, "bin", n, "x64"), env.get(path, "")])
    env["VCToolsInstallDir"] = tools + "\\"
    log(f"C++ compiler {os.path.basename(tools)} and Windows SDK {n}: downloaded")
    return env


def cuda_items():
    d, system = json.load(get(f"{CUDA}redistrib_{CUDA_VERSION}.json")), "windows-x86_64" if WIN else "linux-x86_64"
    root = os.path.join(B, "cuda")
    def put(data, name):
        if name.endswith(".zip"): return unpack(data, root, lambda n: n.split("/", 1)[1] if "/" in n else None)
        import tarfile
        data.seek(0)
        with tarfile.open(fileobj=data) as t:
            for m in t.getmembers():
                m.name = m.name.split("/", 1)[1] if "/" in m.name else ""
                if m.name and not m.name.endswith("_static.a") and not m.name.endswith("_static_nocallback.a"): t.extract(m, root, filter="tar")
    items = [(CUDA + f["relative_path"], f["sha256"], int(f["size"]), lambda x, n=f["relative_path"]: put(x, n)) for f in (d[p][system] for p in PARTS)]
    return items, os.path.join(root, "bin", "nvcc" + (".exe" if WIN else ""))


# ---- compile ---------------------------------------------------------------
def correct(src):
    """npt_mttk iso/aniso: the tilted parts of the cell got the scale factor once, the
    diagonal twice, so the angles of e.g. hexagonal cells changed with the volume."""
    p = os.path.join(src, "integrate", "ensemble_mttk.cu")
    with open(p, encoding="utf-8", newline="") as f: s = f.read()
    a = s.index("void Ensemble_MTTK::propagate_box_diagonal()"); e = s.index("void Ensemble_MTTK::find_thermo", a)
    new, n = re.subn(r"(if \(need_scale\[\d\]\[\d\]\)\s+h\[\d\]\[\d\] \*= expfac);", r"\1 * expfac;", s[a:e])
    if n != 6: raise RuntimeError("the source of GPUMD is not the expected one")
    with open(p, "w", encoding="utf-8", newline="") as f: f.write(s[:a] + new + s[e:])

def compile_(nvcc, env, archs, src):
    make = open(os.path.join(src, "makefile"), encoding="utf-8").read()
    block = re.search(r"SOURCES_GPUMD =(.*?)\n\S", make, re.S).group(1)
    files = [f for g in re.findall(r"wildcard ([^)]+)\)", block) for f in sorted(glob.glob(g, root_dir=src))]
    help_ = run([nvcc, "--help"], env=env).stdout
    flags = [f"-gencode=arch=compute_{a},code=sm_{a}" for a in archs] if all(f"sm_{a}" in help_ for a in archs) else ["-arch=sm_60"]
    own = os.path.join(os.path.dirname(os.path.dirname(nvcc)), "lib" + ("/x64" if WIN else ""))
    base = [nvcc, "-allow-unsupported-compiler"] + (["--use-local-env"] if WIN else ["-std=c++14"])
    import psutil
    jobs = max(1, min((os.cpu_count() or 2) // 2, 12))
    log(f"Compiling {len(files)} files, up to {jobs} at a time, {flags[0]}")
    done, bad, busy, gate = [0], [], [0], threading.Lock()
    def one(f):
        while True:                     # as many as fit in the free memory
            with gate:
                if bad: return
                if not busy[0] or psutil.virtual_memory().available > 1.6e9: busy[0] += 1; break
            time.sleep(1)
        time.sleep(0.3)
        o = os.path.splitext(f)[0] + (".obj" if WIN else ".o")
        r = run(base + ["-O3", "-w", *flags, "-I./", "-c", f, "-o", o] + (["-Xcompiler", "/wd4819"] if WIN else []), cwd=src, env=env)
        with gate: busy[0] -= 1
        if r.returncode: bad.append(f"{f}:\n{r.stdout.strip()[-1800:]}")
        done[0] += 1
        part(0.55 + 0.38 * done[0] / len(files))
        return o
    with ThreadPoolExecutor(jobs) as ex: objs = list(ex.map(one, files))
    if bad: stop("GPUMD could not be compiled.\n" + bad[0])
    step("Linking GPUMD")
    with open(os.path.join(src, "o.txt"), "w") as h: h.write("\n".join(o.replace("\\", "/") for o in objs))
    r = run(base + ["-w", "--options-file", "o.txt", "-o", EXE, "-L" + own, "-lcublas", "-lcusolver", "-lcufft"] + ([] if WIN else ["-lpthread", "-Xlinker", "-rpath=$ORIGIN:" + own]), cwd=src, env=env)
    if r.returncode: stop("GPUMD could not be linked.\n" + r.stdout.strip()[-1800:])


def libraries(nvcc):
    """The CUDA libraries next to the program, so that it runs without the toolkit."""
    top = os.path.dirname(os.path.dirname(nvcc))
    for n in ("cublas", "cublasLt", "cusolver", "cufft", "cusparse", "nvJitLink"):
        found = glob.glob(os.path.join(top, "bin", "**", f"{n}64_*.dll" if n != "nvJitLink" else "nvJitLink_*.dll"), recursive=True) if WIN else glob.glob(os.path.join(top, "lib*", f"lib{n}.so.*"))
        for f in found:
            if not WIN and len(re.findall(r"\.\d+", os.path.basename(f))) != 1: continue        # only libx.so.12
            shutil.copy(os.path.realpath(f), os.path.join(OUT, os.path.basename(f)))


def test():
    """A short molecular dynamics run of silicon on the card."""
    t = os.path.join(B, "test"); os.makedirs(t, exist_ok=True)
    shutil.copy(os.path.join(B, "Si.txt"), t)
    a, n = 5.43, 4
    at = [((i + x) * a, (j + y) * a, (k + z) * a) for i in range(n) for j in range(n) for k in range(n)
          for x, y, z in ((0, 0, 0), (.5, .5, 0), (.5, 0, .5), (0, .5, .5), (.25, .25, .25), (.75, .75, .25), (.75, .25, .75), (.25, .75, .75))]
    L = a * n
    with open(os.path.join(t, "model.xyz"), "w", newline="\n") as f:
        f.write(f'{len(at)}\npbc="T T T" lattice="{L} 0 0 0 {L} 0 0 0 {L}" properties=species:S:1:pos:R:3\n' + "".join(f"Si {x} {y} {z}\n" for x, y, z in at))
    with open(os.path.join(t, "run.in"), "w", newline="\n") as f: f.write("potential Si.txt\nvelocity 300\ntime_step 1\nensemble nve\ndump_thermo 10\nrun 100\n")
    r = run([os.path.join(OUT, EXE)], cwd=t)
    rows = [l.split() for l in open(os.path.join(t, "thermo.out")) if l.strip() and l[0] != "#"] if os.path.exists(os.path.join(t, "thermo.out")) else []
    if r.returncode or len(rows) != 10: stop("GPUMD was compiled but the test run failed.\n" + r.stdout.strip()[-1500:])
    e = [float(x[1]) + float(x[2]) for x in rows]
    if max(e) - min(e) > 0.002 * len(at) or not -6 < e[0] / len(at) < -3: stop(f"GPUMD was compiled but the test run gives wrong energies: {e[0] / len(at):.3f} eV/atom")
    log(f"Test run on the graphics card: {e[0] / len(at):.3f} eV/atom, total energy constant within {(max(e) - min(e)) / len(at) * 1000:.3f} meV/atom")


def main():
    os.makedirs(OUT, exist_ok=True); shutil.rmtree(B, ignore_errors=True); os.makedirs(B)
    step("Checking what is installed"); part(0.01)
    archs = card()
    env = None
    if WIN: env = None if FRESH else vs_environment(); log("C++ compiler: " + ("Visual Studio 2022 is installed" if env else "missing, will be downloaded from Microsoft"))
    else:
        env = dict(os.environ)
        if not shutil.which("g++"): stop("The C++ compiler is missing. Install it with\n  sudo apt install build-essential\nand try again.")
        log("C++ compiler: g++ is installed")
    nvcc = None if FRESH else installed_cuda(archs)
    if not nvcc: log("CUDA toolkit: missing, will be downloaded from NVIDIA")
    step("Downloading the missing tools" if not (env and nvcc) else "Downloading GPUMD")
    items, finish = [], None
    if not env: more, finish = compiler_items(); items += more
    if not nvcc: more, nvcc = cuda_items(); items += more
    def source(d):
        top = f"GPUMD-{COMMIT}/"
        unpack(d, B, lambda n: n[len(top):] if n.startswith(top + "src/") else "Si.txt" if n.endswith("nep/Si_2022_NEP4_3body.txt") else n[len(top):] if n.startswith(top + "LICENSES/") else None)
    items.append((SOURCE, None, 27e6, source))
    log(f"Download: {sum(i[2] for i in items) / 1e9:.1f} GB")
    download(items, 0.02, 0.45)
    if finish: step("Unpacking the compiler"); env = finish()
    step("Compiling GPUMD for this graphics card"); part(0.55)
    src = os.path.join(B, "src")
    correct(src)
    compile_(nvcc, env, archs, src)
    for f in glob.glob(os.path.join(OUT, "*")):
        if os.path.isfile(f): os.remove(f)
    shutil.copy(os.path.join(src, EXE), OUT); libraries(nvcc)
    shutil.copytree(os.path.join(B, "LICENSES"), os.path.join(OUT, "LICENSES"), dirs_exist_ok=True)
    with open(os.path.join(OUT, "SOURCE.txt"), "w") as f: f.write(f"GPUMD, compiled on this computer from\n{SOURCE}\nChanged: src/integrate/ensemble_mttk.cu, propagate_box_diagonal: need_scale components are multiplied by expfac * expfac.\n")
    step("Testing GPUMD"); part(0.95); test()
    shutil.rmtree(B, ignore_errors=True)
    log("GPUMD is ready: " + os.path.join(OUT, EXE))


if __name__ == "__main__":
    try: main()
    except SystemExit:
        if not os.environ.get("KEEP"): shutil.rmtree(B, ignore_errors=True)
        raise
