"""Arbre géant du fond : silhouette sombre (~20 blocs) parcourue de veines dorées lumineuses.
Vu de loin : un voxel = 0,3 bloc."""
from common import *
import numpy as np
import math

V = 0.3                                        # taille d'un voxel en blocs (~20 blocs de haut)
TRUNK = R(["#07080b", "#0b0d11", "#101318", "#151920", "#1b2029"])
LEAF = R(["#050a09", "#08100e", "#0c1613", "#101d19", "#15251f"])
VEIN = R(["#b87a1c", "#e0a232", "#f5c652", "#ffe08a", "#fff3c4"])


def build():
    m = Model("arbre-geant", "arbre géant")
    p = m.part(V, origin=(0, 0, 0))
    vox = {}                                   # (i,j,k) -> ("t"|"l", vein)

    def capsule(a, b, ra, rb, vein_seed):
        a = np.array(a, float); b = np.array(b, float); d = b - a; L2 = d @ d
        lo = np.floor(np.minimum(a, b) - max(ra, rb) - 1).astype(int)
        hi = np.ceil(np.maximum(a, b) + max(ra, rb) + 1).astype(int)
        # repère autour de l'axe pour placer les veines
        ax = d / math.sqrt(L2); ref = np.array([0, 1.0, 0]) if abs(ax[1]) < 0.9 else np.array([1.0, 0, 0])
        e1 = np.cross(ax, ref); e1 /= np.linalg.norm(e1); e2 = np.cross(ax, e1)
        for i in range(lo[0], hi[0]):
            for j in range(max(0, lo[1]), hi[1]):
                for k in range(lo[2], hi[2]):
                    q = np.array([i + 0.5, j + 0.5, k + 0.5])
                    t = min(1, max(0, (q - a) @ d / L2))
                    c = a + d * t; rr = ra + (rb - ra) * t
                    off = q - c; dist = np.linalg.norm(off)
                    if dist > rr:
                        continue
                    ang = math.atan2(off @ e2, off @ e1)
                    s = t * math.sqrt(L2)
                    vein = False
                    for n in range(2):           # deux veines qui serpentent le long de la branche
                        va = math.pi * n + 0.6 + 0.9 * math.sin(s * 0.11 + n * 2.1 + vein_seed) + s * 0.04
                        da = abs((ang - va + math.pi) % (2 * math.pi) - math.pi)
                        if da * max(rr, 1.5) < 0.55 and dist > rr - 1.2:
                            vein = True
                    old = vox.get((i, j, k))
                    vox[(i, j, k)] = ("t", vein or (old is not None and old[0] == "t" and old[1]))

    # ---- tronc évasé avec racines
    capsule((0, 0, 0), (0, 30, 0), 9, 6, 0.0)
    for n in range(6):
        a = 2 * math.pi * (n + 0.3 * h3(n, 1, 1, 601)) / 6
        r = 11 + 5 * h3(n, 2, 2, 602)
        capsule((0, 6, 0), (r * math.cos(a), 0, r * math.sin(a)), 5, 2.5, n)
    # ---- maîtresses branches puis rameaux
    tips = []
    for n in range(6):
        a = 2 * math.pi * (n + 0.4 * h3(n, 3, 3, 603)) / 6
        reach = 16 + 8 * h3(n, 4, 4, 604)
        y0 = 26 + 4 * h3(n, 5, 5, 605)
        mid = (reach * 0.55 * math.cos(a), y0 + 12, reach * 0.55 * math.sin(a))
        end = (reach * math.cos(a), y0 + 22 + 6 * h3(n, 6, 6, 606), reach * math.sin(a))
        capsule((0, y0 - 4, 0), mid, 5, 3.5, 10 + n)
        capsule(mid, end, 3.5, 1.8, 20 + n)
        tips.append(end)
        for b in (-1, 1):                         # rameaux secondaires
            a2 = a + b * 0.7
            e2 = (mid[0] + 9 * math.cos(a2), mid[1] + 13, mid[2] + 9 * math.sin(a2))
            capsule(mid, e2, 2.5, 1.2, 30 + n * 2 + b)
            tips.append(e2)
    capsule((0, 28, 0), (0, 52, 0), 5.5, 2.5, 40)
    tips.append((0, 54, 0))
    # ---- canopée : touffes aplaties au bout des branches
    for n, (x, y, z) in enumerate(tips):
        rx = 9 + 4 * h3(n, 7, 7, 607); ry = 5 + 2 * h3(n, 8, 8, 608)
        cy = y + 3
        for i in range(int(x - rx) - 2, int(x + rx) + 3):
            for j in range(int(cy - ry) - 2, int(cy + ry) + 3):
                for k in range(int(z - rx) - 2, int(z + rx) + 3):
                    dx, dy, dz = (i + 0.5 - x) / rx, (j + 0.5 - cy) / ry, (k + 0.5 - z) / rx
                    bump = 0.25 * (h3(i // 3, j // 2, k // 3, 610) - 0.5)
                    if dx * dx + dy * dy + dz * dz > 1 + bump:
                        continue
                    if (i, j, k) in vox and vox[(i, j, k)][0] == "t":
                        continue
                    vox[(i, j, k)] = ("l", False)
    # ---- couleurs
    for (i, j, k), (kind, vein) in vox.items():
        if kind == "t":
            if vein:
                p.set(i, j, k, tone(VEIN, 0.35 + 0.6 * h3(i, j, k, 620)), glow=True)
            else:
                p.set(i, j, k, tone(TRUNK, 0.3 + 0.5 * h3(i, j, k, 621) + 0.005 * j))
        else:
            if h3(i, j, k, 622) < 0.012:       # quelques lueurs dorées dans le feuillage
                p.set(i, j, k, tone(VEIN, 0.5 + 0.4 * h3(i, j, k, 623)), glow=True)
            else:
                top = 0.15 if (i, j + 1, k) not in vox else 0.0
                p.set(i, j, k, tone(LEAF, 0.25 + 0.5 * h3(i, j, k, 624) + top))
    return m
