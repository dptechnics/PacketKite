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
            inventory=z.read(base+"INVENTORY.txt").decode("utf-8").splitlines()
            directories={p.split("/")[2] for p in z.namelist() if p.startswith(base+"licenses/")}
            for line in inventory:
                name,version=line.split()[:2]
                folder=name+"-"+version.removeprefix("v")
                require(folder in directories, "No notices for "+folder)
                if "supplemental text" in line:
                    for part in ("PROVENANCE.txt","LICENSE","Cargo.toml"):
                        require(z.getinfo(base+"licenses/"+folder+"/"+part).file_size>0, folder)
            print("Inventory",len(inventory),"entries with notice files")
        for msi in out.glob("*.msi"):
            import msilib
            db=msilib.OpenDatabase(str(msi.resolve()),msilib.MSIDBOPEN_READONLY)
            view=db.OpenView("SELECT `Action`, `Sequence` FROM `InstallExecuteSequence`")
            view.Execute(None)
            order={row.GetString(1):row.GetInteger(2) for row in iter(view.Fetch,None)}
            require(order["FindRelatedProducts"] < order["LaunchConditions"], "Downgrade detection")
            require(order["InstallValidate"] < order["RemoveExistingProducts"] < order["InstallInitialize"], "Upgrade ordering")
            require(order["RemoveEnvironmentStrings"] < order["WriteEnvironmentStrings"], "PATH ordering")
            for table,minimum in {"Environment":1,"Media":1,"Component":8,"File":8,
                                  "FeatureComponents":8,"InstallExecuteSequence":20}.items():
                view=db.OpenView("SELECT * FROM "+chr(96)+table+chr(96))
                view.Execute(None)
                require(sum(1 for _ in iter(view.Fetch,None))>=minimum, table)
    elif sys.platform=="darwin":
        subprocess.run(["hdiutil","verify",next(out.glob("*-universal.dmg"))],check=True)
    elif sys.platform.startswith("linux"):
        import platform
        listing=subprocess.check_output(["dpkg-deb","--contents",next(out.glob("*.deb"))],text=True)
        for file in ("usr/bin/kite","usr/bin/packetkite","mime/packages/packetkite.xml","INVENTORY.txt"):
            require(file in listing,file)
        if platform.machine()=="aarch64":
            import tarfile
            with tarfile.open(next(out.glob("*.tar.gz"))) as archive:
                for file in ("kite","packetkite","LICENSE","INVENTORY.txt"):
                    require(archive.getmember(base+file).isfile(),file)
        else:
            subprocess.run(["rpm","-K","--nosignature",next(out.glob("*.rpm"))],check=True)
            with next(out.glob("*.AppImage")).open("rb") as stream:
                require(stream.read(4)==b"\x7fELF","Invalid AppImage")
    print("Verified", len(records), "checksums and", len(files), "tracked source files")


if __name__=="__main__":
    verify(Path(sys.argv[1]), sys.argv[2] if len(sys.argv)>2 else "HEAD")
