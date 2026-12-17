"""Generate a simple 1024x1024 placeholder app icon (pure stdlib PNG writer)."""
import math
import struct
import sys
import zlib

N = 1024


def px(x, y):
    cx = cy = N / 2
    dx, dy = x - cx, y - cy
    r = math.hypot(dx, dy)
    R = N * 0.47
    if r > R:
        return (0, 0, 0, 0)
    t = r / R
    # ocean gradient
    base = (int(5 + 20 * (1 - t)), int(60 + 90 * (1 - t)), int(100 + 120 * (1 - t)))
    # ring
    if R * 0.9 < r <= R:
        return (110, 210, 255, 255)
    # grid lines
    g = N / 8
    if min(x % g, y % g) < 4:
        base = tuple(min(255, c + 40) for c in base)
    # map pin
    px_, py_ = cx, cy - N * 0.06
    pr = N * 0.14
    d = math.hypot(x - px_, y - py_)
    in_tri = (y > py_) and (abs(x - px_) < (pr * (1 - (y - py_) / (N * 0.26))))
    if (d < pr or in_tri) and y < cy + N * 0.2:
        if d < pr * 0.42:
            return (2, 30, 50, 255)
        return (255, 200, 60, 255)
    return base + (255,)


def main(out):
    raw = bytearray()
    for y in range(N):
        raw.append(0)
        for x in range(N):
            raw.extend(px(x, y))
    def chunk(t, d):
        c = struct.pack(">I", len(d)) + t + d
        return c + struct.pack(">I", zlib.crc32(t + d) & 0xFFFFFFFF)
    png = b"\x89PNG\r\n\x1a\n"
    png += chunk(b"IHDR", struct.pack(">IIBBBBB", N, N, 8, 6, 0, 0, 0))
    png += chunk(b"IDAT", zlib.compress(bytes(raw), 9))
    png += chunk(b"IEND", b"")
    with open(out, "wb") as f:
        f.write(png)


if __name__ == "__main__":
    main(sys.argv[1] if len(sys.argv) > 1 else "app-icon.png")
