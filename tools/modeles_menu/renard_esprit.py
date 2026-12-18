"""Renard-esprit : petit renard bleu translucide et lumineux, assis, queue en panache (~1 bloc)."""
from common import *
import math

SPIRIT = R(["#12507e", "#1d6fa8", "#2f8fd0", "#4fb0ec", "#7fd0ff", "#bfeaff", "#f2fcff"])


def ell(c, r, n=1.0):
    """inside test for a (super)ellipsoid centred on c (texels), radii r."""
    def f(i, j, k):
        x, y, z = (i + 0.5 - c[0]) / r[0], (j + 0.5 - c[1]) / r[1], (k + 0.5 - c[2]) / r[2]
        return abs(x) ** (2 * n) + abs(y) ** (2 * n) + abs(z) ** (2 * n) <= 1.0
    return f


def build():
    m = Model("renard-esprit", "renard-esprit")
    def part(group, pivot=None):
        q = m.part(S, origin=(0, 0, 0)); q.group = group; q.pivot = pivot; q.parent = None
        return q
    # tourné vers +z, pattes au sol (y = 0) ; une partie par membre animé (pivots en texels)
    p = part("corps")

    def col(bias=0.0):
        def f(i, j, k):
            t = 0.32 + 0.016 * j + bias + 0.1 * (h3(i, j, k, 401) - 0.5)
            return tone(SPIRIT, t)
        return f

    def blob(c, r, bias=0.0, n=1.0):
        bb = [int(math.floor(c[a] - r[a])) - 1 for a in range(3)]
        be = [int(math.ceil(c[a] + r[a])) + 1 for a in range(3)]
        p.shape(bb[0], be[0], bb[1], be[1], bb[2], be[2], ell(c, r, n), col(bias), glow=True)

    # ---- corps assis : arrière-train, poitrail redressé
    blob((0, 6, -3), (6, 6.5, 6.5))
    blob((0, 13, 0.5), (4.5, 8, 4.5))
    blob((0, 15, 3), (3.5, 5, 3), bias=0.15)                  # poitrail clair
    # pattes avant
    for x in (-2, 1):
        p.box(x, x + 2, 0, 12, 2, 4, col(0.05), glow=True)
        p.box(x, x + 2, 0, 1, 2, 5, col(0.2), glow=True)
    # pattes arrière repliées
    for x0, x1 in ((-6, -3), (3, 6)):
        p.box(x0, x1, 0, 2, -3, 4, col(-0.05), glow=True)
    # ---- tête
    p = part("tete", (0, 19, 1.5))
    blob((0, 23, 2.5), (4.5, 4, 4))
    for j in range(20, 23):                                    # museau effilé
        w = 2 if j < 22 else 1
        for k in range(5, 10 - (j - 20)):
            for i in range(-w, w):
                p.set(i, j, k, tone(SPIRIT, 0.6 + 0.1 * (j - 20)), glow=True)
    p.set(-1, 21, 9, tone(SPIRIT, 0.0), glow=True); p.set(0, 21, 9, tone(SPIRIT, 0.0), glow=True)   # truffe
    # joues blanches
    for i in (-4, 3):
        p.set(i, 21, 3, tone(SPIRIT, 0.95), glow=True); p.set(i, 20, 4, tone(SPIRIT, 0.9), glow=True)
    # yeux
    for i in (-3, 2):
        p.set(i, 23, 6, tone(SPIRIT, 1.0), glow=True); p.set(i, 24, 6, tone(SPIRIT, 0.1), glow=True)
    # oreilles pointues
    for s, x in ((-1, -3), (1, 2)):
        p = part("oreille_g" if s < 0 else "oreille_d", (x + 0.5, 26, 1.5)); p.parent = "tete"
        for j in range(26, 30):
            w = max(1, 3 - (j - 26))
            for a in range(w):
                xi = x - s * a if s > 0 else x + a
                for k in (1, 2):
                    inner = k == 2 and a == 0 and j < 28
                    p.set(xi, j, k, tone(SPIRIT, 0.25 if inner else 0.7 + 0.05 * (j - 26)), glow=True)
    # ---- queue en panache : part de l'arrière, longe le flanc droit et s'enroule devant les pattes avant
    p = part("queue", (0, 4, -8))
    K = [(0, 3, -9, 1.6), (6, 4.5, -7, 3.2), (8.5, 4.5, -1, 3.8), (7, 3.5, 5, 3.2), (2.5, 2.5, 8.5, 2.4), (-2, 2, 8.5, 1.6)]
    N = 40
    for n in range(N + 1):
        u = n / N * (len(K) - 1); a = min(int(u), len(K) - 2); f = u - a
        P0, P1, P2, P3 = K[max(0, a - 1)], K[a], K[a + 1], K[min(len(K) - 1, a + 2)]
        cx, cy, cz, r = (0.5 * (2 * P1[i] + (P2[i] - P0[i]) * f + (2 * P0[i] - 5 * P1[i] + 4 * P2[i] - P3[i]) * f * f
                                + (3 * P1[i] - P0[i] - 3 * P2[i] + P3[i]) * f ** 3) for i in range(4))   # Catmull-Rom
        t = n / N
        bias = 0.15 + 0.5 * max(0, t - 0.75) / 0.25                   # bout de queue presque blanc
        blob((cx, cy, cz), (r, r * 0.85, r), bias=bias)
    # étincelles autour de la queue
    p = part("etincelles", (0, 12, -2))
    for n, (x, y, z) in enumerate([(10, 14, -6), (12, 9, 0), (-8, 18, -5), (9, 20, -2), (-6, 4, 7)]):
        p.set(x, y, z, tone(SPIRIT, 1.0), glow=True)
    return m
