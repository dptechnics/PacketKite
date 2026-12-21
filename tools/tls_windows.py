"""Sample a standalone optimized loopback test and its synthetic server."""
import csv
from pathlib import Path
import subprocess
import sys
import workspace_windows as win

try:
    output = Path("measurements/tls")
    output.mkdir(exist_ok=True)
    with (output / "transport.csv").open("w", newline="") as stream:
        writer = csv.writer(stream)
        writer.writerow(["case","iteration","microseconds","private_ws","private_commit","total_ws"])
        with subprocess.Popen([sys.argv[1],"--ignored","--nocapture","--exact","release_tls_performance"],
                              stdout=subprocess.PIPE, text=True, creationflags=subprocess.CREATE_NO_WINDOW) as child:
            count = 0
            for line in child.stdout:
                if line.startswith("SAMPLE,"):
                    _,kind,index,us = line.strip().split(",")
                    index = int(index)
                    interval = 10 if kind.endswith("change") else 100
                    sample = not kind.endswith("parse") and index % interval == 0
                    writer.writerow([kind,index,us,*(win.mem(child) if sample else ("","",""))])
                    count += 1
                else:
                    print(line.rstrip())
            assert child.wait() == 0 and count == 2204, count
finally:
    win.session.cleanup()
    win.u.CloseDesktop(win.t.HANDLE(win.desk))
