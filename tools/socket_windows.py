"""Win64 release smoke on an isolated desktop. Only sync loopback traffic."""
import base64
import hashlib
import json
from pathlib import Path
import socket
import threading
import time

import workspace_windows as win


def click(window, x, y):
    point = y << 16 | x
    for message, flags in [(512,0),(513,1),(512,1),(514,0)]:
        assert win.u.PostMessageW(window,message,flags,point)
    time.sleep(.35)


def read_frame(stream, opcode):
    head = stream.read(2)
    assert head[0] == 128 | opcode and 128 <= head[1] < 254
    mask = stream.read(4)
    return bytes(b ^ mask[i%4] for i,b in enumerate(stream.read(head[1]-128)))


def respond(listener,received):
    with listener.accept()[0] as peer:
        peer.settimeout(8)
        f = peer.makefile("rb")
        headers = {}
        assert f.readline().startswith(b"GET /events ")
        while (line := f.readline()) != b"\r\n":
            key,value = line.split(b":",1)
            headers[key.lower()] = value.strip()
        digest = hashlib.sha1(headers[b"sec-websocket-key"] + b"258EAFA5-E914-47DA-95CA-C5AB0DC85B11")
        peer.sendall(b"HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\n"
                     b"Connection: Upgrade\r\nSec-WebSocket-Accept: "+
                     base64.b64encode(digest.digest())+b"\r\n\r\n")
        data = read_frame(f,2)
        assert data == Path("fixtures/binary/read-devices.bin").read_bytes()
        received.append(data)
        peer.sendall(b"\x82\x13"+data+b"\x89\x01?")
        assert read_frame(f,10)==b"?"
        received.append(read_frame(f,8))
        peer.sendall(b"\x88\x02\x03\xe8")


def main():
    assert win.u.SetThreadDesktop(win.t.HANDLE(win.desk))
    with socket.socket() as listener:
        listener.bind(("127.0.0.1",0))
        listener.listen()
        listener.settimeout(10)
        file=win.private/"Gateway.json"
        doc=json.loads(Path("fixtures/postman/mixed.json").read_bytes())
        doc["packetkite"]["websockets"][0]["url"]=f"ws://127.0.0.1:{listener.getsockname()[1]}/events"
        original=json.dumps(doc).encode()
        file.write_bytes(original)
        received=[]
        thread=threading.Thread(target=respond,args=(listener,received),daemon=True)
        thread.start()
        p=win.launch("packetkite",args=[str(file)])
        try:
            window=win.wait(p)
            time.sleep(.7)
            assert win.dims(window)==(1280,800)
            click(window,103,167)
            click(window,307,246)
            print("Disconnected private WS", win.mem(p)[0])
            click(window,300,113)
            click(window,468,486)
            print("After send private WS",win.mem(p)[0])
            click(window,300,113)
            thread.join(3)
            assert len(received)==2 and received[1]==b"\x03\xe8",len(received)
        finally:
            assert win.stop(p)==0
        assert file.read_bytes()==original
        p=win.launch("packetkite")
        try:
            win.wait(p)
            listener.settimeout(1.5)
            try:
                listener.accept()[0].close()
                raise AssertionError("Unexpected reconnect after restart")
            except TimeoutError:
                print("Sent 19 bytes, pong, close 1000, no connection after restart")
        finally:
            assert win.stop(p)==0


if __name__=="__main__":
    main()
