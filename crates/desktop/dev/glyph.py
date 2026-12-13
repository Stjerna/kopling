#!/usr/bin/env python3
"""Draws the menu bar's glyph, from icon/kopling.png: its k, a line that
splits in two with a dot on each arm, in black on clear. The Mac tints it,
as a template image, for a light or a dark menu bar. `glyph-dot.png` adds
a dot, for a notification you haven't seen.

    python3 crates/desktop/dev/glyph.py [PREVIEW_DIR]

Writes icon/glyph.png and icon/glyph-dot.png: 36 pixels, for 18 points
on a Retina screen. With PREVIEW_DIR, also 8 times as big, to look at.
No packages needed: it writes the PNGs itself.
"""

import os
import struct
import sys
import zlib

SIZE = 36
# Samples per pixel on a side, for smooth edges.
SAMPLES = 8

# The k, as in the icon, drawn there in a 100 square: a stem, two arms,
# and a dot on the end of each arm.
STEM = ((32, 14), (32, 86))
ARMS = (((32, 60), (70, 26)), ((46, 48), (72, 84)))
DOTS = ((70, 26), (72, 84))
LINE = 8.0  # stroke width, round ends
DOT_R = 9.0
# From the icon's square to the glyph's pixels: a bit left of center, so
# the notification dot has room top right.
SCALE = 0.36
OFFSET = (-2.6, -0.5)
# The dot, top right, with a clear ring between it and the k.
DOT = (31.5, 4.5, 4.5)
RING = 6.3


def to_icon(x, y):
    """A glyph pixel point, in the icon's 100 square."""
    return (x - OFFSET[0]) / SCALE, (y - OFFSET[1]) / SCALE


def near_segment(x, y, a, b, r):
    (ax, ay), (bx, by) = a, b
    dx, dy = bx - ax, by - ay
    t = max(0.0, min(1.0, ((x - ax) * dx + (y - ay) * dy) / (dx * dx + dy * dy)))
    px, py = ax + t * dx, ay + t * dy
    return (x - px) ** 2 + (y - py) ** 2 <= r * r


def covered(x, y, dot):
    if dot:
        dx, dy, r = DOT
        d2 = (x - dx) ** 2 + (y - dy) ** 2
        if d2 <= r * r:
            return True
        if d2 <= RING * RING:
            return False
    ix, iy = to_icon(x, y)
    if any((ix - cx) ** 2 + (iy - cy) ** 2 <= DOT_R * DOT_R for cx, cy in DOTS):
        return True
    return any(near_segment(ix, iy, a, b, LINE / 2) for a, b in (STEM, *ARMS))


def alpha(dot):
    rows = []
    n = SAMPLES
    for py in range(SIZE):
        row = []
        for px in range(SIZE):
            hits = sum(
                covered(px + (i + 0.5) / n, py + (j + 0.5) / n, dot)
                for i in range(n)
                for j in range(n)
            )
            row.append(round(255 * hits / (n * n)))
        rows.append(row)
    return rows


def png(rows, path, scale=1):
    size = len(rows) * scale
    raw = b""
    for row in rows:
        line = b"\x00" + b"".join(bytes((0, 0, 0, a)) * scale for a in row)
        raw += line * scale

    def chunk(kind, data):
        body = kind + data
        return struct.pack(">I", len(data)) + body + struct.pack(">I", zlib.crc32(body))

    header = struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0)
    with open(path, "wb") as f:
        f.write(b"\x89PNG\r\n\x1a\n")
        f.write(chunk(b"IHDR", header))
        f.write(chunk(b"IDAT", zlib.compress(raw, 9)))
        f.write(chunk(b"IEND", b""))


def main():
    icon = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "icon")
    preview = sys.argv[1] if len(sys.argv) > 1 else None
    for name, dot in (("glyph", False), ("glyph-dot", True)):
        rows = alpha(dot)
        png(rows, os.path.join(icon, name + ".png"))
        if preview:
            png(rows, os.path.join(preview, name + "-big.png"), 8)


if __name__ == "__main__":
    main()
