from common import *
import numpy as np
import math

H, W = 1.75, 1.25                     # ridge height, half width at the ground (tent frame)
EX = np.array([0.9438011, 0.0, 0.330514]); EZ = np.array([-0.330514, 0.0, 0.9438011])
RT = np.stack([EX, np.array([0, 1.0, 0]), EZ], 1)
C = np.array([-0.02, 0.0, 0.055])
MUD = R(["#3a2e20", "#4a3b2a", "#5a4934"])
DARK = R(["#0b0907", "#100d0a", "#16120e", "#1c1712"])
PATCH_A = R(["#7e7456", "#8f8463", "#a09571", "#b0a57f"])
PATCH_B = R(["#4f5236", "#5c5f3f", "#6a6d49"])
RUNE_GOLD = R(["#c98a22", "#e8ae3c", "#ffd36a", "#ffeaa8"])


def rune_at(i, k, side):
    """bande de runes dorées lumineuses en haut de chaque pan : True si (i, k) est un trait."""
    if not 14 <= i <= 18:
        return False
    kk = k + 43
    slot, x = kk // 8, kk % 8
    if x >= 3 or slot > 10:
        return False
    g = RUNES[int(h3(slot, side, 0, 360) * len(RUNES))]
    return g[i - 14][x] == "#"


def tpart(m, Rl=np.eye(3), Tl=(0, 0, 0), origin=(0, 0, 0)):
    return m.part(S, Rm=RT @ Rl, T=RT @ np.array(Tl, dtype=float) + C, origin=origin)


def canvas_col(i, k, side):
    """i: texels down the slope from the ridge (0..68), k: texels along the ridge (-45..44)."""
    t = 0.5 + 0.22 * (h3(i, side, k, 301) - 0.5) + 0.05 * ((i + k) % 2)
    t += 0.08 * (h3(k // 3, side, 0, 302) - 0.5)                       # long weave variation
    ramp = CANVAS
    if h3(k, side, 7, 303) < 0.09 and 8 < i < 30 + 20 * h3(k, side, 8, 304):
        t -= 0.18                                                       # rain streaks
    if side == 1 and 24 <= i <= 36 and -12 <= k <= 1:
        ramp = PATCH_A; t = 0.45 + 0.3 * (h3(i, k, 1, 305) - 0.5)
        if i in (24, 36) or k in (-12, 1):
            return tone(ROPE, 0.7) if (i + k) % 2 == 0 else tone(PATCH_A, 0.1)
    if side == -1 and 40 <= i <= 50 and 6 <= k <= 19:
        ramp = PATCH_B; t = 0.45 + 0.3 * (h3(i, k, 2, 306) - 0.5)
        if i in (40, 50) or k in (6, 19):
            return tone(ROPE, 0.7) if (i + k) % 2 == 0 else tone(PATCH_B, 0.05)
    c = tone(ramp, t)
    if k in (-24, -2, 19):                                              # sewn seams
        c = tone(CANVAS, 0.05)
    elif k in (-25, -23, -3, -1, 18, 20) and i % 3 == 0:
        c = tone(ROPE, 0.85)
    if i < 2:
        c = tone(CANVAS, 0.15 + 0.1 * h3(i, k, 3, 307))                 # ridge reinforcement
    if abs(k) >= 44:
        c = tone(CANVAS, 0.12)                                          # side hems
    if i > 56:
        dirt = (i - 56) / 12.0 + 0.4 * (h3(i, k, side, 308) - 0.5)
        if dirt > 0.45:
            c = tone(MUD, h3(i, k, side, 309)) if dirt > 0.8 else mix(c, tone(MUD, 1), 0.5)
    if i >= 67:
        c = tone(MUD, 0.2)
    return c


def build():
    m = Model("tente", "tente")
    slope = math.hypot(W, H)
    n_s = int(round(slope / S))
    u = np.array([W, -H, 0]) / slope; nrm = np.array([H, W, 0]) / slope
    for side in (1, -1):
        su = u * np.array([side, 1, 1]); sn = nrm * np.array([side, 1, 1])
        Rl = np.stack([su, sn, np.cross(su, sn)], 1)
        p = tpart(m, Rl, (0, H, 0))
        flip = np.cross(su, sn)[2] < 0
        for i in range(n_s):
            for kk in range(-45, 45):
                k = -kk - 1 if flip else kk
                if rune_at(i, kk, side):
                    p.set(i, 0, k, tone(RUNE_GOLD, 0.3 + 0.7 * h3(i, kk, side, 361)), glow=True)
                else:
                    p.set(i, 0, k, canvas_col(i, kk, side))
        # reinforced grommets where the side ropes pull
        gi = int(round((H - 0.8) / H * n_s))
        for kz in (-27, 23):
            k0 = -kz - 1 if flip else kz
            for a in range(-1, 2):
                for b in range(-1, 2):
                    p.set(gi + a, 0, k0 + b, tone(LEATHER, 0.6 + 0.2 * h3(a, b, kz, 1)))
            p.set(gi, 1, k0, IRON_HI)
    # ---- gables: closed back with a vent, front with a doorway
    def gable(kz, door):
        p = tpart(m, origin=(0.5, 0, 0))
        for j in range(0, int(H / S)):
            y = (j + 0.5) * S
            half = W * (1 - y / H) - 0.5 * S
            for i in range(-41, 42):
                x = i * S
                if abs(x) > half:
                    continue
                if door and abs(x) <= 0.78 * (1 - y / 1.55):
                    continue
                c = tone(CANVAS, 0.65 + 0.2 * (h3(i, j, kz, 311) - 0.5) + 0.04 * ((i + j) % 2))
                if i == 0 and not door:
                    c = tone(CANVAS, 0.1)
                elif abs(i) == 1 and not door and j % 3 == 0:
                    c = tone(ROPE, 0.85)
                if not door and 44 <= j <= 49 and abs(i) <= (49 - j) // 1 - 1 and abs(i) <= 3:
                    c = tone(DARK, 0.4 + 0.3 * ((i + j) % 2))            # vent mesh
                if j < 3:
                    c = tone(MUD, h3(i, j, kz, 312))
                p.set(i, j, kz, c)
    gable(-46, False)
    gable(45, True)
    # dark interior wall + ground cloth (reads as depth through the doorway)
    p = tpart(m, origin=(0.5, 0, 0))
    for j in range(0, int(H / S)):
        half = W * (1 - (j + 0.5) * S / H) - 1.5 * S
        for i in range(-40, 41):
            if abs(i * S) <= half:
                p.set(i, j, 30, tone(DARK, 0.3 + 0.4 * h3(i, j, 30, 313)))
    for i in range(-36, 37):
        for k in range(31, 45):
            p.set(i, 0, k, tone(DARK, 0.6 + 0.3 * h3(i, 0, k, 314)) if abs(i) < 34 else tone(LEATHER, 0.3))
    # ---- rolled-up door flaps, tied with rope
    for s in (1, -1):
        B = np.array([s * 0.92, 0.22, 1.47]); P = np.array([s * 0.22, 1.43, 1.47])
        d = P - B; L = np.linalg.norm(d); ey = d / L
        ex = np.array([0, 0, 1.0]); ex = np.cross(ey, ex); ex /= np.linalg.norm(ex)
        Rl = np.stack([ex, np.cross(ey, ex), ey], 1)
        p = tpart(m, Rl, B)
        nl = int(L / S)
        def roll(i, j, k, dd, is_end, nl=nl, s=s):
            if is_end:
                return (tone(CANVAS, 0.85) if int(dd * 1.6) % 2 else tone(CANVAS, 0.3)), False
            if abs(k - nl // 2) <= 1:
                return tone(ROPE, 0.5 + 0.4 * ((i + j + k) % 2)), False
            a = math.atan2(j + 0.5, i + 0.5)
            fold = int((a + math.pi) * 2.2 + k * 0.15) % 3 == 0
            return tone(CANVAS, 0.35 + 0.3 * h3(i, j, k, 320) - (0.2 if fold else 0)), False
        log(p, 2.6, 0, nl, seed=321, char=roll)
    # ---- poles, ridge pole, pennant
    for zc in (-1.37, 1.37):
        p = tpart(m, Tl=(0, 0, zc))
        for j in range(-2, 60):
            for i in (-1, 0):
                for k in (-1, 0):
                    p.set(i, j, k, wood_plank(WOOD_L, j, i * 2 + k, i, j, k, seed=330))
        p.set(-1, 60, -1, tone(WOOD_L, 0.9)); p.set(0, 60, 0, tone(WOOD_L, 0.6))
        p.set(-1, 60, 0, tone(WOOD_L, 0.7)); p.set(0, 60, -1, tone(WOOD_L, 0.8))
    p = tpart(m)
    for k in range(-47, 47):
        for i in (-1, 0):
            for j in (56, 57):
                p.set(i, j, k, wood_plank(WOOD_L, k, i + j, i, j, k, seed=331))
        if k % 12 == 0:
            for i in (-2, 1):
                p.set(i, 56, k, tone(ROPE, 0.6))
    p = tpart(m, Tl=(0, 0, 1.37), origin=(0, 0, 0.5))
    FLAG = R(["#4c0808", "#6b0f0f", "#8a1a14", "#a8261a"])
    for a in range(0, 11):
        for b in range(0, 6 - a // 2):
            y = 61 - b
            p.set(1 + a, y, 0, tone(GOLD, 0.6) if b == 0 else tone(FLAG, 0.3 + 0.6 * h3(a, b, 0, 340) - 0.1 * (a % 3 == 0)))
    for j in range(55, 62):
        p.set(0, j, 0, tone(WOOD_L, 0.6)) if not (-1 <= 0 <= 0) else None
    # ---- guy ropes and pegs
    def rope(A, B, sd):
        A = np.array(A, dtype=float); B = np.array(B, dtype=float)
        d = B - A; L = np.linalg.norm(d); ey = d / L
        ref = np.array([0, 1.0, 0]) if abs(ey[1]) < 0.9 else np.array([1.0, 0, 0])
        ex = np.cross(ey, ref); ex /= np.linalg.norm(ex)
        p = tpart(m, np.stack([ex, ey, np.cross(ex, ey)], 1), A, origin=(0.5, 0, 0.5))
        for j in range(int(L / S) + 1):
            p.set(0, j, 0, tone(ROPE, 0.75 if j % 2 else 0.35))
    def peg(x, z, sd):
        p = tpart(m, Rl=rot("z", 8 if x > 0 else -8) if x else rot("x", 8 if z > 0 else -8), Tl=(x, 0, z))
        for j in range(-2, 4):
            for i in (-1, 0):
                p.set(i, j, 0, wood_plank(WOOD_L, j, i, i, j, 0, seed=sd))
        p.set(-1, 4, 0, tone(WOOD_L, 0.9)); p.set(0, 4, 0, tone(WOOD_L, 0.9))
        p.set(-2, 3, 0, tone(WOOD_L, 0.5)); p.set(1, 3, 0, tone(WOOD_L, 0.5))
    rope((0, 1.84, 1.40), (0, 0.10, 2.31), 1); peg(0, 2.32, 351)
    rope((0, 1.84, -1.40), (0, 0.10, -2.24), 2); peg(0, -2.25, 352)
    for sx in (1, -1):
        for z in (-0.84, 0.72):
            rope((sx * 0.70, 0.80, z), (sx * 1.68, 0.10, z), 3); peg(sx * 1.69, z, 353)
    return m
