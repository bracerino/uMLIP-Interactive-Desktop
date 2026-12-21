"""One browser session: runs app.py and ships the recorded element tree."""
import json
import os
import sys
import threading
import time
import traceback
import types

from . import st_api, tweaks
from .st_api import DeltaGenerator, RerunException, StopException, _h

_real_sleep = time.sleep


def _drop_meters():
    """The top bar shows CPU/RAM/GPU live, so the app's own row is not drawn."""
    try:
        from helpers import monitor_resources as m
    except Exception:
        return
    for name in ("detailed", "lightweight", "minimal"):
        setattr(m, f"display_system_monitoring_{name}", lambda: None)
FLUSH_EVERY = 0.25
_code = {}
# One page script at a time: app.py keeps uploads under their own name in the
# working folder while it reads them, so two tabs would delete each other's file.
_turn = threading.Lock()


def _app_code(path):
    """Compiled app.py, recompiled when the file changes."""
    stamp = os.stat(path).st_mtime_ns
    if _code.get("stamp") != stamp:
        with open(path, encoding="utf-8") as fh:
            _code.update(code=compile(tweaks.apply(fh.read()), path, "exec"), stamp=stamp)
    return _code["code"]


def _sleep(seconds):
    """time.sleep for page threads: an interface event ends the wait at once."""
    session = getattr(st_api._tls, "session", None)
    if session is None or session.run is None:
        return _real_sleep(seconds)
    session.run.flush(session)
    _turn.release()
    try:
        woken = session.wake.wait(max(0.0, seconds))
    finally:
        _turn.acquire()
    if woken:
        raise RerunException()


time.sleep = _sleep


class Run:
    def __init__(self, clicked=None):
        self.clicked = clicked
        self.main = DeltaGenerator({"t": "box", "c": []}, "main")
        self.sidebar = DeltaGenerator({"t": "box", "c": []}, "sidebar")
        self.stack = [self.main]
        self.seen, self.widgets, self.refs, self.media = {}, set(), set(), set()
        self.auto = None
        self.scripts = None                 # script generators, shown at the run buttons
        self.parts = {}                     # cards of the page, see tweaks.part
        self.final, self.began = False, time.monotonic()
        self.last_flush = time.monotonic()

    def touched(self, session):
        if session.wake.is_set() and self.clicked is None:
            raise RerunException()
        # a running calculation refreshes the page all the time: only whole pages
        live = session.state.get("calculation_running") and self.clicked is None
        if not live and time.monotonic() - self.last_flush > FLUSH_EVERY:
            self.flush(session)

    def flush(self, session, done=False, ms=None):
        session.send_tree(self, done, ms)
        self.last_flush = time.monotonic()


class Session:
    def __init__(self, sid, app_path, emit, media_dir):
        self.sid, self.app_path, self.emit, self.media_dir = sid, app_path, emit, media_dir
        self.state, self.values, self.meta = {}, {}, {}
        self.run = None
        self.lock = threading.Lock()
        self.events, self.wake = [], threading.Event()
        self.ack, self.sent, self.pending_blobs, self.toasts = 0, set(), {}, []
        self.last_used = time.monotonic()
        self.closed, self.idle_since, self.media_refs = False, None, set()
        self.upload_nodes = {}
        self.start = None                   # a generated script the browser starts next
        self.thread = threading.Thread(target=self._loop, daemon=True, name=f"page-{sid[:6]}")
        self.thread.start()

    # -- called by the recorder ------------------------------------------
    def blob(self, value):
        raw = json.dumps(value, ensure_ascii=False, separators=(",", ":"), default=str)
        key = _h(raw)
        self.run.refs.add(key)
        if key not in self.sent and key not in self.pending_blobs:
            self.pending_blobs[key] = value
        return {"$b": key}

    def media(self, data, name):
        key = _h(data)
        self.run.media.add(key)
        path = os.path.join(self.media_dir, key)
        if not os.path.exists(path):
            tmp = f"{path}.{threading.get_ident()}"
            with open(tmp, "wb") as fh:
                fh.write(data)
            os.replace(tmp, path)
        else:
            os.utime(path)
        return key

    def toast(self, text):
        self.toasts.append(text)

    def send_tree(self, run, done, ms=None):
        if run.auto:
            if not done:
                return
            if run.auto.found:
                # the page of this run shows the script; the next one does not
                self.start = run.auto.found
                run.auto.forget()
                self.wake.set()
                return
            self.start = {"how": run.auto.how}
        start = None
        if done:
            start, self.start = self.start, None
            if start and start.get("media"):
                run.media.add(start["media"])
        if done:
            self.sent &= run.refs
            self.media_refs = run.media
        self.sent |= set(self.pending_blobs)
        blobs, self.pending_blobs = self.pending_blobs, {}
        toasts, self.toasts = self.toasts, []
        self.emit({"op": "tree", "sid": self.sid, "done": done, "ack": self.ack, "ms": ms,
                   "running": bool(self.state.get("calculation_running")), "run": tweaks.run_state(self.state),
                   "auto": start,
                   "main": run.main._node, "side": run.sidebar._node,
                   "refs": sorted(run.refs) if done else None, "blobs": blobs, "toasts": toasts})

    def live_pause(self):
        """End of a page during a calculation: show it, wait, go on."""
        took = time.monotonic() - self.run.began
        self.run.flush(self, done=True, ms=round(took * 1000, 1))
        self.run.final = True
        _turn.release()
        try:
            # long trajectories make heavy pages; never use more than ~1/6 of the time
            self.wake.wait(max(0.5, 5 * took))
        finally:
            _turn.acquire()

    # -- events ----------------------------------------------------------
    def post(self, event):
        with self.lock:
            self.events.append(event)
            self.last_used = time.monotonic()
            self.wake.set()

    def _take(self):
        """Apply queued changes; stop at the first click (one click per run)."""
        clicked, callbacks = None, []
        with self.lock:
            while self.events and clicked is None:
                ev = self.events.pop(0)
                self.ack = max(self.ack, ev.get("seq", 0))
                for wid, raw in (ev.get("changes") or {}).items():
                    meta = self.meta.get(wid)
                    if meta is None or "parse" not in meta:
                        continue
                    try:
                        value = meta["parse"](raw)
                    except Exception:
                        continue
                    old = self.values.get(wid)
                    self.values[wid] = value
                    if meta["key"] is not None and meta["kind"] != "upload":
                        self.state[meta["key"]] = value
                    if meta["on_change"] and not _same(old, value):
                        callbacks.append(meta)
                click = ev.get("click")
                if click and click in self.meta:
                    clicked = click
                    if self.meta[click]["on_change"]:
                        callbacks.append(self.meta[click])
            if not self.events:
                self.wake.clear()
        return clicked, callbacks

    def _loop(self):
        st_api.bind_session(self)
        _drop_meters()
        first = True
        while not self.closed:
            if not first:
                self.wake.wait()
            first = False
            if self.closed:
                return
            again = True
            while again and not self.closed:
                again = self._run_once()

    def _run_once(self):
        with _turn:
            again = self._script()
        if again:
            _real_sleep(0.005)
        return again or self.wake.is_set()

    def _script(self):
        clicked, callbacks = self._take()
        run = self.run = Run(clicked)
        run.auto = tweaks.AutoRun.of(clicked, self.state)
        start = time.perf_counter()
        again = False
        try:
            for meta in callbacks:
                meta["on_change"](*meta["args"], **meta["kwargs"])
            module = types.ModuleType("__main__")
            module.__file__ = self.app_path
            module._umlip = tweaks
            sys.modules["__main__"] = module
            exec(_app_code(self.app_path), module.__dict__)
        except RerunException:
            again = True
        except (StopException, SystemExit):
            pass
        except BaseException as exc:
            traceback.print_exc()
            run.stack = [run.main]
            run.clicked = run.clicked or "error"      # do not interrupt the report
            tweaks.keep_structures(run)
            run.main.exception(exc)
        if clicked and self.meta.get(clicked, {}).get("key") is not None:
            self.state[self.meta[clicked]["key"]] = False
        if not run.final:
            run.flush(self, done=not again, ms=round((time.perf_counter() - start) * 1000, 1))
        self.run = None
        return again

    # -- helpers for the server ------------------------------------------
    def export_structures(self, folder):
        """Write the loaded structures into a job folder: the original files, or
        POSCARs where the generated scripts do not read the original format."""
        import shutil
        originals = {r["name"]: r["path"] for w, v in self.values.items()
                     if self.meta.get(w, {}).get("kind") == "upload" for r in (v or [])}
        names = []
        for name, structure in dict(self.state.get("structures") or {}).items():
            base = os.path.basename(str(name)) or "structure.vasp"
            target = os.path.join(folder, base)
            readable = base.startswith("POSCAR") or base.endswith((".cif", ".vasp", ".poscar", ".xyz", ".extxyz"))
            if readable and name in originals and os.path.exists(originals[name]):
                shutil.copyfile(originals[name], target)
            else:
                from pymatgen.io.vasp import Poscar
                stem = base if readable and not base.endswith((".cif", "xyz")) else os.path.splitext(base)[0] + ".vasp"
                if stem in names or (stem != base and stem in self.state["structures"]):
                    stem = base + ".vasp"
                Poscar(structure.copy()).write_file(os.path.join(folder, stem))
                base = stem
            names.append(base)
        return names


def _same(a, b):
    try:
        return type(a) is type(b) and bool(a == b)
    except Exception:
        return False
