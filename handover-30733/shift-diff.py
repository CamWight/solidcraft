"""Shift check (14 Dec, #30733): png-diff.py's decoder; b shifted by -1, 0, +1 pixels each way against a, inside a box:
how many pixels differ, how many by more than 8, the largest channel difference. A picture on the right pixels differs
least at (0, 0). usage: python -I shift-diff.py a.png b.png x0 y0 x1 y1
Was: Pixel diff of two PNG screenshots (8-bit RGB or RGBA, not interlaced), with no imaging library.
usage: python -I png-diff.py a.png b.png [x0 y0 x1 y1]  (only pixels inside the box, in image pixels)
Prints the size, how many pixels differ, the largest channel difference, and the box round them."""
import struct, sys, zlib


def decode(path):
    data = open(path, "rb").read()
    if data[:8] != b"\x89PNG\r\n\x1a\n":
        sys.exit(f"{path}: not a PNG")
    pos, idat, width = 8, b"", None
    while pos < len(data):
        length, kind = struct.unpack(">I4s", data[pos:pos + 8])
        body = data[pos + 8:pos + 8 + length]
        if kind == b"IHDR":
            width, height, depth, colour, _, _, interlace = struct.unpack(">IIBBBBB", body)
            if depth != 8 or colour not in (2, 6) or interlace:
                sys.exit(f"{path}: depth {depth} colour {colour} interlace {interlace} not handled")
            channels = 3 if colour == 2 else 4
        elif kind == b"IDAT":
            idat += body
        pos += 12 + length
    raw = zlib.decompress(idat)
    stride = width * channels
    rows, prev = [], bytearray(stride)
    for y in range(height):
        f = raw[y * (stride + 1)]
        line = bytearray(raw[y * (stride + 1) + 1:(y + 1) * (stride + 1)])
        for i in range(stride):
            a = line[i - channels] if i >= channels else 0
            b = prev[i]
            c = prev[i - channels] if i >= channels else 0
            if f == 1:
                line[i] = (line[i] + a) & 255
            elif f == 2:
                line[i] = (line[i] + b) & 255
            elif f == 3:
                line[i] = (line[i] + (a + b) // 2) & 255
            elif f == 4:
                p = a + b - c
                pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
                line[i] = (line[i] + (a if pa <= pb and pa <= pc else b if pb <= pc else c)) & 255
        rows.append(bytes(line))
        prev = line
    return width, height, channels, rows


a = decode(sys.argv[1]); b = decode(sys.argv[2])
x0, y0, x1, y1 = map(int, sys.argv[3:7])
W, H, ca, ra = a; _, _, cb, rb = b
for dy in (-1, 0, 1):
    for dx in (-1, 0, 1):
        n = 0; worst = 0; big = 0
        for y in range(y0, y1 + 1):
            for x in range(x0, x1 + 1):
                xs, ys = x + dx, y + dy
                if not (0 <= xs < W and 0 <= ys < H):
                    continue
                pa = ra[y][x * ca:x * ca + 3]; pb = rb[ys][xs * cb:xs * cb + 3]
                if pa != pb:
                    n += 1; d = max(abs(p - q) for p, q in zip(pa, pb)); worst = max(worst, d); big += d > 8
        print(f"shift pic by ({dx},{dy}): {n} differ, {big} by more than 8, worst {worst}", flush=True)