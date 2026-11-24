"""Generate the 1024x1024 source icon (no third-party deps).

Draws a rounded dark square with an emerald ">" chevron and a cyan
underscore, then writes app-icon.png. Run `pnpm tauri icon app-icon.png`
afterwards to produce the platform icon set.
"""

import math
import struct
import zlib

W = H = 1024
RADIUS = 208


def smoothstep(edge0, edge1, value):
    t = max(0.0, min(1.0, (value - edge0) / (edge1 - edge0)))
    return t * t * (3.0 - 2.0 * t)


def dist_to_segment(px, py, ax, ay, bx, by):
    dx, dy = bx - ax, by - ay
    length_sq = dx * dx + dy * dy
    t = ((px - ax) * dx + (py - ay) * dy) / length_sq
    t = max(0.0, min(1.0, t))
    cx, cy = ax + t * dx, ay + t * dy
    return math.hypot(px - cx, py - cy)


def dist_to_round_rect(px, py, left, top, right, bottom, radius):
    half_w = (right - left) / 2.0
    half_h = (bottom - top) / 2.0
    cx = left + half_w
    cy = top + half_h
    dx = abs(px - cx) - (half_w - radius)
    dy = abs(py - cy) - (half_h - radius)
    outside = math.hypot(max(dx, 0.0), max(dy, 0.0))
    inside = min(max(dx, dy), 0.0)
    return outside + inside - radius


def blend(base, overlay, cover):
    return tuple(
        int(round(base[i] * (1.0 - cover) + overlay[i] * cover)) for i in range(3)
    )


raw = bytearray()
for y in range(H):
    raw.append(0)  # PNG filter type: none
    for x in range(W):
        d = dist_to_round_rect(x, y, 0, 0, W - 1, H - 1, RADIUS)
        alpha = 1.0 - smoothstep(-1.5, 1.5, d)
        if alpha <= 0.0:
            raw += b"\x00\x00\x00\x00"
            continue

        t = (x + y) / (W + H)
        color = (
            int(9 + 8 * t),
            int(15 + 12 * t),
            int(25 + 20 * t),
        )

        # ">" chevron
        chevron = min(
            dist_to_segment(x, y, 318, 296, 556, 512),
            dist_to_segment(x, y, 556, 512, 318, 728),
        )
        cover = 1.0 - smoothstep(40.0, 47.0, chevron)
        if cover > 0.0:
            color = blend(color, (52, 211, 153), cover)

        # "_" cursor
        underscore = dist_to_round_rect(x, y, 604, 694, 826, 762, 30)
        cover = 1.0 - smoothstep(-1.0, 3.0, underscore)
        if cover > 0.0:
            color = blend(color, (56, 189, 248), cover)

        raw += bytes((color[0], color[1], color[2], int(round(alpha * 255))))


def chunk(tag, payload):
    return (
        struct.pack(">I", len(payload))
        + tag
        + payload
        + struct.pack(">I", zlib.crc32(tag + payload) & 0xFFFFFFFF)
    )


png = b"\x89PNG\r\n\x1a\n"
png += chunk(b"IHDR", struct.pack(">IIBBBBB", W, H, 8, 6, 0, 0, 0))
png += chunk(b"IDAT", zlib.compress(bytes(raw), 9))
png += chunk(b"IEND", b"")

with open("app-icon.png", "wb") as handle:
    handle.write(png)

print("app-icon.png written:", len(png), "bytes")
