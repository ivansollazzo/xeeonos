#!/usr/bin/env python3
"""Check a screenshot (PPM, from QEMU's screendump) of the boot screen.

  check-screen.py <file> logo    black background, the logo in the middle
                                 and nothing anywhere else (no text)
  check-screen.py <file> black   nothing but black
"""
import sys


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


def main():
    path, want = sys.argv[1], sys.argv[2]
    width, height, pixels = read_ppm(path)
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
