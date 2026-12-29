"""Verify checksums, portable content and archived source without installing."""
import hashlib
from pathlib import Path
import subprocess
import sys
import zipfile


def require(condition, message):
    if not condition:
        raise ValueError(message)


def verify(out, revision):
    records = (out/"SHA256SUMS").read_text().splitlines()
    expected = {p.name for p in out.iterdir() if p.name != "SHA256SUMS"}
    require(len(records)==len(expected), "Wrong checksum count")
    for record in records:
        checksum, name = record.split("  ",1)
        require(name in expected, "Unexpected artifact")
        expected.remove(name)
        with (out/name).open("rb") as f:
            require(hashlib.file_digest(f, "sha256").hexdigest()==checksum, name)
    require(not expected, "Missing checksum")
    source = next(out.glob("*-source.zip"))
    base = source.name.removesuffix("-source.zip")+"/"
    git = subprocess.check_output(["git","ls-tree","-r","--name-only","-z",revision])
    tracked = set(git.decode("utf8").strip("\0").split("\0"))
    with zipfile.ZipFile(source) as z:
        require(z.testzip() is None, "Damaged source")
        files = {f.filename.removeprefix(base) for f in z.infolist() if not f.is_dir()}
        require(files==tracked, "Source archive differs from tracked files")
        require(all(not p.startswith((".local/","target/","offline/",".git/")) for p in files),
                "Unexpected private directory")
        for filename in ["Cargo.toml","Cargo.lock","LICENSE","THIRD_PARTY_NOTICES.md"]:
            reference=subprocess.check_output(["git","show",revision+":"+filename])
            require(z.read(base+filename)==reference, filename)
    if sys.platform=="win32":
        portable=next(out.glob("*-windows-x86_64.zip"))
        with zipfile.ZipFile(portable) as z:
            require(z.testzip() is None, "Damaged portable ZIP")
            for name in ("packetkite.exe","kite.exe","LICENSE","THIRD_PARTY_NOTICES.md","Cargo.lock","INVENTORY.txt"):
                require(z.getinfo(base+name).file_size>0, name)
            print("Inventory", len(z.read(base+"INVENTORY.txt").splitlines()), "entries")
        for msi in out.glob("*.msi"):
            import msilib
            db=msilib.OpenDatabase(str(msi.resolve()),msilib.MSIDBOPEN_READONLY)
            for table,minimum in {"Environment":1,"Media":1,"Component":8,"File":8,
                                  "FeatureComponents":8,"InstallExecuteSequence":20}.items():
                view=db.OpenView("SELECT * FROM "+chr(96)+table+chr(96))
                view.Execute(None)
                require(sum(1 for _ in iter(view.Fetch,None))>=minimum, table)
    print("Verified", len(records), "checksums and", len(files), "tracked source files")


if __name__=="__main__":
    verify(Path(sys.argv[1]), sys.argv[2] if len(sys.argv)>2 else "HEAD")
