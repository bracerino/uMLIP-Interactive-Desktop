# Building and developing uMLIP-Interactive Desktop

The interface is written in Rust (server: axum; page: WebAssembly). The MLIPs, ASE and the script generators stay in Python.

## Start

```bash
./build.sh     # once; needs Rust (https://rustup.rs)
./run.sh       # opens http://localhost:8600
```

Python environments named `*_env` are found in this folder and in `../mace-md-gui`; switch between
them in the top bar. Other places: `./run.sh --envs /path/to/folder` or `--python /path/to/env/bin/python`.
Streamlit does not have to be installed in them.

| Option | |
|---|---|
| `--port 8600` | port |
| `--workdir DIR` | results, saved defaults and jobs (default `workspace/`) |
| `--online` | public demo: script generation only |
| `--host 0.0.0.0` | reachable from other machines. There is no password and the interface runs code: trusted networks only |

Do not point `--workdir` at a folder with your structures: `app.py` briefly stores an uploaded file
there under its own name and then deletes it.

## What is added

- **▶ Run as job** next to every generated Python script: runs in its own folder (`workspace/jobs/`) with the
  loaded structures, live log, stop button, output files. Jobs continue when the page or server is closed.
- **Viewer**: structures, XYZ trajectories with energy plot, numeric tables, Plotly figures.
- **Find** (Ctrl+K), dark theme, resizable sidebar, live CPU/RAM/GPU; a page reload keeps the session.

- **Job queue:** *Run as job* puts a script in the queue; one runs at a time (*Run at once* in the Jobs panel changes it).
  Files of a job are grouped by structure and kind; finished jobs can be removed from the list.
  Waiting jobs survive a restart; the app has to run for the next one to start.
- **Run in folder…** next to *Run as job* runs the generated script on all structures of a folder you choose (a new or empty one gets the loaded structures);
  results, script and log are saved there.
- **Structures** are used as soon as they are dropped in; no accepting or locking. Three examples can be loaded with one click. Each has a **View 3D** button.
- **Progress bar** at the bottom of every tab while a calculation runs. Calculations of several tabs take turns
  (use *Run as job* and *Run at once* for parallel ones).
- **Results** shows only what was calculated, optimization trajectories included.
- **Models** can be sorted by release (`python/umlip_engine/releases.py`; add new models there), by accuracy (CPS of
  Matbench Discovery, `python/umlip_engine/benchmark.py`; only the exact checkpoints tested there) or by recommendation.
- **Run as job** and **Run in folder…** generate the script and start it, for every calculation type. The folder
  below the buttons is where **Run as job** makes a subfolder per job.

## Installers for Windows and Ubuntu

`packaging/package.sh` makes them in `out/` (run it on Linux after `./build.sh`; its head lists the tools it needs):

- `uMLIP-Interactive-<version>-Setup.exe`: Windows 10/11, for the current user, no administrator rights
- `umlip-interactive_<version>_amd64.deb`: `sudo apt install ./umlip-interactive_<version>_amd64.deb`

**Release on GitHub:** raise `version` in `Cargo.toml`, commit, then `git tag v<version> && git push && git push --tags`.
`.github/workflows/release.yml` builds both installers on GitHub and publishes them as a pre-release of that tag.
*Run workflow* on the Actions page builds them without a release (download from the run).

On the first start the user ticks the model families; **Models** in the top bar adds or removes them later. Python and the
packages are downloaded by `uv` (included), nothing else has to be installed. Environments go to
`models` in the folder chosen in the Windows setup, or to `~/.local/share/umlip-interactive` on Ubuntu (another folder can be chosen before the first one),
results to `uMLIP-Interactive` in the home folder. The program ends by itself about 15 seconds after its last window is closed (30 minutes if the whole browser was ended abruptly), unless something is still running; the power
button in the top bar ends it at once.

The families are in `envs/families.json`, their fixed package versions in `envs/lock/`, made by
`envs/lock.py ../mace-md-gui` from the requirements files. Run it again after changing those.
HyFF is Linux only.

NEP can be installed for scripts only or **with GPUMD**. Then `envs/gpumd/build.py` uses the C++ compiler and CUDA toolkit of
the computer, or downloads what is missing (no administrator rights; on Ubuntu `g++` has to be there), compiles a fixed GPUMD
version (with one correction, see `correct` there) for the graphics card into `gpumd` next to the environments, tests it and deletes the downloaded tools.

## Online version (generation of scripts only)

```bash
python3 -m venv online_env && online_env/bin/pip install -r requirements-online.txt
./build.sh
./run.sh --online --no-browser --python "$PWD/online_env/bin/python"
```

It listens on 127.0.0.1:8600; put a web server with HTTPS in front that forwards WebSockets and the `Host` header.
Never expose it without `--online`: visitors could run programs. Streamlit Cloud cannot host it.

## Layout

| | |
|---|---|
| `envs`, `packaging` | installable environments, installers |
| `crates/server` | web server, Python process, uploads, jobs |
| `crates/web` | page: widgets, plots, 3D view |
| `crates/core` | CIF / POSCAR / XYZ / LAMMPS readers |
| `python/app` | copy of the Streamlit app's Python code, with a few corrections made only here |
| `python/umlip_engine/tweaks.py` | the few places of `app.py` that are changed when it is loaded; a change that no longer fits a newer `app.py` is skipped and reported in the terminal |
| `python/shim`, `python/umlip_engine` | replaces `import streamlit`: records the page for the Rust side |

After changing the original app: `scripts/sync_python.sh`, then restart. Corrections made only in `python/app` are kept
(merged); if both sides changed the same lines, it stops and shows where. No Rust changes are needed unless
it uses a Streamlit element that was not used before.

## Tests

```bash
cargo test -p umlip-core
PY=../mace-md-gui/mace_env/bin/python      # needs streamlit, for the comparison
mkdir -p /tmp/par; for m in shim streamlit; do $PY tests/parity.py $m 0 1 /tmp/par/${m}_0.json; done
$PY tests/parity.py compare /tmp/par       # generated scripts are identical
python3 tests/fuzz.py $PY 0 1              # random widget changes, no exceptions
$PY tests/releases.py                      # every model has a release month
```
