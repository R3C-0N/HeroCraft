from common import *
import numpy as np
import math


def build():
    m = Model("bouclier", "bouclier")
    ex = np.array([0.243, 0.0, 0.970]); ex /= np.linalg.norm(ex)
    ey = np.array([0.229, 0.972, -0.057]); ey -= ex * (ey @ ex); ey /= np.linalg.norm(ey)
    ez = np.cross(ex, ey)                      # points to the front (boss side)
    p = m.part(S, Rm=np.stack([ex, ey, ez], 1), T=(-0.016, 0.404, 0.004))
    PAINT = R(["#4c0808", "#5e0b0b", "#72140f", "#861c14", "#9a2618"])
    for i in range(-13, 13):
        for j in range(-13, 13):
            d = math.hypot(i + 0.5, j + 0.5)
            ang = math.degrees(math.atan2(j + 0.5, i + 0.5)) % 360
            if d < 11:
                plank = (i + 13) // 5
                seam = (i + 13) % 5 == 0
                for k in (-1, 0):
                    c = tone(WOOD, 0.05) if seam else wood_plank(WOOD, j, plank, i, j, k, seed=31)
                    if k == 0:
                        quarter = (i < 0) == (j >= 0)       # top-left & bottom-right quarters
                        if quarter and h3(i, j, 5) > 0.12 and not seam:
                            c = tone(PAINT, 0.3 + 0.5 * h3(i // 2, j // 2, 9) + 0.2 * h3(i, j, 10) - 0.2)
                    p.set(i, j, k, c)
            elif d < 12.8:
                for k in (-1, 0, 1):
                    c = jitter(IRON, i, j, k, 12)
                    if k == 1 and d < 11.8:
                        c = tone(IRON, 0.75)
                    p.set(i, j, k, c)
                if 11.3 < d < 12.2 and int(ang + 15) % 45 < 9:
                    p.set(i, j, 2, IRON_HI)            # rim rivets
    # gold split lines between the quarters
    for t in range(-11, 11):
        if abs(t + 0.5) > 4.2:
            p.set(t, 0, 1, tone(GOLD, 0.45 + 0.3 * h3(t, 0, 3)))
            p.set(-1 if t >= 0 else 0, t, 1, None)
            p.set(0, t, 1, tone(GOLD, 0.45 + 0.3 * h3(0, t, 4)))
    # central boss
    for i in range(-5, 5):
        for j in range(-5, 5):
            d = math.hypot(i + 0.5, j + 0.5)
            if d < 4.6:
                p.set(i, j, 1, tone(IRON, 0.35))
                if d > 3.6 and int(math.degrees(math.atan2(j + .5, i + .5)) + 360) % 90 < 25:
                    p.set(i, j, 2, IRON_HI)
            if d < 3.4:
                p.set(i, j, 2, tone(STEEL, 0.35 + 0.3 * (i + j < -1)))
            if d < 2.2:
                p.set(i, j, 3, tone(STEEL, 0.6 + 0.35 * (i + j < 0)))
            if d < 1.0:
                p.set(i, j, 4, tone(STEEL, 0.95))
    # back: two braces and a leather strap
    for j in (-6, 5):
        for i in range(-10, 10):
            if math.hypot(i + 0.5, j + 0.5) < 10.6:
                p.set(i, j, -2, wood_plank(WOOD_L, i, j, i, j, -2, seed=33))
    for j in range(-4, 4):
        for i in (-1, 0):
            p.set(i, j, -2, tone(LEATHER, 0.3 + 0.4 * h3(i, j, 6)))
            p.set(i, j, -3, tone(LEATHER, 0.5 + 0.4 * h3(i, j, 7)) if j in (-4, 3) else None)
    for i in (-1, 0):
        for j in range(-4, 4):
            p.set(i, j, -4, tone(LEATHER, 0.6 + 0.3 * h3(i, j, 8)))
    return m
