#!/usr/bin/env python3
"""Generate the app icons (original spark mark, not Meta's logo).

The PNGs are generated, not committed as the source of truth, so the repo
stays text-only and CI can rebuild icons from scratch:

    python3 scripts/generate-icons.py            # writes src-tauri/icons/
    python3 scripts/generate-icons.py /tmp/out   # writes elsewhere

Requires Pillow (pip install pillow, or python3-pil on Debian/Ubuntu).
"""
import math
import os
import sys

from PIL import Image, ImageDraw

SS = 4  # supersample factor for antialiasing
SIZES = {
    "32x32.png": 32,
    "64x64.png": 64,
    "128x128.png": 128,
    "128x128@2x.png": 256,
    "512x512.png": 512,
    "icon.png": 512,
}


def spark(cx, cy, r_long, r_short, waist=0.21):
    """Four-point spark polygon: long points on the axes, pinched waist."""
    pts = []
    for i in range(8):
        ang = math.pi / 2 * (i // 2) + (math.pi / 4 if i % 2 else 0)
        if i % 2 == 0:  # axis point (top/right/bottom/left)
            r = r_long if (i // 2) % 2 == 0 else r_short
        else:  # diagonal waist point
            r = waist * r_long
        pts.append((cx + r * math.sin(ang), cy - r * math.cos(ang)))
    return pts


def render(size):
    s = size * SS
    img = Image.new("RGBA", (s, s), (0, 0, 0, 0))
    d = ImageDraw.Draw(img)

    # Background: vertical gradient, clipped to a rounded square.
    top, bottom = (23, 16, 54), (43, 29, 96)
    grad = Image.new("RGBA", (1, s))
    for y in range(s):
        t = y / max(s - 1, 1)
        grad.putpixel((0, y), tuple(int(top[c] + (bottom[c] - top[c]) * t)
                                     for c in range(3)) + (255,))
    grad = grad.resize((s, s))
    mask = Image.new("L", (s, s), 0)
    ImageDraw.Draw(mask).rounded_rectangle(
        [0, 0, s - 1, s - 1], radius=int(0.22 * s), fill=255)
    img.paste(grad, (0, 0), mask)
    d = ImageDraw.Draw(img)

    cx = cy = s / 2
    # Main spark: sky outline layer, then white fill slightly smaller.
    d.polygon(spark(cx, cy, 0.385 * s, 0.335 * s), fill=(125, 211, 252, 255))
    d.polygon(spark(cx, cy, 0.335 * s, 0.292 * s), fill=(248, 252, 255, 255))
    # Dark core.
    r = 0.075 * s
    d.ellipse([cx - r, cy - r, cx + r, cy + r], fill=(30, 27, 75, 255))
    # Small violet spark, bottom right.
    d.polygon(spark(0.74 * s, 0.74 * s, 0.085 * s, 0.075 * s, waist=0.22),
              fill=(167, 139, 250, 255))

    return img.resize((size, size), Image.LANCZOS)


def main():
    out = sys.argv[1] if len(sys.argv) > 1 else os.path.join(
        os.path.dirname(os.path.abspath(__file__)), "..", "src-tauri", "icons")
    os.makedirs(out, exist_ok=True)
    cache = {}
    for name, size in SIZES.items():
        if size not in cache:
            cache[size] = render(size)
        cache[size].save(os.path.join(out, name))
        print(f"wrote {name} ({size}x{size})")


if __name__ == "__main__":
    main()
