"""Hands for the VM of start.sh: the pointer, keys, typed text (US layout) and pictures of its screen.
The dock on 1920x1080: files 680, terminal 760, editor 840, browser 920, settings 1000, monitor 1080 (y 1021);
signing in is Enter twice (the name, then the empty password); the strip's buttons for a maximized window
are at x = 211, 240, 268 (y 16)."""
import json, os, socket, time
S = os.environ["RIG"]
def qmp(*cmds):
    s = socket.socket(socket.AF_UNIX); s.connect(f"{S}/qmp.sock"); f = s.makefile("rw")
    f.readline(); out = []
    for c in ({"execute": "qmp_capabilities"},) + cmds:
        f.write(json.dumps(c) + "\n"); f.flush()
        while True:
            r = json.loads(f.readline())
            if "return" in r or "error" in r: out.append(r); break
    return out[1:]
def shot(name):
    p = f"{S}/{name}.png"; qmp({"execute": "screendump", "arguments": {"filename": p, "format": "png"}}); return p
def key(*keys):
    qmp({"execute": "send-key", "arguments": {"keys": [{"type": "qcode", "data": k} for k in keys]}})
NAMES = {" ": "spc", ".": "dot", "/": "slash", "-": "minus", "=": "equal", ",": "comma", ";": "semicolon", "'": "apostrophe", "\n": "ret", "[": "bracket_left", "]": "bracket_right", "\\": "backslash", "`": "grave_accent"}
SHIFTED = {":": "semicolon", "?": "slash", "_": "minus", "+": "equal", "&": "7", "!": "1", "@": "2", "#": "3", "$": "4", "%": "5", "*": "8", "(": "9", ")": "0", '"': "apostrophe", ">": "dot", "<": "comma", "|": "backslash", "~": "grave_accent", "{": "bracket_left", "}": "bracket_right", "^": "6"}
def text(t):
    for c in t:
        if c in SHIFTED: key("shift", SHIFTED[c])
        elif c.isupper(): key("shift", c.lower())
        else: key(NAMES.get(c, c))
        time.sleep(0.04)
def move(x, y, w=1920, h=1080):
    qmp({"execute": "input-send-event", "arguments": {"events": [
        {"type": "abs", "data": {"axis": "x", "value": int(x * 32767 / w)}},
        {"type": "abs", "data": {"axis": "y", "value": int(y * 32767 / h)}}]}})
def press():
    for down in (True, False):
        qmp({"execute": "input-send-event", "arguments": {"events": [{"type": "btn", "data": {"down": down, "button": "left"}}]}}); time.sleep(0.08)
def click(x, y):
    move(x, y); time.sleep(0.15); press()
