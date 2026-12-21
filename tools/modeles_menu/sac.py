from common import *
import math


def build():
    m = Model("sac", "sac")
    p = m.part(S, origin=(0.5, 0, 0.5))
    CLOTH = R(["#2a1408", "#36190b", "#42210f", "#4e2914", "#5c331b"])
    BLANKET = R(["#3a0606", "#4c0a0a", "#5e0d0d", "#6b0f0f", "#7e1717", "#962424"])
    # main body, slightly bulging at mid height
    for j in range(0, 14):
        bulge = 1 if 3 <= j <= 10 else 0
        for i in range(-6 - bulge, 7 + bulge):
            for k in range(-5 - bulge, 6 + bulge):
                if (abs(i) >= 6 + bulge) and (abs(k) >= 5 + bulge):
                    continue  # soft corners
                c = tone(LEATHER, 0.35 + 0.4 * (h3(i, j, k, 51) - 0.5) + 0.04 * j / 3)
                if j == 0:
                    c = tone(LEATHER, 0.1)
                p.set(i, j, k, c)
    # stitching along vertical edges (light dashes)
    for j in range(1, 13, 2):
        for (x, z) in ((-6, -6), (6, -6), (-6, 6), (6, 6)):
            if p.has(x, j, z):
                p.set(x, j, z, tone(ROPE, 0.8))
    # flap over the top, hanging down the front (+z) with a buckle
    for i in range(-7, 8):
        for k in range(-6, 8):
            p.set(i, 14, k, tone(CLOTH, 0.5 + 0.4 * (h3(i, 14, k, 52) - 0.5) + (0.2 if k == 7 else 0)))
        for j in range(9, 14):
            p.set(i, j, 7, tone(CLOTH, 0.4 + 0.4 * (h3(i, j, 7, 53) - 0.5)))
        p.set(i, 8, 7, tone(CLOTH, 0.15) if abs(i) < 7 else None)
    for i in range(-7, 8, 2):
        p.set(i, 13, 7, tone(ROPE, 0.75))  # stitch line on the flap
    for j in range(5, 12):
        p.set(-1, j, 8, tone(LEATHER, 0.65)); p.set(0, j, 8, tone(LEATHER, 0.65))
    for (x, y) in ((-2, 9), (1, 9), (-2, 10), (1, 10), (-2, 8), (-1, 8), (0, 8), (1, 8)):
        p.set(x, y, 9, tone(GOLD, 0.65 + 0.2 * h3(x, y, 1)))
    # front pocket (+z), off-centre like the original
    for i in range(-2, 7):
        for j in range(2, 8):
            edge = j == 7 or i in (-2, 6)
            p.set(i, j, 7, tone(CLOTH, 0.25 if edge else 0.45 + 0.3 * (h3(i, j, 9, 54) - 0.5)))
    for i in range(-2, 7):
        p.set(i, 7, 8, tone(CLOTH, 0.6))
    p.set(2, 6, 8, tone(IRON, 0.8))
    # side straps
    for s in (-1, 1):
        x = 8 * s
        for j in range(1, 14):
            p.set(x, j, -2, tone(LEATHER, 0.75 + 0.2 * h3(x, j, 3)))
        p.set(x, 6, -2, tone(IRON, 0.8)); p.set(x, 6, -3, tone(IRON, 0.6))
    # shoulder straps on the back (-z)
    for x in (-4, 3):
        for j in range(2, 14):
            p.set(x, j, -7, tone(LEATHER, 0.6 + 0.3 * h3(x, j, 5)))
            p.set(x + 1, j, -7, tone(LEATHER, 0.5 + 0.3 * h3(x + 1, j, 6)))
    # rolled blanket on top (cylinder along x) + spiral end + two ties
    for i in range(-7, 8):
        for j in range(15, 20):
            for k in range(-3, 4):
                d = math.hypot(j - 17, k)
                if d <= 2.6:
                    c = tone(BLANKET, 0.3 + 0.5 * (h3(i // 2, j, k, 55) - 0.5) + (0.25 if j >= 18 else 0))
                    if abs(i) == 7:
                        ring = int(d * 1.6) % 2
                        c = tone(BLANKET, 0.9 if ring else 0.2)
                    p.set(i, j, k, c)
    for x in (-4, 4):
        for j in range(14, 21):
            for k in range(-4, 5):
                d = math.hypot(j - 17, k)
                if 2.6 < d <= 3.6:
                    p.set(x, j, k, tone(ROPE, 0.4 + 0.5 * h3(x, j, k, 56)))
    return m
