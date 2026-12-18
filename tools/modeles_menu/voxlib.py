"""Tiny voxel modelling kit: parts on a texel grid -> greedy-meshed OBJ + texture atlas.

Each Part is a voxel grid with its own transform (rotation + translation, in blocks),
so leaning logs, slanted canvas, ropes etc. stay pixel-crisp in their own frame.
Voxels flagged `glow` go to a second material (<name>_lumiere) that carries Ke + map_Ke.
"""
import math
import numpy as np
from PIL import Image


# ---------------------------------------------------------------- colour helpers
def hx(h):
    h = h.lstrip("#")
    return (int(h[0:2], 16), int(h[2:4], 16), int(h[4:6], 16))


def h3(i, j, k, seed=0):
    n = (i * 73856093) ^ (j * 19349663) ^ (k * 83492791) ^ (seed * 2654435761)
    n &= 0xFFFFFFFF
    n = ((n ^ (n >> 13)) * 1274126177) & 0xFFFFFFFF
    n ^= n >> 16
    return (n & 0xFFFFFF) / float(0x1000000)


def shade(c, f):
    return tuple(max(0, min(255, int(round(x * f)))) for x in c)


def mix(a, b, t):
    return tuple(int(round(a[i] + (b[i] - a[i]) * t)) for i in range(3))


def tone(ramp, t):
    """ramp: list of colours dark->light; t in [0,1]."""
    i = int(t * len(ramp))
    return ramp[max(0, min(len(ramp) - 1, i))]


def noisy(ramp, i, j, k, seed=0, bias=0.0, spread=1.0):
    t = 0.5 + (h3(i, j, k, seed) - 0.5) * spread + bias
    return tone(ramp, t)


def R(c):  # ramp from hex list
    return [hx(x) for x in c]


# ---------------------------------------------------------------- transforms
def rot(axis, deg):
    a = math.radians(deg); c, s = math.cos(a), math.sin(a)
    if axis == "x":
        return np.array([[1, 0, 0], [0, c, -s], [0, s, c]])
    if axis == "y":
        return np.array([[c, 0, s], [0, 1, 0], [-s, 0, c]])
    return np.array([[c, -s, 0], [s, c, 0], [0, 0, 1]])


def rots(*pairs):
    M = np.eye(3)
    for ax, d in pairs:
        M = rot(ax, d) @ M
    return M


# ---------------------------------------------------------------- parts
class Part:
    def __init__(self, s, Rm=None, T=(0, 0, 0), origin=(0, 0, 0)):
        self.s = s
        self.R = np.eye(3) if Rm is None else np.array(Rm, dtype=float)
        self.T = np.array(T, dtype=float)
        self.origin = np.array(origin, dtype=float)
        self.v = {}
        self.group = None     # nom d'objet OBJ (« o ») pour les parties animées
        self.pivot = None     # point d'articulation en texels, repère de la partie
        self.parent = None    # partie animée qui la porte (ex. l'oreille suit la tête)

    def set(self, i, j, k, c, glow=False):
        if c is None:
            return
        self.v[(i, j, k)] = (tuple(c), glow)

    def rm(self, i, j, k):
        self.v.pop((i, j, k), None)

    def has(self, i, j, k):
        return (i, j, k) in self.v

    def box(self, x0, x1, y0, y1, z0, z1, c, glow=False):
        """Half-open ranges [x0,x1). c: colour or f(i,j,k)->colour|None."""
        for i in range(x0, x1):
            for j in range(y0, y1):
                for k in range(z0, z1):
                    col = c(i, j, k) if callable(c) else c
                    if col is not None:
                        self.v[(i, j, k)] = (tuple(col), glow)

    def shape(self, x0, x1, y0, y1, z0, z1, inside, c, glow=False):
        for i in range(x0, x1):
            for j in range(y0, y1):
                for k in range(z0, z1):
                    if inside(i, j, k):
                        col = c(i, j, k) if callable(c) else c
                        if col is not None:
                            self.v[(i, j, k)] = (tuple(col), glow)

    def recolor(self, f):
        for key, (c, g) in list(self.v.items()):
            nc = f(key[0], key[1], key[2], c)
            if nc is not None:
                self.v[key] = (tuple(nc), g)

    def to_world(self, p):
        return self.R @ ((np.asarray(p, dtype=float) - self.origin) * self.s) + self.T


# ---------------------------------------------------------------- meshing
DIRS = [(0, 1), (0, -1), (1, 1), (1, -1), (2, 1), (2, -1)]


def greedy(part):
    """yield (axis, sign, layer, glow, u0, v0, w, h, pixels[h][w])"""
    vox = part.v
    groups = {}
    for (i, j, k), (c, g) in vox.items():
        p = (i, j, k)
        for a, sg in DIRS:
            n = list(p); n[a] += sg
            if tuple(n) in vox:
                continue
            ua, va = (a + 1) % 3, (a + 2) % 3
            groups.setdefault((a, sg, p[a], g), {})[(p[ua], p[va])] = c
    for (a, sg, layer, g), cells in groups.items():
        used = set()
        for (u, v) in sorted(cells, key=lambda t: (t[1], t[0])):
            if (u, v) in used:
                continue
            w = 1
            while (u + w, v) in cells and (u + w, v) not in used:
                w += 1
            h = 1
            while True:
                row = [(u + x, v + h) for x in range(w)]
                if all(r in cells and r not in used for r in row):
                    h += 1
                else:
                    break
            px = []
            for y in range(h):
                line = []
                for x in range(w):
                    used.add((u + x, v + y))
                    line.append(cells[(u + x, v + y)])
                px.append(line)
            yield a, sg, layer, g, u, v, w, h, px


def pack(rects, pad=1):
    """rects: list of (w,h). returns positions (x,y) of inner area, W, H."""
    order = sorted(range(len(rects)), key=lambda i: -rects[i][1])
    area = sum((w + 2 * pad) * (h + 2 * pad) for w, h in rects)
    W = 64
    while W * W < area * 1.25 or W < max(w for w, h in rects) + 2 * pad:
        W *= 2
    while True:
        pos = [None] * len(rects)
        x = y = shelf = 0
        for i in order:
            w, h = rects[i]
            ww, hh = w + 2 * pad, h + 2 * pad
            if x + ww > W:
                x = 0; y += shelf; shelf = 0
            pos[i] = (x + pad, y + pad)
            x += ww; shelf = max(shelf, hh)
        H = y + shelf
        Hp = 1
        while Hp < H:
            Hp *= 2
        if Hp <= W * 2:
            return pos, W, Hp
        W *= 2


class Model:
    def __init__(self, name, title=None):
        self.name = name
        self.title = title or name
        self.parts = []

    def part(self, *a, **k):
        p = Part(*a, **k)
        self.parts.append(p)
        return p

    def build(self):
        quads = []  # (corners_world[4], rect_index, glow)
        rects, pixels = [], []
        for part in self.parts:
            for a, sg, layer, g, u, v, w, h, px in greedy(part):
                ua, va = (a + 1) % 3, (a + 2) % 3
                plane = layer + (1 if sg > 0 else 0)
                cs = []
                for du, dv in ((0, 0), (w, 0), (w, h), (0, h)):
                    p = [0, 0, 0]; p[a] = plane; p[ua] = u + du; p[va] = v + dv
                    cs.append((part.to_world(p), du, dv))
                if sg < 0:
                    cs = cs[::-1]
                quads.append((cs, len(rects), g, part.group))
                rects.append((w, h)); pixels.append(px)
        pos, W, H = pack(rects)
        img = np.zeros((H, W, 4), dtype=np.uint8)
        for (x, y), (w, h), px in zip(pos, rects, pixels):
            arr = np.array(px, dtype=np.uint8)  # h,w,3
            arr = np.pad(arr, ((1, 1), (1, 1), (0, 0)), mode="edge")
            img[y - 1:y + h + 1, x - 1:x + w + 1, :3] = arr
            img[y - 1:y + h + 1, x - 1:x + w + 1, 3] = 255
        self.parents = {p.group: p.parent for p in self.parts if p.group and p.parent}
        self.pivots = {p.group: p.to_world(p.pivot) for p in self.parts if p.group and p.pivot is not None}
        self.quads, self.pos, self.W, self.H, self.img = quads, pos, W, H, img
        return self

    def save(self, folder, header=None):
        import os
        n = self.name
        Image.fromarray(self.img, "RGBA").save(os.path.join(folder, n + ".png"))
        has_glow = any(q[2] for q in self.quads)
        with open(os.path.join(folder, n + ".mtl"), "w", encoding="utf-8") as f:
            f.write(f"# HeroCraft : {self.title}\n")
            f.write(f"newmtl {n}\nKd 1 1 1\nmap_Kd {n}.png\n")
            if has_glow:
                f.write(f"\nnewmtl {n}_lumiere\nKd 1 1 1\nKe 1 1 1\nmap_Kd {n}.png\nmap_Ke {n}.png\n")
        lines_v, lines_vt, faces = [], [], {}
        vi = 1
        for cs, ri, g, grp in self.quads:
            x, y = self.pos[ri]
            for wp, du, dv in cs:
                lines_v.append("v %.5f %.5f %.5f" % tuple(wp))
                lines_vt.append("vt %.6f %.6f" % ((x + du) / self.W, 1 - (y + dv) / self.H))
            fl = faces.setdefault(grp, {False: [], True: []})[g]
            fl.append(f"f {vi}/{vi} {vi+1}/{vi+1} {vi+2}/{vi+2}")
            fl.append(f"f {vi}/{vi} {vi+2}/{vi+2} {vi+3}/{vi+3}")
            vi += 4
        with open(os.path.join(folder, n + ".obj"), "w", encoding="utf-8") as f:
            f.write(header or f"# HeroCraft, scène du menu principal : {self.title} (unités : blocs)\n")
            f.write(f"mtllib {n}.mtl\n")
            f.write("\n".join(lines_v) + "\n")
            f.write("\n".join(lines_vt) + "\n")
            for grp, fs in faces.items():
                if grp is not None:
                    f.write(f"o {grp}\n")
                    if grp in self.pivots:
                        f.write("# pivot %s %.5f %.5f %.5f\n" % ((grp,) + tuple(self.pivots[grp])))
                    if grp in self.parents:
                        f.write(f"# parent {grp} {self.parents[grp]}\n")
                if fs[False]:
                    f.write(f"usemtl {n}\n" + "\n".join(fs[False]) + "\n")
                if fs[True]:
                    f.write(f"usemtl {n}_lumiere\n" + "\n".join(fs[True]) + "\n")
        return len(self.quads) * 2, (self.W, self.H)
