import sys, os, math
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from voxlib import *  # noqa

S = 1 / 32.0  # one texel = 1/32 block

WOOD = R(["#3b2210", "#4f2e15", "#603a1c", "#6e4421", "#7d4e27"])
WOOD_L = R(["#5e3b1c", "#74492a", "#8a5a33", "#9c6a3d", "#b07c49"])          # fresh-cut / planks light
DARKWOOD = R(["#140e09", "#1d150e", "#261b12", "#2f2216", "#3a2a1b"])       # bark / charred
BARK = R(["#1a120b", "#241910", "#2e2015", "#3a2a1b", "#4a3622"])
ENDGRAIN = R(["#5c3f22", "#6e4d2b", "#846038", "#977046", "#a98255"])
IRON = R(["#24262a", "#33363b", "#3d3f44", "#50535a", "#666a72"])
IRON_HI = hx("#8a8f98")
GOLD = R(["#7a4f17", "#a06d22", "#cc9333", "#e2ab47", "#f5cf72"])
STEEL = R(["#6f7680", "#8b929c", "#a6adb7", "#bfc5ce", "#dde2e8"])
LEATHER = R(["#2e170a", "#3d1e0f", "#4c2814", "#5c321a", "#6b3d22"])
RED = R(["#3a0606", "#4c0a0a", "#5e0d0d", "#6b0f0f", "#821818"])
CANVAS = R(["#5e503a", "#6e5e44", "#7f6d51", "#8f7c5e", "#a08d6d"])
ROPE = R(["#6e5a3c", "#85704d", "#9e845b", "#b39a6f", "#c7b085"])
STONE = R(["#1c1c1f", "#232326", "#2b2b2e", "#343438", "#404045", "#4d4d53"])
MOSS = R(["#2f4a1c", "#3d5e22", "#4c7029"])


def wood_plank(ramp, along, plank, i, j, k, seed=1, streak=3):
    """grain streaks along one axis; `along` is the coordinate that varies along the plank."""
    t = 0.5 + 0.45 * (h3(plank, streak and along // streak, seed) - 0.5) \
        + 0.35 * (h3(i, j, k, seed + 7) - 0.5) + 0.25 * (h3(plank, 0, seed + 3) - 0.5)
    return tone(ramp, t)


def jitter(ramp, i, j, k, seed=0, bias=0.0, spread=0.8):
    return tone(ramp, 0.5 + bias + spread * (h3(i, j, k, seed) - 0.5))


def log(p, r, z0, z1, seed=0, bark=BARK, end=ENDGRAIN, moss=False, char=None, ends=(True, True)):
    """Round log along local z, centred on the z axis (cell centres at i+0.5)."""
    n = int(math.ceil(r)) + 1
    nstripe = max(8, int(round(2 * math.pi * r / 2)))
    crack = h3(seed, 1, 2) * 2 * math.pi
    for i in range(-n, n):
        for j in range(-n, n):
            x, y = i + 0.5, j + 0.5
            d = math.hypot(x, y)
            if d > r:
                continue
            ang = math.atan2(y, x)
            for k in range(z0, z1):
                is_end = (k == z0 and ends[0]) or (k == z1 - 1 and ends[1])
                if is_end and d <= r - 1:
                    if d < 0.9:
                        c = tone(end, 0.05)
                    elif abs(((ang - crack + math.pi) % (2 * math.pi)) - math.pi) < 0.25 and d > 1.5:
                        c = tone(end, 0.0)
                    else:
                        ring = int(d * 1.25 + 0.6 * h3(i, j, seed))
                        c = tone(end, 0.75 if ring % 2 else 0.4)
                        if d > r - 2:
                            c = tone(end, 0.2)  # sapwood/cambium
                else:
                    s = int((ang + math.pi) / (2 * math.pi) * nstripe)
                    furrow = h3(s, (k + s * 7) // 5, seed) < 0.35
                    lit = 0.15 if y > 0 else -0.1
                    c = tone(bark, (0.1 if furrow else 0.55 + 0.35 * (h3(i, j, k, seed + 1) - 0.5)) + lit)
                    if moss and y > r * 0.55 and h3(i // 2, k // 3, seed + 5) < 0.3:
                        c = tone(MOSS, h3(i, j, k, seed + 6))
                if char is not None:
                    c2 = char(i, j, k, d, is_end)
                    if c2 is not None:
                        p.set(i, j, k, c2[0], glow=c2[1])
                        continue
                p.set(i, j, k, c)


# runes : petits glyphes 3 x 5 (« # » = trait lumineux)
RUNES = [
    ["#.#", "##.", "#..", "#..", "#.."],
    ["###", "#..", "##.", "#..", "###"],
    [".#.", "###", ".#.", "#.#", "#.#"],
    ["#..", "##.", "#.#", "##.", "#.."],
    ["#.#", "#.#", ".#.", "#.#", "#.#"],
    ["###", ".#.", ".#.", "#.#", "###"],
    ["#.#", "###", "#.#", "#..", "#.."],
    [".##", "#..", ".#.", "..#", "##."],
]
