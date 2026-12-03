# time from choosing an app in the app list (Alt+Space, part of its name, Enter) until its content is
# painted on the screen, then close the window.
# arguments: app ("terminal" or "files"), how many windows were opened before in this session, a label to print
import sys, time, os
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import qmp
from PIL import Image
S = os.path.dirname(os.path.abspath(__file__))
app, k, label = sys.argv[1], int(sys.argv[2]) % 8, sys.argv[3]
x, y = 72 + 28 * k, 68 + 28 * k
# What to type in the app list (Alt+Space) to find the app, in the image's language (Portuguese).
typed = {"files": "arq", "terminal": "term"}[app]
box = {"terminal": (x + 4, y + 36, x + 300, y + 92), "files": (x + 8, y + 100, x + 300, y + 160)}[app]
def lit():
    qmp.qmp({"execute": "screendump", "arguments": {"filename": S + "/poll.png", "format": "png"}})
    return sum(1 for p in Image.open(S + "/poll.png").convert("RGB").crop(box).get_flattened_data() if max(p) > 130)
qmp.move(400, 300); time.sleep(0.5); base = lit()
qmp.key("alt", "spc"); time.sleep(0.8)
for letter in typed: qmp.key(letter); time.sleep(0.15)
time.sleep(0.5); qmp.key("ret"); t0 = time.time(); qmp.move(950, 450)
seen = None
while time.time() - t0 < 45:
    if lit() > base + 40: seen = time.time() - t0; break
    time.sleep(0.2)
print(f"{label}: {app} on screen after {seen:.1f} s" if seen else f"{label}: {app} NOT on screen in 45 s (area had {base} lit pixels before)")
time.sleep(1.5); qmp.click(715 + 28 * k - (20 if app == "files" else 0), 84 + 28 * k); time.sleep(3)
