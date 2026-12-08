"""Writes the Neon icon pack from the definitions below. Run from the repo root:

    python tools/neon/make.py

Output (committed, the canonical form of the pack):
    assets/icon-packs/neon/index.theme
    assets/icon-packs/neon/scalable/apps/<name>.svg   the tile, for 32 px and up
    assets/icon-packs/neon/24x24/apps/<name>.svg      the same tile redrawn heavier and larger, for
                                                      list rows and anything 16-24 px

Every icon is a Neon tile, the look of shellman's own app icons (`crates/icons`): on a 100 x 100
canvas a rounded plate (4..96, corner 22) with a deep gradient of the app's hue, a glossy light from
the top, a thin bright rim and a soft drop shadow; on it a vivid glyph with a glow. The colours are
oklch, worked out here (the same maths as `crates/icons/src/color.rs`) and written as `#rrggbbaa`,
so the files are plain static SVG.

Glyphs are drawn on a 24 x 24 grid (the Islands grid: content inside about 3..21), as a list of
parts, each with a role that says how it is painted:

    L   line, the main gradient, glowing            L2  line, the second gradient, glowing
    F   fill, the main gradient, glowing            F2  fill, the second gradient, glowing
    SL  slab: a bright filled shape with a gloss    SC  screen: a dark panel with a glowing rim
    PA  paper: a slab in near white, for a coloured part on it to stand out
    I   ink line: dark, cut into a slab             IF  ink fill: dark
    DIM translucent fill of the main hue            SO  soft area: main hue fading downwards
    X<h> / XF<h>  line / fill in the gradient of hue <h>, for apps of several colours

The small variant draws the glyph larger and its lines heavier; a glyph that has too much detail
for 16 px gets its own small drawing (`SMALL`).
"""

import math
import os
import sys

ROOT = os.path.join(os.path.dirname(__file__), "..", "..", "assets", "icon-packs", "neon")


# --- Colour: oklch to sRGB, as crates/icons/src/color.rs ------------------------------------------

def oklch(l, c, h, a=1.0):
    hr = math.radians(h)
    A, B = c * math.cos(hr), c * math.sin(hr)
    l_ = (l + 0.39633778 * A + 0.21580376 * B) ** 3
    m_ = (l - 0.105561346 * A - 0.06385417 * B) ** 3
    s_ = (l - 0.08948418 * A - 1.2914855 * B) ** 3
    lin = [
        4.0767417 * l_ - 3.3077116 * m_ + 0.23096994 * s_,
        -1.268438 * l_ + 2.6097574 * m_ - 0.34131938 * s_,
        -0.0041960863 * l_ - 0.7034186 * m_ + 1.7076147 * s_,
    ]
    out = []
    for v in lin:
        v = min(max(v, 0.0), 1.0)
        e = v * 12.92 if v <= 0.0031308 else 1.055 * v ** (1 / 2.4) - 0.055
        out.append(int(e * 255 + 0.5))
    al = int(min(max(a, 0.0), 1.0) * 255 + 0.5)
    hexs = "#" + "".join(f"{v:02x}" for v in out)
    return hexs if al == 255 else hexs + f"{al:02x}"


# --- Shapes ---------------------------------------------------------------------------------------

def f(v):
    return f"{v:.2f}".rstrip("0").rstrip(".")


def circle(cx, cy, r):
    return f'<circle cx="{f(cx)}" cy="{f(cy)}" r="{f(r)}"/>'


def rect(x, y, w, h, r):
    return f'<rect x="{f(x)}" y="{f(y)}" width="{f(w)}" height="{f(h)}" rx="{f(r)}"/>'


def path(d, evenodd=False):
    return f'<path d="{d}"' + (' fill-rule="evenodd"' if evenodd else "") + "/>"


def ellipse(cx, cy, rx, ry):
    return f'<ellipse cx="{f(cx)}" cy="{f(cy)}" rx="{f(rx)}" ry="{f(ry)}"/>'


def circle_d(cx, cy, r, ccw=False):
    """A circle as path data, for cutting holes with evenodd."""
    s = 0 if ccw else 1
    return f"M{f(cx - r)} {f(cy)}a{f(r)} {f(r)} 0 1 {s} {f(2 * r)} 0a{f(r)} {f(r)} 0 1 {s} {f(-2 * r)} 0z"


def gear_d(cx, cy, r_out, r_in, teeth, hole, tooth=0.42):
    """A gear's outline (teeth with sloped flanks) and its hole, as path data."""
    pts = []
    step = 2 * math.pi / teeth
    for i in range(teeth):
        a = i * step - math.pi / 2
        w_top = step * tooth / 2
        w_base = step * (tooth + 0.16) / 2
        for ang, r in ((a - w_base, r_in), (a - w_top, r_out), (a + w_top, r_out), (a + w_base, r_in)):
            pts.append((cx + r * math.cos(ang), cy + r * math.sin(ang)))
    d = "M" + "L".join(f"{f(x)} {f(y)}" for x, y in pts) + "z"
    return d + circle_d(cx, cy, hole, ccw=True)


def sector_d(cx, cy, r0, r1, a0, a1):
    """A ring sector from angle a0 to a1 (degrees, clockwise from 3 o'clock, y down)."""
    p = lambda r, a: (cx + r * math.cos(math.radians(a)), cy + r * math.sin(math.radians(a)))
    large = 1 if (a1 - a0) % 360 > 180 else 0
    x0, y0 = p(r1, a0)
    x1, y1 = p(r1, a1)
    x2, y2 = p(r0, a1)
    x3, y3 = p(r0, a0)
    return (f"M{f(x0)} {f(y0)}A{f(r1)} {f(r1)} 0 {large} 1 {f(x1)} {f(y1)}"
            f"L{f(x2)} {f(y2)}A{f(r0)} {f(r0)} 0 {large} 0 {f(x3)} {f(y3)}z")


def dots(pts, r):
    return "".join(circle(x, y, r) for x, y in pts)


# --- Glyphs ---------------------------------------------------------------------------------------
# Each is a list of (role, svg elements), drawn in order. Shapes for slabs and fills must be closed.

PAGE = "M14 3H7.5A2.5 2.5 0 0 0 5 5.5v13A2.5 2.5 0 0 0 7.5 21h9a2.5 2.5 0 0 0 2.5-2.5V8z"
FOLD = "M14 3v3.5A1.5 1.5 0 0 0 15.5 8H19z"
BIN = "M6 8.2h12l-1.05 10.9a2.2 2.2 0 0 1-2.2 1.9h-5.5a2.2 2.2 0 0 1-2.2-1.9z"

G = {
    "trash": [
        ("L", path(BIN)),
        ("L", path("M4 5.6h16M9.6 5.6V3.8h4.8v1.8")),
        ("L2", path("M10.3 11.5v5.5M13.7 11.5v5.5")),
    ],
    "trash-full": [
        ("SL", path(BIN)),
        ("L", path("M4 5.6h16M9.6 5.6V3.8h4.8v1.8")),
        ("I", path("M10.3 11.5v5.5M13.7 11.5v5.5")),
    ],
    "globe": [
        ("SO", circle(12, 12, 8.5)),
        ("L", circle(12, 12, 8.5)),
        ("L2", path("M3.8 12h16.4M12 3.6c2.7 2.6 2.7 14.2 0 16.8M12 3.6c-2.7 2.6-2.7 14.2 0 16.8")),
    ],
    "term": [
        ("SC", rect(2.8, 4, 18.4, 16, 3.6)),
        ("L", path("M7.2 9.4l3.4 2.6-3.4 2.6")),
        ("L2", path("M13 15.4h4")),
    ],
    "doc": [
        ("SL", path(PAGE)),
        ("DIM", path(FOLD)),
        ("I", path("M8.6 12.6h6.8M8.6 16.6h4.4")),
    ],
    "folder": [
        ("DIM", path("M3 7.5A2.5 2.5 0 0 1 5.5 5h3.4a1.5 1.5 0 0 1 1.1.45L11.5 7h7A2.5 2.5 0 0 1 21 9.5v3H3z")),
        ("SL", path("M3 11a1.8 1.8 0 0 1 1.8-1.8h14.4A1.8 1.8 0 0 1 21 11v6.5a2.5 2.5 0 0 1-2.5 2.5h-13A2.5 2.5 0 0 1 3 17.5z")),
    ],
    "mail": [
        ("SL", rect(3, 5.2, 18, 13.6, 3)),
        ("I", path("M5.6 8.4l6.4 4.6 6.4-4.6")),
    ],
    "cal": [
        ("PA", rect(3.5, 4.8, 17, 15.7, 3)),
        ("F", path("M3.5 7.8a3 3 0 0 1 3-3h11a3 3 0 0 1 3 3v2.4h-17z")),
        ("IF", dots([(8, 13.6), (12, 13.6), (16, 13.6), (8, 17.2), (12, 17.2)], 1.15)),
    ],
    "chat": [
        ("SL", path("M4 7A3 3 0 0 1 7 4h10a3 3 0 0 1 3 3v6.5a3 3 0 0 1-3 3h-6.4l-4.2 3.6c-.6.5-1.4.1-1.4-.7v-2.9A3 3 0 0 1 4 13.5z")),
        ("IF", dots([(8.4, 10.3), (12, 10.3), (15.6, 10.3)], 1.3)),
    ],
    "music": [
        ("L", path("M9 17.6V6.2l10.6-2v11.4")),
        ("L2", path("M9 9.4l10.6-2")),
        ("F", circle(6.6, 17.6, 2.7) + circle(17.1, 15.6, 2.7)),
    ],
    "play": [
        ("SC", rect(2.8, 4, 18.4, 16, 3.6)),
        ("F", path("M9.8 8.6c0-.8.9-1.3 1.6-.9l5.3 3.4c.6.4.6 1.4 0 1.8l-5.3 3.4c-.7.4-1.6-.1-1.6-.9z")),
    ],
    "image": [
        ("SC", rect(2.8, 4, 18.4, 16, 3.6)),
        ("F", path("M4.6 17.8l4.2-4.9c.4-.5 1.2-.5 1.6 0l2.6 2.9 2-2.2c.4-.5 1.2-.5 1.6 0l2.8 3.2c.6.7.1 1.7-.8 1.7H5.4c-.9 0-1.4-.4-.8-.7z")),
        ("F2", circle(15.6, 8.8, 1.9)),
    ],
    "game": [
        ("SL", path("M7.6 6.6h8.8a5.4 5.4 0 0 1 5.3 4.4l.8 4.3a2.9 2.9 0 0 1-5 2.4l-1.8-1.9H8.3l-1.8 1.9a2.9 2.9 0 0 1-5-2.4l.8-4.3a5.4 5.4 0 0 1 5.3-4.4z")),
        ("I", path("M7.6 9.6v3.6M5.8 11.4h3.6")),
        ("IF", dots([(15.6, 10.2), (17.6, 12.4)], 1.15)),
    ],
    "calc": [
        ("SL", rect(4.6, 2.8, 14.8, 18.4, 3.2)),
        ("I", path("M8.3 7.3h7.4")),
        ("IF", dots([(8.6, 12), (12, 12), (15.4, 12), (8.6, 16.2), (12, 16.2), (15.4, 16.2)], 1.15)),
    ],
    "camera": [
        ("SL", path("M3.5 9.2a2.7 2.7 0 0 1 2.7-2.7h1.6l1.4-1.9c.3-.4.7-.6 1.2-.6h3.2c.5 0 .9.2 1.2.6l1.4 1.9h1.6a2.7 2.7 0 0 1 2.7 2.7v8.1a2.7 2.7 0 0 1-2.7 2.7H6.2a2.7 2.7 0 0 1-2.7-2.7z")),
        ("IF", circle(12, 13.1, 4.3)),
        ("F2", circle(12, 13.1, 2.3)),
    ],
    "clock": [
        ("SL", circle(12, 12, 8.8)),
        ("I", path("M12 7.4V12l3.2 2.2")),
    ],
    "note": [
        ("SL", path("M19 13.8V6.6A2.6 2.6 0 0 0 16.4 4H7.6A2.6 2.6 0 0 0 5 6.6v10.8A2.6 2.6 0 0 0 7.6 20h5.6z")),
        ("DIM", path("M13.2 20v-3.6a2.6 2.6 0 0 1 2.6-2.6H19z")),
        ("I", path("M8.6 8.8h6.8M8.6 12.4h4")),
    ],
    "map": [
        ("SL", path("M3.5 6.9c0-.4.3-.8.7-1l4.4-1.6c.3-.1.6-.1.9 0l5 1.7c.3.1.6.1.9 0l3.8-1.4c.7-.2 1.3.3 1.3 1v11.5c0 .4-.3.8-.7 1l-4.4 1.6c-.3.1-.6.1-.9 0l-5-1.7c-.3-.1-.6-.1-.9 0l-3.8 1.4c-.7.2-1.3-.3-1.3-1z")),
        ("I", path("M9 5v13M15 6.4v13")),
    ],
    "bag": [
        ("L", path("M8.8 9V7.4a3.2 3.2 0 0 1 6.4 0V9")),
        ("SL", path("M5.2 9.6c.1-.9.8-1.6 1.7-1.6h10.2c.9 0 1.6.7 1.7 1.6l.9 9a2.2 2.2 0 0 1-2.2 2.4H6.5a2.2 2.2 0 0 1-2.2-2.4z")),
        ("I", path("M9.2 12a2.8 2.8 0 0 0 5.6 0")),
    ],
    "gear": [
        ("SL", path(gear_d(12, 12, 9.2, 6.9, 8, 3.0), evenodd=True)),
    ],
    "pulse": [
        ("SC", rect(2.8, 4, 18.4, 16, 3.6)),
        ("SO", path("M5.6 13h3l1.6-3.8 3.2 7.2 1.8-3.4h3.2V18H5.6z")),
        ("L", path("M5.6 13h3l1.6-3.8 3.2 7.2 1.8-3.4h3.2")),
    ],
    "box": [
        ("SL", path("M4.4 9h15.2v8.6a2.6 2.6 0 0 1-2.6 2.6H7a2.6 2.6 0 0 1-2.6-2.6z")),
        ("F2", rect(3, 4.2, 18, 4.4, 1.6)),
        ("I", path("M10 12.6h4")),
    ],
    "viewer": [
        ("SL", path("M12 3H6.5A2.5 2.5 0 0 0 4 5.5v13A2.5 2.5 0 0 0 6.5 21H11a6 6 0 0 1 6.5-9.9V8z")),
        ("DIM", path("M12 3v3.5A1.5 1.5 0 0 0 13.5 8h4z")),
        ("I", path("M7.2 11.8h4.4M7.2 15.4h2.6")),
        ("L2", circle(15.6, 15.2, 3.2) + path("M18 17.6l2.4 2.4")),
    ],
    "code": [
        ("L", path("M8.4 7.2 3.8 12l4.6 4.8M15.6 7.2 20.2 12l-4.6 4.8")),
        ("L2", path("M13.4 5 10.6 19")),
    ],
    "remote": [
        ("SC", rect(2.8, 3.6, 18.4, 12.6, 2.8)),
        ("L", path("M8.4 20.2h7.2M12 16.4v3.6")),
        ("L2", path("M10 7.2h4.4v4.4M14.2 7.4 9.4 12.2")),
    ],
    "cube": [
        ("F", path("M11.2 3.6c.5-.3 1.1-.3 1.6 0l6.4 3.6-7.2 4.1-7.2-4.1z")),
        ("F2", path("M4.4 8.6 11.4 12.6v8.1l-6.2-3.5c-.5-.3-.8-.8-.8-1.4z")),
        ("DIM", path("M19.6 8.6 12.6 12.6v8.1l6.2-3.5c.5-.3.8-.8.8-1.4z")),
    ],
    "crop": [
        ("L", path("M7 3.4v11.1A2.5 2.5 0 0 0 9.5 17h11.1")),
        ("L2", path("M3.4 7h11.1A2.5 2.5 0 0 1 17 9.5v11.1")),
    ],
    "palette": [
        ("SL", path("M12 3.4a8.6 8.6 0 0 0 0 17.2c1.5 0 2.1-1.1 1.6-2.3-.5-1.2.2-2.3 1.6-2.3H17a3.6 3.6 0 0 0 3.6-3.6C20.6 7.3 16.8 3.4 12 3.4z")),
        ("XF12", circle(7.9, 11.2, 1.55)),
        ("XF95", circle(10.6, 7.4, 1.55)),
        ("XF230", circle(15.2, 7.9, 1.55)),
    ],
    "mic": [
        ("SL", rect(8.8, 3.2, 6.4, 11.4, 3.2)),
        ("L", path("M5.4 11.4a6.6 6.6 0 0 0 13.2 0M12 18v2.6")),
    ],
    "down": [
        ("L", path("M12 3.8v11M7 10.2l5 5 5-5")),
        ("L2", path("M5 20.2h14")),
    ],
    "key": [
        ("SL", path(circle_d(8.6, 15.4, 5.2) + circle_d(7.6, 16.4, 1.7, ccw=True), evenodd=True)),
        ("L", path("M12.4 11.6 19.6 4.4M17 7l2.6 2.6M14.6 9.4l2 2")),
    ],
    "sheet": [
        ("SL", rect(3.6, 3.6, 16.8, 16.8, 3.2)),
        ("I", path("M3.6 9.6h16.8M3.6 14.6h16.8M10 9.6v10.8")),
    ],
    "slides": [
        ("SL", rect(3, 3.6, 18, 12.6, 2.6)),
        ("L", path("M12 16.4v3.4M8.4 20.2h7.2")),
        ("I", path("M7.4 12.4l2.8-3.2 2.2 2.2 4-4.4")),
    ],
    "access": [
        ("SL", circle(12, 12, 8.8)),
        ("IF", circle(12, 7.6, 1.5)),
        ("I", path("M7.8 10.2h8.4M12 10.2v3.6l-2.4 3.8M12 13.8l2.4 3.8")),
    ],
    "wrench": [
        ("F", path("M15 3.8a4.8 4.8 0 0 0-4.6 6.2l-6 6a2.1 2.1 0 0 0 3 3l6-6a4.8 4.8 0 0 0 6.2-4.6c0-.5-.6-.8-1-.4l-2.1 2.1-2.4-.4-.4-2.4 2.1-2.1c.4-.4.1-1-.4-1z")),
    ],
    "shield": [
        ("SL", path("M11.3 3.3c.4-.2.9-.2 1.4 0l6.1 2.3c.5.2.8.6.8 1.1v4.9c0 4.4-2.9 7.7-7 9.1-.4.1-.8.1-1.2 0-4.1-1.4-7-4.7-7-9.1V6.7c0-.5.3-.9.8-1.1z")),
        ("I", path("M8.8 12.1l2.3 2.3 4.2-4.4")),
    ],
    # Apps' own marks, redrawn as Neon glyphs: the idea of the mark, not the mark.
    "firefox": [
        ("F2", circle(12.4, 12.8, 5.4)),
        ("L", path("M15.4 3.9c3.5 1.1 5.6 4.5 5.1 8.4-.6 4.6-4.7 8.1-9.3 7.7-4.6-.4-7.9-4.4-7.5-9 .2-2.1 1.1-3.9 2.5-5.3")),
        ("L", path("M6.2 5.7c.1 1.9 1 3 2.6 3.4M15.4 3.9c-1.2 1.2-1.6 2.6-1 4")),
    ],
    "chrome": [
        ("XF25", path(sector_d(12, 12, 4.7, 9, 210, 330))),
        ("XF95", path(sector_d(12, 12, 4.7, 9, 330, 450))),
        ("XF150", path(sector_d(12, 12, 4.7, 9, 90, 210))),
        ("XF255", circle(12, 12, 3.4)),
    ],
    "edge": [
        ("L", path("M20.4 13.4A8.5 8.5 0 1 1 18.8 7")),
        ("L2", path("M20.4 13.4c-.1-3.3-3.4-5.3-6.9-4.7-3 .5-4.6 3.4-3.1 5.8 1.4 2.3 5.1 2.6 7.3.6")),
    ],
    "brave": [
        ("SL", path("M8.2 3.8h7.6l2.4 2.5 1.6-.4-.6 2.6.6 1.6-2.3 7.1L12 20.6l-5.5-3.4-2.3-7.1.6-1.6-.6-2.6 1.6.4z")),
        ("I", path("M10 14.6l2 1.4 2-1.4M9.4 10.6l1.6 1M14.6 10.6l-1.6 1")),
    ],
    "discord": [
        ("SL", path("M6.4 6.6c1.5-.8 3-1.2 3.6-1.3l.6 1.2c.9-.1 1.9-.1 2.8 0l.6-1.2c.6.1 2.1.5 3.6 1.3 2.4 3.5 3 6.9 2.8 10.2-1.8 1.4-3.4 2.1-4.9 2.5l-1-1.7c-2 .5-3 .5-5 0l-1 1.7c-1.5-.4-3.1-1.1-4.9-2.5-.2-3.3.4-6.7 2.8-10.2z")),
        ("IF", ellipse(9.3, 12.5, 1.55, 1.75) + ellipse(14.7, 12.5, 1.55, 1.75)),
    ],
    "steam": [
        ("L", circle(15.6, 8.8, 4.3)),
        ("F2", circle(15.6, 8.8, 1.7)),
        ("F", circle(8.6, 15.8, 3.2)),
        ("L", path("M11 13.6l1.8-1.9M5.6 14.6 3.4 13.6")),
    ],
    "spotify": [
        ("SL", circle(12, 12, 8.8)),
        ("I", path("M7 9.3c3.6-1.1 7.4-.8 10.3.9M7.6 12.5c3-.8 6-.5 8.4.9M8.3 15.6c2.3-.6 4.6-.4 6.5.6")),
    ],
    "vscode": [
        ("L", path("M16.5 4 7.4 12.6 4 10M16.5 20 7.4 11.4 4 14M4 10v4")),
        ("F2", path("M15.6 3.8c.4-.3.9-.4 1.3-.2l2.5 1.2c.4.2.7.7.7 1.1v12.2c0 .5-.3.9-.7 1.1l-2.5 1.2c-.4.2-.9.1-1.3-.2z")),
    ],
    "slack": [
        ("X230", path("M10 4.2v5.4")), ("XF230", circle(5.6, 10, 1.75)),
        ("X160", path("M14.4 10H19.8")), ("XF160", circle(14, 5.6, 1.75)),
        ("X85", path("M14 14.4v5.4")), ("XF85", circle(18.4, 14, 1.75)),
        ("X12", path("M4.2 14h5.4")), ("XF12", circle(10, 18.4, 1.75)),
    ],
    "telegram": [
        ("SL", path("M19.7 4.3 3.9 10.6c-.8.3-.8 1.4 0 1.7l3.9 1.3 1.6 5c.2.7 1.1.9 1.6.4l2.3-2.2 4.2 3.1c.6.5 1.5.1 1.7-.6l2.6-12.4c.2-.9-.7-1.6-1.5-1.3z")),
        ("I", path("M8 13.6 17 8.2l-6.2 6.2")),
    ],
    "whatsapp": [
        ("SL", path("M4.6 19.9c-.5.1-.9-.3-.8-.8l1-3.5A8.6 8.6 0 1 1 8.5 19z")),
        ("IF", path("M9.3 7.7c.4-.4 1-.3 1.2.1l.8 1.7c.1.3 0 .7-.2.9l-.6.6c.6 1.3 1.6 2.3 2.9 2.9l.6-.6c.2-.2.6-.3.9-.2l1.7.8c.4.2.5.8.1 1.2-1.2 1.2-2.9 1.3-5-.3-1.8-1.3-3-3.2-3-4.6 0-1 .3-1.8.6-2.5z")),
    ],
    "zoom": [
        ("SL", rect(2.6, 6.6, 13, 10.8, 3.2)),
        ("F2", path("M16.6 10.6l3.4-2.3c.6-.4 1.4 0 1.4.7v6c0 .7-.8 1.1-1.4.7l-3.4-2.3z")),
    ],
    "obs": [
        ("L", circle(12, 12, 8.6)),
        ("F", circle(12, 8.1, 2.5) + circle(8.6, 14, 2.5) + circle(15.4, 14, 2.5)),
    ],
    "vlc": [
        ("SL", path("M10.3 3.8h3.4c.4 0 .8.3.9.7L18.6 17H5.4L9.4 4.5c.1-.4.5-.7.9-.7z")),
        ("I", path("M8.4 9h7.2M6.9 13.2h10.2")),
        ("L2", path("M3.6 19.8h16.8")),
    ],
    "notion": [
        ("SL", path("M5 6.6c0-.5.3-.9.8-1L15.4 3.4c.3-.1.7 0 1 .2l2.2 1.8c.3.2.4.5.4.8v12.4c0 .5-.4.9-.9 1l-9.9 1.1c-.3 0-.7-.1-.9-.3l-2-2.3c-.2-.2-.3-.4-.3-.7z")),
        ("I", path("M9.4 17V9.4l5 7.6V8.8")),
    ],
    "obsidian": [
        ("SL", path("M8.9 3.9c.3-.4.8-.5 1.2-.4l5.6 1.8c.3.1.5.3.6.6l2.8 6.2c.2.4.1.8-.1 1.2l-4.1 7.2c-.3.4-.7.6-1.2.5l-5.8-1.3c-.3-.1-.6-.3-.7-.5L4.4 13.9c-.2-.4-.2-.9.1-1.2z")),
        ("I", path("M10.2 4.4l.4 6.8-5.4 2.4M10.6 11.2l8.4 1.2M10.6 11.2l4 8.6")),
    ],
    "github": [
        ("SL", path("M5.6 9.8 5.1 5.3c-.1-.6.5-1 1-.7l3.3 1.8a9.6 9.6 0 0 1 5.2 0l3.3-1.8c.5-.3 1.1.1 1 .7l-.5 4.5a6.8 6.8 0 0 1 1.1 3.7c0 4.2-3.3 6.5-7.5 6.5s-7.5-2.3-7.5-6.5a6.8 6.8 0 0 1 1.1-3.7z")),
        ("IF", ellipse(9.3, 13.4, 1.25, 1.5) + ellipse(14.7, 13.4, 1.25, 1.5)),
    ],
    "qbittorrent": [
        ("SL", circle(12, 12, 8.8)),
        ("I", path("M12 6.8v9M8.4 12.4l3.6 3.6 3.6-3.6")),
    ],
    "onepassword": [
        ("L", circle(12, 12, 8.4)),
        ("F2", path("M10.6 7.6c0-.5.4-.8.8-.8h1.2c.5 0 .8.4.8.8v3.4l-1 1 1 1v3.4c0 .5-.4.8-.8.8h-1.2c-.5 0-.8-.4-.8-.8z")),
    ],
    "tailscale": [
        ("DIM", dots([(6.4, 6.4), (12, 6.4), (17.6, 6.4), (6.4, 17.6), (17.6, 17.6)], 2.15)),
        ("F", dots([(6.4, 12), (12, 12), (17.6, 12), (12, 17.6)], 2.15)),
    ],
    "zed": [
        ("SL", rect(3.4, 3.4, 17.2, 17.2, 3.4)),
        ("I", path("M8 8.4h8l-8 7.2h8")),
    ],
    "git": [
        ("SL", path("M10.6 3.6a2 2 0 0 1 2.8 0l7 7a2 2 0 0 1 0 2.8l-7 7a2 2 0 0 1-2.8 0l-7-7a2 2 0 0 1 0-2.8z")),
        ("I", path("M8.6 6.6l3 3v5.4M11.6 9.6l3 3")),
        ("IF", dots([(11.6, 9.6), (11.6, 15.2), (14.6, 12.6)], 1.25)),
    ],
    "claude": [
        ("L", path("M12.00 9.80L12.00 3.20M13.10 10.09L15.20 6.46M13.91 10.90L19.62 7.60M14.20 12.00L18.40 12.00M13.91 13.10L19.62 16.40M13.10 13.91L15.20 17.54M12.00 14.20L12.00 20.80M10.90 13.91L8.80 17.54M10.09 13.10L4.38 16.40M9.80 12.00L5.60 12.00M10.09 10.90L4.38 7.60M10.90 10.09L8.80 6.46")),
        ("F", circle(12, 12, 2.4)),
    ],
    "gemini": [
        ("F", path("M12 2.8C12.5 8 16 11.5 21.2 12 16 12.5 12.5 16 12 21.2 11.5 16 8 12.5 2.8 12 8 11.5 11.5 8 12 2.8Z")),
    ],
    "rex": [
        ("SL", path("M3.8 15.2C3.8 8.9 7.4 4.8 12.6 4.8h4.6c2.3 0 3.8 1.5 3.8 3.8v2.2c0 1-.7 1.7-1.7 1.7H14v1.6h3.1c.8 0 1.3.7 1.1 1.4l-.5 1.8c-.2.6-.7 1-1.3 1H12.4l-1 3.1H5.6c-1 0-1.8-.8-1.8-1.8z")),
        ("IF", circle(15.2, 8.2, 1.3)),
        ("I", path("M14 12.4h5.2")),
    ],
    "xbox": [
        ("SL", circle(12, 12, 8.8)),
        ("I", path("M6.6 6.4c2.6 1.7 6.6 6.6 10 11.8M17.4 6.4c-2.6 1.7-6.6 6.6-10 11.8")),
    ],
}

# Redrawn for 16-24 px where the large drawing has more than a small icon can hold.
SMALL = {
    "cal": [
        ("PA", rect(3.5, 4.8, 17, 15.7, 3)),
        ("F", path("M3.5 7.8a3 3 0 0 1 3-3h11a3 3 0 0 1 3 3v3h-17z")),
        ("IF", rect(10, 13.6, 4, 4, 1)),
    ],
    "calc": [
        ("SL", rect(4.6, 2.8, 14.8, 18.4, 3.2)),
        ("I", path("M8.3 7.2h7.4")),
        ("IF", dots([(9, 12.2), (15, 12.2), (9, 16.8), (15, 16.8)], 1.55)),
    ],
    "game": [
        ("SL", path("M7.6 6.6h8.8a5.4 5.4 0 0 1 5.3 4.4l.8 4.3a2.9 2.9 0 0 1-5 2.4l-1.8-1.9H8.3l-1.8 1.9a2.9 2.9 0 0 1-5-2.4l.8-4.3a5.4 5.4 0 0 1 5.3-4.4z")),
        ("I", path("M7.6 9.6v3.6M5.8 11.4h3.6")),
        ("IF", circle(16.4, 11.4, 1.5)),
    ],
    "doc": [
        ("SL", path(PAGE)),
        ("DIM", path(FOLD)),
        ("I", path("M8.6 13h6.8")),
    ],
    "note": [
        ("SL", path("M19 13.8V6.6A2.6 2.6 0 0 0 16.4 4H7.6A2.6 2.6 0 0 0 5 6.6v10.8A2.6 2.6 0 0 0 7.6 20h5.6z")),
        ("DIM", path("M13.2 20v-3.6a2.6 2.6 0 0 1 2.6-2.6H19z")),
        ("I", path("M8.6 9.2h6.8")),
    ],
    "viewer": [
        ("SL", path("M12 3H6.5A2.5 2.5 0 0 0 4 5.5v13A2.5 2.5 0 0 0 6.5 21H10a6.5 6.5 0 0 1 7.5-10.2V8z")),
        ("L2", circle(15.2, 15, 3.3) + path("M17.7 17.5l2.6 2.6")),
    ],
    "sheet": [
        ("SL", rect(3.6, 3.6, 16.8, 16.8, 3.2)),
        ("I", path("M3.6 10h16.8M10.6 10v10.4")),
    ],
    "slides": [
        ("SL", rect(3, 3.4, 18, 13, 2.6)),
        ("L", path("M12 16.6v3.6")),
        ("I", path("M7.4 12.4l3-3.2 2 2 4.2-4.4")),
    ],
    "access": [
        ("SL", circle(12, 12, 9)),
        ("IF", circle(12, 7.4, 1.7)),
        ("I", path("M8 10.4h8M12 10.4v3.4l-2.4 3.8M12 13.8l2.4 3.8")),
    ],
    "image": [
        ("SC", rect(2.8, 4, 18.4, 16, 3.6)),
        ("F", path("M4.6 18l4.4-5.2c.4-.5 1.2-.5 1.6 0l2.8 3.2 2-2.3c.4-.5 1.2-.5 1.6 0l2.8 3.3c.5.6.1 1-.6 1H5.2c-.7 0-1-.3-.6-.6z")),
        ("F2", circle(15.4, 8.8, 2.2)),
    ],
    "globe": [
        ("SO", circle(12, 12, 8.6)),
        ("L", circle(12, 12, 8.6)),
        ("L2", path("M3.8 12h16.4M12 3.6c3 2.8 3 14 0 16.8M12 3.6c-3 2.8-3 14 0 16.8")),
    ],
    "camera": [
        ("SL", path("M3.5 9.2a2.7 2.7 0 0 1 2.7-2.7h1.6l1.4-1.9c.3-.4.7-.6 1.2-.6h3.2c.5 0 .9.2 1.2.6l1.4 1.9h1.6a2.7 2.7 0 0 1 2.7 2.7v8.1a2.7 2.7 0 0 1-2.7 2.7H6.2a2.7 2.7 0 0 1-2.7-2.7z")),
        ("IF", circle(12, 13.1, 4.6)),
        ("F2", circle(12, 13.1, 2.2)),
    ],
    "box": [
        ("SL", path("M4.4 9h15.2v8.6a2.6 2.6 0 0 1-2.6 2.6H7a2.6 2.6 0 0 1-2.6-2.6z")),
        ("F2", rect(3, 4, 18, 4.4, 1.6)),
        ("I", path("M9.6 13h4.8")),
    ],
    "map": [
        ("SL", path("M3.5 6.9c0-.4.3-.8.7-1l4.4-1.6c.3-.1.6-.1.9 0l5 1.7c.3.1.6.1.9 0l3.8-1.4c.7-.2 1.3.3 1.3 1v11.5c0 .4-.3.8-.7 1l-4.4 1.6c-.3.1-.6.1-.9 0l-5-1.7c-.3-.1-.6-.1-.9 0l-3.8 1.4c-.7.2-1.3-.3-1.3-1z")),
        ("I", path("M9.2 5.4v12.4M14.8 6.8v12")),
    ],
    "palette": [
        ("SL", path("M12 3.4a8.6 8.6 0 0 0 0 17.2c1.5 0 2.1-1.1 1.6-2.3-.5-1.2.2-2.3 1.6-2.3H17a3.6 3.6 0 0 0 3.6-3.6C20.6 7.3 16.8 3.4 12 3.4z")),
        ("IF", circle(8.2, 11.4, 1.8) + circle(12.4, 7.6, 1.8)),
    ],
    "music": [
        ("L", path("M9 17.4V6l10.6-2v11.4")),
        ("F", circle(6.4, 17.4, 2.9) + circle(17, 15.4, 2.9)),
    ],
    "steam": [
        ("L", circle(15.4, 8.8, 4.4)),
        ("F", circle(8.4, 15.8, 3.4)),
        ("L", path("M10.8 13.6l2-2")),
    ],
    "firefox": [
        ("F2", circle(12.4, 12.8, 5.6)),
        ("L", path("M15.4 3.9c3.5 1.1 5.6 4.5 5.1 8.4-.6 4.6-4.7 8.1-9.3 7.7-4.6-.4-7.9-4.4-7.5-9 .2-2.1 1.1-3.9 2.5-5.3")),
    ],
    "edge": [
        ("L", path("M20.4 13.4A8.5 8.5 0 1 1 18.8 7")),
        ("L2", path("M20.4 13.2c-.4-3.2-3.6-4.8-6.8-4.2-2.8.6-4 3.2-2.6 5.2 1.4 2 4.6 2.2 6.6.6")),
    ],
    "brave": [
        ("SL", path("M8.2 3.8h7.6l2.4 2.5 1.6-.4-.6 2.6.6 1.6-2.3 7.1L12 20.6l-5.5-3.4-2.3-7.1.6-1.6-.6-2.6 1.6.4z")),
        ("I", path("M10 14.6l2 1.4 2-1.4")),
    ],
    "slack": [
        ("X230", path("M10 4.4v5.2")), ("XF230", circle(5.4, 10, 2)),
        ("X160", path("M14.4 10H19.6")), ("XF160", circle(14, 5.4, 2)),
        ("X85", path("M14 14.4v5.2")), ("XF85", circle(18.6, 14, 2)),
        ("X12", path("M4.4 14h5.2")), ("XF12", circle(10, 18.6, 2)),
    ],
    "whatsapp": [
        ("SL", path("M4.6 19.9c-.5.1-.9-.3-.8-.8l1-3.5A8.6 8.6 0 1 1 8.5 19z")),
        ("IF", path("M9 7.6c.5-.5 1.2-.4 1.5.2l.8 1.7c.2.4.1.8-.2 1.1l-.6.6c.6 1.2 1.5 2.1 2.7 2.7l.6-.6c.3-.3.7-.4 1.1-.2l1.7.8c.6.3.7 1 .2 1.5-1.3 1.3-3.3 1.4-5.5-.3-1.9-1.4-3.1-3.4-3.1-4.9 0-1.1.3-2 .8-2.6z")),
    ],
    "git": [
        ("SL", path("M10.6 3.2a2 2 0 0 1 2.8 0l7.4 7.4a2 2 0 0 1 0 2.8l-7.4 7.4a2 2 0 0 1-2.8 0l-7.4-7.4a2 2 0 0 1 0-2.8z")),
        ("I", path("M11.6 8.8v6.8M11.6 9.6l3.2 3.2")),
    ],
    "github": [
        ("SL", path("M5.6 9.8 5.1 5.3c-.1-.6.5-1 1-.7l3.3 1.8a9.6 9.6 0 0 1 5.2 0l3.3-1.8c.5-.3 1.1.1 1 .7l-.5 4.5a6.8 6.8 0 0 1 1.1 3.7c0 4.2-3.3 6.5-7.5 6.5s-7.5-2.3-7.5-6.5a6.8 6.8 0 0 1 1.1-3.7z")),
        ("IF", ellipse(9.2, 13.4, 1.5, 1.8) + ellipse(14.8, 13.4, 1.5, 1.8)),
    ],
    "discord": [
        ("SL", path("M6.4 6.6c1.5-.8 3-1.2 3.6-1.3l.6 1.2c.9-.1 1.9-.1 2.8 0l.6-1.2c.6.1 2.1.5 3.6 1.3 2.4 3.5 3 6.9 2.8 10.2-1.8 1.4-3.4 2.1-4.9 2.5l-1-1.7c-2 .5-3 .5-5 0l-1 1.7c-1.5-.4-3.1-1.1-4.9-2.5-.2-3.3.4-6.7 2.8-10.2z")),
        ("IF", ellipse(9.2, 12.4, 1.8, 2) + ellipse(14.8, 12.4, 1.8, 2)),
    ],
    "tailscale": [
        ("DIM", dots([(6.2, 6.2), (12, 6.2), (17.8, 6.2), (6.2, 17.8), (17.8, 17.8)], 2.4)),
        ("F", dots([(6.2, 12), (12, 12), (17.8, 12), (12, 17.8)], 2.4)),
    ],
    "notion": [
        ("SL", path("M5 6.6c0-.5.3-.9.8-1L15.4 3.4c.3-.1.7 0 1 .2l2.2 1.8c.3.2.4.5.4.8v12.4c0 .5-.4.9-.9 1l-9.9 1.1c-.3 0-.7-.1-.9-.3l-2-2.3c-.2-.2-.3-.4-.3-.7z")),
        ("I", path("M9.6 16.6V9.6l4.8 7V9")),
    ],
}

# --- The pack -------------------------------------------------------------------------------------
# Name, glyph, hue (oklch degrees), and options: h2 the second hue (default hue - 40), k the
# chroma (1 vivid, lower for the neutral system tools), lw/iw line and ink widths (x the default).

ICONS = [
    ("user-trash", "trash", 250, dict(k=0.35)),
    ("user-trash-full", "trash-full", 250, dict(k=0.35)),
    # Kinds of app: what any app of the kind gets when it has no tile of its own.
    ("web-browser", "globe", 225, dict(h2=195)),
    ("utilities-terminal", "term", 150, dict(h2=180)),
    ("accessories-text-editor", "doc", 235),
    ("system-file-manager", "folder", 75, dict(h2=60)),
    ("internet-mail", "mail", 250),
    ("office-calendar", "cal", 22),
    ("internet-chat", "chat", 280),
    ("multimedia-audio-player", "music", 350, dict(h2=310)),
    ("multimedia-video-player", "play", 15),
    ("multimedia-photo-manager", "image", 185, dict(h2=85)),
    ("applications-games", "game", 300),
    ("accessories-calculator", "calc", 60, dict(k=0.8)),
    ("camera", "camera", 220, dict(k=0.55, h2=200)),
    ("clock", "clock", 305),
    ("accessories-notes", "note", 90),
    ("maps", "map", 155),
    ("software-store", "bag", 260),
    ("preferences-system", "gear", 250, dict(k=0.4)),
    ("utilities-system-monitor", "pulse", 150),
    ("archive-manager", "box", 60, dict(k=0.6, h2=70)),
    ("document-viewer", "viewer", 25, dict(h2=25)),
    ("code-editor", "code", 290, dict(h2=200)),
    ("preferences-desktop-remote-desktop", "remote", 195),
    ("virtual-machine", "cube", 260, dict(h2=230)),
    ("accessories-screenshot-tool", "crop", 340, dict(h2=290)),
    ("accessories-drawing", "palette", 45),
    ("audio-input-microphone", "mic", 10),
    ("download-manager", "down", 175),
    ("password-manager", "key", 85),
    ("x-office-document", "doc", 260),
    ("x-office-spreadsheet", "sheet", 150),
    ("x-office-presentation", "slides", 45),
    ("preferences-desktop-accessibility", "access", 245),
    ("administration", "wrench", 240, dict(k=0.4)),
    ("preferences-system-privacy", "shield", 180),
    # Well-known apps, in their own colours.
    ("firefox", "firefox", 55, dict(h2=305)),
    ("google-chrome", "chrome", 255, dict(k=0.6)),
    ("microsoft-edge", "edge", 225, dict(h2=160)),
    ("brave-browser", "brave", 38),
    ("discord", "discord", 275),
    ("steam", "steam", 240, dict(h2=230)),
    ("spotify", "spotify", 150),
    ("visual-studio-code", "vscode", 245, dict(h2=235)),
    ("slack", "slack", 330, dict(k=0.8)),
    ("telegram", "telegram", 230),
    ("whatsapp", "whatsapp", 145),
    ("zoom", "zoom", 262, dict(h2=250)),
    ("com.obsproject.studio", "obs", 290, dict(k=0.3)),
    ("vlc", "vlc", 55, dict(h2=60)),
    ("notion", "notion", 270, dict(k=0.12)),
    ("obsidian", "obsidian", 298),
    ("github-desktop", "github", 300),
    ("qbittorrent", "qbittorrent", 255),
    ("1password", "onepassword", 255, dict(h2=250)),
    ("tailscale", "tailscale", 250, dict(k=0.15)),
    ("zed", "zed", 265),
    ("git", "git", 38),
    ("xbox", "xbox", 145),
    ("claude", "claude", 40, dict(h2=30)),
    ("gemini", "gemini", 265, dict(h2=305)),
    ("rex", "rex", 345, dict(h2=40)),
]

# Geometry on the 100 x 100 canvas.
SCALE = {False: 3.05, True: 3.45}   # grid units to canvas units: the glyph is bigger when small
LINE = {False: 6.4, True: 8.8}      # line widths, canvas units
INK = {False: 5.0, True: 7.0}       # ink lines cut into a slab
GLOW = {False: 1.7, True: 1.0}      # the glyph's glow, canvas units

PLATE = "M26 4H74A22 22 0 0 1 96 26V74A22 22 0 0 1 74 96H26A22 22 0 0 1 4 74V26A22 22 0 0 1 26 4Z"


def grad(gid, top, bottom, vertical=False):
    """A gradient across the glyph's grid (user space), top-left to bottom-right."""
    x1, y1, x2, y2 = ("12", "3", "12", "21") if vertical else ("7", "3", "17", "21")
    return (f'<linearGradient id="{gid}" gradientUnits="userSpaceOnUse" x1="{x1}" y1="{y1}" x2="{x2}" y2="{y2}">'
            f'<stop offset="0" stop-color="{top}"/><stop offset="1" stop-color="{bottom}"/></linearGradient>')


def bright(h, k):
    return oklch(0.93, 0.11 * k, h - 18), oklch(0.75, 0.19 * k, h + 12)


def svg(glyph, hue, small, h2=None, k=1.0, lw=1.0, iw=1.0):
    h2 = hue - 40 if h2 is None else h2
    s = SCALE[small]
    parts = (SMALL.get(glyph) if small else None) or G[glyph]
    defs = []
    # The plate, as the shellman Neon icons draw it.
    defs.append(
        f'<linearGradient id="p0" x1="0.37" y1="0.02" x2="0.63" y2="0.98">'
        f'<stop offset="0" stop-color="{oklch(0.31, 0.04 * max(k, 0.3), hue)}"/>'
        f'<stop offset="1" stop-color="{oklch(0.16, 0.022 * max(k, 0.3), hue)}"/></linearGradient>'
        f'<radialGradient id="p1" cx="0.5" cy="-0.1" r="1.2" gradientTransform="translate(0.5 -0.1) scale(1 0.62) translate(-0.5 0.1)">'
        f'<stop offset="0" stop-color="{oklch(0.72, 0.17 * k, hue, 0.42)}"/>'
        f'<stop offset="0.7" stop-color="{oklch(0.72, 0.17 * k, hue, 0)}"/></radialGradient>'
        f'<filter id="ps" x="-20%" y="-20%" width="140%" height="150%">'
        f'<feDropShadow dx="0" dy="2.5" stdDeviation="2.5" flood-color="{oklch(0.25, 0.06 * k, hue, 0.6)}"/></filter>'
        f'<linearGradient id="gl" x1="0" y1="0" x2="0" y2="1">'
        f'<stop offset="0" stop-color="#fff" stop-opacity="0.3"/><stop offset=".55" stop-color="#fff" stop-opacity="0"/></linearGradient>'
    )
    defs.append(grad("a", *bright(hue, k)))
    defs.append(grad("b", *bright(h2, k)))
    defs.append(grad("dim", oklch(0.66, 0.13 * k, hue, 0.55), oklch(0.52, 0.13 * k, hue, 0.42)))
    defs.append(grad("soft", oklch(0.8, 0.18 * k, hue, 0.42), oklch(0.8, 0.18 * k, hue, 0.03), vertical=True))
    defs.append(grad("pa", oklch(0.97, 0.02, hue), oklch(0.86, 0.035, hue)))
    defs.append(grad("ink", oklch(0.27, 0.05 * k, hue), oklch(0.19, 0.035 * k, hue)))
    defs.append(grad("scr", oklch(0.14, 0.02 * k, hue), oklch(0.09, 0.012 * k, hue), vertical=True))
    glow = GLOW[small] / s
    defs.append(
        f'<filter id="g" filterUnits="userSpaceOnUse" x="-4" y="-4" width="32" height="32">'
        f'<feDropShadow dx="0" dy="0" stdDeviation="{f(glow)}" flood-color="{oklch(0.74, 0.2 * k, hue, 0.75 if not small else 0.6)}"/></filter>'
    )
    extra = {}
    body = []
    lwid = f(LINE[small] * lw / s)
    iwid = f(INK[small] * iw / s)
    line = f'fill="none" stroke-width="{lwid}" stroke-linecap="round" stroke-linejoin="round"'
    ink_line = f'fill="none" stroke-width="{iwid}" stroke-linecap="round" stroke-linejoin="round"'
    for role, el in parts:
        if role.startswith("XF") or role.startswith("X"):
            h = float(role[2:] if role.startswith("XF") else role[1:])
            gid = f"x{len(extra)}"
            if h not in extra:
                extra[h] = gid
                defs.append(grad(gid, *bright(h, 1.0)))
            gid = extra[h]
            if role.startswith("XF"):
                body.append(f'<g fill="url(#{gid})" filter="url(#g)">{el}</g>')
            else:
                body.append(f'<g stroke="url(#{gid})" {line} filter="url(#g)">{el}</g>')
        elif role == "L":
            body.append(f'<g stroke="url(#a)" {line} filter="url(#g)">{el}</g>')
        elif role == "L2":
            body.append(f'<g stroke="url(#b)" {line} filter="url(#g)">{el}</g>')
        elif role == "F":
            body.append(f'<g fill="url(#a)" filter="url(#g)">{el}</g>')
        elif role == "F2":
            body.append(f'<g fill="url(#b)" filter="url(#g)">{el}</g>')
        elif role == "SL":
            body.append(f'<g fill="url(#a)" filter="url(#g)">{el}</g><g fill="url(#gl)">{el}</g>')
        elif role == "PA":
            body.append(f'<g fill="url(#pa)" filter="url(#g)">{el}</g>')
        elif role == "SC":
            body.append(f'<g fill="url(#scr)" filter="url(#g)">{el}</g><g fill="url(#gl)" opacity=".5">{el}</g>')
        elif role == "I":
            body.append(f'<g stroke="url(#ink)" {ink_line}>{el}</g>')
        elif role == "IF":
            body.append(f'<g fill="url(#ink)">{el}</g>')
        elif role == "DIM":
            body.append(f'<g fill="url(#dim)">{el}</g>')
        elif role == "SO":
            body.append(f'<g fill="url(#soft)">{el}</g>')
        else:
            sys.exit(f"{glyph}: no role {role}")
    off = 50 - 12 * s
    # Only the gradients and filters this icon uses (the plate's are always used).
    used = "".join(body)
    defs = [d for d in defs if not d.startswith(("<linearGradient", "<filter")) or 'id="p0"' in d
            or f'url(#{d.split('id="')[1].split('"')[0]})' in used]
    return (
        '<svg xmlns="http://www.w3.org/2000/svg" width="100" height="100" viewBox="0 0 100 100">'
        f"<defs>{''.join(defs)}</defs>"
        f'<path d="{PLATE}" fill="url(#p0)" filter="url(#ps)"/>'
        f'<path d="{PLATE}" fill="url(#p1)"/>'
        f'<rect x="4.5" y="4.5" width="91" height="91" rx="21.5" fill="none" stroke-width="1" '
        f'stroke="{oklch(0.85, 0.13 * k, hue, 0.55)}" stroke-opacity=".6"/>'
        f'<g transform="translate({f(off)} {f(off)}) scale({f(s)})">{"".join(body)}</g>'
        "</svg>\n"
    )


THEME = """[Icon Theme]
Name=Neon
Comment=shellman's default icons: deep tinted tiles with glowing glyphs
Directories=scalable/apps,24x24/apps

[scalable/apps]
Size=100
MinSize=32
MaxSize=512
Type=Scalable
Context=Applications

[24x24/apps]
Size=24
MinSize=16
MaxSize=31
Type=Scalable
Context=Applications
"""


def main():
    names = [i[0] for i in ICONS]
    dupes = {n for n in names if names.count(n) > 1}
    if dupes:
        sys.exit(f"twice: {dupes}")
    own = [n for n in names if n.startswith("shellman-")]
    if own:
        sys.exit(f"shellman's own apps keep their crates/icons icons: {own}")
    big = os.path.join(ROOT, "scalable", "apps")
    small = os.path.join(ROOT, "24x24", "apps")
    for d in (big, small):
        os.makedirs(d, exist_ok=True)
        for fn in os.listdir(d):
            if fn.endswith(".svg"):
                os.remove(os.path.join(d, fn))
    for name, glyph, hue, *opt in ICONS:
        opt = opt[0] if opt else {}
        for d, sm in ((big, False), (small, True)):
            with open(os.path.join(d, name + ".svg"), "w", newline="\n") as fh:
                fh.write(svg(glyph, hue, sm, **opt))
    with open(os.path.join(ROOT, "index.theme"), "w", newline="\n") as fh:
        fh.write(THEME)
    print(f"{len(ICONS)} icons")


if __name__ == "__main__":
    main()
