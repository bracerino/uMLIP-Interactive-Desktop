"""Small client for worker.py, used by the checks in this folder."""
import json, os, queue, subprocess, sys, tempfile, threading, time, uuid
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))


class Worker:
    def __init__(self, python, workdir=None, env=None, log=None):
        self.workdir = workdir or tempfile.mkdtemp(prefix="umlip_t_")
        self.p = subprocess.Popen([python, ROOT + "/python/umlip_engine/worker.py", "--app", ROOT + "/python/app/app.py",
                                   "--workdir", self.workdir, "--media", self.workdir + "/.media"],
                                  stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True,
                                  stderr=open(log or os.devnull, "w"), env={**os.environ, **(env or {})})
        self.q, self.seq, self.blobs, self.sid = queue.Queue(), 0, {}, uuid.uuid4().hex
        threading.Thread(target=lambda: [self.q.put(json.loads(l)) for l in self.p.stdout] + [self.q.put(None)], daemon=True).start()

    def send(self, **m):
        self.p.stdin.write(json.dumps({"sid": self.sid, **m}) + "\n"); self.p.stdin.flush()

    def wait(self, timeout=90, done=True):
        end = time.time() + timeout
        while True:
            m = self.q.get(timeout=max(0.01, end - time.time()))
            if m is None:
                raise RuntimeError("worker died")
            if m["op"] == "tree":
                self.blobs.update(m["blobs"]); self.tree = m
                if m["ack"] >= self.seq and (m["done"] or not done):
                    return m

    def open(self, **k):
        self.send(op="open"); return self.wait(**k)

    def event(self, changes=None, click=None, **k):
        self.seq += 1
        self.send(op="event", seq=self.seq, changes=changes or {}, click=click); return self.wait(**k)

    def nodes(self, t=None):
        out = []
        def walk(n):
            if t is None or n["t"] == t: out.append(n)
            for c in n.get("c", []): walk(c)
        walk(self.tree["main"]); walk(self.tree["side"]); return out

    def find(self, t, label):
        r = [n for n in self.nodes(t) if label in n.get("label", "")]
        if not r: raise KeyError((t, label))
        return r[0]

    def body(self, n, k="body"):
        v = n.get(k); return self.blobs[v["$b"]] if isinstance(v, dict) and "$b" in v else v

    def pick(self, t, label, opt, **k):
        n = self.find(t, label); return self.event({n["wid"]: [o.split("\u2003")[0] for o in n["opts"]].index(opt)}, **k)

    def problems(self):
        return [n["head"] for n in self.nodes("exception")]

    def close(self):
        self.p.kill()
