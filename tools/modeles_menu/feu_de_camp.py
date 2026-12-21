from common import *
import numpy as np
import math

EMBER = R(["#7a1a05", "#b8320a", "#ff5b14", "#ff8a2a", "#ffc04a", "#ffe58a"])
CHAR = R(["#0a0807", "#120e0b", "#1a1410", "#241b15", "#2e2219"])
ASH = R(["#1a1816", "#26231f", "#34302b", "#45403a", "#5a554d", "#77716a"])


def charred(seed, hot_below):
    """charred bark with glowing cracks near the bottom of the stick"""
    def f(i, j, k, d, is_end):
        hot = k < hot_below
        crack = h3(i, k // 2, seed) < (0.32 if hot else 0.12) and d > 0.8
        if crack and hot:
            return tone(EMBER, 0.35 + 0.5 * h3(i, j, k, seed + 1)), True
        if is_end:
            return (tone(EMBER, 0.6), True) if hot else (tone(CHAR, 0.3), False)
        return tone(CHAR, 0.3 + 0.5 * h3(i, j, k, seed + 2) + (0.2 if j > 0 else 0)), False
    return f


def build():
    m = Model("feu-de-camp", "feu de camp")
    # ---- ash bed with embers
    bed = m.part(S, origin=(0.5, 0, 0.5))
    for i in range(-20, 21):
        for k in range(-20, 21):
            d = math.hypot(i, k)
            if d > 19.2:
                continue
            n = h3(i, 0, k, 91)
            if d < 9 and n < 0.35:
                bed.set(i, 0, k, tone(EMBER, 0.2 + 0.7 * h3(i, 1, k, 92) - d / 25), glow=True)
            elif d < 13 and n < 0.12:
                bed.set(i, 0, k, tone(EMBER, 0.15), glow=True)
            else:
                bed.set(i, 0, k, tone(ASH, 0.25 + 0.5 * n + (0.25 if d > 14 else 0) - (0.2 if d < 10 else 0)))
            if d < 7 and h3(i, 2, k, 93) < 0.18:  # coal lumps
                bed.set(i, 1, k, tone(EMBER, 0.5 + 0.5 * h3(i, 3, k, 94)), glow=True)
            elif d < 15 and h3(i, 4, k, 95) < 0.06:
                bed.set(i, 1, k, tone(CHAR, 0.4))
    # ---- two crossed burning logs on the bed
    for ang, sd in ((0, 101), (90, 102)):
        p = m.part(S, Rm=rots(("y", ang + 12)), T=(0, 0.085, 0))
        log(p, 2.3, -15, 15, seed=sd, char=charred(sd, 99))
    # ---- teepee of six sticks
    for n in range(6):
        a = math.radians(30 + 60 * n + 4 * (n % 2))
        base = np.array([0.5 * math.cos(a), 0.0, 0.5 * math.sin(a)])
        top = np.array([-0.05 * math.cos(a), 0.81, -0.05 * math.sin(a)])
        ey = top - base; L = np.linalg.norm(ey); ey /= L
        ex = np.cross(ey, np.array([0, 0, 1.0]) if abs(ey[2]) < 0.9 else np.array([1.0, 0, 0])); ex /= np.linalg.norm(ex)
        ez = np.cross(ex, ey)
        # log() builds along local z, so map local z -> ey
        Rm = np.stack([ex, ez * -1, ey], 1) if False else np.stack([ex, np.cross(ey, ex), ey], 1)
        p = m.part(S, Rm=Rm, T=base)
        nvox = int(L / S)
        log(p, 1.7, 0, nvox, seed=110 + n, char=charred(110 + n, int(nvox * 0.38)))
    # ---- ring of stones
    stones = [(0.795, 0.16, .22), (-0.805, 0.07, .22), (0.755, -0.29, .22), (0.56, 0.54, .28), (-0.69, -0.365, .28),
              (0.18, 0.775, .24), (-0.39, -0.7, .24), (-0.275, 0.77, .20), (0.05, -0.82, .20), (-0.625, 0.48, .26),
              (0.465, -0.64, .26)]
    for n, (x, z, h) in enumerate(stones):
        ang = math.degrees(math.atan2(z, x))
        p = m.part(S, Rm=rot("y", -ang - 90 + 10 * (h3(n, 0, 0, 7) - 0.5)), T=(x, 0, z), origin=(0.5, 0, 0.5))
        a, c, b = 6.0 + 1.5 * h3(n, 1, 0), 4.6 + h3(n, 2, 0), h / S
        sd = 120 + n
        for i in range(-8, 9):
            for k in range(-7, 8):
                for j in range(0, int(b) + 2):
                    bump = 0.18 * (h3(i // 2, j // 2, k // 2, sd) - 0.5)
                    e = (i / a) ** 2 + (k / c) ** 2 + (j / b) ** 2 + bump
                    if e > 1:
                        continue
                    t = 0.3 + 0.45 * (j / b) + 0.35 * (h3(i, j, k, sd + 1) - 0.5)
                    col = tone(STONE, t)
                    if k > 2 and j < b * 0.6 and h3(i, j, k, sd + 2) < 0.6:
                        col = tone(CHAR, 0.4)            # soot on the side facing the fire (+z local)
                    if j >= b * 0.7 and k < -1 and h3(i // 2, k // 2, sd + 3) < 0.3:
                        col = tone(MOSS, h3(i, j, k, sd + 4))
                    p.set(i, j, k, col)
    return m
