from common import *


def build():
    m = Model("buche", "bûche")
    p = m.part(S, T=(0, 0.3, 0))
    log(p, 9.6, -30, 31, seed=61, moss=True)
    # axe notch on top near one end: carve a wedge and show fresh wood
    for k in range(14, 21):
        depth = 3 - abs(k - 17) // 2
        for i in range(-3, 3):
            for j in range(9 - depth, 10):
                p.rm(i, j, k)
            p.set(i, 9 - depth - 1, k, wood_plank(WOOD_L, k, 0, i, 0, k, seed=62))
    # branch stub on the side
    b = m.part(S, Rm=rots(("x", -20), ("y", 90)), T=(0.27, 0.36, 0.28))
    log(b, 2.6, 0, 5, seed=63, ends=(False, True))
    b2 = m.part(S, Rm=rots(("x", 30), ("y", -90)), T=(-0.27, 0.22, -0.4))
    log(b2, 1.8, 0, 3, seed=64, ends=(False, True))
    return m
