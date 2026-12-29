"""Assemble local, unsigned test artifacts using an existing locked release build.
Does not install packages, download anything or run the application.
"""
import argparse
import hashlib
import os
from pathlib import Path
import platform
import re
import shutil
import subprocess
import sys
import tempfile
import tomllib
import zipfile

ROOT = Path(__file__).resolve().parent.parent
os.chdir(ROOT)
VERSION = tomllib.loads(Path("Cargo.toml").read_text())["package"]["version"]
NAME = "packetkite-" + VERSION


def run(*args, **kwargs):
    return subprocess.run(args, check=True, **kwargs)


def inventory(dest):
    tree = run("cargo", "tree", "--offline", "--locked", "-e", "normal,build",
               "--prefix", "none", "--format", "{p}|{l}", stdout=subprocess.PIPE,
               encoding="utf-8").stdout
    registry = Path(os.environ.get("CARGO_HOME", Path.home()/".cargo"))/"registry"/"src"
    lines = set()
    for entry in tree.splitlines():
        package, license_id = entry.removesuffix(" (*)").split("|", 1)
        name, version = package.split()[:2]
        if name == "packetkite":
            continue
        if not re.fullmatch(r"[a-zA-Z0-9_-]+", name):
            raise ValueError(name)
        folder = name + "-" + version[1:]
        src = ROOT/"vendor"/name
        if not src.is_dir():
            src = next(registry.glob("*/" + folder))
        licenses = sorted(p for p in src.rglob("*") if p.is_file() and
                          (p.name.upper().startswith(("LICENSE", "LICENCE", "COPYING", "NOTICE", "COPYRIGHT")) or (name=="epaint_default_fonts" and p.suffix==".txt")))
        lines.add(f"{name} {version}  {license_id}  ({len(licenses)} files)")
        for file in licenses:
            target = dest/"licenses"/folder/file.relative_to(src)
            target.parent.mkdir(exist_ok=True, parents=True)
            shutil.copyfile(file, target)
    (dest/"INVENTORY.txt").write_text("\n".join(sorted(lines))+"\n", encoding="utf-8")
    print(len(lines), "dependencies,", sum("(0 files)" in s for s in lines),
          "need manual license file review")


def checksums(out):
    files = sorted(f for f in out.iterdir() if f.is_file() and f.name != "SHA256SUMS")
    with (out/"SHA256SUMS").open("w", encoding="utf-8", newline="\n") as sums:
        for f in files:
            with f.open("rb") as stream:
                digest = hashlib.file_digest(stream, "sha256").hexdigest()
            print(digest, f.name, sep="  ", file=sums)


def linux(stage, out, arch):
    base = NAME+"-linux-"+arch
    appdir = stage.parent/"AppDir"
    bindir = appdir/"usr/bin"
    bindir.mkdir(parents=True)
    for exe in ("packetkite", "kite"):
        shutil.copy2(stage/exe, bindir/exe)
    docs = appdir/"usr/share/doc/packetkite"
    shutil.copytree(stage, docs, ignore=shutil.ignore_patterns("packetkite","kite"))
    desktop = "[Desktop Entry]\nType=Application\nName=PacketKite\nExec=packetkite %f\nIcon=packetkite\nCategories=Development;\n"
    icon = '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"><path fill="#008579" d="M4 23 60 4 41 60 29 35z"/><path fill="#fff" d="M29 35 52 12 32 40z"/></svg>'
    for path, text in [("applications/packetkite.desktop", desktop), ("icons/hicolor/scalable/apps/packetkite.svg", icon)]:
        file = appdir/"usr/share"/path
        file.parent.mkdir(parents=True, exist_ok=True)
        file.write_text(text)
    deb = stage.parent/"debian"
    shutil.copytree(appdir, deb)
    (deb/"DEBIAN").mkdir()
    cpu = {"x86_64":"amd64", "aarch64":"arm64"}[arch]
    (deb/"DEBIAN/control").write_text(f"Package: packetkite\nVersion: {VERSION}\nArchitecture: {cpu}\nMaintainer: PacketKite\nDescription: Native HTTP and WebSocket desktop client\n")
    run("dpkg-deb","--root-owner-group","--build",deb,out/(base+".deb"))
    if arch == "aarch64":
        run("tar","-czf",out/(base+".tar.gz"),"-C",stage.parent,stage.name)
        return
    spec = stage.parent/"packetkite.spec"
    spec.write_text(f"""Name: packetkite
Version: {VERSION}
Release: 1
Summary: Native HTTP and WebSocket desktop client
License: GPL-3.0-only
%description
PacketKite API client
%install
mkdir -p "%{{buildroot}}"
cp -a "{appdir}/usr" "%{{buildroot}}/"
%files
/usr/bin/kite
/usr/bin/packetkite
/usr/share/doc/packetkite
/usr/share/applications/packetkite.desktop
/usr/share/icons/hicolor/scalable/apps/packetkite.svg
""")
    top = stage.parent/"rpm"
    run("rpmbuild","--define",f"_topdir {top}","-bb",spec)
    shutil.copy2(next((top/"RPMS").glob("*/*.rpm")),out/(base+".rpm"))
    (appdir/"packetkite.desktop").write_text(desktop)
    (appdir/"packetkite.svg").write_text(icon)
    launcher = appdir/"AppRun"
    launcher.write_text('#!/bin/sh\nexec "$APPDIR/usr/bin/packetkite" "$@"\n')
    launcher.chmod(0o755)
    run("appimagetool",appdir,out/(base+".AppImage"))


def mac(stage, out):
    volume = stage.parent/"volume"
    app = volume/"PacketKite.app/Contents"
    binaries = app/"MacOS"
    binaries.mkdir(parents=True)
    for exe in ("packetkite","kite"):
        run("lipo","-create",*(Path("target")/(a+"-apple-darwin")/"release"/exe
                              for a in ("aarch64","x86_64")),"-output",binaries/exe)
    import plistlib
    (app/"Info.plist").write_bytes(plistlib.dumps(dict(CFBundleName="PacketKite",
        CFBundleIdentifier="dev.packetkite.desktop",CFBundleExecutable="packetkite",
        CFBundleVersion=VERSION,CFBundleShortVersionString=VERSION,CFBundlePackageType="APPL")))
    shutil.copytree(stage, app/"Resources")
    run("hdiutil","create","-srcfolder",volume,"-format","UDZO",out/(NAME+"-universal.dmg"))


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("out",type=Path)
    parser.add_argument("--msi",action="store_true")
    opts = parser.parse_args()
    out = opts.out.resolve()
    out.mkdir(parents=True,exist_ok=False)
    if run("git","status","--porcelain","--untracked-files=no",stdout=subprocess.PIPE).stdout:
        raise RuntimeError("Commit tracked changes before producing the source archive")
    run("git","archive","--format=zip","--prefix="+NAME+"/","-o",out/(NAME+"-source.zip"),"HEAD")
    with tempfile.TemporaryDirectory(dir=out) as folder:
        stage = Path(folder)/NAME
        stage.mkdir()
        for file in ("LICENSE","THIRD_PARTY_NOTICES.md","README.md","Cargo.lock"):
            shutil.copy2(file,stage/file)
        inventory(stage)
        if sys.platform=="darwin":
            mac(stage,out)
        else:
            for exe in ("packetkite","kite"):
                filename = exe + (".exe" if os.name=="nt" else "")
                shutil.copy2(Path("target/release")/filename, stage/filename)
            if os.name=="nt":
                with zipfile.ZipFile(out/(NAME+"-windows-x86_64.zip"),"w",zipfile.ZIP_DEFLATED) as z:
                    for f in sorted(stage.rglob("*")):
                        if f.is_file():
                            z.write(f,f.relative_to(stage.parent))
                if opts.msi:
                    from windows import build
                    build(stage, out/(NAME+"-windows-x86_64.msi"),VERSION)
            else:
                linux(stage,out,platform.machine())
    checksums(out)


if __name__=="__main__":
    main()
