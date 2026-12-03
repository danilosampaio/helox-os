# send Ctrl+C then a command line to the VM's serial shell, wait, and print what came back
import socket, time, os, sys, re
S = os.path.dirname(os.path.abspath(__file__))
s = socket.socket(socket.AF_UNIX); s.connect(S + "/serial.sock")
if len(sys.argv) < 4: s.sendall(b"\x03"); time.sleep(1)
s.sendall(b"\n" + sys.argv[1].encode() + b"\n"); time.sleep(float(sys.argv[2]))
s.settimeout(1); out = b""
try:
    while True:
        d = s.recv(65536)
        if not d: break
        out += d
except Exception: pass
text = re.sub(r"\x1b\[[0-9;?]*[a-zA-Z]", "", out.decode(errors="replace"))
print("\n".join(l for l in text.splitlines() if "sockopt" not in l and l.strip())[-1500:])
