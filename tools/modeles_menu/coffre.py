from common import *


def build():
    m = Model("coffre", "coffre")
    p = m.part(S)
    # ---- body: planks running along x, 4 texels tall, dark seams
    def body(i, j, k):
        plank = (j - 1) // 4
        if (j - 1) % 4 == 3 and abs(k) < 11 and abs(i) < 15 and (k in (-11, 10) or i in (-15, 14)):
            return tone(WOOD, 0.0)  # seam
        return wood_plank(WOOD, i if k in (-11, 10) else k, plank, i, j, k, seed=11)
    p.box(-15, 15, 1, 16, -11, 11, body)
    # ---- feet
    for x in (-15, 12):
        for z in (-11, 8):
            p.box(x, x + 3, 0, 1, z, z + 3, lambda i, j, k: jitter(IRON, i, j, k, 2, -0.15))
    # ---- domed lid (planks along x), overhangs by one texel
    def lid_top(z):
        a = abs(z + 0.5)
        return 21 if a < 8 else 20 if a < 10 else 19 if a < 11.5 else 18
    for i in range(-16, 16):
        for z in range(-12, 12):
            for j in range(16, lid_top(z)):
                plank = (z + 12) // 4
                c = wood_plank(WOOD, i, plank, i, j, z, seed=23)
                if (z + 12) % 4 == 0 and j == lid_top(z) - 1:
                    c = tone(WOOD, 0.05)
                p.set(i, j, z, c)
    # lid rim (iron band round the lid edge)
    for i in range(-16, 16):
        for z in range(-12, 12):
            if i in (-16, 15) or z in (-12, 11):
                p.set(i, 16, z, jitter(IRON, i, 16, z, 3))
    # ---- corner brackets (L-shaped iron, 1 texel proud)
    for sx in (-1, 1):
        for sz in (-1, 1):
            xe = -16 if sx < 0 else 15
            ze = -12 if sz < 0 else 11
            for j in range(1, 16):
                for d in range(0, 4):
                    xi = xe - sx * d if True else xe
                    p.set(xe - sx * d, j, ze, jitter(IRON, xe, j, d, 4))
                    p.set(xe, j, ze - sz * d, jitter(IRON, xe, j, d, 5))
            for j in (3, 8, 13):  # rivets
                p.set(xe - sx * 2, j, ze + sz, IRON_HI)
                p.set(xe + sx, j, ze - sz * 2, IRON_HI)
    # ---- two iron straps over front, lid and back
    for x0 in (-10, 7):
        for i in range(x0, x0 + 3):
            for j in range(1, 16):
                p.set(i, j, -12, jitter(IRON, i, j, 0, 6))
                p.set(i, j, 11, jitter(IRON, i, j, 1, 6))
            for z in range(-13, 13):
                top = lid_top(min(max(z, -12), 11))
                if -12 <= z <= 11:
                    p.set(i, top, z, jitter(IRON, i, top, z, 7))
                else:
                    for j in range(16, top + 1):
                        p.set(i, j, z, jitter(IRON, i, j, z, 7))
            for j in (4, 10):
                p.set(x0 + 1, j, -13, IRON_HI)
                p.set(x0 + 1, j, 12, IRON_HI)
    # ---- gold lock plate + hasp + keyhole
    for i in range(-3, 3):
        for j in range(10, 16):
            edge = i in (-3, 2) or j in (10, 15)
            p.set(i, j, -13, tone(GOLD, 0.25 if edge else 0.6 + 0.3 * h3(i, j, 1)))
    p.set(-1, 12, -14, tone(GOLD, 0.9)); p.set(0, 12, -14, tone(GOLD, 0.9))
    p.set(-1, 12, -13, hx("#120a05")); p.set(0, 12, -13, hx("#120a05"))
    p.set(-1, 11, -13, hx("#120a05"))
    for i in range(-2, 2):
        for j in range(15, 19):
            p.set(i, j, -14 if j < 17 else -13, tone(GOLD, 0.55 + 0.4 * h3(i, j, 2)))
    # ---- side handles
    for x in (-16, 15):
        for z in range(-4, 4):
            p.set(x, 12, z, jitter(IRON, x, 12, z, 8))
        for j in (10, 11):
            p.set(x, j, -4, jitter(IRON, x, j, 0, 8)); p.set(x, j, 3, jitter(IRON, x, j, 1, 8))
        p.set(x, 13, -5, IRON_HI); p.set(x, 13, 4, IRON_HI)
    return m
