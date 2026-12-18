from common import *
import math


def build():
    m = Model("couchage", "couchage")
    p = m.part(S, T=(0, 0.168, 0))
    WOOL = R(["#3a0606", "#4c0a0a", "#5e0d0d", "#6b0f0f", "#7e1717"])
    LINING = R(["#8a7a5c", "#a08f6c", "#b8a67f", "#cbbb93"])
    rx, ry = 7.0, 5.3
    for i in range(-8, 8):
        for j in range(-6, 6):
            x, y = i + 0.5, j + 0.5
            e = math.hypot(x / rx, y / ry)
            if e > 1:
                continue
            ang = math.atan2(y / ry, x / rx)
            for k in range(-19, 20):
                if k in (-19, 19):
                    # spiral: radius grows with angle -> alternating layers
                    ring = int(e * 4.6)
                    c = tone(LINING, 0.45 + 0.2 * h3(i, j, k, 81)) if ring % 2 == 1 else tone(WOOL, 0.5 + 0.2 * h3(i, j, k, 82))
                    if e < 0.15:
                        c = tone(WOOL, 0.0)
                else:
                    plaid = (k % 9 == 0) or (int((ang + math.pi) * 6) % 5 == 0)
                    t = 0.55 + 0.3 * (h3(i, j, k, 83) - 0.5) + (0.18 if y > 1 else -0.05)
                    c = tone(WOOL, t - (0.45 if plaid else 0))
                    if k % 9 == 0 and int((ang + math.pi) * 6) % 5 == 0:
                        c = tone(LINING, 0.3)
                    # outer edge of the blanket, a seam spiralling along the roll
                p.set(i, j, k, c)
    # two leather straps with iron buckles (slightly staggered like the original)
    for zc, sd in ((-11, 1), (11, 2)):
        for i in range(-9, 9):
            for j in range(-7, 7):
                x, y = i + 0.5, j + 0.5
                e = math.hypot(x / (rx + 1), y / (ry + 1))
                if 0.86 < e <= 1.05:
                    for k in (zc, zc + 1, zc + 2):
                        p.set(i, j, k, tone(LEATHER, 0.45 + 0.4 * h3(i, j, k, 84 + sd) - (0.25 if k == zc + 2 else 0)))
        for k in (zc, zc + 1, zc + 2):
            p.set(-1, 6, k, IRON_HI if k != zc + 1 else tone(IRON, 0.3))
            p.set(0, 6, k, tone(IRON, 0.6))
        p.set(1, 6, zc + 1, tone(LEATHER, 0.8)); p.set(2, 6, zc + 1, tone(LEATHER, 0.8))
    return m
