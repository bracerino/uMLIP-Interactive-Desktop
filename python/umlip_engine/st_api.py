"""The recorded `st.*` API: element tree, widgets and session state."""
import hashlib
import io
import json
import numbers
import textwrap
import threading

_tls = threading.local()


class StopException(BaseException):
    pass


class RerunException(BaseException):
    pass


def stop():
    raise StopException()


def rerun(*_a, **_k):
    raise RerunException()


def _h(*parts):
    m = hashlib.blake2b(digest_size=9)
    for p in parts:
        m.update(p if isinstance(p, bytes) else str(p).encode("utf-8", "replace"))
        m.update(b"\0")
    return m.hexdigest()


# ----------------------------------------------------------------------
#  Session state
# ----------------------------------------------------------------------
class _Detached:
    """Session seen by threads that do not belong to a page (calculations)."""
    def __init__(self):
        self.state, self.run = {}, None


_detached = _Detached()


def current_session():
    return getattr(_tls, "session", None) or _detached


def bind_session(session):
    _tls.session = session


class _StateProxy:
    """st.session_state of whichever session the calling thread belongs to."""
    def _d(self):
        return current_session().state

    def __getitem__(self, k):
        try:
            return self._d()[k]
        except KeyError:
            raise KeyError(f'st.session_state has no key "{k}".') from None

    def __setitem__(self, k, v):
        self._d()[k] = v

    def __delitem__(self, k):
        del self._d()[k]

    def __getattr__(self, k):
        if k.startswith("__"):
            raise AttributeError(k)
        try:
            return self._d()[k]
        except KeyError:
            raise AttributeError(f'st.session_state has no attribute "{k}".') from None

    def __setattr__(self, k, v):
        self._d()[k] = v

    def __delattr__(self, k):
        try:
            del self._d()[k]
        except KeyError:
            raise AttributeError(k) from None

    def __contains__(self, k):
        return k in self._d()

    def __iter__(self):
        return iter(list(self._d()))

    def __len__(self):
        return len(self._d())

    def get(self, k, default=None):
        return self._d().get(k, default)

    def setdefault(self, k, default=None):
        return self._d().setdefault(k, default)

    def update(self, *a, **k):
        self._d().update(*a, **k)

    def pop(self, k, *default):
        return self._d().pop(k, *default)

    def keys(self):
        return list(self._d().keys())

    def values(self):
        return list(self._d().values())

    def items(self):
        return list(self._d().items())

    def clear(self):
        self._d().clear()

    def to_dict(self):
        return dict(self._d())


session_state = _StateProxy()
query_params = {}
secrets = {}


def set_page_config(*_a, **_k):
    pass


def _passthrough(*args, **_k):
    if args and callable(args[0]):
        return args[0]
    return lambda f: f


cache_data = cache_resource = fragment = _passthrough


class UploadedFile(io.BytesIO):
    def __init__(self, rec):
        with open(rec["path"], "rb") as fh:
            super().__init__(fh.read())
        self.name = rec["name"]
        self.size = rec.get("size", len(self.getbuffer()))
        self.type = rec.get("type") or "application/octet-stream"
        self.file_id = rec["id"]


# ----------------------------------------------------------------------
#  Values -> JSON
# ----------------------------------------------------------------------
def _clean(text):
    return textwrap.dedent(str(text)).strip()


def _num(v):
    """Plain int/float of a (numpy) number; None and bool pass through."""
    if v is None or isinstance(v, bool):
        return v
    if isinstance(v, numbers.Integral):
        return int(v)
    return float(v)


def _cell(v):
    import math
    if v is None:
        return None
    if isinstance(v, bool) or type(v).__name__ == "bool_":
        return bool(v)
    if isinstance(v, numbers.Integral):
        return int(v)
    if isinstance(v, numbers.Real):
        f = float(v)
        return f if math.isfinite(f) else None
    s = str(v)
    return None if s in ("NaT", "<NA>") else s


def table_payload(data, hide_index=False):
    """DataFrame / Styler / list / dict -> {cols, kinds, rows, fmt}."""
    import pandas as pd
    styler = None
    if hasattr(data, "data") and hasattr(data, "_display_funcs"):
        styler, data = data, data.data
    if isinstance(data, pd.Series):
        data = data.to_frame()
    elif not isinstance(data, pd.DataFrame):
        data = pd.DataFrame(data)
    default_index = isinstance(data.index, pd.RangeIndex) and data.index.start == 0
    cols = [str(c if not isinstance(c, tuple) else " / ".join(map(str, c))) for c in data.columns]
    values = [data.iloc[:, j].tolist() for j in range(len(cols))]
    rows = [[_cell(values[j][i]) for j in range(len(cols))] for i in range(len(data))]
    out = {"cols": cols, "rows": rows}
    if not hide_index and not default_index:
        out["index"] = [str(i) for i in data.index]
    if styler is not None:
        funcs = styler._display_funcs
        out["fmt"] = [[str(funcs[(i, j)](values[j][i])) for j in range(len(cols))]
                      for i in range(len(data))]
    return out


# ----------------------------------------------------------------------
#  Element tree
# ----------------------------------------------------------------------
# props moved into content-addressed blobs (sent once, re-used by hash)
_BLOB_MIN = 1500


class DeltaGenerator:
    """A container (children are appended) or one element (gets replaced)."""

    def __init__(self, node, root, single=False, slot=False):
        self.__dict__.update(_node=node, _root=root, _single=single, _slot=slot)

    # -- context manager -------------------------------------------------
    def __enter__(self):
        current_session().run.stack.append(self)
        return self

    def __exit__(self, *exc):
        current_session().run.stack.pop()
        return False

    def __getattr__(self, name):
        raise AttributeError(f"st.{name} is not supported by this interface")

    # -- recording -------------------------------------------------------
    def _add(self, node_type, children=None, **props):
        session = current_session()
        run = session.run
        node = {"t": node_type}
        node.update((k, v) for k, v in props.items() if v is not None and v is not False)
        if children is not None:
            node["c"] = children
        if run is None:                       # called from a calculation thread
            return DeltaGenerator(node, "main", slot=True)
        for k in ("body", "data"):
            v = node.get(k)
            if v is not None and (not isinstance(v, str) or len(v) > _BLOB_MIN):
                node[k] = session.blob(v)
        if self._slot:
            self._node.clear()
            self._node.update(node)
            node = self._node
        else:
            kids = self._node["c"]
            if self._single:
                kids.clear()
            kids.append(node)
        run.touched(session)
        return DeltaGenerator(node, self._root, slot=True)

    def _box(self, node_type, single=False, **props):
        dg = self._add(node_type, children=[], **props)
        return DeltaGenerator(dg._node, self._root, single=single)

    # -- text ------------------------------------------------------------
    def markdown(self, body, unsafe_allow_html=False, help=None, **_k):
        text = _clean(body)
        return self._add("md", body=text, html=bool(unsafe_allow_html), help=help)

    def html(self, body, **_k):
        return self._add("md", body=str(body), html=True)

    def latex(self, body, **_k):
        return self._add("code", body=str(body), lang="latex")

    def text(self, body, **_k):
        return self._add("text", body=str(body))

    def caption(self, body, unsafe_allow_html=False, help=None, **_k):
        return self._add("caption", body=_clean(body), html=bool(unsafe_allow_html), help=help)

    def title(self, body, *_a, help=None, **_k):
        return self._add("heading", level=1, body=_clean(body), help=help)

    def header(self, body, *_a, help=None, **_k):
        return self._add("heading", level=2, body=_clean(body), help=help)

    def subheader(self, body, *_a, help=None, **_k):
        return self._add("heading", level=3, body=_clean(body), help=help)

    def divider(self, **_k):
        return self._add("hr")

    def code(self, body, language="python", **_k):
        return self._add("code", body=str(body).strip("\n"), lang=language or "text")

    def _log(self, messages, tail=2000):
        return self._add("log", body="\n".join(map(str, messages[-tail:])), cut=max(0, len(messages) - tail))

    def info(self, body, **_k):
        return self._add("alert", kind="info", body=_clean(body))

    def success(self, body, **_k):
        return self._add("alert", kind="success", body=_clean(body))

    def warning(self, body, **_k):
        return self._add("alert", kind="warning", body=_clean(body))

    def error(self, body, **_k):
        return self._add("alert", kind="error", body=_clean(body))

    def exception(self, e, **_k):
        import traceback
        tb = "".join(traceback.format_exception(type(e), e, e.__traceback__))
        return self._add("exception", head=f"{type(e).__name__}: {e}", body=tb)

    def toast(self, body, **_k):
        session = current_session()
        if session.run is not None:
            session.toast(_clean(body))

    def write(self, *args, unsafe_allow_html=False, **_k):
        texts = []

        def flush():
            if texts:
                self.markdown(" ".join(texts), unsafe_allow_html=unsafe_allow_html)
                texts.clear()

        for a in args:
            name = type(a).__name__
            if isinstance(a, str):
                texts.append(a)
                continue
            if name in ("DataFrame", "Series", "Styler"):
                flush()
                self.dataframe(a)
            elif name == "Figure" and hasattr(a, "to_plotly_json"):
                flush()
                self.plotly_chart(a)
            elif isinstance(a, BaseException):
                flush()
                self.exception(a)
            elif isinstance(a, (dict, list)):
                flush()
                self.json(a)
            else:
                texts.append(f"`{a}`" if not isinstance(a, numbers.Number) else str(a))
        flush()

    # -- data ------------------------------------------------------------
    def dataframe(self, data=None, hide_index=False, height=None, **_k):
        return self._add("table", data=table_payload(data, bool(hide_index)),
                         height=height if isinstance(height, int) else None)

    def table(self, data=None, **_k):
        return self._add("table", data=table_payload(data))

    def json(self, body, **_k):
        if not isinstance(body, str):
            body = json.dumps(body, indent=2, default=str, ensure_ascii=False)
        return self._add("code", body=body, lang="json")

    def metric(self, label, value, delta=None, delta_color="normal", help=None, **_k):
        return self._add("metric", label=str(label), value="—" if value is None else str(value),
                         delta=None if delta is None else str(delta), delta_color=delta_color, help=help)

    def plotly_chart(self, fig, key=None, **_k):
        import plotly.io as pio
        raw = pio.to_json(fig, validate=False, remove_uids=True)
        d = json.loads(raw)
        d.get("layout", {}).pop("template", None)
        return self._add("plot", data=d)

    def image(self, image, caption=None, width=None, **_k):
        import base64
        import mimetypes
        if isinstance(image, str) and image.startswith(("http", "data:")):
            src = image
        else:
            if isinstance(image, (bytes, bytearray)):
                raw, mime = bytes(image), "image/png"
            elif hasattr(image, "save"):
                buf = io.BytesIO()
                image.save(buf, format="PNG")
                raw, mime = buf.getvalue(), "image/png"
            else:
                with open(image, "rb") as fh:
                    raw = fh.read()
                mime = mimetypes.guess_type(str(image))[0] or "image/png"
            src = f"data:{mime};base64," + base64.b64encode(raw).decode()
        return self._add("image", body=src, caption=caption)

    def video(self, url, **_k):
        return self._add("video", url=str(url))

    def iframe(self, src, height=150, **_k):
        from py3Dmol import MARKER
        src = str(src)
        height = height if isinstance(height, int) else 360
        if src.startswith(MARKER):
            return self._add("structure", data=json.loads(src[len(MARKER):]), height=height)
        return self._add("iframe", height=height, body=src, url=src.startswith("http"))

    def progress(self, value, text=None, **_k):
        v = float(value)
        if isinstance(value, int) and not isinstance(value, bool) and value > 1:
            v = value / 100.0
        return self._add("progress", value=max(0.0, min(1.0, v)), text=text)

    # -- layout ----------------------------------------------------------
    def columns(self, spec, gap=None, vertical_alignment=None, border=False, **_k):
        weights = [1] * spec if isinstance(spec, int) else [float(w) for w in spec]
        row = self._box("cols", w=weights, align=vertical_alignment)
        return [row._box("col") for _ in weights]

    def tabs(self, labels, **_k):
        box = self._box("tabs", labels=[str(x) for x in labels])
        return [box._box("tab") for _ in labels]

    def expander(self, label, expanded=False, **_k):
        return self._box("expander", label=str(label), expanded=bool(expanded))

    def container(self, border=False, height=None, key=None, **_k):
        return self._box("box", border=bool(border), height=height if isinstance(height, int) else None)

    def popover(self, label, **_k):
        return self.expander(label)

    def form(self, key=None, **_k):
        return self._box("box", border=True)

    def empty(self):
        return self._box("box", single=True)

    def spinner(self, text="In progress...", **_k):
        # The run is shown live while the block is busy; afterwards it is gone.
        return _Spinner(self._box("spinner", text=str(text)))

    status = expander

    # -- widgets ---------------------------------------------------------
    def _widget(self, kind, label, key, ident, default, meta, props, on_change=None,
                args=None, kwargs=None):
        s = current_session()
        wid = f"k:{key}" if key is not None else "w:" + _h(kind, self._root, label, *ident)
        n = s.run.seen.get(wid, 0)
        s.run.seen[wid] = n + 1
        if n and key is None:                 # identical twins stay independent
            wid = f"{wid}:{n}"
        meta.update(kind=kind, key=key, on_change=on_change, args=args or (), kwargs=kwargs or {},
                    label=label)
        s.meta[wid] = meta
        s.run.widgets.add(wid)
        valid = meta.get("valid", lambda v: True)
        if key is not None and key in s.state and kind != "upload":
            value = s.state[key]
        else:
            value = s.values.get(wid, default)
        if not valid(value):
            value = default
        s.values[wid] = value
        if key is not None and kind != "upload":
            s.state[key] = value
        props["wid"] = wid
        props["label"] = str(label)
        self._add(kind, **props)
        return value

    def _button(self, kind, label, key, props, on_click, args, kwargs):
        s = current_session()
        wid = f"k:{key}" if key is not None else "w:" + _h(kind, self._root, label, props.get("type"))
        n = s.run.seen.get(wid, 0)
        s.run.seen[wid] = n + 1
        if n and key is None:
            wid = f"{wid}:{n}"
        s.meta[wid] = dict(kind=kind, key=key, on_change=on_click, args=args or (), kwargs=kwargs or {})
        s.run.widgets.add(wid)
        clicked = (wid == s.run.clicked or s.run.auto is not None and s.run.auto.presses(key)) and not props.get("disabled")
        if key is not None:
            s.state[key] = clicked
        self._add(kind, wid=wid, label=str(label), **props)
        return clicked

    def button(self, label, key=None, help=None, on_click=None, args=None, kwargs=None,
               type="secondary", disabled=False, **_k):
        return self._button("button", label, key, dict(help=help, type=type, disabled=bool(disabled)),
                            on_click, args, kwargs)

    form_submit_button = button

    def download_button(self, label, data=b"", file_name=None, mime=None, key=None, help=None,
                        on_click=None, args=None, kwargs=None, type="secondary", disabled=False, **_k):
        s = current_session()
        if callable(data):
            data = data()
        if hasattr(data, "getvalue"):
            data = data.getvalue()
        elif hasattr(data, "read"):
            data = data.read()
        if isinstance(data, str):
            data = data.encode("utf-8")
        name = str(file_name or "download")
        url = s.media(bytes(data), name) if s.run is not None else ""
        if s.run is not None and s.run.auto is not None and name.endswith(".py"):
            s.run.auto.script(name, url)
        return self._button("download", label, key,
                            dict(help=help, type=type, disabled=bool(disabled), url=url, file=name,
                                 size=len(data)),
                            on_click if callable(on_click) else None, args, kwargs)

    def link_button(self, label, url, **_k):
        return self.markdown(f"[{label}]({url})")

    def checkbox(self, label, value=False, key=None, help=None, on_change=None, args=None,
                 kwargs=None, disabled=False, **_k):
        s_value = self._widget("checkbox", label, key, (value,), bool(value),
                               {"parse": bool}, {}, on_change, args, kwargs)
        return bool(self._finish(s_value, help=help, disabled=disabled))

    def toggle(self, label, value=False, key=None, **k):
        out = self.checkbox(label, value, key=key, **k)
        return out

    def _finish(self, value, help=None, disabled=False, shown=None, **extra):
        """Attach the current value and common props to the node just added."""
        node = self._last()
        node["v"] = shown if shown is not None or value is None else value
        if help:
            node["help"] = _clean(help)
        if disabled:
            node["disabled"] = True
        for k, v in extra.items():
            if v is not None and v is not False:
                node[k] = v
        return value

    def _last(self):
        return self._node if self._slot else self._node["c"][-1]

    def _choice(self, kind, label, options, index, key, format_func, help, on_change, args, kwargs,
                disabled, **extra):
        opts = list(options) if options is not None else []
        shown = [str(format_func(o)) for o in opts]
        default = None if index is None or not opts else opts[min(int(index), len(opts) - 1)]

        def valid(v):
            return (v is None and index is None) or _pos(opts, v) is not None

        v = self._widget(kind, label, key, (shown, index), default,
                         {"parse": lambda i: None if i is None else opts[int(i)], "valid": valid},
                         {}, on_change, args, kwargs)
        pos = _pos(opts, v)
        self._finish(v, help=help, disabled=disabled, **extra)
        node = self._last()
        node["v"], node["opts"] = pos, shown
        return None if pos is None else opts[pos]

    def selectbox(self, label, options=(), index=0, format_func=str, key=None, help=None,
                  on_change=None, args=None, kwargs=None, placeholder=None, disabled=False,
                  label_visibility="visible", **_k):
        return self._choice("select", label, options, index, key, format_func, help, on_change, args,
                            kwargs, disabled, placeholder=placeholder,
                            hide_label=label_visibility != "visible")

    def radio(self, label, options=(), index=0, format_func=str, key=None, help=None,
              on_change=None, args=None, kwargs=None, disabled=False, horizontal=False,
              captions=None, label_visibility="visible", **_k):
        return self._choice("radio", label, options, index, key, format_func, help, on_change, args,
                            kwargs, disabled, horizontal=horizontal,
                            hide_label=label_visibility != "visible")

    def select_slider(self, label, options=(), value=None, format_func=str, key=None, help=None,
                      on_change=None, args=None, kwargs=None, disabled=False, **_k):
        opts = list(options)
        index = _pos(opts, value) or 0
        return self._choice("select_slider", label, opts, index, key, format_func, help, on_change,
                            args, kwargs, disabled)

    def multiselect(self, label, options=(), default=None, format_func=str, key=None, help=None,
                    on_change=None, args=None, kwargs=None, placeholder=None, disabled=False, **_k):
        opts = list(options)
        if default is None:
            default = []
        elif not isinstance(default, (list, tuple, set)):
            default = [default]
        shown = [str(format_func(o)) for o in opts]
        v = self._widget("multiselect", label, key, (shown, list(default)), list(default),
                         {"parse": lambda ii: [opts[int(i)] for i in ii],
                          "valid": lambda x: isinstance(x, (list, tuple)) and
                          all(_pos(opts, y) is not None for y in x)},
                         {}, on_change, args, kwargs)
        self._finish(v, help=help, disabled=disabled, placeholder=placeholder)
        node = self._last()
        node["v"], node["opts"] = [_pos(opts, y) for y in v], shown
        return list(v)

    def number_input(self, label, min_value=None, max_value=None, value="min", step=None,
                     format=None, key=None, help=None, on_change=None, args=None, kwargs=None,
                     placeholder=None, disabled=False, label_visibility="visible", **_k):
        lo, hi = _num(min_value), _num(max_value)
        if value == "min":
            value = lo if lo is not None else (
                0 if isinstance(step, numbers.Integral) and not isinstance(step, bool) else 0.0)
        value = _num(value)
        ref = [x for x in (value, lo, hi, _num(step)) if x is not None]
        is_int = bool(ref) and all(isinstance(x, int) for x in ref)
        cast = int if is_int else float
        step = _num(step) if step is not None else (1 if is_int else 0.01)
        fmt = format or ("%d" if is_int else "%0.2f")

        def valid(v):
            return v is None or (isinstance(v, numbers.Real)
                                 and (lo is None or v >= lo) and (hi is None or v <= hi))

        def parse(v):
            if v is None:
                return None
            v = cast(v)
            if lo is not None:
                v = max(v, cast(lo))
            if hi is not None:
                v = min(v, cast(hi))
            return v

        v = self._widget("number", label, key, (lo, hi, value, step, fmt),
                         None if value is None else cast(value),
                         {"parse": parse, "valid": valid}, {}, on_change, args, kwargs)
        if v is not None:
            v = cast(v)
        self._finish(v, help=help, disabled=disabled, min=lo, max=hi, step=step, fmt=fmt,
                     int=is_int, placeholder=placeholder, hide_label=label_visibility != "visible")
        node = self._last()
        for k, x in (("min", lo), ("max", hi), ("v", v)):   # 0 is a real bound
            node[k] = x
        return v

    def slider(self, label, min_value=None, max_value=None, value=None, step=None, format=None,
               key=None, help=None, on_change=None, args=None, kwargs=None, disabled=False, **_k):
        lo = 0 if min_value is None else _num(min_value)
        rng = isinstance(value, (list, tuple))
        vals = [_num(x) for x in value] if rng else [_num(lo if value is None else value)]
        hi = _num(max_value) if max_value is not None else (100 if isinstance(lo, int) else 1.0)
        is_int = all(isinstance(x, int) for x in [lo, hi, *vals])
        cast = int if is_int else float
        step = _num(step) if step is not None else (1 if is_int else 0.01)
        default = tuple(cast(x) for x in vals) if rng else cast(vals[0])

        def valid(v):
            vs = v if isinstance(v, (list, tuple)) else [v]
            return isinstance(v, (list, tuple)) == rng and all(
                isinstance(x, numbers.Real) and lo <= x <= hi for x in vs)

        def parse(v):
            return tuple(cast(x) for x in v) if rng else cast(v)

        v = self._widget("slider", label, key, (lo, hi, vals, step), default,
                         {"parse": parse, "valid": valid}, {}, on_change, args, kwargs)
        self._finish(v, help=help, disabled=disabled, step=step, fmt=format, int=is_int)
        node = self._last()
        node["min"], node["max"] = lo, hi
        node["v"] = list(v) if rng else v
        return v

    def _text(self, kind, label, value, key, help, on_change, args, kwargs, disabled, placeholder,
              label_visibility, **extra):
        default = None if value is None else str(value)
        v = self._widget(kind, label, key, (default, extra.get("password")), default,
                         {"parse": lambda x: None if x is None else str(x)}, {}, on_change, args, kwargs)
        self._finish(v, help=help, disabled=disabled, placeholder=placeholder,
                     hide_label=label_visibility != "visible", **extra)
        return v if v is None else str(v)

    def text_input(self, label, value="", key=None, type="default", help=None, on_change=None,
                   args=None, kwargs=None, placeholder=None, disabled=False,
                   label_visibility="visible", **_k):
        return self._text("text_input", label, value, key, help, on_change, args, kwargs, disabled,
                          placeholder, label_visibility, password=type == "password")

    def text_area(self, label, value="", height=None, key=None, help=None, on_change=None, args=None,
                  kwargs=None, placeholder=None, disabled=False, label_visibility="visible", **_k):
        return self._text("text_area", label, value, key, help, on_change, args, kwargs, disabled,
                          placeholder, label_visibility, height=height if isinstance(height, int) else None)

    def file_uploader(self, label, type=None, accept_multiple_files=False, key=None, help=None,
                      on_change=None, args=None, kwargs=None, disabled=False, **_k):
        s = current_session()
        types = [type] if isinstance(type, str) else (list(type) if type else None)
        recs = self._widget("upload", label, key, (types, accept_multiple_files), [],
                            {"parse": list, "valid": lambda v: isinstance(v, list)}, {},
                            on_change, args, kwargs)
        self._finish(recs, help=help, disabled=disabled, types=types, multiple=accept_multiple_files)
        self._last()["v"] = [{"id": r["id"], "name": r["name"], "size": r["size"]} for r in recs]
        s.upload_nodes[key] = self._last()
        files = [UploadedFile(r) for r in recs]
        out = files if accept_multiple_files else (files[-1] if files else None)
        if key is not None:
            s.state[key] = out
        return out


class _Spinner:
    def __init__(self, box):
        self.box = box

    def __enter__(self):
        current_session().run.flush(current_session())
        self.box.__enter__()
        return self

    def __exit__(self, *exc):
        # Streamlit keeps what was written inside the block, not the spinner.
        self.box.__exit__()
        self.box._node["t"] = "box"
        self.box._node.pop("text", None)
        return False


def _pos(options, value):
    for i, o in enumerate(options):
        try:
            if o is value or bool(o == value):
                return i
        except Exception:
            continue
    return None


class _SidebarProxy(DeltaGenerator):
    """st.sidebar of the calling session."""
    def __init__(self):
        pass

    def __getattr__(self, name):
        if name in ("_node", "_root", "_single", "_slot"):
            run = current_session().run
            dg = run.sidebar if run is not None else DeltaGenerator({"t": "box", "c": []}, "sidebar")
            return getattr(dg, name)
        raise AttributeError(name)

    def __enter__(self):
        run = current_session().run
        run.stack.append(run.sidebar)
        return run.sidebar


sidebar = _SidebarProxy()


def current_method(name):
    run = current_session().run
    if run is None:
        dg = DeltaGenerator({"t": "box", "c": []}, "main")
    else:
        dg = run.stack[-1]
    return getattr(dg, name)
