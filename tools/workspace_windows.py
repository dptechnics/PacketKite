"""Run from the repository root after a software release build. Add --measure to record memory."""
import ctypes as c, subprocess as sp, os, time, sys, csv, uuid
from pathlib import Path
from ctypes import wintypes as t
u = c.windll.user32
u.SetProcessDPIAware()
k = c.windll.kernel32
u.CreateDesktopW.restype = t.HANDLE
name = 'kite' + uuid.uuid4().hex
desk = u.CreateDesktopW(name, None, None, 0, 511, None)
if not desk:
    raise OSError(c.WinError())
import tempfile
if c.sizeof(t.HANDLE) != 8:
    raise RuntimeError('Requires 64-bit Windows Python')
root = Path('target/release').resolve()
session = tempfile.TemporaryDirectory()
private = Path(session.name)
profile_dir = private
out = Path('.local/workspace')
out.mkdir(parents=True, exist_ok=True)

def launch(n, **opts):
    return Process(n, opts)

class Process:

    def __init__(self, n, opts):
        args = opts.pop('args', [])
        profile = str(profile_dir)
        os.environ.update(APPDATA=profile, LOCALAPPDATA=profile, **opts)
        # Win64 STARTUPINFOW, with lpDesktop at byte 16. No input to the interactive desktop.
        info = (c.c_ulonglong * 13)()
        info[0] = 104
        desktop = c.create_unicode_buffer(name)
        info[2] = c.addressof(desktop)
        pi = (c.c_ulonglong * 3)()
        if not k.CreateProcessW(str(root / (n + '.exe')), c.create_unicode_buffer(sp.list2cmdline([n] + args)), None, None, False, 0x08000000, None, str(private), info, pi):
            raise OSError(c.WinError())
        self.pid = pi[2] & 4294967295
        self._handle = pi[0]
        k.CloseHandle(t.HANDLE(pi[1]))

    def __del__(self):
        if hasattr(self, '_handle'):
            k.CloseHandle(t.HANDLE(self._handle))

    def poll(self):
        code = t.DWORD()
        k.GetExitCodeProcess(t.HANDLE(self._handle), c.byref(code))
        self.returncode = None if code.value == 259 else code.value
        return self.returncode

    def communicate(self, timeout=1):
        if k.WaitForSingleObject(t.HANDLE(self._handle), int(timeout * 1000)) == 258:
            raise sp.TimeoutExpired('test', timeout)
        return self.poll()

    def kill(self):
        k.TerminateProcess(t.HANDLE(self._handle), 1)

def windows(p):
    handles = []

    @c.WINFUNCTYPE(t.BOOL, t.HWND, t.LPARAM)
    def cb(h, arg):
        pid = t.DWORD()
        u.GetWindowThreadProcessId(h, c.byref(pid))
        if pid.value == p.pid:
            title = c.create_unicode_buffer(128)
            u.GetWindowTextW(h, title, 128)
            if title.value.startswith('PacketKite'):
                handles.append(h)
        return True
    u.EnumDesktopWindows(t.HANDLE(desk), cb, 0)
    return handles

def wait(p):
    for i in range(500):
        if p.poll() is not None:
            raise RuntimeError(p.communicate())
        a = windows(p)
        if a:
            return a[0]
        time.sleep(0.01)
    raise RuntimeError('No window')

def mem(p):
    # PROCESS_MEMORY_COUNTERS_EX2, including PrivateWorkingSetSize.
    a = (c.c_ulonglong * 12)()
    a[0] = 96
    if not c.windll.psapi.GetProcessMemoryInfo(t.HANDLE(int(p._handle)), c.byref(a), 96):
        raise OSError(c.WinError())
    return (a[10], a[9], a[2])

def private_regions(p):
    """Group committed MEM_PRIVATE regions by allocation base in our Win64 test child."""
    blocks = {}
    address = 0
    # Win64 MEMORY_BASIC_INFORMATION layout. No contents or addresses are logged.
    info = (c.c_uint64 * 6)()
    while k.VirtualQueryEx(t.HANDLE(p._handle), c.c_void_p(address),
                           c.byref(info), c.sizeof(info)):
        base, allocation, _, size, flags, kind = info
        if flags & 0xffffffff == 0x1000 and kind & 0xffffffff == 0x20000:
            blocks[allocation] = blocks.get(allocation, 0) + size
        address = base + size
    if k.GetLastError() != 87 or not blocks:
        raise OSError(c.WinError())
    large = sorted(n for n in blocks.values() if n >= 1048576)
    return [len(blocks), sum(blocks.values()) - sum(large), " ".join(map(str, large))]


def cpu(p):
    a = [c.c_ulonglong() for _ in range(4)]
    k.GetProcessTimes(t.HANDLE(int(p._handle)), *(c.byref(x) for x in a))
    return (a[2].value + a[3].value) / 10000000.0

def dims(h):
    a = t.RECT()
    u.GetClientRect(h, c.byref(a))
    return (a.right, a.bottom)

def stop(p):
    if p.poll() is None:
        for h in windows(p):
            u.PostMessageW(h, 16, 0, 0)
    try:
        return p.communicate(timeout=4)
    except sp.TimeoutExpired:
        p.kill()
        return p.communicate()

def smoke():
    folder = private / 'Test Δ projects'
    folder.mkdir()
    file = folder / 'lab collection.json'
    file.write_bytes(Path('fixtures/postman/roundtrip.json').read_bytes())
    ps = []
    try:
        for i in range(5):
            ps.append(launch('packetkite', args=[str(folder) if i % 2 else str(folder) + '/.']))
        time.sleep(2)
        active = [p for p in ps if p.poll() is None]
        print('leaders', len(active), 'statuses', [p.poll() for p in ps], flush=True)
        assert len(active) == 1 and len(windows(active[0])) == 1
        leader = active[0]
        h = windows(leader)[0]
        u.ShowWindowAsync(h, 6)
        time.sleep(0.4)
        assert u.IsIconic(h)
        invalid = launch("kite", args=["no such file.json"])
        assert invalid.communicate(timeout=10) != 0
        for args, n in [(['./Test Δ projects'], 1), (['--new-window'], 2), ([], 2), ([str(file.relative_to(private))], 2), (['.'], 3), (['--new-window'], 4), (['--new-window'], 5)]:
            client = launch('kite', args=args)
            rc = client.communicate(timeout=15)
            time.sleep(0.6)
            print(args[0][-19:] if args else 'normal', rc, len(windows(leader)), mem(leader), flush=True)
            assert rc == 0 and len(windows(leader)) == n and (not u.IsIconic(h))
        for win in windows(leader):
            if win != h:
                u.PostMessageW(win, 16, 0, 0)
        time.sleep(1)
        print('remaining', len(windows(leader)), flush=True)
        assert len(windows(leader)) == 1
    finally:
        codes = [stop(p) for p in ps]
        assert codes == [0] * 5
    import json
    index = json.loads((private / "PacketKite/global.json").read_bytes())
    assert len(index) == 1 and Path(index[0]["path"]).samefile(file)

def measure():
    global profile_dir
    import json
    files = []
    for i in range(5):
        f = private / f'collection{i}.json'
        doc = json.loads(Path('fixtures/postman/roundtrip.json').read_bytes())
        doc["item"] = []
        for group in range(50):
            items = []
            for j in range(group * 20, group * 20 + 20):
                request = dict(method="GET", url=f"http://127.0.0.1:18080/{j}", description="x" * 1900)
                items.append(dict(name=f"Request {j}", request=request))
            doc["item"].append(dict(name=f"Folder {group}", item=items))
        if "--m2d" in sys.argv and "--stability" in sys.argv:
            doc.update(packetkite=dict(version=1,tls=dict(min="V13",exchange="PreferHybrid")))
        if "--m2c" in sys.argv and "--stability" in sys.argv:
            doc.update(variable=[dict(key="api_token", value="")], packetkite=dict(version=1, askOnUse=["api_token"]),
                       auth=dict(type="bearer", bearer=[dict(key="token",value="{{api_token}}",type="string")]))
        doc["info"]["name"] = f"Laboratory {i}"
        doc["info"]["description"] = ""
        doc["info"]["description"] = "x" * (2097152 - len(json.dumps(doc)))
        f.write_bytes(json.dumps(doc).encode())
        assert f.stat().st_size == 2097152
        files.append(str(f))

    def command(arg):
        client = launch('kite', args=[arg])
        assert client.communicate(timeout=14) == 0

    def sample(label, count):
        time.sleep(0.8)
        assert len(windows(p)) == count
        row = [trial, label, count, *mem(p)]
        print(row, dims(windows(p)[0]), flush=True)
        writer.writerow(row)
        stream.flush()

    def close():
        for h in windows(p):
            if h != first:
                u.PostMessageW(h, 16, 0, 0)
    if "--stability" in sys.argv:
        trial = int(sys.argv[-1])
        log = private / "counts.csv"

        def drained(loaded):
            deadline = time.monotonic() + 10
            start = log.stat().st_size if log.exists() else 0
            while time.monotonic() < deadline:
                time.sleep(0.06)
                if not log.exists():
                    continue
                with log.open('rb') as f:
                    f.seek(start)
                    lines = f.read().split(b'\n')[:-1]
                if len(lines) < 3:
                    continue
                last = lines[-3:]
                if len(set(last)) == 1:
                    row = list(map(int, last[-1].split(b',')))
                    if row[0] == 1 + loaded and row[4] == 0 and row[3] == loaded:
                        return row
            raise RuntimeError(("workers did not settle", log.read_bytes()[-200:] if log.exists() else None))

        ownership = "--ownership" in sys.argv
        if ownership:
            (private / "disposable.flag").touch()
            os.environ["KITE_SURFACE_TEST"] = "1"
        p = launch("packetkite", KITE_COUNTS="1")
        try:
            first = wait(p)
            time.sleep(1)
            assert dims(first) == (1280, 800), dims(first)
            profile = "--regions" in sys.argv
            name = "ownership" if ownership else "regions" if profile else "stability"
            with (out / f"{name}{trial}.csv").open("w", newline="") as stream:
                writer = csv.writer(stream)
                writer.writerow(["cycle", "phase", "private_ws", "private_bytes", "handles",
                                 "views", "documents", "watchers", "directories", "jobs",
                                 "cached_rows", "global_refs", "preview_bytes"] +
                                (["jars", "credentials"] if "--extended-counts" in sys.argv else []) +
                                (["allocations", "small_bytes", "large_bytes"] if profile else []) +
                                (["surface_state", "surface_type", "region_bytes", "gdi"] if ownership else []))
                for cycle in range(1, 1001 if "--thousand" in sys.argv else 101):
                    command("--new-window")
                    command(files[0])
                    for loaded in (1, 0):
                        if not loaded:
                            close()
                            time.sleep(0.18 if profile and not ownership else 1)
                        else:
                            time.sleep(0.25)
                        counts = drained(loaded)
                        handles = t.DWORD()
                        assert k.GetProcessHandleCount(t.HANDLE(p._handle), c.byref(handles))
                        assert len(windows(p)) == loaded + 1 and first in windows(p)
                        assert all(dims(h) == (1280, 800) for h in windows(p))
                        surface = []
                        if ownership:
                            # Only the disposable child's transient log contains an address.
                            pointer = counts.pop()
                            info = (c.c_uint64 * 6)()
                            assert pointer and k.VirtualQueryEx(t.HANDLE(p._handle), c.c_void_p(pointer),
                                                               c.byref(info), c.sizeof(info))
                            surface = [info[4] & 0xffffffff, info[5] & 0xffffffff, info[3],
                                       u.GetGuiResources(t.HANDLE(p._handle), 0)]
                        writer.writerow([cycle, "loaded" if loaded else "settled", *mem(p)[:2],
                                         handles.value, *counts, *(private_regions(p) if profile else []), *surface])
                        stream.flush()
        finally:
            assert stop(p) == 0
        return
    if "--cycles" in sys.argv:
        profile_dir = private / "cycles"
        profile_dir.mkdir()
        p = launch("packetkite")
        try:
            first = wait(p)
            time.sleep(1)
            extended = "--extended" in sys.argv
            filename = "baseline300.csv" if extended else "cycles.csv"
            with (out / filename).open("w", newline="") as stream:
                writer = csv.writer(stream)
                fields = ["cycle", "loaded_private_ws", "unloaded_private_ws", "unloaded_private_bytes", "settled_private_ws", "handles"]
                if extended:
                    fields.extend(["settled_private_bytes", "gdi", "user"])
                writer.writerow(fields)
                for cycle in range(1, 301 if extended else 101):
                    command("--new-window")
                    command(files[0])
                    time.sleep(0.25)
                    assert len(windows(p)) == 2
                    loaded = mem(p)[0]
                    close()
                    time.sleep(0.18)
                    assert windows(p) == [first]
                    unloaded = mem(p)[:2]
                    settled = commit = ""
                    if cycle == 1 or cycle % 10 == 0:
                        time.sleep(2)
                        settled, commit = mem(p)[:2]
                    handles = t.DWORD()
                    process = t.HANDLE(p._handle)
                    assert k.GetProcessHandleCount(process, c.byref(handles))
                    row = [cycle, loaded, *unloaded, settled, handles.value]
                    if extended:
                        row.extend([commit, u.GetGuiResources(process, 0), u.GetGuiResources(process, 1)])
                    writer.writerow(row)
                    stream.flush()
        finally:
            assert stop(p) == 0
        return
    with (out / 'memory.csv').open('w', newline='') as stream:
        writer = csv.writer(stream)
        writer.writerow(['trial', 'case', 'windows', 'private_ws_bytes', 'private_bytes', 'working_set_bytes'])
        for trial in range(1, 4):
            for mode in ('empty', 'shared', 'distinct'):
                private_case = private / f'{mode}-{trial}'
                private_case.mkdir()
                profile_dir = private_case
                p = launch('packetkite')
                try:
                    first = wait(p)
                    for i in range(5):
                        if i:
                            command('--new-window')
                        if mode != 'empty':
                            command(files[i if mode == 'distinct' else 0])
                        if i in (0, 2, 4):
                            sample(mode, i + 1)

                    close()
                    sample(mode + '-closed', 1)
                    if mode != 'empty':
                        command('--new-window')
                        u.PostMessageW(first, 16, 0, 0)
                        sample(mode + '-unloaded', 1)
                finally:
                    assert stop(p) == 0
def idle():
    p = launch("packetkite")
    try:
        wait(p)
        time.sleep(10)
        before = mem(p)
        start = cpu(p)
        time.sleep(60)
        elapsed = cpu(p) - start
        with (out / "idle.csv").open("w", newline="") as stream:
            writer = csv.writer(stream)
            writer.writerow(["private_ws_bytes", "private_bytes", "working_set_bytes", "cpu_seconds_over_60s"])
            writer.writerow([*before, elapsed])
    finally:
        assert stop(p) == 0


if __name__ == "__main__":
    try:
        if "--stability" in sys.argv:
            root = Path(".local/m2d" if "--m2d" in sys.argv else ".local/m2c" if "--m2c" in sys.argv else ".local/m2b" if "--m2b" in sys.argv else ".local/stability").resolve()
            measure()
        elif "--idle" in sys.argv:
            idle()
        else:
            smoke()
            if "--measure" in sys.argv or "--cycles" in sys.argv:
                measure()
    finally:
        session.cleanup()
        u.CloseDesktop(t.HANDLE(desk))
