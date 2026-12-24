#!/usr/bin/env python3
"""Check a screenshot (PPM, from QEMU's screendump) of the boot screen.

  check-screen.py <file> logo      black background, the logo in the middle
                                   and nothing anywhere else (no text)
  check-screen.py <file> black     nothing but black
  check-screen.py <file> bar-full  the progress bar is full
  check-screen.py <file> password  the password field, no text under it
  check-screen.py <file> wrong     red text under the field (wrong password)
  check-screen.py <file> caps      grey text under the field (Caps Lock)
  check-screen.py <file> slow-boot the logo, and text under the bar (a step
                                   that takes long)
  check-screen.py <file> slow-shutdown
                                   no logo, text in the middle (a shutdown
                                   step that takes long)
  check-screen.py <file> text      a text console (the log shown with Esc);
                                   also printed (PNG64) to look at
  check-screen.py <file> gdm-logo  the login screen: a logo 20-44 pixels high
                                   in the bottom fifth (GDM, scale 1)
  check-screen.py <file> window    a light window in the middle of the screen
                                   (XeeonOS Assistant), not a text console;
                                   also saved as <file>.png to look at
  check-screen.py <file> show      no check: saved as <file>.png and printed
                                   (half size, PNG in base64, lines starting
                                   "PNG64 <file> ") to look at from the log
  check-screen.py <file> show-full the same at full size
  check-screen.py <file> corners <x>,<y> <w>x<h> radius <r> stage <W>x<H> ...
                                   a menu at that place of the stage
                                   (logical pixels, from XeeonOS Shell's
                                   journal): its four corners are round,
                                   with no squarer shadow around them; the
                                   corners are printed zoomed (PNG64)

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


def lit_rows(width, pixels, top, bottom):
    count = 0
    for y in range(max(int(top), 0), int(bottom)):
        row = y * width * 3
        for x in range(0, width, 2):
            if sum(pixels[row + 3 * x : row + 3 * x + 3]) > 200:
                count += 1
    return count


def check_slow(path, want, width, height, pixels, u):
    # xeeonos.script: the logo 48u high just above the middle; the slow
    # text two lines from height/2 + 82u (boot) or height/2 (shutdown).
    logo = lit_rows(width, pixels, height / 2 - 46 * u, height / 2 - 20 * u)
    if want == "slow-boot":
        text = lit_rows(width, pixels, height / 2 + 68 * u, height / 2 + 122 * u)
    else:
        text = lit_rows(width, pixels, height / 2 - 14 * u, height / 2 + 40 * u)
    print(f"{path}: logo pixels {logo}, text pixels {text}")
    if text < 100:
        sys.exit("FAIL: no text about the slow step")
    if want == "slow-boot" and logo < 100:
        sys.exit("FAIL: no logo")
    if want == "slow-shutdown" and logo > 0:
        sys.exit("FAIL: something above the text (the logo?) at shutdown")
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
    # The middle half of the screen: the installer and Recovery are a
    # window over a dark wallpaper, the setup fills the screen.
    light = total = 0
    for y in range(height // 4, height * 3 // 4, 4):
        row = y * width * 3
        for x in range(width // 4, width * 3 // 4, 4):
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


def lum(pixels, width, height, x, y):
    """Mean brightness of the 3x3 square around (x, y)."""
    total = n = 0
    for yy in range(y - 1, y + 2):
        for xx in range(x - 1, x + 2):
            if 0 <= xx < width and 0 <= yy < height:
                r, g, b = pixel(pixels, width, xx, yy)
                total += (r + g + b) / 3
                n += 1
    return total / n if n else None


def corners(path, width, height, pixels, args):
    import base64
    import os
    import tempfile

    sx, sy = (float(v) for v in args[0].split(","))
    w, h = (float(v) for v in args[1].split("x"))
    r = float(args[args.index("radius") + 1])
    stage_w = float(args[args.index("stage") + 1].split("x")[0])
    k = width / stage_w  # screen pixels per stage pixel (the scale)
    x0, y0, x1, y1 = sx * k, sy * k, (sx + w) * k, (sy + h) * k
    rk = r * k
    name = os.path.basename(path)
    print(f"CORNERS {name}: menu {x1 - x0:.0f}x{y1 - y0:.0f}+{x0:.0f}+{y0:.0f}, "
          f"radius {rk:.1f} screen pixels (scale {k:.2f})")
    failed = checked = 0
    # Each corner: its point on the box, and the way out of the menu.
    side = int(min(rk * 1.6, 120))
    tiles = []
    for label, cx, cy, dx, dy in (("top-left", x0, y0, -1, -1), ("top-right", x1, y0, 1, -1),
                                  ("bottom-left", x0, y1, -1, 1), ("bottom-right", x1, y1, 1, 1)):
        # The box's corner (1.5 pixels inside it): with round corners it
        # is 0.41 radius outside the menu, where no shadow reaches; the
        # same as a point further out. Inside: the menu itself.
        px, py = int(cx - dx * 1.5), int(cy - dy * 1.5)
        ox, oy = int(cx + dx * 8), int(cy + dy * 8)
        ix, iy = int(cx - dx * rk), int(cy - dy * rk)
        tx = int(cx - side * 0.75) if dx > 0 else int(cx - side * 0.25)
        ty = int(cy - side * 0.75) if dy > 0 else int(cy - side * 0.25)
        tiles.append((tx, ty))
        if not (0 <= ox < width and 0 <= oy < height and rk >= 6):
            print(f"CORNERS {name} {label}: at the screen's edge, not checked")
            continue
        corner, outside, inside = (lum(pixels, width, height, x, y)
                                   for x, y in ((px, py), (ox, oy), (ix, iy)))
        # What is outside must be the same all around the corner (not the
        # top bar on one side and a window on the other): next to both
        # edges, near the corner, and out on the diagonal.
        around = [lum(pixels, width, height, x, y) for x, y in (
            (int(cx + dx * 4), int(cy - dy * rk * 0.6)),
            (int(cx - dx * rk * 0.6), int(cy + dy * 4)),
            (int(cx + dx * 4), int(cy + dy * 4)), (ox, oy))]
        if None in around or max(around) - min(around) > 30:
            print(f"CORNERS {name} {label}: not the same all around the corner "
                  f"({', '.join('-' if v is None else f'{v:.0f}' for v in around)}), not checked")
            continue
        contrast = outside - inside
        if abs(contrast) < 40:
            print(f"CORNERS {name} {label}: too little contrast "
                  f"(outside {outside:.0f}, menu {inside:.0f}), not checked")
            continue
        checked += 1
        share = (corner - inside) / contrast  # 1: like outside, 0: like the menu
        ok = share >= 0.85
        failed += not ok
        print(f"CORNERS {name} {label}: corner {corner:.0f}, outside {outside:.0f}, "
              f"menu {inside:.0f}: {share:.0%} of the way to outside {'ok' if ok else 'SQUARE'}")
    # The four corners side by side, zoomed 4 times, for the log.
    zoom = 4
    tw = side * zoom
    out = bytearray(b"\xff" * (3 * (4 * tw + 3 * 8) * tw))
    ow = 4 * tw + 3 * 8
    for i, (tx, ty) in enumerate(tiles):
        for y in range(tw):
            for x in range(tw):
                X, Y = tx + x // zoom, ty + y // zoom
                c = pixel(pixels, width, X, Y) if 0 <= X < width and 0 <= Y < height else (255, 0, 255)
                j = 3 * (y * ow + i * (tw + 8) + x)
                out[j:j + 3] = bytes(c)
    fd, tmp = tempfile.mkstemp(suffix=".png")
    os.close(fd)
    write_png(tmp, ow, tw, bytes(out))
    data = base64.b64encode(open(tmp, "rb").read()).decode()
    os.unlink(tmp)
    for i in range(0, len(data), 4000):
        print(f"PNG64 {name}-corners {data[i:i + 4000]}")
    if failed:
        sys.exit(f"FAIL: {failed} square corner(s) in {name}")
    print(f"CORNERS {name}: PASS ({checked} corners checked)")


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
    if want in ("slow-boot", "slow-shutdown"):
        return check_slow(path, want, width, height, pixels, u)
    if want == "text":
        show(path, width, height, pixels)
        lit = lit_rows(width, pixels, 0, height)
        print(f"{path}: {lit} lit pixels")
        if lit < 2000:
            sys.exit("FAIL: no text on the screen")
        print("PASS")
        return
    if want == "corners":
        return corners(path, width, height, pixels, sys.argv[3:])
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
