#!/usr/bin/env python3
"""Deterministic vector-to-ICO/PNG rasterizer for Fulcrum icon.svg (Bauhaus chamfered octagon + 4n white pixel matrix)."""
from pathlib import Path
from PIL import Image, ImageDraw

ROOT = Path(__file__).resolve().parent.parent
ASSETS = ROOT / "assets"

RADIANT = (13, 148, 136, 255)   # #0D9488
DIRE = (190, 18, 60, 255)       # #BE123C
OBSIDIAN = (15, 23, 42, 255)    # #0F172A
WHITE = (255, 255, 255, 255)

# Exact 100x100 polygons matching assets/icon.svg
OCTAGON = [(28, 12), (72, 12), (88, 28), (88, 72), (72, 88), (28, 88), (12, 72), (12, 28)]
RADIANT_FACET = [(28, 12), (72, 12), (88, 28), (88, 36), (12, 56), (12, 28)]
FULCRUM_WEDGE = [(50, 52), (28, 88), (72, 88)]

# 4n integer-grid tilted lever beam (union polygon, seam-free)
LEVER_BEAM = [
    (20, 44), (44, 44), (44, 40), (52, 40), (52, 36), (68, 36), (68, 28), (80, 28),
    (80, 40), (68, 40), (68, 44), (56, 44), (56, 48), (48, 48), (48, 52), (32, 52),
    (32, 56), (20, 56),
]

# Full-detail 4n stepped fulcrum pyramid (>= 32px)
PIVOT_FULL = [
    (48, 52), (52, 52), (52, 56), (56, 56), (56, 64), (64, 64), (64, 72), (68, 72),
    (68, 76), (32, 76), (32, 72), (36, 72), (36, 64), (44, 64), (44, 56), (48, 56),
]

# Simplified 24px pivot (12x12 upper block for crisp apex)
PIVOT_24 = [
    (44, 52), (56, 52), (56, 64), (64, 64), (64, 72), (68, 72),
    (68, 76), (32, 76), (32, 72), (36, 72), (36, 64), (44, 64),
]

# Simplified 16px pivot (omit foundation bar & widen apex so triangle reads cleanly in Windows tray)
PIVOT_16 = [
    (44, 56), (56, 56), (56, 64), (64, 64), (64, 76),
    (36, 76), (36, 64), (44, 64),
]


def render_icon(size: int) -> Image.Image:
    # Oversample 4x for crisp antialiasing on diagonal chassis edges while keeping 4n grid razor-sharp
    ss = 4 if size <= 64 else 2
    w = size * ss
    s = w / 100.0
    img = Image.new("RGBA", (w, w), (0, 0, 0, 0))
    draw = ImageDraw.Draw(img)

    def pts(coords):
        return [(round(x * s), round(y * s)) for x, y in coords]

    # 1. Full chamfered octagon base (Dire crimson)
    draw.polygon(pts(OCTAGON), fill=DIRE)
    # 2. Upper-left Radiant teal facet along tilted lever plane
    draw.polygon(pts(RADIANT_FACET), fill=RADIANT)
    # 3. Central obsidian slate architectural wedge anchoring the fulcrum
    draw.polygon(pts(FULCRUM_WEDGE), fill=OBSIDIAN)

    # 4. 4n integer-grid pure white pixel matrix (tilted beam + fulcrum pivot)
    draw.polygon(pts(LEVER_BEAM), fill=WHITE)
    if size <= 16:
        draw.polygon(pts(PIVOT_16), fill=WHITE)
    elif size <= 24:
        draw.polygon(pts(PIVOT_24), fill=WHITE)
    else:
        draw.polygon(pts(PIVOT_FULL), fill=WHITE)

    return img.resize((size, size), Image.Resampling.LANCZOS)


def render_verification_sheet(out_path: Path) -> None:
    sizes = [256, 64, 32, 24, 16]
    pad = 24
    gap = 28
    row_h = 256 + 48
    row_w = pad * 2 + sum(sizes) + gap * (len(sizes) - 1)
    sheet = Image.new("RGBA", (row_w, row_h * 2), (0, 0, 0, 0))
    draw = ImageDraw.Draw(sheet)

    bgs = [(30, 31, 34, 255), (248, 250, 252, 255)]  # #1E1F22 dark, #F8FAFC light
    for row_idx, bg in enumerate(bgs):
        y0 = row_idx * row_h
        draw.rectangle([0, y0, row_w, y0 + row_h], fill=bg)
        x = pad
        for sz in sizes:
            icon = render_icon(sz)
            iy = y0 + (row_h - sz) // 2
            sheet.alpha_composite(icon, (x, iy))
            x += sz + gap

    sheet.convert("RGB").save(out_path)


def main() -> None:
    png_256 = render_icon(256)
    png_256.save(ASSETS / "icon.png")

    sizes = [16, 24, 32, 48, 64, 128, 256]
    frames = [render_icon(sz) for sz in sizes]
    frames[-1].save(
        ASSETS / "fulcrum.ico",
        format="ICO",
        sizes=[(sz, sz) for sz in sizes],
        append_images=frames[:-1],
    )
    sheet_path = Path("/tmp/fulcrum_icon_sheet.png")
    render_verification_sheet(sheet_path)
    print(f"Generated {ASSETS / 'icon.png'}, {ASSETS / 'fulcrum.ico'} ({sizes}), and {sheet_path}")


if __name__ == "__main__":
    main()
