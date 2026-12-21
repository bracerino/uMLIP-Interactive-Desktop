"""Python side of the interface. Started by the Rust server:

    python worker.py --app <app.py> --workdir <dir> --media <dir>

Speaks JSON lines on stdin/stdout; anything the libraries print goes to stderr.
"""
import argparse
import json
import os
import sys
import threading
import time

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(HERE)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--app", required=True)
    ap.add_argument("--workdir", required=True)
    ap.add_argument("--media", required=True)
    a = ap.parse_args()

    wire = os.fdopen(os.dup(1), "w", encoding="utf-8")
    os.dup2(2, 1)
    # our own input, away from stdin: on Windows everything that looks at stdin
    # (NumPy, subprocess) would hang while this process waits for a line there
    feed = os.fdopen(os.dup(0), "r", encoding="utf-8")
    null = os.open(os.devnull, os.O_RDONLY)
    os.dup2(null, 0)
    os.close(null)
    sys.stdout = sys.stderr
    app = os.path.abspath(a.app)
    media = os.path.abspath(a.media)
    os.makedirs(media, exist_ok=True)
    os.makedirs(a.workdir, exist_ok=True)
    # shim first: `import streamlit` / `import py3Dmol` must find the stand-ins
    sys.path[:0] = [os.path.join(ROOT, "shim"), os.path.dirname(app), ROOT]
    if HERE in sys.path:
        sys.path.remove(HERE)
    sys.argv = [app]
    os.chdir(a.workdir)
    if not os.path.lexists("images"):      # app.py reads images/ from the cwd
        src = os.path.join(os.path.dirname(app), "images")
        try:
            os.symlink(src, "images")
        except OSError:                    # Windows without developer mode
            import shutil
            shutil.copytree(src, "images")
    os.environ.setdefault("MPLBACKEND", "Agg")
    # with Float32 results are NumPy numbers that json refuses; Float64 ones are Python floats
    import json as _json
    refuse = _json.JSONEncoder.default

    def plain(self, o):
        if type(o).__module__ == "numpy" and hasattr(o, "tolist"):
            return o.tolist()
        return refuse(self, o)
    _json.JSONEncoder.default = plain

    lock = threading.Lock()

    def emit(msg):
        line = json.dumps(msg, ensure_ascii=False, separators=(",", ":"), default=str)
        with lock:
            wire.write(line + "\n")
            wire.flush()

    from umlip_engine.session import Session, _real_sleep
    sessions = {}

    def janitor():
        while True:
            _real_sleep(60)
            now = time.monotonic()
            # downloads nobody can reach any more
            used = set().union(*[s.media_refs for s in list(sessions.values())])
            for name in os.listdir(media):
                path = os.path.join(media, name)
                try:
                    if name not in used and time.time() - os.stat(path).st_mtime > 900:
                        os.remove(path)
                except OSError:
                    pass
            for sid, s in list(sessions.items()):
                if (not s.state.get("calculation_running") and s.idle_since
                        and now - s.idle_since > 3600):
                    s.closed = True
                    s.wake.set()
                    sessions.pop(sid, None)
                    emit({"op": "closed", "sid": sid})

    threading.Thread(target=janitor, daemon=True).start()
    emit({"op": "hello", "python": sys.version.split()[0], "prefix": sys.prefix})

    for line in feed:
        try:
            m = json.loads(line)
        except ValueError:
            continue
        op, sid = m.get("op"), m.get("sid")
        if op == "open":
            if sid not in sessions:
                sessions[sid] = Session(sid, app, emit, media)
            sessions[sid].idle_since = None
        elif op == "idle" and sid in sessions:
            sessions[sid].idle_since = time.monotonic()
        elif op == "event" and sid in sessions:
            sessions[sid].post(m)
        elif op == "export":
            try:
                names = sessions[sid].export_structures(m["dir"]) if sid in sessions else []
                emit({"op": "exported", "id": m["id"], "files": names})
            except Exception as exc:
                emit({"op": "exported", "id": m["id"], "error": f"{type(exc).__name__}: {exc}"})
    os._exit(0)


if __name__ == "__main__":
    main()
