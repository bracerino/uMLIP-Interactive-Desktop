"""Stand-in for Streamlit.

The app's Python files are executed unchanged; every `st.*` call lands here and
is recorded as a node of an element tree, which the Rust server forwards to the
Rust/WebAssembly interface. Only what the app uses is implemented.
"""
import sys as _sys

from umlip_engine import st_api as _api
from umlip_engine.st_api import (  # noqa: F401
    DeltaGenerator, StopException, RerunException, session_state, sidebar,
    stop, rerun, set_page_config, cache_data, cache_resource, fragment,
    query_params, secrets,
)

__version__ = "1.67.0"
experimental_rerun = rerun


def __getattr__(name):
    if name.startswith("__"):
        raise AttributeError(name)
    return _api.current_method(name)


from . import components  # noqa: E402,F401
