"""Release month of the models, shown next to them, and the order of the menus.

The date is when the checkpoint first became public: GitHub / Hugging Face /
Figshare / nequip.net upload, otherwise the paper. Checked 12/2026.
(*) month of the paper or package, the upload itself could not be dated.
NEP files converted to a newer file format keep the date of the original model.

Add new models here; one without an entry is listed without a date.
"""
import re

from .benchmark import score

# (start of the name in the menu as a regular expression, month/year); first match wins
MODELS = [
    # MACE
    (r"MACE-MP-0b3", "12/2024"), (r"MACE-MP-0b2", "11/2024"), (r"MACE-MP-0b ", "04/2024"),
    (r"MACE-MP-0 \(large\)", "01/2024"), (r"MACE-MP-0 ", "12/2023"),
    (r"MACE-MPA-0", "12/2024"), (r"MACE-OMAT-0 \(small\)", "07/2025"), (r"MACE-OMAT-0", "01/2025"),
    (r"MACE-MATPES", "03/2025"), (r"MACE-OFF23", "01/2024"), (r"MACE-OMOL-0", "07/2025"),
    (r"MACE-MDP", "03/2026"), (r"MACE-MH-", "10/2025"), (r"MACE-POLAR-1", "02/2026"),
    (r"uMOF-", "09/2026"),
    # UPET
    (r"UPET PET-MAD-1\.5", "02/2026"), (r"UPET PET-MAD ", "03/2025"),
    (r"UPET PET-(OMAD|OAM|OMat|OMATPES|SPICE)", "01/2026"),                          # (*)
    # CHGNet, SevenNet, MatterSim
    (r"CHGNet-0\.3\.0", "10/2023"), (r"CHGNet-0\.2\.0", "02/2023"),
    (r"SevenNet-Nano", "07/2026"), (r"SevenNet-Omni", "11/2025"),
    (r"SevenNet-(MF-OMPA|OMAT24)", "03/2025"), (r"SevenNet-L3I5", "12/2024"), (r"SevenNet-0", "07/2024"),
    (r"MatterSim-v1\.0\.0", "12/2024"),
    # ORB
    (r"OrbMol-v2", "05/2026"), (r"OrbMol-v1|ORB-v3 .*OMol", "08/2025"), (r"ORB-v3", "04/2025"),
    (r"ORB-v2", "10/2024"),
    # Nequix, Allegro / NequIP
    (r"Nequix-(OAM|OMAT)-1|Nequix-MP-1-PFT", "01/2026"), (r"Nequix-MP-1", "08/2025"),
    (r"Allegro-(OAM|MP)-L", "08/2025"), (r"NequIP-(OAM|MP)-", "02/2026"),
    # GRACE
    (r"GRACE-\dL-SMAX", "03/2026"), (r"GRACE-\dL-OMAT-(medium|large)", "08/2025"),
    (r"GRACE-\dL-OAM", "02/2025"), (r"GRACE-(FS-OAM|FS-OMAT|\dL-OMAT)", "03/2025"),
    (r"GRACE-\dL-MP", "11/2024"),
    # UMA and the other fairchem models
    (r"UMA-S-1\.2\.1", "08/2026"), (r"UMA-S-1\.2", "03/2026"), (r"UMA-[SM]-1\.1", "07/2025"),
    (r"AllScAIP", "05/2026"), (r"eSEN.*OC25", "09/2025"), (r"eSEN.*ODAC25", "08/2025"),  # ODAC25 (*)
    (r"eSEN.*OMol25", "05/2025"),
    # DPA
    (r"DPA4", "08/2026"), (r"DPA-3\.3", "06/2026"), (r"DPA-3\.2", "12/2025"),
    (r"DPA-3\.1", "06/2025"), (r"DPA-2\.4", "04/2025"),                              # both (*)
    # ALIGNN, Prophet, HyFF
    (r"ALIGNN-FF MATPES", "08/2026"), (r"Prophet-", "09/2026"),
    (r"HyFF Mat-|HyFF Mol-", "12/2026"), (r"HyFF ", "11/2026"),
    # NEP
    (r"NEP89", "04/2025"), (r"UNEP-v1", "05/2024"), (r"Carbon NEP4 \(Fan 2024\)", "03/2024"),
    (r"Carbon NEP4 \(Fan 2022\)", "04/2022"), (r"Silicon NEP4", "05/2022"),          # silicon (*)
]
MODELS = [(re.compile(p), d) for p, d in MODELS]
GAP = "\u2003"          # the browser shows what follows as a date on the right


NEWEST, ACCURATE, RECOMMENDED = "Newest", "Accuracy", "Recommended"
ORDERS = (NEWEST, ACCURATE, RECOMMENDED)
STARRED = ("MACE-MP-0b3 (medium)",)         # recommended as well, without a star in app.py


def date(model):
    return next((d for p, d in MODELS if p.match(model)), "")


def recommended(model):
    return "⭐" in model or model.startswith(STARRED)


def _when(d):
    return (int(d[3:]), int(d[:2])) if d else (0, 0)


def _rank(order):
    """What comes first; own (custom) models and those without a value stay at the end."""
    if order == ACCURATE:
        return lambda m: (score(m) or 0, _when(date(m)))
    if order == RECOMMENDED:
        return lambda m: (recommended(m), _when(date(m)))
    return lambda m: _when(date(m))


def _state():
    from .st_api import current_session
    return current_session().state


def order():
    return _state().get("_umlip_order") or NEWEST


def choose_order():
    import streamlit as st
    st.radio("Sort models by", ORDERS, key="_umlip_order", horizontal=True,
             help="**Accuracy** is the CPS of [Matbench Discovery](https://matbench-discovery.materialsproject.org), "
                  "one test of stability, phonons and geometries of crystals (0 to 1, higher is better; 12/2026). "
                  "Models without a number were not tested there, for example those for molecules; "
                  "that does not mean they are worse. **Recommended** is a personal choice.")


def models(family_models):
    """Names of one family in the chosen order."""
    return sorted(family_models, key=_rank(order()), reverse=True)


def _best(family_models):
    return max((score(m) or 0 for m in family_models), default=0)


def family_date(family_models):
    return max((date(m) for m in family_models), key=_when, default="")


def families(all_families):
    def rank(f):
        new = _when(family_date(all_families[f]))
        return (_best(all_families[f]), new) if order() == ACCURATE else new
    return sorted(all_families, key=rank, reverse=True)


def _beside(name, *facts):
    facts = " · ".join(f for f in facts if f)
    return f"{name}{GAP}{facts}" if facts else name


def show(model):
    s = score(model)
    star = " ⭐" if recommended(model) and "⭐" not in model else ""
    return _beside(model + star, f"CPS {s:.2f}" if s else "", date(model))


def show_family(all_families):
    def name(family):
        best = _best(all_families[family]) if order() == ACCURATE else 0
        return _beside(family, f"CPS up to {best:.2f}" if best else "", family_date(all_families[family]))
    return name


def last(menu, options, index):
    """Position of what was chosen before: another order must not change the choice.
    Only the first value of the menu: the menus have fixed keys, so a changing index cannot bring back an old choice."""
    was = _state().get("_umlip_chosen", {}).get(menu)
    return options.index(was) if was in options else index


def chosen(menu, value):
    _state().setdefault("_umlip_chosen", {})[menu] = value
