"""Every model in app.py has a release month (custom models and QE excepted)."""
import ast, importlib, os, sys
R = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "python")
sys.path[:0] = [R + "/shim", R + "/app", R]
from umlip_engine import releases as r
src = open(R + "/app/app.py", encoding="utf-8").read()
ns = {}
for mod in ("uma", "umof", "dpa", "alignn", "prophet", "hyff", "nep"):
    ns.update(vars(importlib.import_module(f"helpers.{mod}_models")))
for mod in ("quantum_espresso", "mace_mdp"):
    ns.update(vars(importlib.import_module(f"helpers.{mod}")))
for n in ast.parse(src).body:
    if isinstance(n, ast.Assign) and getattr(n.targets[0], "id", "") in ("MACE_OMOL_MODEL_KEY", "MACE_OMOL_URL", "MODEL_FAMILIES"):
        exec(compile(ast.Module([n], []), "app", "exec"), ns)
fam = ns["MODEL_FAMILIES"]
for f in r.families(fam):
    print(f"{r.family_date(fam[f]) or '   -   '}  {f}")
    last = None
    for m in r.models(fam[f]):
        if "-v" in sys.argv:
            print("      ", r.date(m) or "   -   ", m)
missing = [m for f in fam for m in fam[f] if not r.date(m) and "Custom" not in m and f != ns["QE_FAMILY_NAME"]]
print("without a date:", missing)
sys.exit(bool(missing))
