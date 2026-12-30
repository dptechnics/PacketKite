"""Exercise two trusted local portable builds in sequence using a disposable profile."""
import json
from pathlib import Path
import sys
import time
import zipfile

import workspace_windows as win


def upgrade(before, after):
    data = Path("fixtures/postman/roundtrip.json").read_bytes()
    source = win.private / "example.json"
    source.write_bytes(data)
    for step, folder in enumerate([before, after]):
        archive = next(Path(folder).glob("*-windows-x86_64.zip"))
        with zipfile.ZipFile(archive) as package:
            package.extractall(win.private / "portable")
        win.root = win.private / "portable" / archive.name.removesuffix("-windows-x86_64.zip")
        app = win.launch("packetkite", args=[] if step else [str(source)])
        try:
            win.wait(app)
            time.sleep(2)
            print(folder, "memory bytes", win.mem(app))
            if step:
                launcher = win.launch("kite", args=["--new-window"])
                assert launcher.communicate(timeout=10) == 0
                time.sleep(1)
                assert len(win.windows(app)) == 2
        finally:
            assert win.stop(app) == 0
        assert source.read_bytes() == data
        index = json.loads((win.private / "PacketKite/global.json").read_bytes())
        assert len(index) == 1 and Path(index[0]["path"]).samefile(source)
        print("Collection index and source intact")


if __name__ == "__main__":
    try:
        upgrade(*sys.argv[1:])
    finally:
        win.session.cleanup()
        win.u.CloseDesktop(win.t.HANDLE(win.desk))
