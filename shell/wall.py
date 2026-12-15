#!/usr/bin/env python3
"""Draws the desktop's backdrop, static/wall.jpg: a night over a lake, mountains in layers, the moon, and a
cherry tree in sparse blossom, its leaves small shapes of straight edges. Run it after changing it:  ./wall.py
(needs ImageMagick's magick and Pillow; the picture is drawn as SVG and kept as a JPEG, which the engine on Redox
paints faster than it would a drawing of thousands of shapes)."""
import math
import pathlib
import random
import subprocess
import tempfile

from PIL import Image

random.seed(7)
W, H = 1920, 950
out = []
add = out.append
add(f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {W} {H}">')
add('''<defs>
<linearGradient id="sky" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#01050c"/><stop offset="0.55" stop-color="#04141f"/><stop offset="1" stop-color="#0a2b3c"/></linearGradient>
<radialGradient id="glow" cx="0.5" cy="0.5" r="0.5"><stop offset="0" stop-color="#bfefff" stop-opacity="0.45"/><stop offset="0.25" stop-color="#59cfee" stop-opacity="0.14"/><stop offset="1" stop-color="#22e3ff" stop-opacity="0"/></radialGradient>
<radialGradient id="moon" cx="0.38" cy="0.36" r="0.75"><stop offset="0" stop-color="#ffffff"/><stop offset="0.6" stop-color="#d9f3ff"/><stop offset="1" stop-color="#9fd6ee"/></radialGradient>
<linearGradient id="mist" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#3fb6d4" stop-opacity="0"/><stop offset="0.6" stop-color="#3fb6d4" stop-opacity="0.16"/><stop offset="1" stop-color="#3fb6d4" stop-opacity="0"/></linearGradient>
<linearGradient id="lake" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#0d3346"/><stop offset="1" stop-color="#020b12"/></linearGradient>
</defs>''')
add(f'<rect width="{W}" height="{H}" fill="url(#sky)"/>')
for _ in range(240):
    x, y = random.uniform(0, W), random.uniform(0, H * 0.62)
    add(f'<circle cx="{x:.0f}" cy="{y:.0f}" r="{random.choice([0.6, 0.6, 0.8, 0.8, 1.0, 1.3])}" fill="#d7f9ff" opacity="{random.uniform(0.25, 0.9):.2f}"/>')

MX, MY, MR = 1210, 250, 78
add(f'<circle cx="{MX}" cy="{MY}" r="{MR * 5}" fill="url(#glow)"/>')
add(f'<circle cx="{MX}" cy="{MY}" r="{MR}" fill="url(#moon)"/>')
for cx, cy, r, o in [(-22, -18, 14, 0.10), (20, 10, 20, 0.08), (-8, 30, 10, 0.09), (30, -30, 8, 0.08)]:
    add(f'<circle cx="{MX + cx}" cy="{MY + cy}" r="{r}" fill="#6fa9c2" opacity="{o}"/>')


def ridge(base, rough, seed, step=24, peaks=()):
    rnd = random.Random(seed)
    points, y = [], base
    for x in range(-step, W + step * 2, step):
        y += rnd.uniform(-rough, rough)
        y += (base - y) * 0.08
        points.append((x, y - sum(h * math.exp(-((x - px) / w) ** 2) for px, h, w in peaks)))
    return points


def fill(points, colour):
    d = "M" + " L".join(f"{x:.0f},{y:.0f}" for x, y in points) + f" L{W + 40},{H} L-40,{H} Z"
    add(f'<path d="{d}" fill="{colour}"/>')


far = ridge(560, 16, 1, peaks=[(520, 250, 210), (900, 170, 160), (1480, 300, 240), (1760, 150, 150)])
fill(far, "#12394d")
for px in (520, 1480):  # snow on the two highest
    x0, y0 = min(far, key=lambda p: abs(p[0] - px))
    add(f'<path d="M{x0 - 70},{y0 + 86} L{x0 - 26},{y0 + 34} L{x0},{y0} L{x0 + 30},{y0 + 40} L{x0 + 78},{y0 + 90} L{x0 + 40},{y0 + 70} L{x0 + 10},{y0 + 96} L{x0 - 24},{y0 + 66} Z" fill="#cfefff" opacity="0.5"/>')
add(f'<rect x="0" y="470" width="{W}" height="170" fill="url(#mist)"/>')
fill(ridge(650, 14, 2, peaks=[(240, 150, 200), (1100, 120, 260), (1660, 90, 180)]), "#0b2a3b")
add(f'<rect x="0" y="590" width="{W}" height="150" fill="url(#mist)"/>')
fill(ridge(740, 10, 3, peaks=[(760, 70, 240), (1500, 110, 300)]), "#071d2a")
add(f'<rect x="0" y="790" width="{W}" height="{H - 790}" fill="url(#lake)"/>')
for i in range(26):  # the moon on the water
    w = 150 - i * 4 + random.uniform(-20, 20)
    add(f'<rect x="{MX - w / 2 + random.uniform(-14, 14):.0f}" y="{800 + i * 6}" width="{w:.0f}" height="2" fill="#bfefff" opacity="{0.34 - i * 0.011:.2f}"/>')
fill([(-40, 760)] + [(x, 760 + 0.000153 * x * x + 10 * math.sin(x / 90)) for x in range(0, 1000, 30)] + [(1000, 960)], "#020a11")
fill(ridge(905, 5, 5), "#01060b")

# The cherry tree: a trunk and straight boughs, and its blossom as few, small leaves of straight edges
# (kites and triangles) set along the outer boughs, with the boughs and the night showing between them.
boughs = []


def grow(x, y, angle, length, width, depth):
    x2, y2 = x + math.cos(angle) * length, y - math.sin(angle) * length
    boughs.append((x, y, x2, y2, width, depth))
    if depth == 0:
        return
    for i in range(2):
        spread = random.uniform(0.34, 0.6) * (1 if i else -1)
        grow(x2, y2, angle + spread, length * random.uniform(0.7, 0.8), width * 0.66, depth - 1)


grow(330, 800, math.radians(80), 160, 24, 4)
grow(320, 690, math.radians(142), 125, 13, 3)
boughs.append((346, 710, 320, 690, 13, 4))  # the low bough's foot, in the trunk
for x, y, x2, y2, w, _ in boughs:
    add(f'<path d="M{x:.0f},{y:.0f} L{x2:.0f},{y2:.0f}" stroke="#0d0a12" stroke-width="{max(w, 2):.1f}" stroke-linecap="square"/>')

PINKS = ["#ffd3e4", "#ffb3d0", "#f58bb8", "#e0669f", "#b8457f"]


def leaf(x, y, long, wide, turn, colour, opacity=1.0):
    """A kite: a point, its two sides a third of the way down, and its foot; or, one time in four, a triangle."""
    shape = [(0, -long / 2), (wide / 2, -long / 6), (0, long / 2), (-wide / 2, -long / 6)]
    if random.random() < 0.25:
        shape = [(0, -long / 2), (wide / 2, long / 3), (-wide / 2, long / 3)]
    c, n = math.cos(turn), math.sin(turn)
    corners = " ".join(f"{x + px * c - py * n:.1f},{y + px * n + py * c:.1f}" for px, py in shape)
    add(f'<polygon points="{corners}" fill="{colour}"{"" if opacity == 1 else f" opacity=\"{opacity:.2f}\""}/>')


leaves = 0
for x, y, x2, y2, _, depth in boughs:
    if depth > 2:
        continue
    for _ in range(random.randint(2, 4) + (3 if depth == 0 else 0)):
        along = random.uniform(0.25, 1.15)
        lx = x + (x2 - x) * along + random.uniform(-24, 24)
        ly = y + (y2 - y) * along + random.uniform(-22, 18)
        leaf(lx, ly, random.uniform(13, 24), random.uniform(8, 14), random.uniform(0, math.pi), PINKS[min(len(PINKS) - 1, max(0, round(random.gauss(1.6, 1.1))))])
        leaves += 1
for _ in range(18):  # petals on the wind, the same shapes, smaller
    leaf(random.uniform(140, 1250), random.uniform(380, 860), random.uniform(6, 10), random.uniform(4, 6), random.uniform(0, math.pi), random.choice(PINKS[1:4]), random.uniform(0.5, 0.85))
add('</svg>')

here = pathlib.Path(__file__).resolve().parent
with tempfile.TemporaryDirectory() as folder:
    drawing, picture = pathlib.Path(folder, "wall.svg"), pathlib.Path(folder, "wall.png")
    drawing.write_text("\n".join(out))
    subprocess.run(["magick", "-density", "128", str(drawing), "-resize", "2560x", str(picture)], check=True)
    Image.open(picture).convert("RGB").save(here / "static" / "wall.jpg", quality=88, optimize=True)
print(f"static/wall.jpg: {leaves} leaves on {len(boughs)} boughs")
