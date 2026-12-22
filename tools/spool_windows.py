"""Check exclusive scratch ownership and abrupt process cleanup inside a fresh temp directory."""
import os
from pathlib import Path
import subprocess
import sys
import tempfile

with tempfile.TemporaryDirectory() as root:
    env = dict(os.environ, TEMP=root, TMP=root)
    with subprocess.Popen([sys.argv[1], "--exact", "release_payloads", "--ignored", "--nocapture"],
                          stdout=subprocess.PIPE, text=True, env=env,
                          creationflags=subprocess.CREATE_NO_WINDOW) as child:
        try:
            for line in child.stdout:
                if line.startswith("SAMPLE,download,"):
                    break
            else:
                raise RuntimeError("Missing completion marker")
            files = list(Path(root).iterdir())
            locked = []
            for path in files:
                try:
                    with path.open("rb"):
                        pass
                except PermissionError:
                    locked.append(path)
            assert len(locked) == 1, (len(files), len(locked))
            print("Exclusive spool while retained", len(locked))
        finally:
            if child.poll() is None:
                child.kill()
            child.wait()
        assert not locked[0].exists()
        print("Spool gone after termination. Remaining named fixture files", len(list(Path(root).iterdir())))
