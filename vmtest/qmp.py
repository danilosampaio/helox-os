import json, socket, sys, os, time
S = os.path.dirname(os.path.abspath(__file__))
def qmp(*cmds):
    s = socket.socket(socket.AF_UNIX); s.connect(S + "/qmp.sock"); f = s.makefile("rw")
    f.readline(); out = []
    for c in ({"execute": "qmp_capabilities"},) + cmds:
        f.write(json.dumps(c) + "\n"); f.flush()
        while True:
            r = json.loads(f.readline())
            if "return" in r or "error" in r: out.append(r); break
    return out[1:]
def shot(name):
    p = f"{S}/{name}.png"; print(qmp({"execute": "screendump", "arguments": {"filename": p, "format": "png"}}), p)
def key(*keys):
    qmp({"execute": "send-key", "arguments": {"keys": [{"type": "qcode", "data": k} for k in keys]}})
def text(t):
    m = {" ": "spc", "/": "slash", ".": "dot", "-": "minus", "\n": "ret", "_": ("shift", "minus")}
    for ch in t:
        k = m.get(ch, ch.lower()); k = k if isinstance(k, tuple) else (("shift", k) if ch.isupper() else (k,))
        key(*k); time.sleep(0.04)
def rel(dx, dy):
    ev = lambda *e: qmp({"execute": "input-send-event", "arguments": {"events": list(e)}})
    while dx or dy:
        sx = max(-40, min(40, dx)); sy = max(-40, min(40, dy)); dx -= sx; dy -= sy
        ev({"type": "rel", "data": {"axis": "x", "value": sx}}, {"type": "rel", "data": {"axis": "y", "value": sy}}); time.sleep(0.02)
def move(x, y, w=1280, h=800):
    qmp({"execute": "input-send-event", "arguments": {"events": [
        {"type": "abs", "data": {"axis": "x", "value": int(x * 32767 / w)}}, {"type": "abs", "data": {"axis": "y", "value": int(y * 32767 / h)}}]}}); time.sleep(0.2)
def press():
    ev = lambda *e: qmp({"execute": "input-send-event", "arguments": {"events": list(e)}})
    ev({"type": "btn", "data": {"down": True, "button": "left"}}); time.sleep(0.08)
    ev({"type": "btn", "data": {"down": False, "button": "left"}})
def click(x, y):
    move(x, y); press()
if __name__ == "__main__":
    a = sys.argv[1:]
    {"shot": lambda: shot(a[1]), "key": lambda: key(*a[1:]), "text": lambda: text(a[1]),
     "click": lambda: click(int(a[1]), int(a[2])), "dclick": lambda: (click(int(a[1]), int(a[2])), time.sleep(0.12), press()), "move": lambda: move(int(a[1]), int(a[2]))}[a[0]]()
