from common import *
import numpy as np


def build():
    m = Model("epee", "épée")
    tip = np.array([0.0, -0.03, -0.01])
    pom = np.array([0.485, 0.925, 0.39])
    ey = (pom - tip) / np.linalg.norm(pom - tip)
    g = np.array([0.0, 0.0, 1.0]); g = g - ey * (g @ ey); ex = g / np.linalg.norm(g)
    ez = np.cross(ex, ey)
    Rm = np.stack([ex, ey, ez], axis=1)
    p = m.part(S, Rm=Rm, T=tip, origin=(0, 0, 0))
    RUBY = R(["#4a0707", "#7a0f0f", "#a81c1c", "#d43a3a", "#ff8080"])
    # ---- blade: 4 wide, 2 thick, tapered tip, fuller down the middle
    for j in range(0, 24):
        half = 2 if j >= 4 else [0, 1, 1, 2][j]
        for i in range(-half, half):
            for k in (-1, 0):
                edge = i in (-half, half - 1)
                if j < 4:
                    c = tone(STEEL, 0.85 if edge else 0.7)
                elif edge:
                    c = tone(STEEL, 0.8 + 0.2 * h3(i, j, k, 3))
                elif 6 <= j <= 20:
                    c = tone(STEEL, 0.15 + 0.15 * h3(i, j, k, 4))  # fuller
                else:
                    c = tone(STEEL, 0.45 + 0.2 * h3(i, j, k, 5))
                p.set(i, j, k, c)
    # runes bleues lumineuses dans la gouttière, sur les deux faces
    BLUE = R(["#2a7fd8", "#4fb0ff", "#8fd6ff", "#d6f3ff"])
    strip = ["##", "#.", ".#", "##", "..", "#.", "##", ".#", "..", "##", "#.", "#.", "..", ".#", "##"]
    for n, row in enumerate(strip):
        j = 20 - n
        for x, ch in enumerate(row):
            if ch == "#":
                for k in (-1, 0):
                    p.set(x - 1, j, k, tone(BLUE, 0.3 + 0.7 * h3(x, j, k, 11)), glow=True)
    p.set(1, 13, 0, tone(STEEL, 0.3)); p.set(1, 13, -1, tone(STEEL, 0.3))  # a nick
    # ---- crossguard with flared, down-turned ends and a ruby
    for i in range(-6, 6):
        for k in (-2, -1, 0, 1):
            if abs(i + 0.5) > 4.5 and k in (-2, 1):
                continue
            for j in (24, 25):
                c = tone(GOLD, 0.35 + 0.55 * (j == 25) * h3(i, j, k, 6) + 0.1 * (j == 25))
                p.set(i, j, k, c)
    for i in (-6, 5):
        p.set(i, 23, -1, tone(GOLD, 0.3)); p.set(i, 23, 0, tone(GOLD, 0.3))
        p.set(i, 22, -1, tone(GOLD, 0.6)); p.set(i, 22, 0, tone(GOLD, 0.6))
    p.set(-1, 24, -3, tone(RUBY, 0.4)); p.set(0, 24, -3, tone(RUBY, 0.6))
    p.set(-1, 25, -3, tone(RUBY, 0.7)); p.set(0, 25, -3, tone(RUBY, 0.95))
    p.set(-1, 24, 2, tone(RUBY, 0.4)); p.set(0, 25, 2, tone(RUBY, 0.9)); p.set(-1, 25, 2, tone(RUBY, 0.6)); p.set(0, 24, 2, tone(RUBY, 0.5))
    # ---- grip: diagonal leather wrap
    for j in range(26, 33):
        for i in (-1, 0):
            for k in (-1, 0):
                wrap = ((j + i + k) % 3) == 0
                p.set(i, j, k, tone(LEATHER, 0.85 if wrap else 0.25 + 0.2 * h3(i, j, k, 7)))
    for j in (26, 32):  # gold ferrules
        for i in (-2, -1, 0, 1):
            for k in (-2, -1, 0, 1):
                if (i in (-2, 1)) and (k in (-2, 1)):
                    continue
                p.set(i, j, k, tone(GOLD, 0.5 + 0.3 * h3(i, j, k, 8)))
    # ---- pommel
    for j in range(33, 36):
        for i in range(-2, 2):
            for k in range(-2, 2):
                corner = (i in (-2, 1)) and (k in (-2, 1))
                if corner and j != 34:
                    continue
                p.set(i, j, k, tone(GOLD, 0.3 + 0.6 * h3(i, j, k, 9) * (j > 33)))
    p.set(-1, 34, -3, tone(RUBY, 0.8)); p.set(0, 34, -3, tone(RUBY, 0.5))
    p.set(-1, 34, 2, tone(RUBY, 0.8)); p.set(0, 34, 2, tone(RUBY, 0.5))
    return m
