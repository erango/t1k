#!/usr/bin/env python3
"""Generate T1K's app icons from the 16x16 pixel face.

Writes resources/icon.svg (the app icon: the stern liquid-metal android) and
resources/icon-alert.svg + icon-alert.png (the Dock icon while a tab needs you:
eyes open wide in red). Design: canvas board "Logo · take 4", face A + D3.
Run after editing the grids; bundle.sh turns icon.svg into the .icns.
"""
import json
import subprocess
from pathlib import Path

PALETTE = {
    "w": "#FFFFFF", "a": "#F7F9FC", "b": "#D4DAE2", "c": "#9AA4B2",
    "d": "#6E7886", "e": "#3A414B", "k": "#0B0C0E", "r": "#FF4A4F",
}

FACE = [
    "....cccccccc....",
    "...cbbbbbbbbc...",
    "..cbbbbwwbbbbc..",
    "..cddddddddddc..",
    "..cebbbbbbbbec..",
    "..cbeebbbbeebc..",
    "..cbkkkbbkkkbc..",
    "..ccbbbbbbbbcc..",
    "..ccbbbccbbbcc..",
    "..cdbbbccbbbdc..",
    "...ccbbbbbbcc...",
    "...cbbeeeebbc...",
    "....cebbbbec....",
    ".....cddddc.....",
    "......dddd......",
    "......eeee......",
]

# Needs you: the slits open into red 3x2 blocks.
ALERT = FACE.copy()
ALERT[6] = "..cbrrrbbrrrbc.."
ALERT[7] = "..ccrrrbbrrrcc.."


def face_rects(rows, cell, ox, oy):
    assert all(len(r) == 16 for r in rows) and len(rows) == 16
    assert all(r == r[::-1] for r in rows), "the face is mirror-symmetric"
    out = []
    for y, row in enumerate(rows):
        for x, ch in enumerate(row):
            if ch in PALETTE:
                out.append(f'<rect x="{ox + x * cell}" y="{oy + y * cell}" width="{cell}" height="{cell}" fill="{PALETTE[ch]}"/>')
    return "\n    ".join(out)


TILE = """<linearGradient id="tile" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#1B1E23"/><stop offset="1" stop-color="#0B0C0E"/></linearGradient>"""
CHROME = """<linearGradient id="chrome" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#F7F9FC"/><stop offset=".45" stop-color="#B7C0CC"/><stop offset=".58" stop-color="#7E8896"/><stop offset="1" stop-color="#D4DAE2"/></linearGradient>"""


# The app icon's tile is mid-tone slate, not near-black: a black squircle vanishes on a dark
# Dock and reads as a hole on a light one, so the icon looked smaller than its neighbours
# (canvas boards "v3-s · App icon presence" and "v3-af", which made it steel blue).
SLATE = (0x4C6B91, 0x273B57)
SLATE_DARK = (0x3A5577, 0x1D2D44)
SLATE_TILE = """<linearGradient id="slate" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#4C6B91"/><stop offset="1" stop-color="#273B57"/></linearGradient><linearGradient id="toplight" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#FFFFFF" stop-opacity=".18"/><stop offset=".45" stop-color="#FFFFFF" stop-opacity="0"/></linearGradient>"""
# The face is as big as its tall shape allows (54 px cells: 63% wide, 84% tall), and the tile
# is steel blue, which separates from gray Docks in hue and value (canvas v3-af D).
FACE_CELL = 54


def svg(rows):
    # Apple's icon grid: an 824 tile at 100 px, so the Dock draws it at the same size as
    # every other app (the bundle itself uses resources/T1K.icon, see below).
    cell = FACE_CELL * 824 // 1024
    origin = (1024 - 16 * cell) // 2
    return f"""<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024" width="1024" height="1024">
  <defs>{SLATE_TILE}</defs>
  <rect x="100" y="100" width="824" height="824" rx="185" fill="url(#slate)"/>
  <rect x="100" y="100" width="824" height="824" rx="185" fill="url(#toplight)"/>
  <g shape-rendering="crispEdges">
    {face_rects(rows, cell, origin, origin)}
  </g>
</svg>
"""


def tile(body, defs=""):
    return f"""<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024" width="1024" height="1024">
  <defs>{TILE}{defs}</defs>
  <rect x="100" y="100" width="824" height="824" rx="185" fill="url(#tile)"/>
  <rect x="103" y="103" width="818" height="818" rx="182" fill="none" stroke="#2A2E35" stroke-width="6"/>
  {body}
</svg>
"""


# One chrome band across the whole tile, so the chevron and the cursor share a horizon.
CHROME_TILE = """<linearGradient id="chrome" gradientUnits="userSpaceOnUse" x1="0" y1="330" x2="0" y2="700"><stop offset="0" stop-color="#F7F9FC"/><stop offset=".45" stop-color="#B7C0CC"/><stop offset=".58" stop-color="#7E8896"/><stop offset="1" stop-color="#D4DAE2"/></linearGradient>"""


def prompt_svg(alert=False):
    """Alt icon 1: a shell prompt (>_) in the wordmark's chrome. Needs you: the cursor goes red."""
    cursor = "#FF4A4F" if alert else "url(#chrome)"
    return tile(f"""<path d="M314 352 L490 512 L314 672" fill="none" stroke="url(#chrome)" stroke-width="84" stroke-linecap="square" stroke-linejoin="miter"/>
  <rect x="554" y="610" width="200" height="72" fill="{cursor}"/>""", CHROME_TILE)


def wordmark_svg(alert=False):
    """Alt icon 2: the chrome "T1K" wordmark. Needs you: the 1 goes red."""
    one = '<tspan fill="#FF4A4F">1</tspan>' if alert else "1"
    return tile(f"""<text x="512" y="620" text-anchor="middle" font-family="JetBrains Mono" font-weight="800" font-size="320" letter-spacing="6" fill="url(#chrome)">T{one}K</text>""",
                CHROME_TILE.replace('y1="330" x2="0" y2="700"', 'y1="400" x2="0" y2="620"'))


# Red to violet, as light leaves a prism: each band is a wedge from the face to the tile's edge.
SPECTRUM = ["#FF5D5D", "#FF9F45", "#FFD84D", "#5FD98A", "#4FB6FF", "#8C7BFF"]


def prism_svg(alert=False):
    """Alt icon 3: the android as a glass prism. A beam comes in from the left and leaves as a
    spectrum; the tile has a glass rim. Needs you: the eyes open in red, as on the face."""
    cell, mid = 41, 512
    ox, oy = 512 - 8 * cell, 512 - 8 * cell + 6
    left, right = 100, 924
    inner = ox + 13 * cell
    out0, out1, in0, in1 = 372, 740, 470, 560
    n = len(SPECTRUM)
    at = lambda a, b, i: a + (b - a) * i / n
    fan = "\n    ".join(
        f'<path d="M{inner} {at(in0, in1, i):.1f} L{right} {at(out0, out1, i):.1f} V{at(out0, out1, i + 1):.1f} L{inner} {at(in0, in1, i + 1):.1f}Z" fill="{c}"/>'
        for i, c in enumerate(SPECTRUM)
    )
    return f"""<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024" width="1024" height="1024">
  <defs>
    <linearGradient id="glass" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#5D7391"/><stop offset=".55" stop-color="#2B3850"/><stop offset="1" stop-color="#1A2234"/></linearGradient>
    <linearGradient id="rim" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#FFFFFF" stop-opacity=".75"/><stop offset=".4" stop-color="#FFFFFF" stop-opacity=".12"/><stop offset="1" stop-color="#FFFFFF" stop-opacity=".45"/></linearGradient>
    <linearGradient id="beam" x1="0" y1="0" x2="1" y2="0"><stop offset="0" stop-color="#FFFFFF" stop-opacity=".55"/><stop offset="1" stop-color="#FFFFFF"/></linearGradient>
    <linearGradient id="sheen" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#FFFFFF" stop-opacity=".22"/><stop offset=".5" stop-color="#FFFFFF" stop-opacity="0"/></linearGradient>
    <clipPath id="tile"><rect x="{left}" y="100" width="824" height="824" rx="185"/></clipPath>
  </defs>
  <g clip-path="url(#tile)">
    <rect x="{left}" y="100" width="824" height="824" fill="url(#glass)"/>
    <path d="M{left} 580 L{ox + 3 * cell} 492 V528 L{left} 616Z" fill="url(#beam)"/>
    {fan}
    <rect x="{left}" y="100" width="824" height="824" fill="url(#sheen)"/>
  </g>
  <g shape-rendering="crispEdges">
    {face_rects(ALERT if alert else FACE, cell, ox, oy)}
  </g>
  <rect x="104" y="104" width="816" height="816" rx="181" fill="none" stroke="url(#rim)" stroke-width="8"/>
</svg>
"""


def srgb(hex_):
    r, g, b = (hex_ >> 16) & 255, (hex_ >> 8) & 255, hex_ & 255
    return f"srgb:{r / 255:.5f},{g / 255:.5f},{b / 255:.5f},1.00000"


def gradient(stops):
    return {"linear-gradient": [srgb(stops[0]), srgb(stops[1])]}


# No rim layer: macOS 26 draws its own glass edge highlight on the icon.
ICON_JSON = {
    "fill-specializations": [
        {"value": gradient(SLATE)},
        {"appearance": "dark", "value": gradient(SLATE_DARK)},
    ],
    "groups": [
        {
            "layers": [{"image-name": "face.svg", "name": "face"}],
            "shadow": {"kind": "neutral", "opacity": 0.5},
            "translucency": {"enabled": False, "value": 0.5},
        },
        {
            "layers": [{"image-name": "toplight.svg", "name": "top light"}],
            "shadow": {"kind": "none", "opacity": 0.5},
            "translucency": {"enabled": False, "value": 0.5},
            "specular": False,
        },
    ],
    "supported-platforms": {"circles": ["watchOS"], "squares": "shared"},
}


def write_icon_composer(res):
    """resources/T1K.icon: the app icon as an Icon Composer document (dark gradient fill, the
    face as its one layer). bundle.sh compiles it with actool into Assets.car + T1K.icns.
    macOS 26 draws only compiled icons at full size; a bare .icns gets shrunk onto a platter."""
    d = res / "T1K.icon"
    (d / "Assets").mkdir(parents=True, exist_ok=True)
    (d / "icon.json").write_text(json.dumps(ICON_JSON, indent=2) + "\n")
    cell = FACE_CELL
    o = (1024 - 16 * cell) // 2
    (d / "Assets" / "face.svg").write_text(
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024" width="1024" height="1024"><g shape-rendering="crispEdges">{face_rects(FACE, cell, o, o)}</g></svg>\n'
    )
    # White 18% at the top, gone by 45% of the height: lifts the tile off a dark Dock.
    (d / "Assets" / "toplight.svg").write_text(
        '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024" width="1024" height="1024"><defs><linearGradient id="l" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#FFFFFF" stop-opacity=".18"/><stop offset=".45" stop-color="#FFFFFF" stop-opacity="0"/></linearGradient></defs><rect width="1024" height="1024" fill="url(#l)"/></svg>\n'
    )


def lockup(width, height, cell, text_px, bg=True, tagline=""):
    """Face + chrome "T1K" wordmark side by side, centered (README header, social preview)."""
    face = 16 * cell
    gap = cell * 3
    text_w = int(text_px * 0.6 * 3 * 1.04)  # JetBrains Mono: 0.6 em per glyph, +4% tracking
    x0 = (width - (face + gap + text_w)) // 2
    y0 = (height - face) // 2
    # bg: True = full dark background; "round" = a dark rounded panel (reads on light pages too).
    back = {True: f'<rect width="{width}" height="{height}" fill="#0B0C0E"/>', "round": f'<rect width="{width}" height="{height}" rx="28" fill="#0B0C0E"/>'}.get(bg, "")
    return f"""<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {width} {height}" width="{width}" height="{height}">
  <defs>{CHROME}</defs>
  {back}
  <g shape-rendering="crispEdges">
    {face_rects(FACE, cell, x0, y0)}
  </g>
  <text x="{x0 + face + gap}" y="{y0 + face / 2 + text_px * 0.36}" font-family="JetBrains Mono" font-weight="800" font-size="{text_px}" letter-spacing="{text_px * 0.04}" fill="url(#chrome)">T1K</text>
  {f'<text x="{width / 2}" y="{height - 70}" text-anchor="middle" font-family="Helvetica Neue, Helvetica, Arial" font-size="30" fill="#8C939C">{tagline}</text>' if tagline else ""}
</svg>
"""


def main():
    res = Path(__file__).resolve().parent.parent / "resources"
    (res / "icon.svg").write_text(svg(FACE))
    write_icon_composer(res)
    (res / "icon-alert.svg").write_text(svg(ALERT))
    subprocess.run(["rsvg-convert", "-w", "512", "-h", "512", str(res / "icon-alert.svg"), "-o", str(res / "icon-alert.png")], check=True)
    subprocess.run(["rsvg-convert", "-w", "256", "-h", "256", str(res / "icon.svg"), "-o", str(res / "icon-256.png")], check=True)
    # Alternative app icons (Settings › Appearance › App icon). The Dock shows them while T1K
    # runs; each has a needs-you variant.
    (res / "icons").mkdir(exist_ok=True)
    for name, make in {"prompt": prompt_svg, "wordmark": wordmark_svg, "prism": prism_svg}.items():
        for alert in (False, True):
            path = res / "icons" / f"{name}{'-alert' if alert else ''}.svg"
            path.write_text(make(alert))
            subprocess.run(["rsvg-convert", "-w", "512", "-h", "512", str(path), "-o", str(path.with_suffix(".png"))], check=True)
    # Brand images: README header (transparent), GitHub social preview (1280x640), and the
    # lockup the app shows in About / Welcome (transparent).
    (res / "brand").mkdir(exist_ok=True)
    for name, (w, h, cell, text, bg, tag) in {
        "readme-header": (1200, 300, 12, 150, "round", ""),
        "social-preview": (1280, 640, 18, 210, True, "The terminal for running many coding agents at once"),
        "lockup": (720, 200, 8, 104, False, ""),
    }.items():
        path = res / "brand" / f"{name}.svg"
        path.write_text(lockup(w, h, cell, text, bg, tag))
        subprocess.run(["rsvg-convert", "-w", str(w * 2 if name != "social-preview" else w), str(path), "-o", str(path.with_suffix(".png"))], check=True)
    print("wrote resources/icon.svg, icon-alert.*, icon-256.png, icons/*, brand/*")


if __name__ == "__main__":
    main()
