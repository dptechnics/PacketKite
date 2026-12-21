"""M2b isolated Win64 release scenarios. Build both binaries as in the measurement report."""
import copy
import csv
import json
import os
import shutil
from pathlib import Path
import sys
import time
import workspace_windows as win

out = Path("measurements/session")
out.mkdir(parents=True, exist_ok=True)
prod = win.root
review = Path(".local/m2b").resolve()
base = win.private
(base / "disposable.flag").touch()
(base / ".local").mkdir()
(base / "devices.json").write_bytes(Path("fixtures/postman/roundtrip.json").read_bytes())
profile = base / "PacketKite"
session = profile / "session"
manifest = session / "session.json"
ready = profile / "startup.csv"


def await_file(path, process, timeout=9):
    end = time.monotonic() + timeout
    while time.monotonic() < end:
        if path.exists() and path.stat().st_size:
            return path.read_bytes()
        if process.poll() is not None:
            raise RuntimeError(("exited", process.poll()))
        time.sleep(.005)
    raise RuntimeError(("timeout", path.name))


def seed():
    win.root = review
    process = win.launch("packetkite", KITE_SCENE="seed")
    try:
        win.wait(process)
        time.sleep(.75)
    finally:
        assert win.stop(process) == 0
    data = json.loads(manifest.read_bytes())
    assert len(data["tabs"]) == 3, data
    return data


def setup(data, count=0, size=0, scene=""):
    doc = copy.deepcopy(data)
    if scene:
        doc["layout"]["side"] = scene in ("side", "compact")
        if scene == "compact":
            doc["layout"].update(size=[1024,700], hidden=True)
        doc["current"] = 1 if scene == "settings" else 2
        doc["tabs"].append(copy.deepcopy(doc["tabs"][0]))
        doc["tabs"][-1]["kind"]["Temporary"].update(method="GET", url="http://127.0.0.1:18080/status")
        (profile / "appearance").write_text("Dark" if scene == "dark" else "Light")
    else:
        doc["expanded"] = []
        doc["current"] = 0
        doc["tabs"] = [copy.deepcopy(data["tabs"][0]) for _ in range(count)]
        for i, tab in enumerate(doc["tabs"]):
            tab["kind"]["Temporary"]["url"] = f"http://127.0.0.1:18080/{i}"
    for path in session.glob("preview-*"):
        path.unlink()
    if size == 104857600:
        large = review / "large"
        doc = json.loads((large / "session.json").read_bytes())
        doc["layout"] = data["layout"]
        filename = doc["tabs"][0]["body"]["file"]
        shutil.copyfile(large / filename, session / filename)
    elif size:
        for i, tab in enumerate(doc["tabs"]):
            if "Settings" in tab["kind"]:
                continue
            body = (b'{\n  "devices": [\n    { "id": "walter-01", "state": "online" },\n'
                    b'    { "id": "walter-02", "state": "offline" }\n  ]\n}\n')
            if not scene:
                body = b"x" * min(size, 512 * 1024)
            filename = f"preview-{i:020d}"
            (session / filename).write_bytes(body)
            tab["body"] = dict(file=filename, meta=dict(timestamp=1797768000, status=200,
                version="HTTP/1.1", headers="content-type: application/json\n",
                elapsed=dict(secs=0, nanos=86000000), bytes=len(body) if scene else size,
                stored=len(body), interrupted=None))
    manifest.write_text(json.dumps(doc, separators=(",", ":")), encoding="utf8")
    return sum(f.stat().st_size for f in session.iterdir())


def capture(data):
    for scene in ("stacked", "side", "query", "settings", "search", "dark", "compact", "structured"):
        setup(data, size=1, scene=scene)
        process = win.launch("packetkite", KITE_SCENE=scene)
        image = base / ".local/capture.png"
        try:
            await_file(image, process)
            time.sleep(.25)
            image.replace(out / f"{scene}.png")
            print(scene, flush=True)
        finally:
            # The structured scene intentionally leaves an unsaved synthetic edit.
            if scene == "structured" and process.poll() is None:
                process.kill()
                process.communicate()
            else:
                assert win.stop(process) == 0


def saved_tabs(data, count, catalog):
    doc = copy.deepcopy(data)
    doc.update(current=0, expanded=[], tabs=[copy.deepcopy(data["tabs"][2]) for _ in range(count)])
    for i, tab in enumerate(doc["tabs"]):
        link = tab["kind"]["Saved"]
        source = Path(link["path"])
        target = source.with_name(f"copy-{i}.json")
        raw = source.read_bytes()
        if catalog:
            # Keep the original item bytes and fingerprint, adding 998 siblings in 48 folders.
            groups = [{"name": f"Group {j}", "item": []} for j in range(48)]
            for n in range(998):
                groups[n % 48]["item"].append(dict(name=f"Request {n}", request=dict(
                    method="GET", url=f"http://127.0.0.1:18080/{n}", description="x"*1900)))
            key = b'"item": ['
            raw = raw.replace(key, key + json.dumps(groups).encode()[1:-1] + b",", 1)
            raw += b" " * (2097152 - len(raw))
            assert len(raw) == 2097152
        target.write_bytes(raw)
        link["path"] = str(target)
    manifest.write_text(json.dumps(doc, separators=(",", ":")), encoding="utf8")
    return manifest.stat().st_size


def measure(data):
    index = profile / "global.json"
    initial = index.read_bytes()
    index.write_bytes(b"[]")
    win.root = prod
    os.environ.pop("KITE_SCENE", None)
    with (out / "startup.csv").open("w", newline="") as stream:
        writer = csv.writer(stream)
        writer.writerow(["case","trial","editor_ms","usable_ms","disk_bytes","reads","documents","private_ws","commit","ws"])
        for case, count, size in (("empty",0,0), ("ten",10,0), ("fifty",50,0),
                ("saved10",10,0), ("saved50",50,0), ("catalog",1,0),
                ("small",50,4096), ("oneMiB",50,1048576), ("hundredMiB",1,104857600),
                ("collection",4,1)):
            if case == "collection":
                index.write_bytes(initial)
            for trial in range(21 if case in ("empty","collection") else 1):
                disk = setup(data, count, size, "stacked" if case == "collection" else "")
                if case in ("saved10", "saved50", "catalog"):
                    disk = saved_tabs(data, count, case == "catalog")
                ready.unlink(missing_ok=True)
                start = time.time_ns()
                p = win.launch("packetkite", PACKETKITE_LOG_READY="1")
                try:
                    first, usable, reads, documents = map(int, await_file(ready,p).split(b","))
                    assert reads == int(bool(size)), (case, reads)
                    assert documents == int(case in ("saved10","saved50","catalog","collection")), (case,documents)
                    assert win.dims(win.wait(p)) == (1280,800)
                    time.sleep(10 if case=="empty" and trial==0 else .8)
                    row = [case,trial,(first-start)/1e6,(usable-start)/1e6,disk,reads,documents,*win.mem(p)]
                    print(row,flush=True)
                    writer.writerow(row)
                    stream.flush()
                finally:
                    assert win.stop(p)==0
    win.root = review
    setup(data,50,1048576)
    os.environ.pop("PACKETKITE_LOG_READY", None)
    p = win.launch("packetkite", KITE_SCENE="switch")
    try:
        with (out / "switch.csv").open("w", newline="") as f:
            writer=csv.writer(f)
            writer.writerow(["stage","private_ws","commit","ws"])
            win.wait(p)
            for i in range(100):
                time.sleep(.25)
                if (base/"switched.txt").exists():
                    break
                writer.writerow([i,*win.mem(p)])
            assert int(await_file(base/"switched.txt",p))==101
            shutil.copyfile(base/"latency.csv", out/"latency.csv")
            time.sleep(1)
            writer.writerow(["closed",*win.mem(p)])
    finally:
        assert win.stop(p)==0
    assert len(json.loads(manifest.read_bytes())["tabs"])==1
    assert not list(session.glob("preview-*"))
    print("Final session bytes", sum(f.stat().st_size for f in session.iterdir()), flush=True)


try:
    snapshot=seed()
    if "--capture" in sys.argv:
        capture(snapshot)
    else:
        measure(snapshot)
finally:
    win.session.cleanup()
    win.u.CloseDesktop(win.t.HANDLE(win.desk))
