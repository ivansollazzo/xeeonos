#!/usr/bin/env python3
"""The XeeonOS login screen background: the colours of "Colline" (hills.py)
reduced to a deep blue sky with one soft glow behind the user list.

Usage: login.py OUT.png [W H]    (default 1920x1080; needs numpy + Pillow)

Also the backdrop of the installer and Recovery windows (XeeonOS Assistant).
"""
import sys
import numpy as np
from PIL import Image

out = sys.argv[1]
W, H = (int(sys.argv[2]), int(sys.argv[3])) if len(sys.argv) > 3 else (1920, 1080)


def colour(h):
    return np.array([int(h[i:i + 2], 16) for i in (1, 3, 5)], np.float32)


yy, xx = np.mgrid[0:H, 0:W].astype(np.float32)
v = yy / H
a = W / H
X = xx / W * a

# Sky: night blue at the top, deep ice blue at the bottom.
top, mid, low = colour('#010a1f'), colour('#03214f'), colour('#04376e')
t = np.clip(v / .5, 0, 1)[..., None]
u = np.clip((v - .5) / .5, 0, 1)[..., None]
img = np.where(v[..., None] < .5, top + (mid - top) * t, mid + (low - mid) * u)

# One soft glow where the user list stands.
d = np.hypot(X - .5 * a, (v - .45) * 1.8) / .55
img = img + (colour('#1a8fe0') - img) * (np.exp(-d * d * 1.6) * .4)[..., None]

# Darker toward the top, so it meets the top bar without a band.
img = img * (1 - .2 * np.clip(1 - v / .4, 0, 1) ** 1.6)[..., None]
img = img * .9

# Fine grain, so the gradient does not band.
img = img + np.random.default_rng(9).normal(0, 1.2, (H, W, 1)).astype(np.float32)
Image.fromarray(np.clip(img, 0, 255).astype(np.uint8)).save(out)
