"""Win64 software release validation from the repository root.

Use Python -B and no optimization. The default runs the native scenario.
Run --bench, --bench --large, --windows and --startup separately after
the main scenario. Each series replaces its own CSV, except helper.csv
which collects the native picker samples across scenarios. The driver
uses real windows on a disposable desktop and posts messages only to
those test windows. The synthetic server binds exclusively to loopback.
"""
import os
import json, time, threading, csv, ctypes as c, sys, struct, zlib
import http.server
from pathlib import Path
import workspace_windows as win
from check_har import check

assert win.u.SetThreadDesktop(win.t.HANDLE(win.desk))
out=Path('measurements/logbook')
out.mkdir(exist_ok=True)
received=[]
size=2
status=200
block=b'A'*65536
class Server(http.server.BaseHTTPRequestHandler):
    def do_GET(self):
        received.append(self.path)
        self.reply()

    def do_POST(self):
        received.append(self.rfile.read(int(self.headers['content-length'])))
        self.reply()

    def reply(self):
        n=size
        if not status: return
        self.send_response(status)
        self.send_header('Content-Type','text/plain')
        self.send_header('Content-Length',str(n))
        self.end_headers()
        if n==2: self.wfile.write(b'ok')
        else:
            while n:
                self.wfile.write(block[:n])
                n-=min(n,len(block))
    def log_message(self,*args): pass

server=http.server.HTTPServer(('127.0.0.1',0),Server)
threading.Thread(target=server.serve_forever,daemon=True).start()
manifest=win.private/'PacketKite/session/session.json'
manifest.parent.mkdir(parents=True)
url=f'http://127.0.0.1:{server.server_port}/message'
draft=dict(url=url,method='POST',headers=[],body=dict(mode='raw',raw='{"city":"Brussels"}',options=dict(raw=dict(language='json'))))
def seed(tabs):
    manifest.write_text(json.dumps(dict(version=1,layout=dict(size=[1280,800],hidden=True),tabs=[dict(kind=dict(Temporary=draft)) for _ in range(tabs)])))
seed(1)
def capture(name):
    w,height=win.dims(h)
    g=c.windll.gdi32
    handle=c.c_void_p
    for func in (win.u.GetDC,g.CreateCompatibleDC,g.CreateCompatibleBitmap,g.SelectObject):
        func.restype=handle
    dc=handle(win.u.GetDC(h))
    tmp=handle(g.CreateCompatibleDC(dc))
    bmp=handle(g.CreateCompatibleBitmap(dc,w,height))
    old=handle(g.SelectObject(tmp,bmp))
    if not g.BitBlt(tmp,0,0,w,height,dc,0,0,0xcc0020):
        g.SelectObject(tmp,old)
        g.DeleteObject(bmp)
        g.DeleteDC(tmp)
        win.u.ReleaseDC(h,dc)
        raise RuntimeError('window capture unavailable')
    g.SelectObject(tmp,old)
    info=struct.pack("<IiiHHIIiiII",40,w,-height,1,32,0,0,0,0,0,0)
    pixels=c.create_string_buffer(w*height*4)
    assert g.GetDIBits(tmp,bmp,0,height,pixels,info,0)
    g.DeleteObject(bmp)
    g.DeleteDC(tmp)
    win.u.ReleaseDC(h,dc)
    def chunk(tag,data):
        return struct.pack('>I',len(data))+tag+data+struct.pack('>I',zlib.crc32(tag+data))
    b=pixels.raw
    rgb=bytearray(w*height*3)
    rgb[::3],rgb[1::3],rgb[2::3]=b[2::4],b[1::4],b[::4]
    scan=b''.join(b'\0'+rgb[i:i+w*3] for i in range(0,len(rgb),w*3))
    target=Path(".local") if name=="blocked" else out
    (target/(name+'.png')).write_bytes(b'\x89PNG\r\n\x1a\n'+chunk(b'IHDR',struct.pack('>IIBBBBB',w,height,8,2,0,0,0))+chunk(b'IDAT',zlib.compress(scan))+chunk(b'IEND',b''))

def click(x,y,pause=.25):
    pt=(y<<16)+x
    win.u.PostMessageW(h,512,0,pt-1)
    time.sleep(.03)
    for msg,wp in [(512,0),(513,1),(512,1),(514,0)]:
        assert win.u.PostMessageW(h,msg,wp,pt)
    time.sleep(pause)
def dialog(x,y,cancel=False):
    click(x,y)
    time.sleep(.55)
    import ctypes as c
    u=win.u
    t=win.t
    dialogs=[]
    @c.WINFUNCTYPE(t.BOOL,t.HWND,t.LPARAM)
    def dialog(w,arg):
        pid=t.DWORD()
        u.GetWindowThreadProcessId(w,c.byref(pid))
        title=c.create_unicode_buffer(256)
        u.GetWindowTextW(w,title,256)
        if title.value=="Export redacted log to a new file":
            name=c.create_unicode_buffer(256)
            u.GetClassNameW(w,name,256)
            if name.value=="#32770" and u.IsWindowVisible(w):
                dialogs.append(w)
        return True
    for i in range(60):
        u.EnumDesktopWindows(t.HANDLE(win.desk),dialog,0)
        if dialogs: break
        if i in (15,35): click(x+1,y)
        time.sleep(.1)
    print("dialogs",len(dialogs),flush=True)
    assert len(dialogs)==1
    dlg=dialogs[0]
    pid=t.DWORD()
    u.GetWindowThreadProcessId(dlg,c.byref(pid))
    assert pid.value!=p.pid
    proc=win.k.OpenProcess(0x410,False,pid.value)
    assert proc
    try:
        class Picker:
            _handle=proc
        print("picker memory",win.mem(Picker),flush=True)
        with (out/"helper.csv").open("a",newline="") as log:
            csv.writer(log).writerow(["cancel" if cancel else "save",*win.mem(Picker)])
    finally:
        win.k.CloseHandle(t.HANDLE(proc))
    edits=[]
    @c.WINFUNCTYPE(t.BOOL,t.HWND,t.LPARAM)
    def find(w,arg):
        name=c.create_unicode_buffer(64)
        u.GetClassNameW(w,name,64)
        if name.value=="Edit" and u.IsWindowVisible(w):
            val=c.create_unicode_buffer(256)
            u.SendMessageW(w,13,256,val)
            if val.value.startswith("PacketKite"):
                edits.append(w)
        return True
    u.EnumChildWindows(dlg,find,0)
    if cancel:
        u.PostMessageW(dlg,16,0,0)
        time.sleep(.5)
        return
    path=win.private/"trial.har"
    print("edit",len(edits),flush=True)
    if len(edits)!=1:
        u.PostMessageW(dlg,16,0,0)
        raise AssertionError("filename")
    assert u.SendMessageW(edits[0],12,0,c.c_wchar_p(str(path)))
    global confirmed
    confirmed=time.perf_counter()
    u.PostMessageW(u.GetDlgItem(dlg,1),245,0,0)
    for _ in range(3000):
        time.sleep(.01)
        if path.exists():break
    assert path.exists()
    return path

def send():
    before=len(received)
    for attempt in range(8):
        click(1110+attempt,128,.045)
        for _ in range(40):
            if len(received)>before:
                time.sleep(.04)
                assert len(received)==before+1
                return
            time.sleep(.02)
    capture("blocked")
    raise AssertionError(('Send failed',before))

def start():
    global p,h
    p=win.launch("packetkite")
    h=win.wait(p)
    time.sleep(.8)
    assert win.dims(h)==(1280,800),win.dims(h)
    win.u.PostMessageW(h,7,0,0)

def drag():
    for edge in (608,607,609):
        def pointer(message,x,y):
            assert win.u.PostMessageW(h,message,int(message!=514),(y<<16)+x)
        pointer(512,630,edge)
        pointer(513,634,edge)
        time.sleep(.04)
        pointer(512,650,edge)
        time.sleep(.05)
        for i in range(12):
            pointer(512,660+i,edge-10*i)
            time.sleep(.06)
        pointer(514,672,edge-110)
        time.sleep(.3)
        dc=win.t.HANDLE(win.u.GetDC(h))
        try:
            pixel=win.c.windll.gdi32.GetPixel(dc,100,567)
        finally: win.u.ReleaseDC(h,dc)
        if pixel!=0xece3dc: return
    raise AssertionError("No visible resize")

def drag_only():
    start()
    try:
        click(160,760)
        send()
        click(55,760)
        click(180,650)
        drag()
    finally:
        capture("resize")
        assert win.stop(p)==0

def demo():
    global status
    start()
    try:
        send()
        click(145,755)
        send()
        send()
        click(145,755)
        send()
        capture("collapsed")
        click(55,755)
        capture("expanded")
        click(180,652)
        capture("inspect")
        click(180,680)
        (out/"helper.csv").write_text("action,private_ws,commit,ws\n")
        with (out/"picker.csv").open("w",newline="") as file:
            table=csv.writer(file)
            table.writerow(["stage","private_ws","commit","ws","handles"])
            table.writerow(["before",*win.mem(p),handles()])
            for i in range(12):
                dialog(335,585,True)
                time.sleep(.65)
                assert not (win.private/"trial.har").exists()
                table.writerow(["cancel"+str(i+1),*win.mem(p),handles()])
            path=dialog(335,585)
            time.sleep(.7)
            table.writerow(["save",*win.mem(p),handles()])
            time.sleep(12)
            table.writerow(["settled",*win.mem(p),handles()])
        data=path.read_bytes()
        log=json.loads(data)["log"]
        assert check(log)==[b"ok",b"ok"]
        assert all(e["request"]["postData"]["text"]=='{"city":"Brussels"}' for e in log["entries"])
        time.sleep(.4)
        capture("export")
        click(147,585)
        status=0
        send()
        time.sleep(.35)
        click(150,710)
        capture("error")
        click(240,585)
        capture("clear")
        status=200
        send()
        time.sleep(.3)
        click(180,651)
        drag()
        capture("resize")
    finally:
        assert win.stop(p)==0
    assert b"logbook" not in manifest.read_bytes().lower()
    start()
    try:
        assert len(received)==6 and path.read_bytes()==data
        capture("restart")
        click(55,755)
        capture("empty")
        win.u.SetWindowPos(h,0,0,0,940,690,6)
        time.sleep(.45)
        capture("compact")
    finally:
        assert win.stop(p)==0

def handles():
    n=win.t.DWORD()
    assert win.k.GetProcessHandleCount(win.t.HANDLE(p._handle),c.byref(n))
    return n.value

def clear_log():
    for _ in range(4):
        click(243,760)
        if not list(scratch.iterdir()): return
    capture("blocked")
    raise AssertionError("Clear left storage")

def sample(label,ms=0,peak=None):
    time.sleep(.2)
    mem=win.mem(p)
    disk=sum(item.stat().st_size for item in scratch.iterdir() if item.is_file())
    row=[trial,label,*mem,handles(),disk,round(ms,2),*(peak or mem[:2])]
    print(row,flush=True)
    writer.writerow(row)
    file.flush()

def peak_during(action):
    peak=list(win.mem(p)[:2])
    done=threading.Event()
    def monitor():
        while not done.wait(.004):
            peak[:]=map(max,peak,win.mem(p))
    thread=threading.Thread(target=monitor)
    thread.start()
    try:
        action()
    finally:
        done.set()
        thread.join()
    return peak

def benchmark():
    global size,trial,file,writer,scratch,h
    scratch=win.private/"scratch"
    scratch.mkdir()
    os.environ.update(TEMP=str(scratch),TMP=str(scratch))
    series="large" if "--large" in sys.argv else "usage"
    with (out/(series+".csv")).open("w",newline="") as file:
        writer=csv.writer(file)
        writer.writerow("trial,case,private_ws,commit,ws,handles,temp_bytes,ms,peak_private_ws,peak_commit".split(","))
        for trial in range(3):
            seed(2 if series=="usage" else 1)
            start()
            try:
                if series=="usage":
                    sample("collapsed")
                    click(52,755)
                    sample("expanded")
                    click(52,585)
                    for _ in range(12): send()
                    sample("disabled")
                    click(165,760)
                    for i in range(1,251):
                        if i==6: click(240,55)
                        send()
                        if i in (10,100,250): sample(str(i))
                    capture("full")
                    assert sum(x.stat().st_size for x in scratch.iterdir())==500
                    sample("pre-picker")
                    path=dialog(350,760)
                    assert len(check(json.loads(path.read_bytes())["log"]))==250
                    path.unlink()
                    sample("post-picker")
                    time.sleep(.5)
                    clear_log()
                    sample("clear")
                    for i in range(10):
                        for _ in range(5): send()
                        clear_log()
                        sample("cycle"+str(i))
                    original=h
                    assert win.launch("kite",args=["--new-window"]).communicate(timeout=10)==0
                    time.sleep(.6)
                    h=next(w for w in win.windows(p) if w!=original)
                    width,height=win.dims(h)
                    click(145,height-45)
                    capture("second")
                    sample("two")
                    win.u.PostMessageW(h,16,0,0)
                    h=original
                    time.sleep(.5)
                    continue
                for mode in ("off","on"):
                    if mode=="on": click(162,760)
                    size=100*1024*1024
                    sample("before-"+mode)
                    def transfer():
                        global elapsed
                        assert not list(scratch.iterdir())
                        t=time.perf_counter()
                        send()
                        # Wait for the anonymous file to reach the final length.
                        for _ in range(3000):
                            if any(x.stat().st_size==size for x in scratch.iterdir()):
                                elapsed=(time.perf_counter()-t)*1000
                                time.sleep(.55)
                                return
                            time.sleep(.005)
                        raise AssertionError(list(scratch.iterdir()))
                    peak=peak_during(transfer)
                    sample(mode,elapsed,peak)
                    size=2
                    send()
                    sample("replace-"+mode)
                    assert sum(x.stat().st_size for x in scratch.iterdir())==(104857602 if mode=="on" else 0), mode
                def publish():
                    global duration
                    path=dialog(335,760)
                    duration=(time.perf_counter()-confirmed)*1000
                    assert path.stat().st_size>139810000
                peak=peak_during(publish)
                sample("export",duration,peak)
                path=win.private/"trial.har"
                assert check(json.loads(path.read_bytes())["log"])==[b"A"*(100*1024*1024),b"ok"]
                path.unlink()
                time.sleep(.5)
                clear_log()
                sample("release")
            finally:
                assert win.stop(p)==0
                assert not list(scratch.iterdir())

def windows():
    global h,trial,file,writer,scratch
    scratch=win.private/"scratch"
    scratch.mkdir()
    os.environ.update(TEMP=str(scratch),TMP=str(scratch))
    with (out/"windows.csv").open("w",newline="") as file:
        writer=csv.writer(file)
        writer.writerow("trial,case,private_ws,commit,ws,handles,temp_bytes,ms,peak_private_ws,peak_commit".split(","))
        for trial in range(3):
            seed(1)
            start()
            try:
                first=h
                opened=[h]
                for n in range(1,6):
                    if n>1:
                        folder=win.private/f"Lab{trial}-{n}"
                        folder.mkdir()
                        doc=json.loads(Path("fixtures/postman/roundtrip.json").read_bytes())
                        doc["info"]["name"]="Lab"
                        doc["item"]=[dict(name="Sample",request=dict(method="GET",url=url+str(n)))]
                        collection=folder/"lab.json"
                        source=json.dumps(doc).encode()
                        collection.write_bytes(source)
                        assert win.launch("kite",args=[str(folder)]).communicate(timeout=10)==0
                        time.sleep(.8)
                        h=next(w for w in win.windows(p) if w not in opened)
                        opened.append(h)
                        assert win.dims(h)==(1280,800)
                        win.u.PostMessageW(h,7,0,0)
                        # Wait for the GET row to be painted on this isolated desktop.
                        for attempt in range(5):
                            click(51+attempt,160,.55)
                            dc=win.t.HANDLE(win.u.GetDC(h))
                            try:
                                visible=any((win.c.windll.gdi32.GetPixel(dc,x,y)&255)<150
                                            for x in range(73,116,2) for y in range(188,200,2))
                            finally:
                                win.u.ReleaseDC(h,dc)
                            if visible: break
                        assert visible
                        click(96,193)
                        click(95,194)
                        time.sleep(.3)
                        send()
                        assert received[-1]=="/message"+str(n)
                        assert sum(x.stat().st_size for x in scratch.iterdir())==2*(n-1)
                    click(160,760)
                    send()
                    sample(str(n))
                    assert sum(x.stat().st_size for x in scratch.iterdir())==2*n
                assert collection.read_bytes()==source
                capture("fifth")
                click(242,760)
                assert sum(x.stat().st_size for x in scratch.iterdir())==8
                for other in opened[1:]:
                    win.u.PostMessageW(other,16,0,0)
                time.sleep(.7)
                h=first
                sample("closed")
                assert sum(x.stat().st_size for x in scratch.iterdir())==2
            finally:
                assert win.stop(p)==0
            assert not list(scratch.iterdir())

def startup():
    ready=manifest.parent.parent/"startup.csv"
    with (out/"startup.csv").open("w",newline="") as file:
        writer=csv.writer(file)
        writer.writerow(["trial","editor_ms","usable_ms","private_ws","commit","ws","idle_cpu_seconds_60"])
        for trial in range(21):
            seed(0)
            ready.unlink(missing_ok=True)
            before=time.time_ns()
            child=win.launch("packetkite", PACKETKITE_LOG_READY="1")
            try:
                window=win.wait(child)
                for _ in range(300):
                    if ready.exists() and ready.stat().st_size: break
                    time.sleep(.01)
                first,usable,reads,docs,lookups=map(int,ready.read_bytes().split(b","))
                assert reads==docs==lookups==0
                time.sleep(10 if not trial else .8)
                assert win.dims(window)==(1280,800),win.dims(window)
                mem=win.mem(child)
                idle=""
                if not trial:
                    cpu=win.cpu(child)
                    time.sleep(60)
                    idle=win.cpu(child)-cpu
                writer.writerow([trial,(first-before)/1e6,(usable-before)/1e6,*mem,idle])
                file.flush()
            finally:
                assert win.stop(child)==0

try:
    if "--startup" in sys.argv: startup()
    elif "--drag" in sys.argv: drag_only()
    elif "--windows" in sys.argv: windows()
    elif "--bench" in sys.argv: benchmark()
    else: demo()
finally:
    server.shutdown()
    win.session.cleanup()
    win.u.CloseDesktop(win.t.HANDLE(win.desk))
