from common import *
import numpy as np


def build():
    m = Model("reserve-de-bois", "réserve de bois")
    Rp = rot("y", -17.5)
    r = 2.9
    logs = [  # (y, z, x-offset, half-length in texels, seed)
        (0.093, -0.19, 0.02, 12, 71), (0.093, 0.0, -0.03, 13, 72), (0.093, 0.19, 0.01, 12, 73),
        (0.265, -0.095, 0.03, 12, 74), (0.265, 0.095, -0.02, 13, 75),
    ]
    for y, z, dx, hl, sd in logs:
        p = m.part(S, Rm=Rp @ rot("y", 90), T=Rp @ np.array([dx, y, z]))
        log(p, r, -hl, hl, seed=sd, moss=(sd == 72))
    # a split quarter leaning on the pile, showing pale inner wood
    q = m.part(S, Rm=Rp @ rots(("z", 0), ("y", 90), ("x", 0)), T=Rp @ np.array([0.0, 0.36, 0.0]))
    for i in range(-3, 3):
        for j in range(0, 3):
            for k in range(-10, 10):
                if (i + 0.5) ** 2 + (j + 0.5) ** 2 > 9:
                    continue
                top = j == 2 or (i + 0.5) ** 2 + (j + 1.5) ** 2 > 9
                c = jitter(BARK, i, j, k, 76) if (j == 0 or abs(i + 0.5) > 2) and not top else wood_plank(WOOD_L, k, 0, i, j, k, seed=77)
                if k in (-10, 9):
                    c = tone(ENDGRAIN, 0.6 if (i + j) % 2 else 0.4)
                q.set(i, j, k, c)
    return m
