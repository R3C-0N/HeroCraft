from common import *


def build():
    m = Model("lanterne", "lanterne")
    p = m.part(S, origin=(0.5, 0, 0.5))
    GLASS = R(["#c9762a", "#e39a3e", "#ffc672", "#ffd98f", "#ffeab8"])
    iron = lambda i, j, k: jitter(IRON, i, j, k, 21, -0.1)
    # base: two stepped plates + little feet
    p.box(-4, 5, 0, 1, -4, 5, lambda i, j, k: iron(i, j, k) if not (abs(i) == 4 and abs(k) == 4) else None)
    for x in (-4, 4):
        for z in (-4, 4):
            p.set(x, 0, z, tone(IRON, 0.1))
    p.box(-3, 4, 1, 2, -3, 4, iron)
    # posts
    for x in (-3, 3):
        for z in (-3, 3):
            p.box(x, x + 1, 2, 8, z, z + 1, lambda i, j, k: tone(IRON, 0.55 if j % 2 else 0.4))
    # glowing panes with a cross bar and a candle-shaped hot spot
    def pane(a, j):
        if j == 5:
            return None
        heat = 1.0 - 0.18 * abs(a) - 0.12 * abs(j - 4)
        return tone(GLASS, heat + 0.15 * (h3(a, j, 3) - 0.5))
    for j in range(2, 8):
        for a in range(-2, 3):
            for (x, z) in ((a, -3), (a, 3), (-3, a), (3, a)):
                c = pane(a, j)
                if c is None:
                    p.set(x, j, z, tone(IRON, 0.45))
                else:
                    p.set(x, j, z, c, glow=True)
    p.box(-2, 3, 2, 8, -2, 3, tone(GLASS, 0.6), glow=True)  # inside (hidden, keeps it solid)
    # roof
    p.box(-4, 5, 8, 9, -4, 5, iron)
    p.box(-3, 4, 9, 10, -3, 4, lambda i, j, k: tone(IRON, 0.3 + 0.4 * ((i + k) % 2)))
    p.box(-2, 3, 10, 11, -2, 3, iron)
    for x in (-4, 4):  # drip edge rivets
        for z in (-4, 0, 4):
            p.set(x, 8, z, IRON_HI); p.set(z, 8, x, IRON_HI)
    p.box(-1, 2, 11, 12, -1, 2, tone(IRON, 0.6))
    # handle ring
    for (x, y) in ((-2, 12), (-2, 13), (-1, 14), (0, 14), (1, 14), (2, 13), (2, 12)):
        p.set(x, y, 0, tone(IRON, 0.7 if y == 14 else 0.45))
    return m
