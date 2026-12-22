"""Generate disposable M2e.1 ownership inputs before starting the sampler."""
from pathlib import Path
import base64
import json

root = Path(".local/ownership")
root.mkdir(parents=True, exist_ok=True)
for case in ("json1", "json10", "json50", "text10", "text50", "xml10", "many", "hex10"):
    n = int("".join(c for c in case if c.isdigit()) or 1) << 20
    source = "x" * n
    if case.startswith("json"):
        source = '"' + source + '"'
    if case == "many":
        source = "[0" + ",0" * 500000 + "]"
    if case.startswith("xml"):
        source = "<x>" + source + "</x>"
    obj = dict(mode="raw", raw=source, options={"raw": {"language": case.rstrip("0123456789")}})
    if case == "hex10":
        obj = dict(mode="file", file={"src": None}, options={"packetkite": {
            "version": 1, "format": "hex", "base64": base64.b64encode(bytes(n)).decode()}})
    path = root / case
    content = json.dumps(obj)
    if path.exists():
        if json.loads(path.read_text()) != obj:
            raise ValueError(f"Existing input differs: {case}")
    else:
        with path.open("x") as stream:
            stream.write(content)
