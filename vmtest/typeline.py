# type a line into whatever has the keyboard in the VM, slowly enough for Redox, and press Enter
import sys, time, os
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import qmp
M = {" ": ("spc",), "/": ("slash",), ".": ("dot",), "-": ("minus",), "_": ("shift", "minus"), "&": ("shift", "7"), "$": ("shift", "4"), "?": ("shift", "slash"),
     ";": ("semicolon",), "|": ("shift", "backslash"), ">": ("shift", "dot"), "=": ("equal",), "~": ("shift", "grave_accent")}
for ch in sys.argv[1]:
    k = M.get(ch) or ((("shift", ch.lower()) if ch.isupper() else (ch,)))
    qmp.key(*k); time.sleep(0.12)
time.sleep(0.8)
if len(sys.argv) < 3: qmp.key("ret")
