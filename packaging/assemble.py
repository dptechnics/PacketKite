"""Verify all hosted packages against this checkout and write a single release manifest."""
import hashlib
import re
from pathlib import Path
import shutil
import subprocess
import sys
import tomllib
import zipfile


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def require(condition, message):
    if not condition:
        raise ValueError(message)


def assemble(inputs, out, ref):
    version = tomllib.loads(Path("Cargo.toml").read_text())["package"]["version"]
    require(re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+(?:-[a-zA-Z0-9.-]+)?", version), "Invalid version")
    tag = "v" + version
    require(ref.startswith("refs/heads/") or ref == "refs/tags/" + tag, "Unexpected ref or tag")
    base = "packetkite-" + version
    source = base + "-source.zip"
    targets = {
        "windows-2022": ["windows-x86_64.zip", "windows-x86_64.msi"],
        "ubuntu-24.04": ["linux-x86_64.deb", "linux-x86_64.rpm", "linux-x86_64.AppImage"],
        "ubuntu-24.04-arm": ["linux-aarch64.deb", "linux-aarch64.tar.gz"],
    }
    out.mkdir()
    tree = subprocess.check_output(["git", "ls-tree", "-r", "-z", "HEAD"])
    tracked = {}
    for row in tree.rstrip(b"\0").split(b"\0"):
        meta, name = row.split(b"\t", 1)
        tracked[base + "/" + name.decode()] = meta.split()[2].decode()
    for os_name, suffixes in targets.items():
        root = inputs / ("native-" + os_name)
        required = {base + "-" + s for s in suffixes} | {source}
        require({p.name for p in root.iterdir()} == required | {"SHA256SUMS"}, os_name)
        for line in (root / "SHA256SUMS").read_text().splitlines():
            checksum, name = line.split("  ", 1)
            require(name in required and digest(root / name) == checksum, name)
            required.remove(name)
            if name != source or os_name == "ubuntu-24.04":
                shutil.copyfile(root / name, out / name)
        require(not required, "Incomplete checksums")
        # Git archive timestamps and ZIP compression can differ across hosts.
        with zipfile.ZipFile(root / source) as archive:
            files = [p for p in archive.infolist() if not p.is_dir()]
            require(sorted(p.filename for p in files) == sorted(tracked), source)
            for entry in files:
                data = archive.read(entry)
                blob = b"blob %d\0" % len(data) + data
                require(hashlib.sha1(blob).hexdigest() == tracked[entry.filename], entry.filename)
    lines = [f"{digest(p)}  {p.name}\n" for p in sorted(out.iterdir())]
    (out / "SHA256SUMS").write_text("".join(lines), encoding="utf-8", newline="\n")
    print(tag)


if __name__ == "__main__":
    assemble(Path(sys.argv[1]), Path(sys.argv[2]), sys.argv[3])
