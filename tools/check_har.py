"""Independent offline checks of PacketKite's HAR 1.2 profile. Run without -O."""
import base64
import copy
from datetime import datetime
import json
from pathlib import Path
import sys
from urllib.parse import urlsplit


def check(log):
    assert log["version"] == "1.2" and isinstance(log["entries"], list)
    assert "Canary928" not in json.dumps(log)
    for k in ("name", "version"):
        assert type(log["creator"][k]) is str and log["creator"][k]
    prev = None
    bodies = []
    for e in log["entries"]:
        when = datetime.strptime(e["startedDateTime"], "%Y-%m-%dT%H:%M:%S.%fZ")
        assert prev is None or prev <= when
        prev = when
        assert type(e["cache"]) is dict and type(e["time"]) is int
        phases = [e["timings"][k] for k in ("send", "wait", "receive")]
        assert all(type(v) is int and v >= 0 for v in phases)
        assert e["time"] == sum(phases)
        req, res = e["request"], e["response"]
        for part in (req, res):
            assert type(part["httpVersion"]) is str
            for key in ("headersSize", "bodySize"):
                assert type(part[key]) is int and part[key] >= -1
            for fields in (part["headers"], part["cookies"], req["queryString"]):
                assert type(fields) is list
                for item in fields:
                    assert type(item["name"]) is str and type(item["value"]) is str
        assert type(req["method"]) is str and req["method"]
        assert urlsplit(req["url"]).scheme in ("http", "https")
        if "postData" in req:
            post = req["postData"]
            assert type(post["mimeType"]) is str
            assert len(post["text"].encode()) == req["bodySize"]
        assert type(res["status"]) is int and (100 <= res["status"] <= 599 or
                                               (res["status"] == 0 and res["comment"]))
        assert type(res["statusText"]) is str and type(res["redirectURL"]) is str
        data = res["content"]
        assert type(data["size"]) is int and data["size"] >= 0
        assert type(data["mimeType"]) is str and data["mimeType"]
        body = None
        if "text" in data:
            assert type(data["text"]) is str
            if "encoding" in data:
                assert data["encoding"] == "base64"
                body = base64.b64decode(data["text"], validate=True)
            else:
                body = data["text"].encode()
            assert len(body) == data["size"] or (
                len(body) < data["size"] and "Truncated" in data["comment"])
            assert b"Canary928" not in body
        elif data["size"]:
            assert data["comment"]
        bodies.append(body)
    return bodies


def controls(log):
    assert check(log) == [b"", b"\x00\xff\x01", b"A"*8, None, None, None, b"B"*9000]
    assert [e["response"]["comment"] for e in log["entries"][3:6]] == [
        "HTTP request failed", "Cancelled", "Timed out"]
    for change in (
        lambda e: e.pop("cache"),
        lambda e: e["response"].update(status="200"),
        lambda e: e.update(startedDateTime="yesterday"),
        lambda e: e["response"]["content"].update(text="!!"),
        lambda e: e.update(time=-1),
        lambda e: e["request"].update(method="Canary928"),
    ):
        bad = copy.deepcopy(log)
        change(bad["entries"][1])
        try:
            check(bad)
        except (KeyError, ValueError, AssertionError):
            continue
        raise AssertionError("Invalid archive accepted")
    print("Six invalid variants rejected")


if __name__ == "__main__":
    if not __debug__ or len(sys.argv) < 2:
        raise SystemExit("python tools/check_har.py FILE.har ...")
    for arg in sys.argv[1:]:
        path = Path(arg)
        log = json.loads(path.read_bytes())["log"]
        print(path.name, len(check(log)), "entries passed")
        if path.name == "controls.har":
            controls(log)
