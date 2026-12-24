#!/usr/bin/env python3
"""The XeeonOS wallpaper "Colline" (hills): five layers of glass over a night
sky with coloured glows, so the glass shows the colours behind it blurred.
Dark theme: vivid ice blue and cyan on a night sky. Light theme: the same
hills in a lighter ice blue.

Usage: hills.py light|dark OUT.png [WIDTH HEIGHT]   (default 3840x2160)
Run by desktop/build.sh; needs python-numpy and python-pillow."""
import sys
import numpy as np
from PIL import Image, ImageFilter

theme, out = sys.argv[1], sys.argv[2]
W, H = (int(sys.argv[3]), int(sys.argv[4])) if len(sys.argv) > 4 else (3840, 2160)
dark = theme == 'dark'
S = W / 1920.0                        # sizes below are given for 1920 px
a = W / H
yy, xx = np.mgrid[0:H, 0:W].astype(np.float32)
v = yy / H                            # 0 at the top, 1 at the bottom
X = xx / W * a                        # 0..a, so circles stay round

if dark:   # night: vivid ice blue and cyan
    SKY = ['#010a1f', '#06348f', '#0a76c8']                   # top, middle, horizon
    GLOWS = [(.25, .50, .32, '#22e1ff'), (.65, .45, .28, '#2d7bff'), (.90, .58, .30, '#5ab8ff')]
    TINT, RIM, LOW = '#1f7bff', '#e2f7ff', '#03204f'
else:      # day: halfway between the night and a pale bright ice
    SKY = ['#18447a', '#3a75c0', '#68b0e4']
    GLOWS = [(.25, .50, .32, '#58eaff'), (.65, .45, .28, '#5e9aff'), (.90, .58, .30, '#87cdff')]
    TINT, RIM, LOW = '#3c92ff', '#f0fbff', '#204e8a'


def colour(h):
    h = h.lstrip('#')
    return np.array([int(h[i:i + 2], 16) for i in (0, 2, 4)], np.float32)


def blur(img, radius):
    """Gaussian blur done at quarter size (the glass needs only a soft picture)."""
    im = Image.fromarray(np.clip(img, 0, 255).astype(np.uint8))
    small = im.resize((W // 4, H // 4), Image.BILINEAR).filter(ImageFilter.GaussianBlur(max(radius * S / 4, .5)))
    return np.asarray(small.resize((W, H), Image.BICUBIC)).astype(np.float32)


# Sky: gradient plus three coloured glows near the horizon.
t = v[..., None]
s0, s1, s2 = (colour(c) for c in SKY)
img = np.where(t < .5, s0 * (1 - t * 2) + s1 * t * 2, s1 * (1 - (t - .5) * 2) + s2 * (t - .5) * 2)
for gx, gy, r, c in GLOWS:
    d = np.hypot(X - gx * a, (v - gy) * 1.4) / r
    g = np.exp(-d * d * 1.6)[..., None] * (.9 if dark else .8)
    img = img + (colour(c) - img) * g

# Radial light around the middle of the horizon, darker toward the corners,
# and a sky that darkens toward the top so it meets the top bar's veil
# (dark veil + white text, docs/desktop.md) without a visible band.
rad = np.hypot((X - a * .5) / a * 1.2, v - .55)
img = img * (1 - (.35 if dark else .30) * np.clip((rad - .25) / .5, 0, 1) ** 1.3)[..., None]
top = np.clip(1 - v / .32, 0, 1) ** 1.6
img = img * (1 - (.25 if dark else .45) * top)[..., None]

# The moon, behind the glass.
d = np.hypot(X - .78 * a, v - .22)
img = img + (255 * (.92 if dark else 1.0) - img) * np.clip((.035 - d) * H / 2, 0, 1)[..., None]
img = img + (colour('#dfe9ff') - img) * (np.exp(-(d / .105) ** 2) * .45)[..., None]

tint, low = colour(TINT), colour(LOW)
rim = colour(RIM) if dark else np.full(3, 255, np.float32)

# Five glass hills, far to near.
for i in range(5):
    depth = i / 4
    ridge = (.50 + i * .11) - .07 * np.sin(X * (1.6 + .3 * i) + i * 1.7) - .035 * np.sin(X * (4.1 + i) + i)
    edge = (v - ridge) * H                                    # pixels below the ridge
    inside = np.clip(edge / (1.2 * S), 0, 1)[..., None]
    # the colours behind, blurred, with a light frost; darker toward the bottom
    glass = blur(img, 30 + 20 * depth) * .70 + tint * .12 + 255 * (.06 if dark else .08)
    down = np.clip(edge / (H * .35), 0, 1)[..., None]
    glass = glass * (1 - .35 * down * depth) + low * .35 * down * depth
    glass = glass + np.exp(-np.maximum(edge, 0) / (H * .05))[..., None] * (40 if dark else 30)
    img = img * (1 - inside) + glass * inside
    # bright rim, with a hint of dispersion: warm just above, cool just below
    line = np.exp(-np.abs(edge - 1.5 * S) / (1.2 * S))[..., None]
    warm = np.exp(-np.abs(edge + 1.2 * S) / (1.0 * S))[..., None]
    cool = np.exp(-np.abs(edge - 4.0 * S) / (1.5 * S))[..., None]
    k = .6 if dark else .45
    img = img + (rim - img) * line * .8
    img = img + np.array([40, 10, -10], np.float32) * warm * k + np.array([-15, 15, 45], np.float32) * cool * k

# Fine grain, so the gradients do not band.
img = img + np.random.default_rng(9).normal(0, 1.4, (H, W, 1)).astype(np.float32)
Image.fromarray(np.clip(img, 0, 255).astype(np.uint8)).save(out)
