from common import *
import math


def build():
    m = Model("marmite", "marmite")
    p = m.part(S, origin=(0.5, 0, 0.5))
    POT = R(["#1b1c20", "#24262a", "#2d2f34", "#383a40", "#45484f"])
    RUST = R(["#4a2a16", "#6b3a1c", "#8a4f25"])
    STEW = R(["#5a3313", "#7a4a1c", "#9a6326"])
    radius = {1: 4.6, 2: 5.6, 3: 6.3, 4: 6.6, 5: 6.6, 6: 6.4, 7: 6.0, 8: 6.7}
    for j, r in radius.items():
        for i in range(-7, 8):
            for k in range(-7, 8):
                d = math.hypot(i, k)
                if d <= r:
                    hollow = j >= 7 and d < r - 1.3
                    if hollow:
                        continue
                    t = 0.35 + 0.06 * j + 0.18 * (h3(i, j, k, 41) - 0.5)
                    if i + k < -4:
                        t += 0.15                     # light from the top-left
                    c = tone(POT, t)
                    if j <= 2 and h3(i, j, k, 42) < 0.5:
                        c = hx("#121214")              # soot
                    if h3(i // 2, j, k // 2, 43) < 0.012:
                        c = tone(RUST, h3(i, j, k, 44))
                    p.set(i, j, k, c)
    # feet
    for a in (0, 120, 240):
        x = round(3.2 * math.cos(math.radians(a))); z = round(3.2 * math.sin(math.radians(a)))
        p.set(x, 0, z, tone(POT, 0.2))
    # stew surface just under the lip + a drip over the rim
    for i in range(-6, 7):
        for k in range(-6, 7):
            if math.hypot(i, k) < 5.4:
                p.set(i, 6, k, tone(STEW, h3(i, 6, k, 45)))
    # lid, sitting slightly ajar
    for i in range(-6, 7):
        for k in range(-6, 7):
            d = math.hypot(i - 0.5, k)
            if d < 5.6:
                p.set(i, 9, k, tone(POT, 0.55 + 0.3 * (h3(i, 9, k, 46) - 0.5) + (0.2 if d > 4.6 else 0)))
            if d < 4.2:
                p.set(i, 10, k, tone(POT, 0.45 + 0.3 * (h3(i, 10, k, 47) - 0.5)))
    p.box(0, 2, 11, 12, -1, 1, tone(POT, 0.8))
    p.set(0, 12, 0, tone(POT, 0.9)); p.set(1, 12, -1, tone(POT, 0.9)); p.set(0, 12, -1, tone(POT, 0.6)); p.set(1, 12, 0, tone(POT, 0.6))
    for j in (7, 8):  # stew drip on the front
        p.set(0, j, -7, tone(STEW, 0.7))
    p.set(0, 6, -7, tone(STEW, 0.4))
    # lugs + bail handle (an arch over the pot)
    for s in (-1, 1):
        p.set(7 * s, 7, 0, tone(POT, 0.6)); p.set(7 * s, 8, 0, tone(POT, 0.6))
    for i in range(-7, 8):
        y = 8 + round(5.6 * math.sqrt(max(0.0, 1 - (i / 7.4) ** 2)))
        for yy in range(y, y + 1):
            p.set(i, yy, 0, tone(IRON, 0.55 + 0.3 * (i % 3 == 0)))
        if abs(i) == 7:
            for yy in range(8, y + 1):
                p.set(i, yy, 0, tone(IRON, 0.55))
    for i in range(-6, 7):  # fill the arch's steps so it reads continuous
        y = 8 + round(5.6 * math.sqrt(max(0.0, 1 - (i / 7.4) ** 2)))
        yn = 8 + round(5.6 * math.sqrt(max(0.0, 1 - ((i + (1 if i < 0 else -1)) / 7.4) ** 2)))
        for yy in range(min(y, yn), max(y, yn)):
            p.set(i, yy, 0, tone(IRON, 0.5))
    return m
