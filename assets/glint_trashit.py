"""TRASHIT in brushed obsidian steel with a diagonal cyan glint sweep.

Compatible with arberMi/glint: copy or symlink to ~/.local/share/glint/scenes/trashit.py
and run `glint show trashit`.
"""
import math

from engine import GLYPH_FOR_MASK, NOISE, Mask, mix, smooth, two_tone

ABOUT = "TRASHIT in obsidian steel with a cyan light sweep"
RECORD = (6, 1)

LETTERS = [
    (74, [(0, 0), (74, 0), (74, 22), (48, 22), (48, 100), (26, 100), (26, 22), (0, 22)], []),
    (
        74,
        [
            (0, 0), (56, 0), (72, 16), (72, 42), (56, 56),
            (74, 100), (50, 100), (34, 60), (22, 60), (22, 100), (0, 100),
        ],
        [[(22, 20), (46, 20), (50, 24), (50, 36), (46, 40), (22, 40)]],
    ),
    (
        76,
        [
            (24, 0), (52, 0), (76, 100), (53, 100),
            (47, 74), (29, 74), (23, 100), (0, 100),
        ],
        [[(38, 18), (49, 57), (27, 57)]],
    ),
    (
        72,
        [
            (16, 0), (70, 0), (70, 20), (25, 20), (22, 23), (22, 37), (25, 40),
            (56, 40), (72, 56), (72, 84), (56, 100), (0, 100), (0, 80),
            (47, 80), (50, 77), (50, 63), (47, 60), (16, 60), (0, 44), (0, 16),
        ],
        [],
    ),
    (
        72,
        [
            (0, 0), (22, 0), (22, 39), (50, 39), (50, 0), (72, 0),
            (72, 100), (50, 100), (50, 61), (22, 61), (22, 100), (0, 100),
        ],
        [],
    ),
    (22, [(0, 0), (22, 0), (22, 100), (0, 100)], []),
    (74, [(0, 0), (74, 0), (74, 22), (48, 22), (48, 100), (26, 100), (26, 22), (0, 22)], []),
]

GAP, DEPTH, BEVEL = 22, 10, 6
WIDE = sum(w for w, _, _ in LETTERS) + GAP * (len(LETTERS) - 1) + DEPTH
STEEL = [(16, 19, 26), (58, 68, 84), (154, 168, 188), (238, 244, 250)]
GLINT = [(14, 58, 72), (34, 146, 170), (84, 206, 228), (220, 250, 255)]
BG_CENTER, BG_EDGE = (18, 20, 26), (9, 10, 14)
SHADES = 64
TAGLINE = "safe disk bloat triage for Linux package managers"
SWEEP = 4.0


def ramp(stops):
    out = []
    for i in range(SHADES):
        k = i / (SHADES - 1) * (len(stops) - 1)
        n = min(len(stops) - 2, int(k))
        out.append(mix(stops[n], stops[n + 1], k - n))
    return out


class Scene:
    def __init__(self, w, h):
        self.w, self.h = w, h
        self.unit = min(w * 2 * 0.92 / WIDE, h * 4 * 0.68 / (100 + DEPTH))
        self.left = (w * 2 - WIDE * self.unit) / 2
        self.top = (h * 4 - (100 + DEPTH) * self.unit) * 0.45
        self.steel = ramp(STEEL)
        self.glint = ramp(GLINT)
        self.build_geometry()
        self.build_planes()

    def build_geometry(self):
        sw, sh, u = self.w * 2, self.h * 4, self.unit
        mask = Mask(self.w, self.h)
        x = self.left
        for idx, (lw, outer, holes) in enumerate(LETTERS, 1):
            mask.polygon([(x + px * u, self.top + py * u) for px, py in outer], idx)
            for hole in holes:
                mask.polygon([(x + px * u, self.top + py * u) for px, py in hole], 0)
            x += (lw + GAP) * u
        face = mask.data
        far = [0.0 if not v else 99.0 for v in face]
        for order, near in (
            (range(sw * sh), ((-1, 0, 1), (0, -1, 1), (-1, -1, 1.41), (1, -1, 1.41))),
            (range(sw * sh - 1, -1, -1), ((1, 0, 1), (0, 1, 1), (1, 1, 1.41), (-1, 1, 1.41))),
        ):
            for i in order:
                if face[i]:
                    y, x_ = divmod(i, sw)
                    for dx, dy, cost in near:
                        inside = 0 <= x_ + dx < sw and 0 <= y + dy < sh
                        d = (far[i + dy * sw + dx] if inside else 0) + cost
                        if d < far[i]:
                            far[i] = d
        self.owner = [0] * (sw * sh)
        self.light = [0.0] * (sw * sh)
        bevel, depth = max(1.4, BEVEL * u), max(1, round(DEPTH * u))
        for i in range(sw * sh):
            y, x_ = divmod(i, sw)
            if face[i]:
                self.owner[i] = face[i]
                d = far[i]
                down = (y - self.top) / (100 * u)
                if d <= bevel + 0.5:
                    gx = (far[i + 1] if x_ + 1 < sw else 0) - (far[i - 1] if x_ else 0)
                    gy = (far[i + sw] if y + 1 < sh else 0) - (far[i - sw] if y else 0)
                    lng = math.hypot(gx, gy) or 1
                    level = 0.56 + 0.42 * (gx * 0.55 + gy * 0.83) / lng
                else:
                    level = (
                        0.80 - 0.34 * smooth(down / 0.5)
                        if down < 0.5
                        else 0.36 + 0.42 * smooth((down - 0.5) / 0.5)
                    )
                    level += 0.04 * (NOISE[(y * 57) % 4096] - 0.5)
                self.light[i] = max(0.0, min(1.0, level))
                continue
            for s in range(1, depth + 1):
                if x_ >= s and y >= s and face[i - s * sw - s]:
                    j = i - s * sw - s
                    self.owner[i] = face[j]
                    below = y - s + 1 < sh and not face[j + sw]
                    self.light[i] = (0.14 if below else 0.28) * (1.15 - 0.55 * s / depth) + (0.10 if s == 1 else 0)
                    break

    def build_planes(self):
        w, sw = self.w, self.w * 2
        self.bg = []
        self.parts = []
        plain = []
        for y in range(self.h):
            for x in range(w):
                i = y * w + x
                off = math.hypot((x / w - 0.5) * 1.4, y / self.h - 0.5)
                back = mix(BG_CENTER, BG_EDGE, smooth(off * 1.5))
                self.bg.append(back)
                dots = [(y * 4 + b) * sw + x * 2 + a for b in range(4) for a in (0, 1)]
                mine = [d for d in dots if self.owner[d]]
                if not mine:
                    plain.append((" ", back, back))
                    continue
                level = sum(self.light[d] for d in mine) / len(mine)
                if len(mine) < 8:
                    bits = 0
                    for d in dots:
                        bits = bits * 2 + (self.owner[d] > 0)
                    a, b = level, None
                    if len(mine) > 4:
                        a, b, bits = b, a, 255 - bits
                    ch = GLYPH_FOR_MASK[bits]
                else:
                    cell = two_tone([(self.light[d] * 255,) * 3 for d in dots])
                    if cell:
                        ch, a, b = cell[0], cell[1][0] / 255, cell[2][0] / 255
                    else:
                        ch, a, b = "#", level, level
                self.parts.append((i, x, y, a, b))
                plain.append((ch, self.tone(self.steel, a, i), self.tone(self.steel, b, i)))
        if self.h * 4 - self.top - (100 + DEPTH) * self.unit > 12:
            y = min(self.h - 2, int((self.top + (100 + DEPTH) * self.unit) / 4) + 2)
            x = (w - len(TAGLINE)) // 2
            if x >= 0:
                for n, ch in enumerate(TAGLINE):
                    i = y * w + x + n
                    plain[i] = (ch, (132, 148, 170), self.bg[i])
        self.planes = [list(p) for p in zip(*plain)]

    def tone(self, colors, level, i):
        return self.bg[i] if level is None else colors[max(0, min(SHADES - 1, int(level * (SHADES - 1))))]

    def draw(self, cv, t):
        cv.ch[:], cv.fg[:], cv.bg[:] = self.planes
        flash = (t % SWEEP) / 1.4 * (self.w + self.h * 2 + 20) - 10
        for i, x, y, a, b in self.parts:
            dist = abs(x + y * 1.15 - flash)
            if dist >= 10:
                continue
            k = (1 - dist / 10) ** 1.6
            for plane, level in ((cv.fg, a), (cv.bg, b)):
                if level is not None:
                    s = max(0, min(SHADES - 1, int((level + 0.35 * k) * (SHADES - 1))))
                    plane[i] = mix(self.steel[s], self.glint[s], k * 0.85)
