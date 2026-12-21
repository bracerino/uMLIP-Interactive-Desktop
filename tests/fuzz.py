"""Change many widgets at random for every calculation type; report exceptions.

  fuzz.py <python> <shard> <nshards> [family]
"""
import random, sys, time; sys.path.insert(0, __file__.rsplit("/", 1)[0])
from drive import *; from parity import CALCS, DATA, FILES
py, i, n = sys.argv[1], int(sys.argv[2]), int(sys.argv[3]); rnd = random.Random(i); end = time.time() + 50
w = Worker(py); w.open(); up = w.find("upload", "Upload structure files")
w.event({up["wid"]: [{"id": f, "name": f, "size": 1, "path": f"{DATA}/{f}"} for f in FILES]})
if len(sys.argv) > 4: w.pick("select", "Model Family", sys.argv[4])
seen, count, slow = set(), 0, 0
SKIP = ("Model Family", "Calculation Type", "Show Model")
mine = CALCS[i::n]
for k, c in enumerate(mine):
    # a randomly chosen special model (MACE-MDP) offers one calculation type only
    if len(sys.argv) <= 4: w.pick("select", "Select MACE Model", "MACE-MP-0 (small) - Original")
    w.pick("radio", "Calculation Type", c); stop = time.time() + (end - time.time()) / (len(mine) - k)
    while time.time() < stop:
        # a background file upload or a heavy action is not what is tested here
        ws = [x for x in w.nodes() if x.get("wid") and not x.get("disabled") and x["t"] not in ("button", "download", "upload", "text_input", "text_area") and not any(s in x["label"] for s in SKIP)]
        x = rnd.choice(ws); t = x["t"]
        if t == "checkbox": v = not x["v"]
        elif t in ("select", "radio", "select_slider"):
            if not x["opts"]: continue
            v = rnd.randrange(len(x["opts"]))
        elif t == "multiselect": v = rnd.sample(range(len(x["opts"])), min(2, len(x["opts"])))
        elif t == "number":
            lo, hi, st = x["min"], x["max"], x["step"]; v = (x["v"] or 0) + rnd.choice([-1, 1, 3]) * st
            v = min(max(v, lo if lo is not None else v), hi if hi is not None else v)
        elif t == "slider":
            if isinstance(x["v"], list): continue
            v = rnd.choice([x["min"], x["max"], x["v"]])
        else: continue
        t0 = time.time(); w.event({x["wid"]: v}, timeout=40); slow = max(slow, time.time() - t0); count += 1
        for e in w.problems():
            if (c, e) not in seen: seen.add((c, e)); print("EXC", c, "|", x["label"], "=", v, "|", e[:220], flush=True)
print(f"shard {i}: {count} changes, {len(mine)} types, {len(seen)} distinct exceptions, slowest {slow*1000:.0f} ms"); w.close()
