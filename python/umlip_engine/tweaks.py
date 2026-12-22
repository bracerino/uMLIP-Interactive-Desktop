"""Changes to app.py for this interface, applied when it is loaded.

The file itself stays identical to the Streamlit version. Every change names
the exact text it replaces; a group whose text is not found (after an update of
app.py) is left out as a whole and reported, and the original behaviour remains.
"""
import sys
import threading

from . import releases  # noqa: F401  (used by the changed app.py)

# (first text, text it stops before or None, replacement)
GROUPS = {
    "no pointer to the desktop version inside the desktop version": [
        ("SHOW_DESKTOP_BANNER = True\n", None, "SHOW_DESKTOP_BANNER = False\n"),
    ],
    "order of the models and families, release month and accuracy next to them": [
        ("    selected_family = st.selectbox(\n", None, "    _umlip.releases.choose_order()\n    family_names = _umlip.releases.families(MODEL_FAMILIES)\n    selected_family = st.selectbox(\n"),
        ("        index=family_names.index(default_family),\n", None,
         "        index=_umlip.releases.last('family', family_names, family_names.index(default_family)),\n        format_func=_umlip.releases.show_family(MODEL_FAMILIES),\n        key='_umlip_family',\n"),
        ("    family_models = MODEL_FAMILIES[selected_family]\n", None, "    _umlip.releases.chosen('family', selected_family)\n    family_models = MODEL_FAMILIES[selected_family]\n"),
        ("    model_size = family_models[selected_model]\n", None, "    _umlip.releases.chosen(selected_family, selected_model)\n    model_size = family_models[selected_model]\n"),
        ("then pick a specific version below.\"", None, "then pick a specific version below. The date is the release of its newest model.\""),
        ("    model_keys = list(family_models.keys())\n\n    default_model_index = 0\n", None,
         "    model_keys = _umlip.releases.models(family_models)\n\n"
         "    default_model_index = model_keys.index(next(iter(family_models)))\n"),
        ("        model_keys,\n        index=default_model_index\n    )", None,
         "        model_keys,\n        index=_umlip.releases.last(selected_family, model_keys, default_model_index),\n        format_func=_umlip.releases.show,\n        key=f'_umlip_model_{selected_family}',\n    )"),
    ],
    "softer colours in the geometry optimization plots (no red)": [
        ("y=a_changes, marker_color='red'))", None, "y=a_changes, marker_color='#f28e2b'))"),
        ("y=b_changes, marker_color='green'))", None, "y=b_changes, marker_color='#59a14f'))"),
        ("y=c_changes, marker_color='blue'))", None, "y=c_changes, marker_color='#4e79a7'))"),
        ("marker_color=['green' if v < 0 else 'red' for v in volume_changes],", None,
         "marker_color=['#59a14f' if v < 0 else '#f28e2b' for v in volume_changes],"),
        ("                                    name='Energy',\n                                    line=dict(width=2, color='blue'),", None,
         "                                    name='Energy',\n                                    line=dict(width=2, color='#4e79a7'),"),
        ("                                    name='Max Force',\n                                    line=dict(width=2, color='red'),", None,
         "                                    name='Max Force',\n                                    line=dict(width=2, color='#f28e2b'),"),
    ],
    "optimization trajectory can be switched off (the steps are still kept for the convergence check)": [
        ("            if self.save_trajectory:\n                self.trajectory.append(trajectory_step)\n", None,
         "            if self.trajectory is not None:\n                self.trajectory.append(trajectory_step)\n"),
        ("                if self.save_trajectory:\n                    self.trajectory.append(trajectory_step)\n", None,
         "                if self.trajectory is not None:\n                    self.trajectory.append(trajectory_step)\n"),
        ("                            opt_name = optimization_params['optimizer']\n", None,
         "                            logger.trajectory = []   # energy convergence needs the last steps\n"
         "                            opt_name = optimization_params['optimizer']\n"),
        ("                            log_queue.put({\n                                'type': 'complete_trajectory',\n", None,
         "                            if save_traj: log_queue.put({\n                                'type': 'complete_trajectory',\n"),
    ],
    "one calculation at a time": [
        ("                target=run_mace_calculation,\n", None, "                target=_umlip.in_turn(run_mace_calculation),\n"),
    ],
    "only results that exist, trajectories among them": [
        ("                if trajectory:\n                    col1, col2, col3 = st.columns([2, 1, 1])\n", None,
         "                if trajectory:\n                    col1, col2, col3 = st.columns([3, 2, 7])\n"),
        ('"📊 Results & Analysis", "📈 Optimization Trajectories and Convergence"]', None, '"📊 Results & Analysis"]'),
        ("    tab1, tab_qe, tab_st, tab2, tab3, tab4 = _tabs\n", None, "    tab1, tab_qe, tab_st, tab2, tab3 = _tabs\n"),
        ("    tab1, tab_st, tab2, tab3, tab4 = _tabs\n", None, "    tab1, tab_st, tab2, tab3 = _tabs\n"),
        ("        results_tab1, results_tab2, results_tab3, results_tab4, results_tab_eos, results_tab6, results_NEB, results_MD, results_tab5, = st.tabs([",
         "    if st.session_state.results:\n\n        with results_MD:",
         "        (results_tab1, results_tab2, tab4, results_tab3, results_tab4, results_tab_eos, results_tab6,\n"
         "         results_NEB, results_MD, results_tab5) = _umlip.result_tabs()\n"
         "    else:\n        tab4 = _umlip.shown_if(st.session_state.optimization_trajectories)\n\n"),
    ],
    "structures are used as soon as they are uploaded": [
        ("    elif not st.session_state.structures_locked:\n        uploaded_files = st.sidebar", None,
         "    elif True:\n        uploaded_files = st.sidebar"),
        ('            key="structure_uploader"\n        )', None,
         '            key="structure_uploader",\n            disabled=st.session_state.calculation_running,\n        )'),
        ("        if uploaded_files:\n            new_structures = {}", "        if st.session_state.structures:\n            st.success(f\"✅ {len(",
         "        _umlip.sync_structures(uploaded_files, load_structure)\n\n"),
        ("            st.success(f\"✅ {len(st.session_state.structures)} structures loaded and ready to be locked.\")\n", "        col1, col2 = st.columns(2)\n\n        with col1:\n            if st.sidebar.button(\"🔒 Lock",
         "            _n = len(st.session_state.structures)\n"
         "            st.success(f\"✅ {_n} structure{'s' if _n > 1 else ''} ready\")\n\n"),
        ("        with col1:\n            if st.sidebar.button(\"🔒 Lock Structures for Calculation\"", "        with col2:\n            if st.sidebar.button(\"🗑️ Clear All",
         ""),
        ("st.sidebar.button(\"🗑️ Clear All Structures\", type='secondary'):", None,
         "st.session_state.structures and st.sidebar.button(\"🗑️ Clear All Structures\", "
         "help='Also clears the results shown here. Saved files stay.', disabled=st.session_state.calculation_running):\n                _umlip.clear_uploads()"),
        ("**Upload** or **Lock** structure files to begin", None, "Add structure files in the sidebar to begin"),
    ],
    "settings in titled cards, structures next to the illustration": [
        ('white-space:nowrap;">Model Selection</span>', None, 'white-space:nowrap;">Settings</span>'),
        ("    defaults = st.session_state.default_settings\n", None, "    defaults = st.session_state.default_settings\n    _umlip.section('Model')\n"),
        ("    use_qe = is_qe_model(selected_model, model_size)\n", None, "    use_qe = is_qe_model(selected_model, model_size)\n    _umlip.section('Model options')\n"),
        ('    if st.button("🔍 Check available calculators"):', None, "    _umlip.section('Model')\n" '    if st.button("🔍 Check available calculators"):'),
        ("    if not use_qe:\n        cols1, cols2 = st.columns([1, 1])\n", None, "    _umlip.section('Compute')\n    if not use_qe:\n        cols1, cols2 = st.columns([1, 1])\n"),
        ("    uma_settings = None\n    if use_uma:\n", None, "    uma_settings = None\n    _umlip.section('Model options')\n    if use_uma:\n"),
        ("    if (is_mace_family and selected_model not in (MDP_MODEL_KEY", None, "    _umlip.section('Compute')\n    if (is_mace_family and selected_model not in (MDP_MODEL_KEY"),
        ("    col_mult1, col_mult2 = st.columns([1, 1])\n", None, "    _umlip.section('Model options')\n    col_mult1 = col_mult2 = _umlip.part('Model options')\n"),
        ("    col_c1, col_c2 = st.columns([1, 1])\n    with col_c1:\n        st.session_state.thread_count", None,
         "    col_c1, col_c2 = _umlip.part('Compute'), _umlip.part('')\n    with col_c1:\n        st.session_state.thread_count"),
        ("    if ONLINE_MODE:\n        try:\n            today_views", None, "    _umlip.section('About')\n    if ONLINE_MODE:\n        try:\n            today_views"),
        ('    st.sidebar.info(\n        "Try also', None, '    _umlip.part("About").info(\n        "Try also'),
        ('    st.sidebar.markdown("""\n<style>\n.github-btn', None, '    _umlip.part("About").markdown("""\n<style>\n.github-btn'),
        ("    st.sidebar.markdown(_journal_badge_html()", None, "    _umlip.part('About').markdown(_journal_badge_html()"),
        ('        st.sidebar.header("Upload Structure Files")\n', None, "        pass\n"),
        ("uploaded_files = st.sidebar.file_uploader(", None, "uploaded_files = _umlip.part('Structures').file_uploader("),
        ("        _umlip.sync_structures(uploaded_files, load_structure)\n", None,
         "        with _umlip.part('Structures'):\n            _umlip.sync_structures(uploaded_files, load_structure)\n"),
        ("            st.success(f\"✅ {_n} structure", None, "            _umlip.part('Structures').success(f\"✅ {_n} structure"),
        ('st.session_state.structures and st.sidebar.button("🗑️ Clear All Structures"', None,
         'st.session_state.structures and _umlip.part("Structures").button("🗑️ Clear All Structures"'),
        ("Add structure files in the sidebar to begin", None, "Add structure files to begin"),
        ("        col_calc_setup, col_calc_image = st.columns([2, 1.6])\n", None,
         "        col_calc_setup, col_calc_image = _umlip.setup_columns(ONLINE_MODE)\n"),
    ],
    "what to do without a structure": [
        ("          Alternatively, you can select a calculation setup, configure it, generate the standalone\n"
         "          Python script, and run it directly in a folder containing your crystal structure.\"\"\"", None,
         "          <strong>or generate the standalone Python code</strong>: configure a calculation below, generate its\n"
         "          script and run it in a folder containing your crystal structures.\"\"\""),
        ("<code>extended .xyz</code>, <code>.lmp</code>).\n", None, "<code>extended .xyz</code>, <code>.lmp</code>),\n"),
    ],
    "no separate structure preview: every structure has View 3D": [
        ("        col_tutorials, col_preview_toggle = st.columns([2, 1])\n        with col_preview_toggle:\n"
         "            show_preview = st.checkbox(\"Show Structure Preview\", value=False)\n", None,
         "        col_tutorials, show_preview = st.container(), False\n"),
    ],
    "Float32 unless another precision was saved as default": [
        ("    'dtype': \"float64\",\n", None, "    'dtype': \"float32\",\n"),
        ("Float64 is more accurate but uses more memory.\"", None,
         "Float64 is more accurate but uses more memory; recommended for phonons, elastic properties and tight force limits.\""),
    ],
    "run as a job next to the preview": [
        ("        if st.button(\"👁️ Preview Core Code\",\n                     type=\"primary\"):\n", None,
         "        but_local_script = _umlip.run_buttons(calc_type, external_only, ONLINE_MODE) or but_local_script\n"
         "        if _umlip.preview_shown():\n"),
        ("        if (but_script or but_local_script) and calc_type == \"Birch-Murnaghan EOS\":\n", None,
         "        _umlip.scripts_here()\n        if (but_script or but_local_script) and calc_type == \"Birch-Murnaghan EOS\":\n"),
        ("    if external_only:\n        # Per-type label", None,
         "    if external_only and not ONLINE_MODE and calc_type != \"Selected postprocessing scripts\":\n"
         "        _umlip.run_hint(calc_type)\n    elif external_only:\n        # Per-type label"),
    ],
    "scripts of the single calculations on the page Start Calculations": [
        ("            st.divider()\n            st.subheader(\"Generate Standalone MD Script\")\n", None,
         "            _umlip.to_start()\n            st.subheader(\"Generate Standalone MD Script\")\n"),
        ("        if calc_type == \"PET-MAD-DOS\":\n            render_petmad_dos_panel", None,
         "        _umlip.to_setup()\n        if calc_type == \"PET-MAD-DOS\":\n            render_petmad_dos_panel"),
        ("            st.markdown(\"---\")\n            st.subheader(\"Generate Standalone Tensile Test Script\")\n", None,
         "            _umlip.to_start()\n            st.subheader(\"Generate Standalone Tensile Test Script\")\n"),
        ("        if calc_type == \"Finite-T Elastic Properties\":\n            from helpers", None,
         "        _umlip.to_setup()\n        if calc_type == \"Finite-T Elastic Properties\":\n            from helpers"),
        ("            st.markdown(\"---\")\n            st.subheader(\"Generate Standalone Finite-T Elastic Script\")\n", None,
         "            _umlip.to_start()\n            st.subheader(\"Generate Standalone Finite-T Elastic Script\")\n"),
        ("        if calc_type == \"Ion Implantation\":\n            from helpers", None,
         "        _umlip.to_setup()\n        if calc_type == \"Ion Implantation\":\n            from helpers"),
        ("            if ion_params is not None:\n                st.markdown(\"---\")\n", None,
         "            if ion_params is not None:\n                _umlip.to_start()\n                st.subheader(\"Generate Standalone Ion Implantation Script\")\n"),
        ("        if calc_type == \"Energy Grid Scan\":\n            from helpers", None,
         "        _umlip.to_setup()\n        if calc_type == \"Energy Grid Scan\":\n            from helpers"),
        ("                [\"📝 Generate standalone script\", \"📊 Output analysis\"]\n", None,
         "                [\"⚙️ Settings\", \"📊 Output analysis\"]\n"),
        ("                st.markdown(\"---\")\n                st.subheader(\"Generate Standalone Energy Grid Scan Script\")\n", None,
         "                _umlip.to_start()\n                st.subheader(\"Generate Standalone Energy Grid Scan Script\")\n"),
        ("            neb_params = setup_neb_parameters_ui()\n", None,
         "            neb_params = setup_neb_parameters_ui()\n            _umlip.to_start()\n"),
        ("        if calc_type == \"Selected postprocessing scripts\":\n            render_postprocessing_panel()", None,
         "        _umlip.to_setup()\n        if calc_type == \"Selected postprocessing scripts\":\n            render_postprocessing_panel()"),
        # the general buttons of that page generate the same EOS script
        ("            st.markdown(\"---\")\n            st.subheader(\"Generate Standalone Birch–Murnaghan EOS Script\")\n",
         "        if calc_type == \"GA Structure Optimization\":", ""),
        ("        col1, col2, col3 = st.columns(3)\n        with col1:\n            start_calc = st.button(\n", None,
         "        col1, col2, col3 = _umlip.start_columns(calc_type, external_only)\n        with col1:\n            start_calc = st.button(\n"),
        ("            st.caption(\"📝 The standalone MD script is generated in the **Molecular Dynamics** \"\n"
         "                       \"panel of the first tab (**Generate MD Python Script**).\")\n", None, "            pass\n"),
        ("            f\"4. Click **{_generate_button_label}**\\n\"\n", None,
         "            f\"4. {'Click' if calc_type == 'Selected postprocessing scripts' else 'Come back to this page and click'} **{_generate_button_label}**\\n\"\n"),
    ],
    "short name of the citations": [
        ('"📚 Show Model **Citations & GitHub** Repositories"', None, '"📚 Citations & GitHub"'),
        ("(see 'Show Model Citations' in the right corner)", None, "(see 'Citations & GitHub' in the right corner)"),
    ],
    "steady page while a calculation runs": [
        ("if st.session_state.calculation_running:\n    with st.container():\n        col1, col2, col3 = st.columns([1, 2, 1])", "_tab_labels = [", ""),
        ("        st.info(\"🔄 Calculation in progress...\")\n\n        if st.button(\"🛑 Stop Calculation (the current structure will still finish)\", key=\"console_stop\"):", None,
         "        if st.button(\"Stop after the current structure\", key=\"console_stop\"):"),
        ("    max_messages_per_cycle = 10\n", None, "    max_messages_per_cycle = 5000\n    _umlip_log = st.container()\n"),
        ("    if st.session_state.log_messages:\n        render_calculation_log(st.session_state.log_messages)\n\n    if has_new_messages and st.session_state.calculation_running:\n        time.sleep(0.5)\n        st.rerun()\n", None,
         "    with _umlip_log:\n        _umlip.live_log(st.session_state.log_messages)\n"),
        ("if st.session_state.calculation_running:\n    time.sleep(2)\n    st.rerun()", None,
         "if st.session_state.calculation_running:\n    _umlip.live_pause()\n    st.rerun()"),
    ],
}


def apply(src):
    for title, changes in GROUPS.items():
        new = src
        for start, stop, text in changes:
            if new.count(start) != 1:
                print(f"[umlip] app.py changed, not applied: {title} ({start.strip()[:60]!r})", file=sys.stderr)
                break
            a = new.index(start)
            b = a + len(start) if stop is None else new.find(stop, a)
            if b < 0:
                print(f"[umlip] app.py changed, not applied: {title} (end of {start.strip()[:60]!r})", file=sys.stderr)
                break
            new = new[:a] + text + new[b:]
        else:
            src = new
    return src


# ----------------------------------------------------------------------
#  Called from the changed places as `_umlip.…`
# ----------------------------------------------------------------------
def _state():
    from .st_api import current_session
    return current_session().state


SIDEBAR = ("Model", "Model options", "Compute", "", "About")


def part(name):
    """The card `name`: of the sidebar, or "Structures", which setup_columns places."""
    from .st_api import DeltaGenerator, current_session
    run = current_session().run
    if not run.parts:
        for title in (*SIDEBAR, "Structures"):
            run.parts[title] = {"t": "box", "c": [], "card": title or "-"}
        run.sidebar._node["c"].extend(run.parts[t] for t in SIDEBAR)
    return DeltaGenerator(run.parts[name], "main" if name == "Structures" else "sidebar")


def section(name):
    """What follows in the open `with st.sidebar:` goes into this card."""
    from .st_api import current_session
    current_session().run.stack[-1] = part(name)


def setup_columns(online):
    """Calculation types | illustration | structures."""
    import streamlit as st
    if online:
        return st.columns([2, 1.6])
    types, image, files = st.columns([1.1, 1.35, 1.35])
    files._node["c"].append(part("Structures")._node)
    part("Structures")._node["placed"] = True
    return types, image


def keep_structures(run):
    """The page broke before the setup: structures must still be removable."""
    node = run.parts.get("Structures")
    if node and not node.get("placed"):
        run.main._node["c"].append(node)


class AutoRun:
    """A press of "Run as job" / "Run in folder": this run of the page also
    generates the script, and the browser then starts it."""
    BUTTONS = {"k:_umlip_job": "job", "k:_umlip_folder": "folder"}
    # the generators that have their own button in the panel of the calculation
    GENERATORS = {"generate_md_script_button", "generate_tensile_script_button",
                  "generate_finite_t_elastic_script_button", "generate_ion_implantation_script_button",
                  "generate_energy_grid_script_button", "generate_eos_script_button", "gen_neb_full_btn"}

    def __init__(self, how, state):
        self.how, self.found, self.state = how, None, state
        self.before = {k: v for k, v in state.items() if self._mine(k)}

    @staticmethod
    def _mine(key):
        return str(key).startswith("generated_") or key in ("gen_neb_full", "gen_neb_min")

    @classmethod
    def of(cls, clicked, state):
        return cls(cls.BUTTONS[clicked], state) if clicked in cls.BUTTONS else None

    def presses(self, key):
        return key in self.GENERATORS

    def script(self, name, url):
        if self.found is None and not name.startswith("core_"):
            self.found = {"how": self.how, "file": name, "media": url, "base": str(self.state.get(PLACE) or "")}

    def forget(self):
        """The script was made for the job only: the page is as before."""
        for k in [k for k in self.state if self._mine(k)]:
            if k in self.before:
                self.state[k] = self.before[k]
            else:
                del self.state[k]


# these read one structure; with several loaded the first in the folder counts
ONE_STRUCTURE = ("Virtual Tensile Test", "Finite-T Elastic Properties", "Ion Implantation")


def run_hint(calc_type):
    import streamlit as st
    st.info(f"**{calc_type}** runs as a job: press **▶ Run as job** below. Its log, plots and files "
            "appear under **Jobs**, and it continues when this page is closed.")
    if calc_type in ONE_STRUCTURE and len(_state().get("structures") or {}) > 1:
        st.warning(f"**{calc_type}** calculates one structure per job. Several are loaded: "
                   "keep only the one you want.")


def run_buttons(calc_type, external_only, online):
    """Preview | Run as job | Run in folder. True when the script is to be generated further down."""
    import streamlit as st
    from .st_api import current_session
    run = current_session().run
    if online or calc_type == "Selected postprocessing scripts":      # these read files of an earlier calculation
        run.preview = st.container()
        return False
    run.preview, job, folder = st.columns(3)
    ready = bool(_state().get("structures"))
    a = job.button("▶ Run as job", key="_umlip_job", type="run", disabled=not ready,
                   help="Puts the calculation with the current settings and the loaded structures in the job queue. "
                        "The script is generated automatically." if ready else "Add a structure first.")
    b = folder.button("📂 Run in folder…", key="_umlip_folder", type="run",
                      help="Same, for the structures in a folder of yours; the results are saved there.")
    job_place()
    if not (a or b):
        return False
    if external_only or calc_type == "Molecular Dynamics":
        return False                                        # generated in the panel above
    run.auto.found = None                                   # an older script of that panel
    return True


PLACE = "_umlip_jobs_in"


def job_place():
    """Where "Run as job" puts its folders: shown, and can be changed. Remembered next to the jobs."""
    import os
    import streamlit as st
    state = _state()
    usual = os.path.join(os.getcwd(), "jobs")
    note = os.path.join(usual, ".place")
    if not str(state.get(PLACE) or "").strip():
        try:
            with open(note, encoding="utf-8") as f:
                state[PLACE] = f.read().strip() or usual
        except OSError:
            state[PLACE] = usual

    def keep():
        os.makedirs(usual, exist_ok=True)
        with open(note, "w", encoding="utf-8") as f:
            f.write(str(state.get(PLACE) or "").strip())
    path, choose = st.columns([5, 1], vertical_alignment="bottom")
    path.text_input("Run as job saves to", key=PLACE, on_change=keep,
                    help="Every job gets its own subfolder here, named by date and calculation. "
                         "The folder is created if needed. Empty the field for the usual one.")
    choose.button("📁 Change…", key="_umlip_jobs_choose")


def preview_shown():
    """The button shows and hides the code. While shown, the code is made anew in every run, so it follows the settings."""
    from .st_api import current_session
    state = _state()

    def switch():
        state["_umlip_preview"] = not state.get("_umlip_preview")
    shown = bool(state.get("_umlip_preview"))
    current_session().run.preview.button("🙈 Hide Core Code" if shown else "👁️ Preview Core Code", key="_umlip_preview_button",
                                         type="primary", on_click=switch)
    if not shown:
        state["core_preview_code"] = None
    return shown


def to_start():
    """What follows (a script generator) is shown on the page "Start Calculations"."""
    from .st_api import DeltaGenerator, current_session
    run = current_session().run
    if run.scripts is None:
        run.scripts = {"t": "box", "c": []}
        run.setup = run.stack[-1]
    run.stack[-1] = DeltaGenerator(run.scripts, "main")


def to_setup():
    from .st_api import current_session
    run = current_session().run
    if run.scripts is not None:
        run.stack[-1] = run.setup


def scripts_here():
    from .st_api import current_session
    run = current_session().run
    if run.scripts is not None:
        run.stack[-1]._node["c"].append(run.scripts)


def start_columns(calc_type, external_only):
    """Start | the two general script buttons. Those that cannot be used are left out."""
    import streamlit as st
    if external_only or calc_type == "Molecular Dynamics":
        return st.container() if not external_only else shown_if(False), shown_if(False), shown_if(False)
    return st.columns(3)


def shown_if(there):
    """A container on the page, or one that is filled but never shown."""
    import streamlit as st
    from .st_api import DeltaGenerator
    return st.container() if there else DeltaGenerator({"t": "box", "c": []}, "main")


def result_tabs():
    """Tabs for the results that exist, in a fixed order; the others stay hidden."""
    import streamlit as st
    s = _state()
    res = s["results"]

    def ok(key):
        return any((r.get(key) or {}).get("success") for r in res)

    tabs = [
        ("📊 Energies", True),
        ("🔧 Geometry optimization", any(r["calc_type"] == "Geometry Optimization" and r["energy"] is not None for r in res)),
        ("📈 Trajectories & convergence", any(s.get("optimization_trajectories", {}).values())),
        ("🧱 Elastic properties", ok("elastic_results")),
        ("🎵 Phonons", ok("phonon_results")),
        ("📈 Birch-Murnaghan EOS", any(r.get("eos_results") for r in res)),
        ("🧬 GA optimization", any(r.get("ga_results") for r in res)),
        ("⛰️ NEB", any(r.get("neb_results") for r in res)),
        ("🌡️ Molecular dynamics", any(r.get("md_results") for r in res)),
        ("⏱️ Computation times", bool(s.get("computation_times"))),
    ]
    shown = iter(st.tabs([name for name, there in tabs if there]))
    return [next(shown) if there else shown_if(False) for _, there in tabs]


def _view(name, structure):
    """Formula and a POSCAR for the 3D view in the browser."""
    info = f"{structure.composition.formula.replace(' ', '')} · {len(structure)} atoms"
    if len(structure) > 50000 or not structure.is_ordered:
        return info, None
    from pymatgen.io.vasp import Poscar
    return info, {"name": f"{name}.vasp", "text": str(Poscar(structure.copy(), comment=name))}


def sync_structures(files, load):
    """Keep st.session_state.structures equal to the uploaded files.

    Each file is parsed once; taking a file off the list takes its structure out.
    """
    import streamlit as st
    s = _state()
    known = s.setdefault("_umlip_files", {})        # file id -> (name, error, info, view)
    files = list(files or [])
    if not s.get("calculation_running"):
        ids = {f.file_id for f in files}
        for fid in [i for i in known if i not in ids]:
            name = known.pop(fid)[0]
            if not any(k[0] == name for k in known.values()):
                s["structures"].pop(name, None)
        new = [f for f in files if f.file_id not in known]
        bar = st.progress(0.0, text="Reading structures…") if len(new) > 5 else None
        for i, f in enumerate(new):
            box = st.container()
            try:
                with box:
                    s["structures"][f.name] = load(f)
                try:
                    view = _view(f.name, s["structures"][f.name])
                except Exception:
                    view = ("", None)
                known[f.file_id] = (f.name, None, *view)
            except Exception as exc:
                known[f.file_id] = (f.name, str(exc) or "the format was not recognised", "", None)
            box._node["c"].clear()                  # the message is shown below
            if bar is not None:
                bar.progress((i + 1) / len(new), text=f"Reading structures… {i + 1} of {len(new)}")
        if bar is not None:
            bar._node.clear()
            bar._node.update(t="box", c=[])
        s["structures_locked"] = bool(s["structures"])
    from .st_api import current_session
    session = current_session()
    node = session.upload_nodes.get("structure_uploader")
    if node:
        node["examples"] = True
    for item in session.upload_nodes.get("structure_uploader", {}).get("v", []):
        _, error, info, view = known.get(item["id"], ("", None, "", None))
        item.update(info=info, bad=bool(error))
        if view:
            item["data"] = session.blob(view)
    for name, error, *_ in known.values():
        if error:
            st.error(f"**{name}** could not be read: {error}")


def clear_uploads():
    from .st_api import current_session
    session = current_session()
    session.values["k:structure_uploader"] = []
    session.state["_umlip_files"] = {}
    session.state["structures_locked"] = False


_calculating = threading.Lock()
_waiting = set()


def in_turn(calculate):
    """Calculations of different tabs run one after another.

    Loading a model traces it with torch.fx, which patches torch for the whole
    process: an evaluation in another thread then fails with "module is not
    installed as a submodule". Background jobs are processes and not affected.
    """
    def run(*args, **kwargs):
        log_queue, stop = args[8], args[9]
        if not _calculating.acquire(blocking=False):
            _waiting.add(id(log_queue))
            log_queue.put("Waiting for the calculation in another tab to finish…")
            try:
                while not _calculating.acquire(timeout=0.3):
                    if stop.is_set():
                        log_queue.put("CALCULATION_FINISHED")
                        return
            finally:
                _waiting.discard(id(log_queue))
        try:
            calculate(*args, **kwargs)
        finally:
            _calculating.release()
    return run


def live_log(messages):
    import streamlit as st
    if messages:
        st._log(messages)


def live_pause():
    from .st_api import current_session
    current_session().live_pause()


def run_state(s):
    """What the progress bar of the interface shows; without a run: are there results."""
    if not s.get("calculation_running"):
        for k in ("current_md_info", "current_tensile_info"):
            if s.get(k):                    # or the next run starts with the old numbers
                s[k] = {}
        return {"ok": any(not r.get("error") for r in s.get("results") or ())}
    total = s.get("current_structure_progress") or {}
    out = {"start": s.get("total_calculation_start_time") if total else None,    # else: of the previous run
            "title": total.get("name") or "Starting…",
           "item": total.get("current", 0) + 1 if total else None, "items": total.get("total")}
    frac, left, text = None, None, ""
    opt, md, ga = s.get("current_optimization_info") or {}, s.get("current_md_info") or {}, s.get("ga_progress_info") or {}
    if opt.get("is_optimizing"):
        frac = opt.get("current_step", 0) / max(1, opt.get("max_steps") or 1)
        text = f"Optimization step {opt.get('current_step', 0)} (limit {opt.get('max_steps')})"
        if "current_max_force" in opt:
            text += f" · max force {opt['current_max_force']:.4f} eV/Å (target {opt['fmax']:g})"
        frac = None                         # the step limit says nothing about the end
    elif md and md.get("structure") == total.get("name"):
        frac, left = md.get("progress") or 0, md.get("estimated_remaining_time")
        text = f"MD step {md['step']:,} of {md['total_steps']:,} · {md['temperature']:.0f} K"
    elif (s.get("current_tensile_info") or {}).get("structure") == total.get("name") and total:
        t = s["current_tensile_info"]
        if t.get("total_steps"):
            frac = min(1.0, t["step"] / t["total_steps"])
        left = t.get("estimated_remaining_time")
        text = f"Step {t['step']:,} · strain {t['strain_percent']:.2f}% · stress {t['stress_GPa']:.2f} GPa"
    elif ga:
        text = f"Run {ga['run_id'] + 1} · generation {ga['generation']} · structure {ga['current_structure']} of {ga['total_structures']}"
    if id(s.get("log_queue")) in _waiting:
        out["title"], text = "Waiting", "A calculation in another tab is running; this one starts after it"
    n = total.get("total") or 0
    if n:
        out["frac"] = min(1.0, (total.get("current", 0) + (frac or 0.0)) / n)
        out["known"] = frac is not None or n > 1
    out["text"], out["left"] = text, left
    return out
