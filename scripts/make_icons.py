#!/usr/bin/env python3
"""Generate VYTRON's application icons.

The mark is drawn procedurally (no external assets) so the repository contains
only reproducible source. Outputs:

* ``assets/windows/vytron.ico`` — 16/32/48/64/128/256 px, BMP frames plus a
  PNG frame for 256 px (the layout Windows expects).
* ``assets/linux/vytron-256.png`` / ``vytron-512.png`` — freedesktop icons.

Run from the repository root::

    python3 scripts/make_icons.py
"""

from __future__ import annotations

import math
import struct
import zlib
from pathlib import Path

PLATE = (0x15, 0x1B, 0x21, 255)
GREEN = (0x39, 0xD9, 0x8A, 255)
BLUE = (0x54, 0xA8, 0xFF, 255)
SUPERSAMPLE = 4
ROOT = Path(__file__).resolve().parent.parent


def render(size: int) -> bytes:
    """Render the monogram at ``size`` px with 4x supersampling."""
    work = size * SUPERSAMPLE
    pixels = [[(0, 0, 0, 0)] * work for _ in range(work)]
    radius = work * 0.22

    def inside_plate(px: float, py: float) -> bool:
        cx = min(max(px, radius), work - radius)
        cy = min(max(py, radius), work - radius)
        return (px - cx) ** 2 + (py - cy) ** 2 <= radius * radius

    for y in range(work):
        row = pixels[y]
        for x in range(work):
            if inside_plate(x + 0.5, y + 0.5):
                row[x] = PLATE

    thickness = work * 0.125
    top = work * 0.26
    bottom = work * 0.74
    left = work * 0.27
    right = work * 0.73
    middle = work * 0.5

    def stroke(x: float, y: float, x1: float, y1: float, x2: float, y2: float, colour) -> None:
        dx, dy = x2 - x1, y2 - y1
        length2 = dx * dx + dy * dy
        t = max(0.0, min(1.0, ((x - x1) * dx + (y - y1) * dy) / length2))
        nearest_x, nearest_y = x1 + t * dx, y1 + t * dy
        distance = math.hypot(x - nearest_x, y - nearest_y)
        edge = thickness / 2
        ix, iy = int(x), int(y)
        if distance <= edge - 0.5:
            pixels[iy][ix] = colour
        elif distance <= edge + 0.7:
            alpha = (edge + 0.7 - distance) / 1.2
            base = pixels[iy][ix]
            pixels[iy][ix] = tuple(
                int(base[channel] * (1 - alpha) + colour[channel] * alpha) for channel in range(3)
            ) + (255,)

    for y in range(work):
        for x in range(work):
            stroke(x + 0.5, y + 0.5, left, top, middle, bottom, GREEN)
            stroke(x + 0.5, y + 0.5, right, top, middle, bottom, BLUE)

    out = bytearray()
    factor = SUPERSAMPLE * SUPERSAMPLE
    for y in range(size):
        for x in range(size):
            acc = [0, 0, 0, 0]
            for sy in range(SUPERSAMPLE):
                row = pixels[y * SUPERSAMPLE + sy]
                for sx in range(SUPERSAMPLE):
                    pixel = row[x * SUPERSAMPLE + sx]
                    for channel in range(4):
                        acc[channel] += pixel[channel]
            out.extend(bytes(value // factor for value in acc))
    return bytes(out)


def png(size: int, rgba: bytes) -> bytes:
    raw = b"".join(b"\x00" + rgba[y * size * 4 : (y + 1) * size * 4] for y in range(size))

    def chunk(tag: bytes, data: bytes) -> bytes:
        return (
            struct.pack(">I", len(data))
            + tag
            + data
            + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)
        )

    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0))
        + chunk(b"IDAT", zlib.compress(raw, 9))
        + chunk(b"IEND", b"")
    )


def bmp_frame(size: int, rgba: bytes) -> bytes:
    """32-bit BGRA DIB plus the 1-bit AND mask used by classic ICO frames."""
    header = struct.pack("<IiiHHIIiiII", 40, size, size * 2, 1, 32, 0, 0, 0, 0, 0, 0)
    rows = bytearray()
    for y in range(size - 1, -1, -1):
        for x in range(size):
            offset = (y * size + x) * 4
            r, g, b, a = rgba[offset : offset + 4]
            rows.extend((b, g, r, a))
    mask_stride = ((size + 31) // 32) * 4
    mask = bytearray()
    for y in range(size - 1, -1, -1):
        row = bytearray(mask_stride)
        for x in range(size):
            if rgba[(y * size + x) * 4 + 3] == 0:
                row[x // 8] |= 1 << (7 - (x % 8))
        mask.extend(row)
    return header + bytes(rows) + bytes(mask)


def main() -> None:
    sizes = [16, 32, 48, 64, 128, 256]
    images = {size: render(size) for size in sizes}

    (ROOT / "assets/linux").mkdir(parents=True, exist_ok=True)
    (ROOT / "assets/windows").mkdir(parents=True, exist_ok=True)
    (ROOT / "assets/linux/vytron-256.png").write_bytes(png(256, images[256]))
    (ROOT / "assets/linux/vytron-512.png").write_bytes(png(512, render(512)))

    frames = []
    offset = 6 + 16 * len(sizes)
    for size in sizes:
        data = png(size, images[size]) if size >= 256 else bmp_frame(size, images[size])
        frames.append((size, data, offset))
        offset += len(data)

    icon = bytearray(struct.pack("<HHH", 0, 1, len(sizes)))
    for size, data, position in frames:
        icon.extend(
            struct.pack("<BBBBHHII", size % 256, size % 256, 0, 0, 1, 32, len(data), position)
        )
    for _, data, _ in frames:
        icon.extend(data)
    (ROOT / "assets/windows/vytron.ico").write_bytes(bytes(icon))
    print(f"wrote icons: {', '.join(f'{size}px' for size in sizes)} ({len(icon)} bytes ICO)")


if __name__ == "__main__":
    main()
