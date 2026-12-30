"""Compare a trusted local Windows MSI cabinet with its portable archive, without installation."""
import ctypes as c
import msilib
from pathlib import Path
import subprocess
import sys
import tempfile
import zipfile


def cabinet(path, dest):
    # Python's msilib provides no GetStream. Use the Windows Installer read-only API.
    api = c.WinDLL("msi")
    db, view, record = c.c_uint(), c.c_uint(), c.c_uint()

    def check(code):
        if code:
            raise c.WinError(code)

    try:
        check(api.MsiOpenDatabaseW(str(path.resolve()), None, c.byref(db)))
        query = "SELECT `Data` FROM `_Streams` WHERE `Name`='files.cab'"
        check(api.MsiDatabaseOpenViewW(db, query, c.byref(view)))
        check(api.MsiViewExecute(view, 0))
        check(api.MsiViewFetch(view, c.byref(record)))
        buffer = c.create_string_buffer(65536)
        with dest.open("xb") as stream:
            while True:
                size = c.c_uint(len(buffer))
                check(api.MsiRecordReadStream(record, 1, buffer, c.byref(size)))
                if not size.value:
                    break
                stream.write(buffer.raw[:size.value])
    finally:
        for handle in (record, view, db):
            if handle.value:
                api.MsiCloseHandle(handle)


def check_package(path, portable, root):
    db = msilib.OpenDatabase(str(path.resolve()), msilib.MSIDBOPEN_READONLY)

    def rows(query):
        view = db.OpenView(query)
        view.Execute(None)
        return [tuple(row.GetString(i+1) for i in range(row.GetFieldCount()))
                for row in iter(view.Fetch, None)]

    props = dict(rows("SELECT * FROM Property"))
    version, code = props["ProductVersion"], props["UpgradeCode"]
    expected = {(code, "", version, "", "512", "", "OLDVERSION"),
                (code, version, "", "", "2", "", "LATER")}
    if set(rows("SELECT * FROM Upgrade")) != expected or not any(
            row[0] == "NOT LATER" for row in rows("SELECT * FROM LaunchCondition")):
        raise ValueError("Unexpected upgrade or downgrade rules")
    files = rows("SELECT File, FileName FROM File")
    cab = root / "files.cab"
    cabinet(path, cab)
    subprocess.run(["expand.exe", "-F:*", cab, root], check=True, stdout=subprocess.PIPE)
    with zipfile.ZipFile(portable) as archive:
        base = portable.name.removesuffix("-windows-x86_64.zip") + "/"
        if base.rstrip("/").removeprefix("packetkite-").split("-")[0] != version:
            raise ValueError("Installer version does not match portable archive")
        expected = {p.removeprefix(base) for p in archive.namelist() if p.startswith(base)}
        found = set()

        def compare(name, data):
            if name in found or data != archive.read(base+name):
                raise ValueError(name)
            found.add(name)

        for key, filename in files:
            name = filename.split("|")[-1]
            if name == "licenses.zip":
                with zipfile.ZipFile(root/key) as licenses:
                    for part in licenses.namelist():
                        compare(part, licenses.read(part))
            else:
                compare(name, (root/key).read_bytes())
        if found != expected:
            raise ValueError(expected ^ found)
        print(version, len(files), "MSI files,", len(found), "matching portable files")
    return props["ProductCode"], code, rows("SELECT ComponentId, KeyPath FROM Component")


if __name__ == "__main__":
    previous = None
    for folder in map(Path, sys.argv[1:]):
        with tempfile.TemporaryDirectory() as temp:
            current = check_package(next(folder.glob("*.msi")),
                                    next(folder.glob("*-windows-x86_64.zip")), Path(temp))
            if previous and (current[0] == previous[0] or current[1] != previous[1]
                             or set(current[2]) != set(previous[2])):
                raise ValueError("Rebuild identity mismatch")
            previous = current
