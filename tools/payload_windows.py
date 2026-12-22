"""Run a single optimized payload test and sample the test process on Win64."""
import csv
from pathlib import Path
import subprocess
import sys
import threading
import time
import workspace_windows as win

def measure():
    root = Path("measurements/bodies-1")
    probe = "phases" if "phases.csv" in sys.argv else "ownership" if "ownership-" in sys.argv[1] else "release_payloads"
    root.mkdir(exist_ok=True)
    with subprocess.Popen([sys.argv[1], "--ignored", "--exact", probe, "--nocapture"],
                          stdout=subprocess.PIPE, text=True, creationflags=subprocess.CREATE_NO_WINDOW) as child:
        samples = []
        def poll():
            while child.poll() is None:
                try:
                    samples.append((time.perf_counter_ns(), *win.mem(child)[:2]))
                except OSError:
                    break
                time.sleep(.002)
        worker = threading.Thread(target=poll)
        worker.start()
        marks = []
        for line in child.stdout:
            if line.startswith(("BEGIN,", "SAMPLE,")):
                marks.append((time.perf_counter_ns(), line.strip().split(",")))
            else:
                print(line.strip())
        worker.join()
        assert child.wait() == 0 and marks and marks[-1][1][1] in ("replacement", "closed")
        with (root/(sys.argv[2] if len(sys.argv)>2 else "payloads.csv")).open("w",newline="") as stream:
            out=csv.writer(stream)
            out.writerow(["phase","operation","size","us","samples","private_ws","private_commit","peak_private_ws","peak_private_commit"])
            start=0
            for stamp, fields in marks:
                if fields[0]=="BEGIN":
                    start=stamp
                    fields.append("")
                group=[v for v in samples if start<=v[0]<=stamp+20_000_000]
                assert group
                out.writerow([*fields,len(group),*group[-1][1:],max(v[1] for v in group),max(v[2] for v in group)])
try:
    measure()
finally:
    win.session.cleanup()
    win.u.CloseDesktop(win.t.HANDLE(win.desk))
