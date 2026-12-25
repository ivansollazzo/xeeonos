#!/usr/bin/env python3
"""Draws the XeeonOS system sounds (README.md) from the notes below.

    ./generate.py OUTPUT_DIR      needs Python, numpy and ffmpeg (libvorbis)

The results are kept in xeeonos/stereo: the image build only copies them, so
what is installed is exactly what was listened to and measured.
"""
import os
import re
import subprocess
import sys

import numpy as np

SR = 48000
SEMITONE = {'C': -9, 'D': -7, 'E': -5, 'F': -4, 'G': -2, 'A': 0, 'B': 2}

# event: (loudness in LUFS, ring, [(start in seconds, note, strength), ...])
# Up for "yes", down for "no"; plugging in and out are mirror images. What is
# wrong does not simply go down, or it would sound like something unplugged.
SOUNDS = {
    'message-new-instant': (-18, 1.2, [(0, 'A4', .75), (.11, 'D5', 1)]),
    'bell': (-19, .7, [(0, 'D4', 1)]),
    'audio-volume-change': (-24, .35, [(0, 'A4', 1)]),
    'device-added': (-18, 1.1, [(0, 'D4', .75), (.11, 'A4', 1)]),
    'device-removed': (-18, 1, [(0, 'A4', .75), (.11, 'D4', 1)]),
    'complete': (-18, 1.5, [(0, 'D3', .4), (0, 'D4', .7), (.12, 'A4', .8), (.24, 'D5', 1)]),
    'power-plug': (-18, 1.2, [(0, 'A3', .75), (.12, 'E4', 1)]),
    'power-unplug': (-18, 1, [(0, 'E4', .75), (.12, 'A3', 1)]),
    'battery-low': (-17, 1.1, [(0, 'F4', .8), (.16, 'C4', 1)]),
    'battery-caution': (-18, .9, [(0, 'F4', .8), (.13, 'C4', 1), (.46, 'F4', .8), (.59, 'C4', 1)]),
    'dialog-information': (-18, 1, [(0, 'F#4', .75), (.10, 'B4', 1)]),
    'dialog-warning': (-18, .8, [(0, 'F#4', .85), (.15, 'F#4', 1)]),
    'dialog-error': (-17, .8, [(0, 'G#3', .9), (0, 'D4', .7), (.13, 'G#3', 1), (.13, 'D4', .8)]),
}


def hz(note):
    """Everything sounds a minor third higher than written: clear on small speakers."""
    n = SEMITONE[note[0]] + note.count('#') + 12 * (int(note[-1]) - 4)
    return 440 * 2 ** ((n + 3) / 12)


def clock(seconds):
    return np.arange(int(SR * seconds)) / SR


def soft_start(t, seconds):
    return np.sin(np.clip(t / seconds, 0, 1) * np.pi / 2) ** 2


def shape(X, f, lo=None, hi=None):
    """Second-order Butterworth filters, causal: nothing rings before the start."""
    if lo:
        s = 1j * f / lo
        X = X * s ** 2 / (s ** 2 + np.sqrt(2) * s + 1)
    if hi:
        s = 1j * f / hi
        X = X / (s ** 2 + np.sqrt(2) * s + 1)
    return X


def band(x, lo=None, hi=None):
    n = len(x) + SR // 4  # padding: no wrap-around from the end to the start
    return np.fft.irfft(shape(np.fft.rfft(x, n), np.fft.rfftfreq(n, 1 / SR), lo, hi), n)[:len(x)]


def room(seconds=0.75):
    """Small bright room: early reflections, then a tail whose highs die first."""
    rng = np.random.default_rng(26)
    t = np.arange(int(SR * seconds)) / SR
    ir = np.zeros((2, len(t)))
    for ch in range(2):
        for lo, hi, rt in ((250, 900, 0.60), (900, 3000, 0.50), (3000, 7500, 0.28)):
            ir[ch] += band(rng.standard_normal(len(t)), lo, hi) * 10 ** (-3 * t / rt)
        ir[ch] *= 1 - np.exp(-t / 0.02)
        ir[ch] /= np.sqrt((ir[ch] ** 2).sum())
        for ms in rng.uniform(7, 32, 5):
            ir[ch, int(ms * SR / 1000)] += rng.choice((-1, 1)) * 0.22
    return ir


ROOM = np.array([band(channel, None, 2600) for channel in room(.6)])


def tone(note, strength=1, ring=1):
    """A round, almost pure note that starts in 6 ms and fades quickly."""
    f = hz(note)
    fade = .078 * ring ** .6 * (440 / f) ** .25
    t = clock(8 * fade)
    x = sum(level * np.sin(2 * np.pi * f * ratio * t) * np.exp(-t / (fade * last))
            for ratio, level, last in ((1, 1, 1), (2, .014, .5), (.5, .05, .8)))
    x = strength * x * soft_start(t, .006)
    return np.array([x, x])


def click(seconds, lo, hi, fade, seed):
    t = clock(seconds)
    x = np.random.default_rng(seed).standard_normal((2, len(t))) * soft_start(t, .002) * np.exp(-t / fade)
    x = np.array([band(channel, lo, hi) for channel in x * .4 + x.mean(axis=0)])
    return x / np.abs(x).max()


def mix(events, wet=.065):
    """events: (seconds, stereo sound, pan -1..1). wet: how much of the room."""
    n = max(int(at * SR) + x.shape[1] for at, x, _ in events)
    dry = np.zeros((2, n))
    for at, x, pan in events:
        i, a = int(at * SR), (pan + 1) * np.pi / 4
        dry[:, i:i + x.shape[1]] += x * np.sqrt(2) * np.array([[np.cos(a)], [np.sin(a)]])
    dry = np.tanh(.5 * dry) / .5  # tames the peaks
    size = n + ROOM.shape[1]
    D, R = np.fft.rfft(dry, size), np.fft.rfft(ROOM, size)
    return np.fft.irfft(shape(D * (1 + wet * R), np.fft.rfftfreq(size, 1 / SR), 110, 5000), size)


def pan(note):
    """Low notes a little to the left, high ones to the right."""
    return .6 * max(-.35, min(.35, (hz(note) - 390) / 500))


def shutter():
    """Screenshot: two rounded clicks, the second with a short note on top."""
    return mix([(at, x * .13, side) for at, x, side in (
        (0, .5 * click(.06, 350, 2600, .006, 1), -.06), (.08, .8 * click(.09, 250, 1900, .011, 2), .06),
        (.08, tone('A4', .2, .4), 0))], .04)


def trim(x):
    """Cut where the sound falls 55 dB below its peak, with a smooth end."""
    level = np.abs(x).max(axis=0)
    end = np.nonzero(level > level.max() * 10 ** (-55 / 20))[0][-1] + 1
    x = x[:, :end].copy()
    n = min(end // 3, int(.12 * SR))
    x[:, -n:] *= np.cos(np.linspace(0, np.pi / 2, n)) ** 2
    return x


def ffmpeg(args, x):
    return subprocess.run(['ffmpeg', '-hide_banner', '-nostats', '-f', 'f32le', '-ar', str(SR), '-ac', '2', '-i', '-',
                           *args], input=x.T.astype('<f4').tobytes(), capture_output=True, check=True)


def loudness(x):
    """The loudest moment (EBU R128, momentary), in LUFS."""
    log = ffmpeg(['-af', 'ebur128', '-f', 'null', '-'], np.pad(x, ((0, 0), (SR // 2, SR // 2)))).stderr.decode()
    return max(float(m) for m in re.findall(r' M:\s*(-?[\d.]+)', log))


def write(path, x, target):
    x = trim(x)
    x *= 10 ** ((target - loudness(x)) / 20)
    peak = 20 * np.log10(np.abs(x).max())
    if peak > -1.5:
        sys.exit(f'{path}: peak {peak:.1f} dB, lower its loudness')
    ffmpeg(['-c:a', 'libvorbis', '-q:a', '7', '-map_metadata', '-1', '-y', path], x)


if __name__ == '__main__':
    out = sys.argv[1]
    os.makedirs(out, exist_ok=True)
    for event, (target, ring, notes) in SOUNDS.items():
        x = mix([(at, .13 * tone(note, strength, ring), pan(note)) for at, note, strength in notes])
        write(os.path.join(out, event + '.oga'), x, target)
    write(os.path.join(out, 'screen-capture.oga'), shutter(), -24)
