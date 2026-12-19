"""Draws the app icon (a gold gem on a dark tile) and writes icon.ico next to this file.

Standard library only. Run with `python make_icon.py` after changing the design.
"""

import struct
import zlib
from pathlib import Path

SIZES = (16, 24, 32, 48, 64, 128, 256)
SUPERSAMPLE = 4

TILE = (0x21, 0x20, 0x1C)
TILE_EDGE = (0x5C, 0x3D, 0x05)
GOLD_LIGHT = (0xFF, 0xDC, 0x6E)
GOLD = (0xFF, 0xC5, 0x3D)
GOLD_DARK = (0xC8, 0x8A, 0x10)


def inside_rounded_square(x, y, lo, hi, r):
    cx = min(max(x, lo + r), hi - r)
    cy = min(max(y, lo + r), hi - r)
    return (x - cx) ** 2 + (y - cy) ** 2 <= r * r


def shade(u, v):
    """Colour of the gem at unit coordinates (0..1), or None outside it."""
    # Diamond: a flat crown on top, a pointed pavilion below.
    top, girdle, bottom = 0.22, 0.42, 0.84
    half_top, half_girdle = 0.20, 0.34
    dx = abs(u - 0.5)
    if top <= v <= girdle:
        t = (v - top) / (girdle - top)
        if dx > half_top + (half_girdle - half_top) * t:
            return None
        # Crown facets: the table in the middle is the brightest.
        return GOLD_LIGHT if dx < half_top * (1 - t) + 0.06 * t else GOLD
    if girdle < v <= bottom:
        t = (v - girdle) / (bottom - girdle)
        if dx > half_girdle * (1 - t):
            return None
        return GOLD if u < 0.5 else GOLD_DARK
    return None


def pixel(u, v):
    if not inside_rounded_square(u, v, 0.02, 0.98, 0.2):
        return None
    gem = shade(u, v)
    if gem:
        return gem
    if not inside_rounded_square(u, v, 0.05, 0.95, 0.17):
        return TILE_EDGE
    return TILE


def render(size):
    n = size * SUPERSAMPLE
    rows = []
    for y in range(size):
        row = bytearray([0])  # PNG filter type: none
        for x in range(size):
            r = g = b = a = 0
            for sy in range(SUPERSAMPLE):
                for sx in range(SUPERSAMPLE):
                    c = pixel((x * SUPERSAMPLE + sx + 0.5) / n, (y * SUPERSAMPLE + sy + 0.5) / n)
                    if c:
                        r, g, b, a = r + c[0], g + c[1], b + c[2], a + 1
            samples = SUPERSAMPLE * SUPERSAMPLE
            if a:
                row += bytes((r // a, g // a, b // a, 255 * a // samples))
            else:
                row += bytes(4)
        rows.append(bytes(row))
    return png(size, b"".join(rows))


def png(size, raw):
    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))

    header = struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0)
    return b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", header) + chunk(b"IDAT", zlib.compress(raw, 9)) + chunk(b"IEND", b"")


def ico(images):
    out = struct.pack("<HHH", 0, 1, len(images))
    offset = 6 + 16 * len(images)
    for size, data in images:
        dim = 0 if size == 256 else size
        out += struct.pack("<BBBBHHII", dim, dim, 0, 0, 1, 32, len(data), offset)
        offset += len(data)
    return out + b"".join(data for _, data in images)


if __name__ == "__main__":
    target = Path(__file__).with_name("icon.ico")
    target.write_bytes(ico([(s, render(s)) for s in SIZES]))
    print(f"wrote {target}")
