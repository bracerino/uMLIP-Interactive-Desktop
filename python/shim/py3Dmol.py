"""Stand-in for py3Dmol: hands the model text to the interface's own 3D viewer."""
import json

MARKER = "<!--umlip-structure-->"


class view:
    def __init__(self, *args, width=400, height=300, **kwargs):
        self.width, self.height = width, height
        self.models, self.cell = [], False

    def addModel(self, text, fmt="xyz", *a, **k):
        self.models.append((str(text), str(fmt)))

    addModels = addModelsAsFrames = addModel

    def addUnitCell(self, *a, **k):
        self.cell = True

    def __getattr__(self, name):
        if name.startswith("__"):
            raise AttributeError(name)
        return lambda *a, **k: self

    def _make_html(self):
        text, fmt = self.models[0] if self.models else ("", "xyz")
        return MARKER + json.dumps({"text": text, "format": fmt, "cell": self.cell})

    write_html = _make_html
