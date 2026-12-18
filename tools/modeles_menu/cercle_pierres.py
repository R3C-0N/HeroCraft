"""Cercle de pierres grises irrégulières autour du feu de camp (~2,2 blocs de diamètre)."""
from common import *
import math

GREY = R(["#3d3d42", "#4c4c52", "#5b5b61", "#6b6b71", "#7c7c82", "#8f8f95", "#a3a3a8"])


def build():
    m = Model("cercle-pierres", "cercle de pierres")
    n = 13
    for s in range(n):
        a = 2 * math.pi * (s + 0.3 * (h3(s, 1, 2, 501) - 0.5)) / n
        rad = 0.9 + 0.05 * (h3(s, 3, 4, 502) - 0.5)
        cx, cz = rad * math.cos(a), rad * math.sin(a)
        p = m.part(S, Rm=rot("y", math.degrees(-a) + 25 * (h3(s, 5, 6, 503) - 0.5)), T=(cx, 0, cz))
        rx = 4.0 + 2.2 * h3(s, 7, 8, 504)        # le long du rayon
        rz = 4.5 + 2.5 * h3(s, 9, 1, 505)        # le long du cercle
        ry = 3.5 + 2.5 * h3(s, 2, 3, 506)
        sk = 1.6 * (h3(s, 4, 4, 507) - 0.5)      # pierre un peu penchée
        ex = 1.7 + 0.8 * h3(s, 5, 5, 508)        # carré -> galet
        for i in range(-8, 9):
            for k in range(-9, 10):
                for j in range(-1, 10):
                    x = (i + 0.5 - sk * (j / 6.0)) / rx
                    z = (k + 0.5) / rz
                    y = (j + 0.5 + 1.0) / (ry + 1.0)
                    bump = 0.18 * (h3(i // 2, j // 2, k // 2, 510 + s) - 0.5)
                    if abs(x) ** ex + abs(y) ** ex + abs(z) ** ex > 1 + bump or j < -1:
                        continue
                    t = 0.3 + 0.35 * (j / max(1, ry)) + 0.35 * (h3(i, j, k, 520 + s) - 0.5)
                    if h3(i // 2, j, k // 2, 530 + s) < 0.12:
                        t -= 0.2                                 # fissures, creux
                    c = tone(GREY, t)
                    if j > ry * 0.6 and h3(i, k, s, 540) < 0.1:
                        c = tone(MOSS, h3(i, j, k, 541))
                    p.set(i, j, k, c)
    return m
