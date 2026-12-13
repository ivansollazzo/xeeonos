#!/usr/bin/env python3
"""Check a screenshot (PPM, from QEMU's screendump) of the boot screen.

  check-screen.py <file> logo      black background, the logo in the middle
                                   and nothing anywhere else (no text)
  check-screen.py <file> black     nothing but black
  check-screen.py <file> bar-full  the progress bar is full
  check-screen.py <file> password  the password field, no text under it
  check-screen.py <file> wrong     red text under the field (wrong password)
  check-screen.py <file> caps      grey text under the field (Caps Lock)
  check-screen.py <file> gdm-logo  the login screen: a logo 20-44 pixels high
                                   in the bottom fifth (GDM, scale 1)
  check-screen.py <file> window    a light window over most of the screen
                                   (XeeonOS Assistant), not a text console;
                                   also saved as <file>.png to look at
  check-screen.py <file> show      no check: saved as <file>.png and printed
                                   (half size, PNG in base64, lines starting
                                   "PNG64 <file> ") to look at from the log
  check-screen.py <file> show-full the same at full size

The places follow xeeonos.script: sizes in units of screen height / 1080.
"""
import struct
import sys
import zlib


def read_ppm(path):
    data = open(path, "rb").read()
    # Header: "P6", width, height, maximum value, then the RGB bytes.
    fields, pos = [], 0
    while len(fields) < 4:
        while data[pos : pos + 1].isspace():
            pos += 1
        if data[pos : pos + 1] == b"#":
            pos = data.index(b"\n", pos)
            continue
        end = pos
        while not data[end : end + 1].isspace():
            end += 1
        fields.append(data[pos:end])
        pos = end
    if fields[0] != b"P6":
        sys.exit(f"{path}: not a PPM (P6) image")
    width, height = int(fields[1]), int(fields[2])
    return width, height, data[pos + 1 :]


def pixel(pixels, width, x, y):
    i = 3 * (y * width + x)
    return pixels[i], pixels[i + 1], pixels[i + 2]


def check_dialog(path, want, width, height, pixels, u):
    # The field: from height/2 + 30u, 40u high, with a lighter border.
    field_top, field_bottom = int(height / 2 + 30 * u), int(height / 2 + 70 * u)
    border = 0
    for y in range(field_top, field_bottom + 1):
        for x in range(width):
            r, g, b = pixel(pixels, width, x, y)
            if r + g + b > 150:
                border += 1
    # The text under the field: from height/2 + 86u, about 20u high.
    red = grey = 0
    for y in range(int(height / 2 + 78 * u), int(height / 2 + 120 * u)):
        for x in range(width):
            r, g, b = pixel(pixels, width, x, y)
            if r > 150 and g < 150 and b < 150:
                red += 1
            elif r + g + b > 200 and max(r, g, b) - min(r, g, b) < 30:
                grey += 1
    print(f"{path}: field pixels {border}, text under it: {red} red, {grey} grey")
    if border < 100:
        sys.exit("FAIL: no password field")
    if want == "password" and red + grey > 10:
        sys.exit("FAIL: text under the password field")
    if want == "wrong" and red < 50:
        sys.exit("FAIL: no red text (wrong password) under the field")
    if want == "caps" and (grey < 50 or red > 10):
        sys.exit("FAIL: no grey text alone (Caps Lock) under the field")
    print("PASS")


def check_bar(path, width, height, pixels, u):
    # The bar: 190u wide, centred, at height/2 + 44u; filled part bright.
    bar_w = int(190 * u)
    widest = 0
    for y in range(int(height / 2 + 40 * u), int(height / 2 + 52 * u)):
        lit = sum(1 for x in range(width) if sum(pixel(pixels, width, x, y)) > 450)
        widest = max(widest, lit)
    print(f"{path}: progress bar {widest} of {bar_w} pixels filled")
    if widest < bar_w * 0.97:
        sys.exit("FAIL: the progress bar is not full")
    print("PASS")


def check_gdm_logo(path, width, height, pixels):
    # Bright pixels in the bottom fifth, grouped into blocks separated by at
    # least 40 empty columns: the logo is the block in the middle (other
    # things may be lit at the sides, e.g. buttons in the corners).
    lit = {}
    for y in range(int(height * 0.8), height):
        for x in range(width):
            if sum(pixel(pixels, width, x, y)) > 600:
                lit.setdefault(x, []).append(y)
    if not lit:
        sys.exit(f"{path}: FAIL: no logo at the bottom of the login screen")
    blocks, columns = [], sorted(lit)
    for x in columns:
        if blocks and x - blocks[-1][-1] <= 40:
            blocks[-1].append(x)
        else:
            blocks.append([x])
    for b in blocks:
        ys = [y for x in b for y in lit[x]]
        print(f"{path}: lit block x {b[0]}-{b[-1]}, y {min(ys)}-{max(ys)}")
    middle = width / 2
    logo = min(blocks, key=lambda b: 0 if b[0] <= middle <= b[-1] else min(abs(b[0] - middle), abs(b[-1] - middle)))
    ys = [y for x in logo for y in lit[x]]
    logo_w, logo_h = logo[-1] - logo[0] + 1, max(ys) - min(ys) + 1
    print(f"{path}: logo {logo_w}x{logo_h} pixels")
    if not 20 <= logo_h <= 44 or logo_w > width * 0.3:
        sys.exit("FAIL: the logo is not about 32 pixels high")
    print("PASS")


def write_png(path, width, height, pixels):
    def chunk(kind, data):
        body = kind + data
        return struct.pack(">I", len(data)) + body + struct.pack(">I", zlib.crc32(body))

    rows = b"".join(
        b"\0" + pixels[y * width * 3 : (y + 1) * width * 3] for y in range(height)
    )
    with open(path, "wb") as f:
        f.write(b"\x89PNG\r\n\x1a\n")
        f.write(chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)))
        f.write(chunk(b"IDAT", zlib.compress(rows, 9)))
        f.write(chunk(b"IEND", b""))


def window(path, width, height, pixels):
    write_png(path + ".png", width, height, pixels)
    light = total = 0
    for y in range(0, height, 4):
        row = y * width * 3
        for x in range(0, width, 4):
            r, g, b = pixels[row + 3 * x : row + 3 * x + 3]
            total += 1
            if r + g + b > 600:
                light += 1
    share = light / total
    print(f"{path}: {width}x{height}, light pixels: {share:.0%}")
    if share < 0.5:
        sys.exit("FAIL: no window on the screen (a text console?)")
    print("PASS")


def show(path, width, height, pixels, full=False):
    import base64
    import os
    import tempfile

    if full:
        w, h, small = width, height, pixels
    else:
        # Half size: the mean of every 2x2 square.
        w, h = width // 2, height // 2
        small = bytearray(3 * w * h)
    for y in range(0 if full else h):
        a, b = 2 * y * width * 3, (2 * y + 1) * width * 3
        for x in range(w):
            for c in range(3):
                i = 6 * x + c
                small[3 * (y * w + x) + c] = (
                    pixels[a + i] + pixels[a + i + 3] + pixels[b + i] + pixels[b + i + 3]
                ) // 4
    fd, tmp = tempfile.mkstemp(suffix=".png")
    os.close(fd)
    write_png(tmp, w, h, bytes(small))
    data = base64.b64encode(open(tmp, "rb").read()).decode()
    os.unlink(tmp)
    name = os.path.basename(path)
    for i in range(0, len(data), 4000):
        print(f"PNG64 {name} {data[i:i + 4000]}")
    print(f"{path}: {width}x{height}, printed at {w}x{h}")


def main():
    path, want = sys.argv[1], sys.argv[2]
    width, height, pixels = read_ppm(path)
    u = max(height / 1080, 0.6)
    if want != "window":
        write_png(path + ".png", width, height, pixels)
    if want == "gdm-logo":
        return check_gdm_logo(path, width, height, pixels)
    if want == "bar-full":
        return check_bar(path, width, height, pixels, u)
    if want in ("password", "wrong", "caps"):
        return check_dialog(path, want, width, height, pixels, u)
    if want == "window":
        return window(path, width, height, pixels)
    if want in ("show", "show-full"):
        return show(path, width, height, pixels, full=want == "show-full")
    # Lit pixels (anything clearly brighter than black), and where they are.
    inside = outside = 0
    x0, x1 = width * 0.25, width * 0.75
    y0, y1 = height * 0.35, height * 0.65
    for y in range(height):
        row = y * width * 3
        for x in range(0, width, 2):
            r, g, b = pixels[row + 3 * x : row + 3 * x + 3]
            if r + g + b > 120:
                if x0 <= x <= x1 and y0 <= y <= y1:
                    inside += 1
                else:
                    outside += 1
    print(f"{path}: {width}x{height}, lit pixels: {inside} in the middle, {outside} elsewhere")
    if want == "black" and inside + outside:
        sys.exit("FAIL: the screen is not black")
    if want == "logo":
        if inside < 200:
            sys.exit("FAIL: no logo in the middle of the screen")
        if outside:
            sys.exit("FAIL: something else is drawn on the screen (text?)")
    print("PASS")


main()
