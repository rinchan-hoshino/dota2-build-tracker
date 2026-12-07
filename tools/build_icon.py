#!/usr/bin/env python3
"""Deterministic vector-to-ICO/PNG rasterizer for DotaBP icon.svg (exact Bauhaus polygons + 4n white grid)."""
from pathlib import Path
from PIL import Image, ImageDraw

ROOT = Path(__file__).resolve().parent.parent
ASSETS = ROOT / "assets"

RADIANT = (13, 148, 136, 255)   # #0D9488
DIRE = (190, 18, 60, 255)       # #BE123C
WHITE = (255, 255, 255, 255)


def render_icon(size: int) -> Image.Image:
    # Oversample 4x for crisp antialiasing on diagonal chassis edges while keeping 4n grid razor-sharp
    ss = 4 if size <= 64 else 2
    w = size * ss
    s = w / 100.0
    img = Image.new("RGBA", (w, w), (0, 0, 0, 0))
    draw = ImageDraw.Draw(img)

    def pts(coords):
        return [(round(x * s), round(y * s)) for x, y in coords]

    # Full chamfered octagon base (Dire lower-right)
    draw.polygon(pts([(12, 12), (64, 12), (88, 36), (88, 88), (36, 88), (12, 64)]), fill=DIRE)
    # Upper-left Radiant half
    draw.polygon(pts([(12, 12), (64, 12), (88, 36), (12, 64)]), fill=RADIANT)

    # 4n integer-grid pure white pixel matrix
    # For 16px small size, slightly simplify inner dots to guarantee legibility
    rects = (
        [
            (24, 24, 36, 36),
            (32, 48, 68, 56),
            (56, 40, 64, 64),
            (64, 68, 76, 80),
        ]
        if size <= 16
        else [
            (24, 24, 36, 36),
            (44, 24, 56, 32),
            (32, 48, 68, 56),
            (56, 40, 64, 48),
            (56, 56, 64, 64),
            (64, 68, 76, 80),
            (44, 72, 56, 80),
        ]
    )
    for x0, y0, x1, y1 in rects:
        draw.rectangle([round(x0 * s), round(y0 * s), round(x1 * s) - 1, round(y1 * s) - 1], fill=WHITE)

    return img.resize((size, size), Image.Resampling.LANCZOS)


def main() -> None:
    png_256 = render_icon(256)
    png_256.save(ASSETS / "icon.png")

    sizes = [16, 24, 32, 48, 64, 128, 256]
    frames = [render_icon(sz) for sz in sizes]
    frames[-1].save(
        ASSETS / "dotabp.ico",
        format="ICO",
        sizes=[(sz, sz) for sz in sizes],
        append_images=frames[:-1],
    )
    print(f"Generated {ASSETS / 'icon.png'} and {ASSETS / 'dotabp.ico'} ({sizes})")


if __name__ == "__main__":
    main()
