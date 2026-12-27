"""Exercise native messages on just the isolated Windows software client."""
import json, time, threading
import http.server
from pathlib import Path
import workspace_windows as win

assert win.u.SetThreadDesktop(win.t.HANDLE(win.desk))
received=[]
class Server(http.server.BaseHTTPRequestHandler):
    def do_POST(self):
        received.append(self.rfile.read(int(self.headers['content-length'])))
        self.send_response(200)
        self.send_header('Content-Length','2')
        self.end_headers()
        self.wfile.write(b'ok')

server=http.server.HTTPServer(('127.0.0.1',0),Server)
threading.Thread(target=server.serve_forever,daemon=True).start()
manifest=win.private/'PacketKite/session/session.json'
manifest.parent.mkdir(parents=True)
url=f'http://127.0.0.1:{server.server_port}/message'
draft=dict(url=url,method='POST',headers=[],body=dict(mode='raw',raw='{"city":"Brussels"}',options=dict(raw=dict(language='json'))))
manifest.write_text(json.dumps(dict(version=1,layout=dict(size=[1280,800],hidden=True),tabs=[dict(kind=dict(Temporary=draft))])))
def capture(name):
    import ctypes as c, struct
    g=c.windll.gdi32
    handle=c.c_void_p
    for func in (win.u.GetDC,g.CreateCompatibleDC,g.CreateCompatibleBitmap,g.SelectObject):
        func.restype=handle
    dc=handle(win.u.GetDC(h))
    tmp=handle(g.CreateCompatibleDC(dc))
    bmp=handle(g.CreateCompatibleBitmap(dc,1280,800))
    old=handle(g.SelectObject(tmp,bmp))
    if not g.BitBlt(tmp,0,0,1280,800,dc,0,0,0xcc0020):
        g.SelectObject(tmp,old)
        g.DeleteObject(bmp)
        g.DeleteDC(tmp)
        win.u.ReleaseDC(h,dc)
        print('window capture unavailable')
        return
    g.SelectObject(tmp,old)
    info=struct.pack("<IiiHHIIiiII",40,1280,-800,1,32,0,0,0,0,0,0)
    pixels=c.create_string_buffer(1280*800*4)
    assert g.GetDIBits(tmp,bmp,0,800,pixels,info,0)
    g.DeleteObject(bmp)
    g.DeleteDC(tmp)
    win.u.ReleaseDC(h,dc)
    if name is None:
        return b''.join(pixels.raw[4*(1280*y+301):4*(1280*y+337)] for y in range(205,221))
    Path('.local/'+name+'.bmp').write_bytes(struct.pack('<2sIHHI',b'BM',54+len(pixels),0,0,54)+info+pixels.raw)

def click(x,y):
    pt=(y<<16)+x
    win.u.PostMessageW(h,512,0,pt-1)
    time.sleep(.03)
    for msg,wp in [(512,0),(513,1),(512,1),(514,0)]:
        assert win.u.PostMessageW(h,msg,wp,pt)
    time.sleep(.42)
def edit_button(x,y):
    # Wait for the template byte count to change. These three edits all change size.
    previous=capture(None)
    for _ in range(3):
        click(x,y)
        if capture(None)!=previous:
            return
    raise AssertionError('No edit observed in the template size label')

def open_body():
    # Wait for the selected tab background on the isolated light-theme window.
    for _ in range(4):
        click(358,176)
        dc=win.t.HANDLE(win.u.GetDC(h))
        try:
            color=win.c.windll.gdi32.GetPixel(dc,340,170)
        finally:
            win.u.ReleaseDC(h,dc)
        if color != -1 and ((color>>8)&255) > (color&255)+12:
            return
    raise AssertionError('The body tab did not become active')

def key(vk,scan):
    for msg,bits in [(256,0),(257,0xc0000000)]:
        assert win.u.PostMessageW(h,msg,vk,(scan<<16)|1|bits)
        time.sleep(.09)

try:
    p=win.launch('packetkite')
    try:
        h=win.wait(p)
        time.sleep(.8)
        print(win.dims(h),flush=True)
        assert win.dims(h)==(1280,800)
        win.u.PostMessageW(h,7,0,0)
        open_body()
        capture("native-body")
        initial=capture(None)
        for _ in range(3):
            click(88,306)
            key(35,0x4f)
            key(32,0x39)
            time.sleep(.2)
            if capture(None)!=initial:
                break
        else:
            raise AssertionError("Initial key edit was not received")
        def send():
            # Only this disposable HTTP server accepts these synthetic messages.
            # A hidden window can miss a click. Wait for the loopback observation
            # before proceeding, and never retry a send that reached the server.
            before=len(received)
            for attempt in range(2):
                click(1110,128)
                deadline=time.monotonic()+1.5
                while len(received)==before and time.monotonic()<deadline:
                    time.sleep(.05)
                if len(received)>before:
                    time.sleep(.4)
                    assert len(received)==before+1
                    return
                print('No loopback activity after click',attempt+1,flush=True)
            raise AssertionError('Send button did not deliver a loopback request')
        send()
        edit_button(40,279)
        send()
        edit_button(106,279)
        send()
        edit_button(120,246)
        time.sleep(.3)
        send()
        capture('native-send')
        print('received',received,flush=True)
    finally:
        print('exit',win.stop(p),flush=True)
    saved=json.loads(manifest.read_bytes())['tabs'][0]['kind']['Temporary']
    print('restored',saved['body']['raw'],flush=True)
    original=draft['body']['raw'].encode()
    assert received[:3]==[original+b' ',original,original+b' ']
    assert len(received)==4 and b'\n' in received[3] and json.loads(received[3])==json.loads(original)
    assert received[-1]==saved['body']['raw'].encode()
    p=win.launch('packetkite')
    try:
        h=win.wait(p)
        time.sleep(.95)
        win.u.PostMessageW(h,7,0,0)
        send()
        assert len(received)==5 and received[4]==received[3]
    finally:
        assert win.stop(p)==0
    data=json.loads(manifest.read_bytes())
    original='x'*56000
    data['tabs'][0]['kind']['Temporary']['body']['raw']=original
    data['tabs'][0]['body']=None
    manifest.write_text(json.dumps(data))
    p=win.launch('packetkite')
    try:
        h=win.wait(p)
        time.sleep(.95)
        win.u.PostMessageW(h,7,0,0)
        open_body()
        capture("native-before")
        def pointer(message,x,y):
            assert win.u.PostMessageW(h,message,int(message!=514),(y<<16)+x)
        pointer(512,80,330)
        pointer(513,80,338)
        time.sleep(.04)
        pointer(512,160,338)
        time.sleep(.05)
        for _ in range(12):
            pointer(512,250+_,476+_)
            time.sleep(.06)
        capture("native-drag")
        pointer(512,250,370)
        time.sleep(.05)
        pointer(514,250,370)
        time.sleep(.15)
        key(32,0x39)
        send()
        capture('native-typed')
        print('after drag',len(received[-1]),flush=True)
        assert len(received)==6 and len(received[-1])<32000
        assert received[-1].count(b' ')==1 and received[-1].replace(b' ',b'').strip(b'x')==b''
    finally:
        assert win.stop(p)==0
finally:
    server.shutdown()
    win.session.cleanup()
    win.u.CloseDesktop(win.t.HANDLE(win.desk))
