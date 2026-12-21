"""Hero: keep every original piece except the cape (2 quads) and the void crystal (bipyramid),
which are rebuilt as voxel parts and appended to the original OBJ."""
from common import *
import numpy as np
import math, os, re, shutil

HT = 0.42476 / 8          # hero skin texel (head = 8 texels)
SC = HT / 2               # cape texel
SX = HT / 3               # crystal texel

CAPE = R(["#2e0404", "#3d0606", "#4c0808", "#5b0b0b", "#6e1010", "#842018"])
LINING = R(["#1a0a24", "#24102f", "#2e163b", "#3a1d4a"])
HERO_GOLD = R(["#8a6418", "#b8891f", "#f5c542", "#ffe08c"])

# ---- pose: right arm raised in front of the chest, head turned down towards the crystal
# quads (4 vertices each): right-arm skin (incl. its shoulder and hand caps, quads 366-367) + its armour
ARM_QUADS = set(q for g in list(range(53, 61)) + list(range(172, 187)) for q in range(g * 6, g * 6 + 6)) | {366, 367}
HEAD_QUADS = set(range(0, 52 * 6))
_TOP = np.array([0.2333, 0.6405, -0.0717]); _HAND = np.array([0.6795, 0.2152, -0.2010])
_D0 = (_HAND - _TOP) / np.linalg.norm(_HAND - _TOP)
_W0 = np.array([0.69, 0.72, 0.03]); _W0 = _W0 - _D0 * (_W0 @ _D0); _W0 /= np.linalg.norm(_W0)
ARM_PIVOT = _TOP + _D0 * 0.08
HAND_TARGET = np.array([0.36, 0.48, -0.55])
_D1 = (HAND_TARGET - ARM_PIVOT) / np.linalg.norm(HAND_TARGET - ARM_PIVOT)
_W1 = np.array([1.0, 0, 0]); _W1 = _W1 - _D1 * (_W1 @ _D1); _W1 /= np.linalg.norm(_W1)
_F0 = np.stack([_D0, _W0, np.cross(_D0, _W0)], 1); _F1 = np.stack([_D1, _W1, np.cross(_D1, _W1)], 1)
ARM_R = _F1 @ _F0.T
HAND_NEW = ARM_PIVOT + ARM_R @ (_HAND - ARM_PIVOT)
NECK = np.array([0.0, 0.69, -0.13])
HEAD_R = rot("y", -24) @ rot("x", -18)
CRYSTAL_C = HAND_NEW + np.array([0.03, 0.27, -0.04])

VOID_LAYERS = [  # (max e, ramp)  -- from the outside in, like the reference
    (1.00, R(["#c76ac3", "#e08ad9", "#f0a9e8", "#ffd2f5"])),
    (0.84, R(["#a3409f", "#b955b8", "#cc6dcb"])),
    (0.70, R(["#6e2a8f", "#7f33a6", "#8f3fb8"])),
    (0.55, R(["#3a1466", "#45197a", "#521f8c"])),
    (0.40, R(["#120626", "#170830", "#1d0b3a", "#240e45"])),
]


def cape_segment(m, top, bottom, hw0, hw1, k_off, nseg, last):
    top = np.array(top); bottom = np.array(bottom)
    ek = bottom - top; L = np.linalg.norm(ek); ek /= L
    ex = np.array([1.0, 0, 0]); ej = np.cross(ek, ex)
    p = m.part(SC, Rm=np.stack([ex, ej, ek], 1), T=top)
    n = int(round(L / SC))
    for k in range(n + (0 if last else 1)):
        kk = k + k_off                         # running index down the whole cape
        hw = hw0 + (hw1 - hw0) * k / max(1, n)
        for i in range(-int(math.ceil(hw)) - 1, int(math.ceil(hw)) + 1):
            x = i + 0.5
            if abs(x) > hw:
                continue
            # folds deepen towards the hem; always outwards from the original plane
            amp = 0.6 + 1.6 * kk / 38.0
            f = int(round(amp * (0.5 + 0.5 * math.sin(x * 2 * math.pi / 7.0 + 0.6 * math.sin(kk / 6.0)))))
            ridge = math.cos(x * 2 * math.pi / 7.0 + 0.6 * math.sin(kk / 6.0))
            hem = last and k >= n - 2
            if hem and h3(i, kk, 0, 401) < 0.45 and k == n - 1:
                continue                                         # tattered hem
            t = 0.55 + 0.25 * ridge + 0.12 * (h3(i, kk, 0, 402) - 0.5) - 0.12 * (kk / 38.0)
            outer = tone(CAPE, t)
            if abs(x) > hw - 1:
                outer = tone(HERO_GOLD, 0.55 + 0.3 * h3(i, kk, 1, 403))  # gold edging down both sides
            if last and k in (n - 4, n - 3):
                outer = tone(HERO_GOLD, 0.45 + 0.4 * h3(i, kk, 2, 404))  # embroidered band above the hem
            # crest on the back: a small violet diamond (echoes the crystal)
            cy = 11
            if abs(kk - cy) + abs(x) * 1.4 <= 4.2 and nseg == 0:
                d = abs(kk - cy) + abs(x) * 1.4
                outer = tone(HERO_GOLD, 0.7) if d > 3.2 else (hx("#9e47ff") if d > 1.6 else hx("#e2c6ff"))
            p.set(i, f, k, tone(LINING, 0.4 + 0.5 * (h3(i, kk, 3, 405) - 0.5)))
            p.set(i, f + 1, k, outer)
            for g in range(0, f):                 # fill under a fold so the cloth stays closed
                p.set(i, g, k, tone(LINING, 0.2))
    return p, n


def build_parts():
    m = Model("heros-details", "héros : cape et cristal du néant")
    # ---- cape, along the original two quads, slightly flaring
    p1, n1 = cape_segment(m, (0, 0.65651, 0.09045), (0, 0.10594, 0.21610), 0.35042 / SC, 0.38228 / SC, 0, 0, False)
    cape_segment(m, (0, 0.10594, 0.21610), (0, -0.21386, 0.51610), 0.38228 / SC, 0.405 / SC, n1, 1, True)
    # rolled collar + two gold clasps at the shoulders
    for i in range(-14, 14):
        for j in range(0, 3):
            if (i + 0.5) ** 2 / 196 + ((j - 1.2) ** 2) / 2.5 <= 1:
                p1.set(i, j, -1, tone(CAPE, 0.35 + 0.4 * h3(i, j, 9, 406) + 0.15 * (j == 2)))
                p1.set(i, j, 0, tone(CAPE, 0.3 + 0.4 * h3(i, j, 10, 407)))
    for cx in (-12, 11):
        for a in range(2):
            for b in range(2):
                p1.set(cx + a, 3, -1 + b, tone(HERO_GOLD, 0.6 + 0.35 * ((a + b) % 2)))
        p1.set(cx + (1 if cx < 0 else 0), 4, 0, hx("#9e47ff"))
    # ---- void crystal (almond portal, pink rim -> violet -> void), with floating motes
    # floats just above the raised hand, tilted back towards the hero's eyes
    q = m.part(SX, Rm=rot("x", 16) @ rot("z", -6), T=CRYSTAL_C, origin=(0.5, 0.5, 0.5))
    RX, RY = 7.2, 13.0

    def inside(x, y, s):
        if s <= 0:
            return False
        yy = abs(y) / (RY * s)
        if yy >= 1:
            return False
        return abs(x) <= RX * s * (1 - yy ** 1.7) ** 0.75

    for i in range(-9, 10):
        for j in range(-14, 15):
            if not inside(i, j, 1.0):
                continue
            lo, hi = 0.0, 1.0                     # smallest almond scale containing the cell
            for _ in range(14):
                mid = (lo + hi) / 2
                if inside(i, j, mid):
                    hi = mid
                else:
                    lo = mid
            e = hi
            ramp = VOID_LAYERS[0][1]
            for lim, rp in VOID_LAYERS:
                if e <= lim:
                    ramp = rp
            lit = 0.18 if (i - j) < -3 else (-0.2 if (i - j) > 4 else 0)   # light from the top-left
            t = 0.5 + lit + 0.3 * (h3(i, j, 0, 410) - 0.5)
            col = tone(ramp, t)
            if e <= 0.40 and h3(i, j, 1, 411) < 0.06:
                col = hx("#c9a3ff")                                     # specks in the void
            depth = 2 if e > 0.84 else 1 if e > 0.55 else 0             # rim stands proud, void recessed
            for k in range(-depth, depth + 1):
                c = col
                if abs(k) == depth and depth > 0 and e > 0.84 and h3(i, j, k, 412) < 0.25:
                    c = tone(ramp, 0.95)                                # glints on the rim
                q.set(i, j, k, c, glow=True)
    MOTE = R(["#8f63d9", "#b48cff", "#cfb0ff", "#efe2ff"])
    motes = [(-13, 6, -3, 2), (12, -3, -4, 2), (-10, -11, 3, 2), (14, 10, 2, 1), (3, 18, -2, 2), (-4, -19, -1, 1),
             (16, -14, 0, 1), (-16, 15, 1, 1), (9, 15, 4, 1)]
    for (x, y, z, s) in motes:
        for a in range(s):
            for b in range(s):
                for c in range(s):
                    lit = (a == 0 and b == s - 1)
                    q.set(x + a, y + b, z + c, tone(MOTE, 0.95 if lit else 0.55), glow=True)
        if s == 2:  # soft halo: one texel on each face, dimmer
            for (dx, dy, dz) in ((-1, 0, 0), (2, 1, 1), (0, 2, 0), (1, -1, 1), (0, 1, -1), (1, 0, 2)):
                q.set(x + dx, y + dy, z + dz, tone(MOTE, 0.25), glow=True)
    return m


def build_hero(src_dir, out_dir):
    m = build_parts().build()
    m.save(out_dir)                        # writes heros-details.obj/.mtl/.png
    det = open(os.path.join(out_dir, "heros-details.obj"), encoding="utf-8").read().splitlines()
    # original hero minus the last 56 vertices (cape + crystal) and their faces
    CUT = 6480
    out, nv = [], 0
    lines = open(os.path.join(src_dir, "heros.obj"), encoding="utf-8").read().splitlines()
    vcount = vtcount = 0
    skip_mat = {"couleur_5b0b0b", "couleur_4c0808", "couleur_7e39cc", "couleur_9e47ff"}
    cur = None
    for ln in lines:
        if ln.startswith("v "):
            vcount += 1
            if vcount > CUT:
                continue
            qd = (vcount - 1) // 4
            if qd in ARM_QUADS or qd in HEAD_QUADS:
                v = np.array([float(x) for x in ln.split()[1:4]])
                if qd in ARM_QUADS:
                    v = ARM_PIVOT + ARM_R @ (v - ARM_PIVOT)
                else:
                    v = NECK + HEAD_R @ (v - NECK)
                ln = "v %.5f %.5f %.5f" % tuple(v)
        elif ln.startswith("vt "):
            vtcount += 1
            if vtcount > CUT:
                continue
        elif ln.startswith("usemtl "):
            cur = ln.split()[1]
            if cur in skip_mat:
                continue
        elif ln.startswith("f "):
            if cur in skip_mat:
                continue
            assert all(int(t.split("/")[0]) <= CUT for t in ln.split()[1:]), ln
        out.append(ln)
    out[0] = "# HeroCraft, scène du menu principal : heros (unités : blocs) — cape et cristal du néant redessinés, bras levé vers le cristal"
    for ln in det:
        if ln.startswith("v ") or ln.startswith("vt ") or ln.startswith("usemtl "):
            out.append(ln)
        elif ln.startswith("f "):
            parts = []
            for t in ln.split()[1:]:
                a, b = t.split("/")
                parts.append(f"{int(a) + CUT}/{int(b) + CUT}")
            out.append("f " + " ".join(parts))
    open(os.path.join(out_dir, "heros.obj"), "w", encoding="utf-8").write("\n".join(out) + "\n")
    mtl = open(os.path.join(src_dir, "heros.mtl"), encoding="utf-8").read()
    for name in ("couleur_5b0b0b", "couleur_4c0808", "couleur_7e39cc", "couleur_9e47ff"):
        mtl = re.sub(r"newmtl %s\nKd [^\n]*\n\n?" % name, "", mtl)
    extra = open(os.path.join(out_dir, "heros-details.mtl"), encoding="utf-8").read().split("\n", 1)[1]
    open(os.path.join(out_dir, "heros.mtl"), "w", encoding="utf-8").write(mtl.rstrip() + "\n\n" + extra)
    shutil.copy(os.path.join(src_dir, "heros.png"), os.path.join(out_dir, "heros.png"))
    os.remove(os.path.join(out_dir, "heros-details.obj")); os.remove(os.path.join(out_dir, "heros-details.mtl"))
    return m


if __name__ == "__main__":
    build_hero("/home/claude/src", "/home/claude/new")
