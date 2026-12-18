from common import *
import math

CAP = R(["#0f6f8f", "#1a9cc0", "#2fc4e8", "#3fd8ff", "#59f2ff", "#a8fbff"])
GILL = R(["#0b3c4a", "#11566a", "#1a7088"])
STEM = R(["#5d8c96", "#73a3ad", "#8cbfcc", "#a6d3dd", "#c3e6ee"])


def mushroom(p, cx, cz, h, w, sd, lean=(0, 0)):
    """cx, cz in texels; h = cap height in texels; w = cap width in texels."""
    r = w / 2.0
    sw = 1 if w < 6 else 2
    top = int(h)
    for j in range(0, top):
        t = j / max(1, top)
        ox = round(lean[0] * t * t); oz = round(lean[1] * t * t)
        for a in range(sw):
            for b in range(sw):
                c = tone(STEM, 0.4 + 0.3 * t + 0.3 * (h3(a, j, b, sd) - 0.5))
                p.set(cx + ox + a, j, cz + oz + b, c)
    ox = round(lean[0]); oz = round(lean[1])
    ccx, ccz = cx + ox + sw / 2.0, cz + oz + sw / 2.0
    n = int(math.ceil(r)) + 1
    layers = 3 if r > 3 else 2
    for L in range(layers):
        rr = r * (1.0 - 0.28 * L * L / max(1, layers - 1) ** 1.2)
        for i in range(-n - 2, n + 2):
            for k in range(-n - 2, n + 2):
                x, z = i + 0.5 - (ccx - math.floor(ccx)), k + 0.5 - (ccz - math.floor(ccz))
                d = math.hypot(x, z)
                if d > rr:
                    continue
                gi, gk = int(math.floor(ccx)) + i, int(math.floor(ccz)) + k
                if L == 0:
                    edge = d > rr - 1
                    if edge:
                        c = tone(CAP, 0.35)
                    else:
                        c = tone(GILL, 0.3 + 0.6 * ((int(math.atan2(z, x) * 4) % 2)))   # gills underneath
                    p.set(gi, top + L, gk, c, glow=edge)
                else:
                    t = 0.45 + 0.25 * L + 0.2 * (h3(gi, L, gk, sd + 3) - 0.5) - 0.12 * d / r
                    spot = h3(gi, L, gk, sd + 4) < 0.12 and L == layers - 1
                    p.set(gi, top + L, gk, tone(CAP, 1.0 if spot else t), glow=True)


def build():
    m = Model("champignons-luisants", "champignons luisants")
    p = m.part(S, origin=(0, 0, 0))
    T = lambda v: int(round(v / S))
    shrooms = [  # (x, z, cap y, cap width, lean)
        (-0.34, -0.16, 0.135, 0.17, (-1, 0)), (0.26, 0.21, 0.215, 0.21, (1, 1)),
        (0.15, 0.56, 0.115, 0.16, (0, 1)), (-0.01, -0.01, 0.33, 0.26, (-1, -1)),
        (0.39, -0.255, 0.25, 0.23, (1, -1)), (-0.2, 0.3, 0.175, 0.19, (-1, 1)),
    ]
    for n, (x, z, y, w, lean) in enumerate(shrooms):
        mushroom(p, T(x) - 1, T(z) - 1, y / S, w / S, 200 + n, lean)
    # little sprouts at the feet of the cluster
    for n, (x, z, h) in enumerate([(0.05, 0.2, 2), (-0.12, -0.25, 3), (0.32, 0.05, 2), (0.02, 0.4, 2), (-0.3, 0.1, 3)]):
        cx, cz = T(x), T(z)
        for j in range(h):
            p.set(cx, j, cz, tone(STEM, 0.5 + 0.2 * j))
        p.set(cx, h, cz, tone(CAP, 0.8), glow=True)
        for (a, b) in ((1, 0), (-1, 0), (0, 1), (0, -1)):
            if h3(n, a, b, 5) < 0.6:
                p.set(cx + a, h, cz + b, tone(CAP, 0.45), glow=True)
    return m
