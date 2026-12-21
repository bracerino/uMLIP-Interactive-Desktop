import sys,time,json,collections; sys.path.insert(0,__file__.rsplit("/",1)[0])
from drive import *
t=time.time(); w=Worker(sys.argv[1],log=sys.argv[2]); m=w.open(); print("first run",round(time.time()-t,1),"s; script ms",m["ms"]); print(w.problems())
print(collections.Counter(n["t"] for n in w.nodes())); print("tree bytes",len(json.dumps([m["main"],m["side"]])))
for n in w.nodes():
    if n["t"] in("select","radio","checkbox","button","download","tabs","upload"): print(n["t"],n.get("label",n.get("labels")),n.get("opts",[])[:60] if n["t"]!="select" or len(n["opts"])<30 else len(n["opts"]),n.get("v"))
t=time.time(); w.event({}); print("rerun",round((time.time()-t)*1000,1),"ms")
