#!/usr/bin/env python3
"""Dessine les textures des effets de compétences (assets/effects/textures/).

Chaque texture est dessinée en 1024 px puis réduite en 256 px (lissage Lanczos) : des bords nets
et sans escalier, même étirés sur une grande partie de l'écran. Blanc sur fond transparent (le
jeu les teinte), sauf l'éclat, ombré sur une moitié.

    python3 tools/textures_effets.py            # réécrit toutes les textures
    python3 tools/textures_effets.py rune star  # seulement celles-ci
"""

import math
import random
import sys
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw, ImageFilter

BIG = 1024
OUT = 256
DIR = Path(__file__).resolve().parent.parent / "assets" / "effects" / "textures"


def grid():
    """Coordonnées centrées, de -1 à 1"""
    t = (np.arange(BIG) + 0.5) / BIG * 2.0 - 1.0
    return np.meshgrid(t, t)


def white(alpha):
    """Image blanche d'opacité `alpha` (tableau de 0 à 1)"""
    a = (np.clip(alpha, 0.0, 1.0) * 255.0).astype(np.uint8)
    rgba = np.full((BIG, BIG, 4), 255, np.uint8)
    rgba[..., 3] = a
    return Image.fromarray(rgba, "RGBA")


def mask_image():
    return Image.new("L", (BIG, BIG), 0)


def from_mask(mask, blur=0.0):
    if blur > 0.0:
        mask = mask.filter(ImageFilter.GaussianBlur(blur))
    return white(np.asarray(mask, np.float32) / 255.0)


def noise(seed, octaves=5):
    """Bruit fractal lisse, de 0 à 1"""
    rng = np.random.default_rng(seed)
    total = np.zeros((BIG, BIG), np.float32)
    amp, norm = 1.0, 0.0
    for o in range(octaves):
        cells = 4 * 2**o
        small = rng.random((cells, cells)).astype(np.float32)
        layer = np.asarray(Image.fromarray((small * 255).astype(np.uint8), "L").resize((BIG, BIG), Image.BICUBIC), np.float32) / 255.0
        total += layer * amp
        norm += amp
        amp *= 0.5
    return total / norm


def soft():
    x, y = grid()
    r = np.hypot(x, y)
    return white(np.exp(-((r / 0.42) ** 2)) * np.clip((1.0 - r) / 0.15, 0, 1))


def spark():
    x, y = grid()
    r = np.hypot(x, y)
    core = np.exp(-((r / 0.16) ** 2))
    glow = np.exp(-((r / 0.45) ** 2)) * 0.35
    fade = np.clip(1.0 - r, 0, 1)
    rays = (np.exp(-((y / 0.018) ** 2)) * np.clip(1 - np.abs(x), 0, 1) ** 1.5 + np.exp(-((x / 0.018) ** 2)) * np.clip(1 - np.abs(y), 0, 1) ** 1.5)
    return white(np.maximum(core, glow * fade) + rays * 0.9)


def flame():
    x, y = grid()
    # Goutte : large en bas, effilée en haut
    yy = (y + 1.0) / 2.0  # 0 en haut, 1 en bas
    half = 0.22 * np.sin(np.clip(yy, 0, 1) * math.pi) ** 0.8 * (0.35 + 0.65 * yy)
    inside = np.clip((half - np.abs(x)) / 0.06, 0, 1) * np.clip((0.97 - np.abs(y)) / 0.08, 0, 1)
    core = np.clip((half * 0.45 - np.abs(x)) / 0.05, 0, 1) * 0.25
    return white(inside * (0.75 + core))


def smoke():
    x, y = grid()
    r = np.hypot(x, y)
    n = noise(7)
    blob = np.clip((0.78 + (n - 0.5) * 0.7 - r) / 0.25, 0, 1)
    return white(blob * (0.35 + 0.45 * n))


def shard():
    pts = [(BIG / 2, 20), (BIG * 0.79, BIG / 2), (BIG / 2, BIG - 20), (BIG * 0.21, BIG / 2)]
    img = Image.new("RGBA", (BIG, BIG), (255, 255, 255, 0))
    d = ImageDraw.Draw(img)
    d.polygon(pts, fill=(255, 255, 255, 255))
    d.polygon([pts[0], pts[1], pts[2]], fill=(214, 214, 220, 255))
    # Un filet clair sur l'arête
    d.line([pts[0], pts[2]], fill=(255, 255, 255, 255), width=10)
    return img


def star_polygon(points, outer, inner, rotation=-math.pi / 2, center=(BIG / 2, BIG / 2)):
    out = []
    for i in range(points * 2):
        a = rotation + i * math.pi / points
        r = outer if i % 2 == 0 else inner
        out.append((center[0] + math.cos(a) * r, center[1] + math.sin(a) * r))
    return out


def star():
    m = mask_image()
    ImageDraw.Draw(m).polygon(star_polygon(5, BIG * 0.48, BIG * 0.2), fill=255)
    return from_mask(m, 1.5)


def rune():
    """Cercle magique : double anneau, glyphes entre les anneaux, pentagramme et anneau intérieur"""
    m = mask_image()
    d = ImageDraw.Draw(m)
    c = BIG / 2

    def ring(r, w):
        d.ellipse([c - r, c - r, c + r, c + r], outline=255, width=w)

    ring(BIG * 0.485, 16)
    ring(BIG * 0.455, 6)
    ring(BIG * 0.365, 10)
    ring(BIG * 0.335, 4)
    ring(BIG * 0.13, 6)
    # Graduations sur l'anneau extérieur
    for i in range(72):
        a = i * math.tau / 72
        r0, r1 = BIG * 0.455, BIG * (0.44 if i % 6 else 0.425)
        d.line([(c + math.cos(a) * r0, c + math.sin(a) * r0), (c + math.cos(a) * r1, c + math.sin(a) * r1)], fill=255, width=4)
    # Pentagramme et étoile intérieure
    rp = BIG * 0.335
    tips = [(c + math.cos(-math.pi / 2 + i * math.tau / 5) * rp, c + math.sin(-math.pi / 2 + i * math.tau / 5) * rp) for i in range(5)]
    for i in range(5):
        d.line([tips[i], tips[(i + 2) % 5]], fill=255, width=9)
    hexa = star_polygon(6, BIG * 0.12, BIG * 0.07, rotation=0)
    d.line(hexa + [hexa[0]], fill=255, width=5)
    # Glyphes entre les anneaux : de petits signes anguleux, chacun différent
    rng = random.Random(11)
    glyphs = 16
    for i in range(glyphs):
        a = i * math.tau / glyphs + math.tau / glyphs / 2
        gr = BIG * 0.41
        gx, gy = c + math.cos(a) * gr, c + math.sin(a) * gr
        # Repère local : tangent et radial
        tx, ty = -math.sin(a), math.cos(a)
        rx, ry = math.cos(a), math.sin(a)
        s = BIG * 0.03
        strokes = rng.randint(2, 4)
        for _ in range(strokes):
            u0, v0, u1, v1 = (rng.uniform(-1, 1) for _ in range(4))
            p0 = (gx + (tx * u0 + rx * v0) * s, gy + (ty * u0 + ry * v0) * s)
            p1 = (gx + (tx * u1 + rx * v1) * s, gy + (ty * u1 + ry * v1) * s)
            d.line([p0, p1], fill=255, width=7)
        if rng.random() < 0.5:
            d.ellipse([gx - 7, gy - 7, gx + 7, gy + 7], fill=255)
    # Petits points au bout des branches du pentagramme
    for x, y in tips:
        d.ellipse([x - 14, y - 14, x + 14, y + 14], fill=255)
    return from_mask(m, 1.2)


def crack():
    """Fissures ramifiées depuis le centre, effilées"""
    m = mask_image()
    d = ImageDraw.Draw(m)
    rng = random.Random(5)

    def branch(x, y, a, length, width, depth):
        steps = int(length / 18)
        for _ in range(steps):
            a += rng.uniform(-0.35, 0.35)
            nx, ny = x + math.cos(a) * 18, y + math.sin(a) * 18
            if not (8 < nx < BIG - 8 and 8 < ny < BIG - 8):
                return
            d.line([(x, y), (nx, ny)], fill=255, width=max(2, int(width)))
            x, y = nx, ny
            width *= 0.93
            if depth < 3 and rng.random() < 0.12:
                branch(x, y, a + rng.choice([-1, 1]) * rng.uniform(0.5, 1.0), length * 0.45, width * 0.8, depth + 1)

    for i in range(6):
        a = i * math.tau / 6 + rng.uniform(-0.3, 0.3)
        branch(BIG / 2, BIG / 2, a, BIG * rng.uniform(0.32, 0.47), 30, 0)
    d.ellipse([BIG / 2 - 26, BIG / 2 - 26, BIG / 2 + 26, BIG / 2 + 26], fill=255)
    return from_mask(m, 1.5)


def scorch():
    x, y = grid()
    r = np.hypot(x, y)
    n = noise(3)
    edge = 0.72 + (n - 0.5) * 0.45
    blob = np.clip((edge - r) / 0.22, 0, 1)
    return white(blob * (0.6 + 0.35 * n))


def impact_star():
    """Étoile d'impact : quatre grandes pointes, quatre petites"""
    m = mask_image()
    d = ImageDraw.Draw(m)
    c = BIG / 2
    pts = []
    for i in range(16):
        a = -math.pi / 2 + i * math.tau / 16
        if i % 4 == 0:
            r = BIG * 0.49
        elif i % 2 == 0:
            r = BIG * 0.26
        else:
            r = BIG * 0.055
        pts.append((c + math.cos(a) * r, c + math.sin(a) * r))
    d.polygon(pts, fill=255)
    return from_mask(m, 1.2)


def shock_lines():
    """Traits de vitesse partant d'un anneau vide, longueurs au hasard"""
    m = mask_image()
    d = ImageDraw.Draw(m)
    rng = random.Random(9)
    c = BIG / 2
    for _ in range(46):
        a = rng.uniform(0, math.tau)
        r0 = BIG * rng.uniform(0.2, 0.3)
        r1 = BIG * rng.uniform(0.36, 0.49)
        w = rng.uniform(0.008, 0.02)
        # Coin effilé vers l'extérieur
        d.polygon(
            [
                (c + math.cos(a - w) * r0, c + math.sin(a - w) * r0),
                (c + math.cos(a + w) * r0, c + math.sin(a + w) * r0),
                (c + math.cos(a) * r1, c + math.sin(a) * r1),
            ],
            fill=255,
        )
    return from_mask(m, 1.0)


def holy_sigil():
    """Sceau sacré du Prêtre-guerrier : double anneau, hexagramme, rayons courts vers l'extérieur
    et un losange au centre (plus géométrique, plus solaire que le cercle de runes)"""
    m = mask_image()
    d = ImageDraw.Draw(m)
    c = BIG / 2

    def ring(r, w):
        d.ellipse([c - r, c - r, c + r, c + r], outline=255, width=w)

    ring(BIG * 0.40, 14)
    ring(BIG * 0.37, 5)
    ring(BIG * 0.22, 8)
    # Rayons courts, longs aux points cardinaux
    for i in range(24):
        a = i * math.tau / 24
        r0 = BIG * 0.41
        r1 = BIG * (0.495 if i % 6 == 0 else 0.455 if i % 2 == 0 else 0.435)
        w = 12 if i % 6 == 0 else 6
        d.line([(c + math.cos(a) * r0, c + math.sin(a) * r0), (c + math.cos(a) * r1, c + math.sin(a) * r1)], fill=255, width=w)
    # Hexagramme : deux triangles inscrits dans l'anneau
    r = BIG * 0.37
    for k in range(2):
        tri = [(c + math.cos(-math.pi / 2 + k * math.pi + i * math.tau / 3) * r, c + math.sin(-math.pi / 2 + k * math.pi + i * math.tau / 3) * r) for i in range(3)]
        d.line(tri + [tri[0]], fill=255, width=9)
    # Losange plein au centre, et petits cercles aux pointes de l'hexagramme
    d.polygon([(c, c - BIG * 0.09), (c + BIG * 0.05, c), (c, c + BIG * 0.09), (c - BIG * 0.05, c)], fill=255)
    for i in range(6):
        a = -math.pi / 2 + i * math.tau / 6
        x, y = c + math.cos(a) * r, c + math.sin(a) * r
        d.ellipse([x - 16, y - 16, x + 16, y + 16], outline=255, width=6)
    return from_mask(m, 1.2)


def cross_flare():
    """Éclat en croix : une longue branche verticale, une plus courte à l'horizontale, un cœur
    lumineux (la lumière sacrée qui frappe)"""
    x, y = grid()
    r = np.hypot(x, y)
    core = np.exp(-((r / 0.12) ** 2))
    glow = np.exp(-((r / 0.35) ** 2)) * 0.3
    vertical = np.exp(-((x / (0.05 * (1 - np.abs(y)) + 0.004)) ** 2)) * np.clip(1 - np.abs(y), 0, 1) ** 0.7
    horizontal = np.exp(-((y / (0.04 * (1 - np.abs(x) / 0.7) + 0.004)) ** 2)) * np.clip(1 - np.abs(x) / 0.7, 0, 1) ** 0.9
    return white(np.maximum.reduce([core, glow, vertical, horizontal]))


def light_rays():
    """Rayons de lumière qui partent du centre, de largeurs inégales, fondus vers le bord"""
    x, y = grid()
    r = np.hypot(x, y)
    a = np.arctan2(y, x)
    rng = np.random.default_rng(4)
    rays = np.zeros_like(r)
    for i in range(28):
        at = -math.pi + (i + rng.uniform(-0.35, 0.35)) * math.tau / 28
        width = rng.uniform(0.03, 0.09)
        reach = rng.uniform(0.6, 1.0)
        diff = np.angle(np.exp(1j * (a - at)))
        rays = np.maximum(rays, np.exp(-((diff / width) ** 2)) * np.clip((reach - r) / 0.35, 0, 1) * rng.uniform(0.5, 1.0))
    centre = np.exp(-((r / 0.18) ** 2))
    return white(np.maximum(rays * np.clip(r / 0.08, 0, 1), centre))



def hammer():
    """Silhouette d'un marteau de guerre, la tête en haut : le marteau de lumière du Prêtre-guerrier"""
    m = mask_image()
    d = ImageDraw.Draw(m)
    c = BIG / 2
    # Manche, pommeau, tête à deux faces avec un renflement au centre
    d.rounded_rectangle([c - 34, BIG * 0.24, c + 34, BIG * 0.93], radius=20, fill=255)
    d.ellipse([c - 60, BIG * 0.9 - 60, c + 60, BIG * 0.9 + 60], fill=255)
    d.rounded_rectangle([BIG * 0.12, BIG * 0.08, BIG * 0.88, BIG * 0.34], radius=36, fill=255)
    d.rounded_rectangle([c - 110, BIG * 0.04, c + 110, BIG * 0.38], radius=30, fill=255)
    # Bandes creusées sur la tête : le dessin reste lisible même teinté et lumineux
    for x in (BIG * 0.22, BIG * 0.78):
        d.rectangle([x - 10, BIG * 0.12, x + 10, BIG * 0.30], fill=110)
    return from_mask(m, 2.0)



def skull():
    """Crâne de face : calotte, orbites et cavité nasale creusées, mâchoire à dents"""
    m = mask_image()
    d = ImageDraw.Draw(m)
    c = BIG / 2
    d.ellipse([c - 330, BIG * 0.08, c + 330, BIG * 0.70], fill=255)
    d.rounded_rectangle([c - 210, BIG * 0.55, c + 210, BIG * 0.86], radius=60, fill=255)
    # Orbites, nez, joues creusées
    for side in (-1, 1):
        x = c + side * 150
        # Orbites anguleuses, le coin intérieur plus bas : un regard mauvais
        d.polygon([(c + side * 40, BIG * 0.47), (c + side * 255, BIG * 0.37), (c + side * 245, BIG * 0.56), (c + side * 150, BIG * 0.60), (c + side * 55, BIG * 0.53)], fill=0)
        d.polygon([(c + side * 330, BIG * 0.52), (c + side * 230, BIG * 0.66), (c + side * 340, BIG * 0.70)], fill=0)
    d.polygon([(c, BIG * 0.58), (c - 45, BIG * 0.68), (c + 45, BIG * 0.68)], fill=0)
    # Dents : des fentes verticales dans la mâchoire
    for i in range(-3, 4):
        x = c + i * 52
        d.rectangle([x - 6, BIG * 0.73, x + 6, BIG * 0.86], fill=0)
    d.rectangle([c - 210, BIG * 0.78, c + 210, BIG * 0.795], fill=0)
    return from_mask(m, 2.0)


def wisp():
    """Feu follet : une tête ronde et lumineuse, une traînée qui ondule et s'effile vers le bas"""
    x, y = grid()
    head = np.exp(-((np.hypot(x, y + 0.45) / 0.22) ** 2))
    t = np.clip((y + 0.45) / 1.4, 0, 1)  # 0 à la tête, 1 au bout de la traînée
    centre = 0.12 * np.sin(t * 7.0) * t
    width = 0.2 * (1 - t) ** 1.2 + 0.01
    tail = np.exp(-(((x - centre) / width) ** 2)) * (1 - t) ** 0.8 * np.clip((y + 0.6) / 0.2, 0, 1)
    return white(np.clip(head * 1.2 + tail * 0.8, 0, 1))


def necro_sigil():
    """Sceau du Nécromancien : anneau dentelé de pointes tournées vers le centre, crâne au milieu,
    croissants et petits os entre deux anneaux"""
    m = mask_image()
    d = ImageDraw.Draw(m)
    c = BIG / 2

    def ring(r, w):
        d.ellipse([c - r, c - r, c + r, c + r], outline=255, width=w)

    ring(BIG * 0.48, 12)
    ring(BIG * 0.40, 8)
    # Pointes qui mordent vers l'intérieur, comme une mâchoire
    for i in range(28):
        a = i * math.tau / 28
        w = math.tau / 28 * 0.35
        r0, r1 = BIG * 0.40, BIG * (0.31 if i % 2 else 0.34)
        d.polygon([(c + math.cos(a - w) * r0, c + math.sin(a - w) * r0), (c + math.cos(a + w) * r0, c + math.sin(a + w) * r0), (c + math.cos(a) * r1, c + math.sin(a) * r1)], fill=255)
    # Croissants entre les anneaux
    for i in range(8):
        a = i * math.tau / 8 + math.tau / 16
        x, y = c + math.cos(a) * BIG * 0.44, c + math.sin(a) * BIG * 0.44
        d.ellipse([x - 22, y - 22, x + 22, y + 22], fill=255)
        ox, oy = x + math.cos(a) * 9, y + math.sin(a) * 9
        d.ellipse([ox - 18, oy - 18, ox + 18, oy + 18], fill=0)
    # Crâne au centre
    sk = np.asarray(skull().resize((int(BIG * 0.38), int(BIG * 0.38)), Image.LANCZOS))[..., 3]
    m.paste(Image.fromarray(sk, "L"), (int(c - BIG * 0.19), int(c - BIG * 0.2)), Image.fromarray(sk, "L"))
    ring(BIG * 0.25, 5)
    return from_mask(m, 1.2)



def hand():
    """Main spectrale qui sort du sol, doigts crochus vers le haut, effilée vers le poignet"""
    m = mask_image()
    d = ImageDraw.Draw(m)
    c = BIG / 2
    # Paume large et poignet qui s'efface vers le bas
    d.rounded_rectangle([c - 175, BIG * 0.42, c + 175, BIG * 0.70], radius=70, fill=255)
    d.polygon([(c - 150, BIG * 0.62), (c + 150, BIG * 0.62), (c + 90, BIG * 0.98), (c - 90, BIG * 0.98)], fill=255)
    # Quatre doigts en éventail, trois phalanges, le bout recourbé vers la paume : une griffe
    for i, (x0, lean, length) in enumerate([(-130, -0.5, 0.28), (-45, -0.17, 0.34), (45, 0.17, 0.33), (130, 0.48, 0.27)]):
        x, y = c + x0, BIG * 0.46
        a = -math.pi / 2 + lean
        w = 70.0
        curl = 0.07 if x0 < 0 else -0.07
        for k in range(3):
            seg = BIG * length / 3
            nx, ny = x + math.cos(a) * seg, y + math.sin(a) * seg
            d.line([(x, y), (nx, ny)], fill=255, width=int(w))
            d.ellipse([nx - w / 2, ny - w / 2, nx + w / 2, ny + w / 2], fill=255)
            x, y = nx, ny
            a += curl * (k + 1)
            w *= 0.8
        # Griffe pointue au bout
        tip = (x + math.cos(a) * 60, y + math.sin(a) * 60)
        side = (math.cos(a + math.pi / 2) * w / 2, math.sin(a + math.pi / 2) * w / 2)
        d.polygon([(x + side[0], y + side[1]), (x - side[0], y - side[1]), tip], fill=255)
    # Pouce écarté
    d.line([(c - 150, BIG * 0.62), (c - 265, BIG * 0.50), (c - 300, BIG * 0.40)], fill=255, width=56)
    d.ellipse([c - 328, BIG * 0.40 - 28, c - 272, BIG * 0.40 + 28], fill=255)
    img = from_mask(m, 3.0)
    # Le poignet se fond dans le sol
    a = np.asarray(img, np.float32)
    fade = np.clip((BIG * 0.98 - np.arange(BIG)) / (BIG * 0.3), 0, 1)[:, None]
    a[..., 3] *= fade
    return Image.fromarray(a.astype(np.uint8), "RGBA")



def leaf():
    """Feuille : limbe en amande, nervure centrale et nervures obliques creusées, pétiole"""
    m = mask_image()
    d = ImageDraw.Draw(m)
    c = BIG / 2
    pts = []
    for i in range(64):
        t = i / 63
        y = BIG * (0.08 + 0.78 * t)
        w = BIG * 0.30 * math.sin(math.pi * t) ** 0.8 * (1.0 - 0.25 * t)
        pts.append((c + w, y))
    pts += [(c - x + c - c, y) for (x, y) in reversed(pts)]
    pts = pts[:64] + [(2 * c - x, y) for (x, y) in reversed(pts[:64])]
    d.polygon(pts, fill=255)
    d.line([(c, BIG * 0.1), (c, BIG * 0.97)], fill=90, width=14)
    for k in range(5):
        y = BIG * (0.25 + 0.12 * k)
        for side in (-1, 1):
            d.line([(c, y + 30), (c + side * BIG * 0.15 * (1 - 0.15 * k), y - 30)], fill=150, width=8)
    return from_mask(m, 1.5)


def claw_marks():
    """Trois entailles parallèles en biais, effilées aux deux bouts : griffes d'une bête"""
    m = mask_image()
    d = ImageDraw.Draw(m)
    for k in (-1, 0, 1):
        x0, y0 = BIG * (0.30 + 0.17 * k), BIG * 0.08
        x1, y1 = BIG * (0.70 + 0.17 * k), BIG * 0.92
        dx, dy = x1 - x0, y1 - y0
        length = math.hypot(dx, dy)
        nx, ny = -dy / length, dx / length
        width = 46 if k == 0 else 36
        pts = []
        for i in range(21):
            t = i / 20
            w = width * math.sin(math.pi * t) ** 0.6
            pts.append((x0 + dx * t + nx * w, y0 + dy * t + ny * w))
        for i in range(20, -1, -1):
            t = i / 20
            w = width * math.sin(math.pi * t) ** 0.6 * 0.3
            pts.append((x0 + dx * t - nx * w, y0 + dy * t - ny * w))
        d.polygon(pts, fill=255)
    return from_mask(m, 1.5)


def root_sigil():
    """Sceau du Druide : anneau tressé de racines, feuilles aux quatre points, triskèle au centre"""
    m = mask_image()
    d = ImageDraw.Draw(m)
    c = BIG / 2
    # Deux racines qui s'entrelacent autour du cercle
    for phase in (0.0, math.pi):
        pts = []
        for i in range(361):
            a = i / 360 * math.tau
            r = BIG * (0.42 + 0.025 * math.sin(a * 12 + phase))
            pts.append((c + math.cos(a) * r, c + math.sin(a) * r))
        d.line(pts, fill=255, width=12)
    d.ellipse([c - BIG * 0.36, c - BIG * 0.36, c + BIG * 0.36, c + BIG * 0.36], outline=255, width=5)
    # Radicelles qui partent vers l'intérieur
    rng = random.Random(3)
    for i in range(18):
        a = i * math.tau / 18 + rng.uniform(-0.1, 0.1)
        x, y = c + math.cos(a) * BIG * 0.40, c + math.sin(a) * BIG * 0.40
        for _ in range(4):
            a += rng.uniform(-0.4, 0.4)
            nx, ny = x - math.cos(a) * 22, y - math.sin(a) * 22
            d.line([(x, y), (nx, ny)], fill=255, width=5)
            x, y = nx, ny
    # Triskèle : trois spirales
    for k in range(3):
        base = k * math.tau / 3
        pts = []
        for i in range(80):
            t = i / 79
            a = base + t * 3.4
            r = BIG * 0.2 * t
            pts.append((c + math.cos(a) * r, c + math.sin(a) * r))
        d.line(pts, fill=255, width=12)
    # Feuilles aux quatre points cardinaux, à l'extérieur
    lf = np.asarray(leaf().resize((int(BIG * 0.14), int(BIG * 0.14)), Image.LANCZOS))[..., 3]
    for k in range(4):
        a = k * 90
        tile = Image.fromarray(lf, "L").rotate(-a, expand=True)
        r = BIG * 0.43
        x = c + math.cos(math.radians(a - 90)) * r - tile.width / 2
        y = c + math.sin(math.radians(a - 90)) * r - tile.height / 2
        m.paste(255, (int(x), int(y)), tile)
    return from_mask(m, 1.2)



def feather():
    """Plume : un tuyau fin, deux barbes inégales qui s'effilochent en encoches"""
    m = mask_image()
    d = ImageDraw.Draw(m)
    c = BIG / 2
    pts_l, pts_r = [], []
    for i in range(41):
        t = i / 40
        y = BIG * (0.05 + 0.85 * t)
        w = BIG * 0.16 * math.sin(math.pi * min(1.0, t * 1.1)) ** 0.7
        pts_l.append((c - w * 0.8, y))
        pts_r.append((c + w, y))
    d.polygon(pts_r + list(reversed(pts_l)), fill=255)
    # Encoches : la plume s'effiloche
    rng = random.Random(8)
    for side in (-1, 1):
        for _ in range(5):
            y = BIG * rng.uniform(0.2, 0.8)
            x = c + side * BIG * 0.16
            d.polygon([(x, y), (c + side * BIG * 0.04, y + 40), (x, y + 25)], fill=0)
    d.line([(c, BIG * 0.03), (c, BIG * 0.97)], fill=255, width=14)
    d.line([(c, BIG * 0.1), (c, BIG * 0.85)], fill=140, width=6)
    return from_mask(m, 1.5)



def crescent():
    """Croissant fin et tranchant : la trace d'une lame qui coupe l'air, épaisse au milieu"""
    x, y = grid()
    outer = np.hypot(x, y + 0.35) < 0.95
    inner = np.hypot(x, y + 0.55) < 0.98
    band = outer & ~inner & (y < 0.62)
    # Bords nets, s'effile aux deux pointes
    fade = np.clip(1.0 - np.abs(x) / 0.95, 0, 1) ** 0.6
    m = Image.fromarray((band * fade * 255).astype(np.uint8), "L")
    return from_mask(m, 2.0)


def kunai():
    """Kunai, pointe en haut : lame en losange avec arête, poignée bandée, anneau"""
    m = mask_image()
    d = ImageDraw.Draw(m)
    c = BIG / 2
    d.polygon([(c, BIG * 0.02), (c + 95, BIG * 0.36), (c + 40, BIG * 0.50), (c - 40, BIG * 0.50), (c - 95, BIG * 0.36)], fill=255)
    d.line([(c, BIG * 0.05), (c, BIG * 0.48)], fill=150, width=10)
    d.rectangle([c - 26, BIG * 0.50, c + 26, BIG * 0.80], fill=255)
    for k in range(6):
        y = BIG * (0.53 + 0.045 * k)
        d.line([(c - 26, y), (c + 26, y + 18)], fill=120, width=6)
    d.ellipse([c - 70, BIG * 0.80, c + 70, BIG * 0.96], outline=255, width=22)
    return from_mask(m, 1.5)



def muzzle_flash():
    """Éclair de bouche : une gerbe vers le haut (le sens du tir), deux pointes en biais, un cœur"""
    m = mask_image()
    d = ImageDraw.Draw(m)
    c = BIG / 2
    def spike(a, length, width):
        a = math.radians(a - 90)
        tip = (c + math.cos(a) * length, c + math.sin(a) * length)
        n = (math.cos(a + math.pi / 2) * width, math.sin(a + math.pi / 2) * width)
        d.polygon([(c + n[0], c + n[1]), tip, (c - n[0], c - n[1])], fill=255)
    spike(0, BIG * 0.48, 70)
    for a, l, w in ((-35, 0.32, 45), (35, 0.32, 45), (-80, 0.2, 30), (80, 0.2, 30), (180, 0.14, 40), (-150, 0.12, 25), (150, 0.12, 25)):
        spike(a, BIG * l, w)
    d.ellipse([c - 90, c - 90, c + 90, c + 90], fill=255)
    return from_mask(m, 2.0)


def reticle():
    """Viseur hexagonal : hexagone, quatre traits qui pointent le centre, coins en équerre, point central"""
    m = mask_image()
    d = ImageDraw.Draw(m)
    c = BIG / 2
    r = BIG * 0.40
    hexa = [(c + math.cos(math.radians(30 + 60 * i)) * r, c + math.sin(math.radians(30 + 60 * i)) * r) for i in range(6)]
    d.line(hexa + [hexa[0]], fill=255, width=12)
    r2 = BIG * 0.47
    for k in range(4):
        a = math.radians(45 + 90 * k)
        x, y = c + math.cos(a) * r2, c + math.sin(a) * r2
        sx, sy = -math.copysign(1, math.cos(a)), -math.copysign(1, math.sin(a))
        d.line([(x, y), (x + sx * 90, y)], fill=255, width=10)
        d.line([(x, y), (x, y + sy * 90)], fill=255, width=10)
    for k in range(4):
        a = math.radians(90 * k)
        d.line([(c + math.cos(a) * BIG * 0.30, c + math.sin(a) * BIG * 0.30), (c + math.cos(a) * BIG * 0.12, c + math.sin(a) * BIG * 0.12)], fill=255, width=10)
    d.ellipse([c - 20, c - 20, c + 20, c + 20], fill=255)
    d.ellipse([c - BIG * 0.22, c - BIG * 0.22, c + BIG * 0.22, c + BIG * 0.22], outline=255, width=5)
    return from_mask(m, 1.2)



def wings():
    """Paire d'ailes d'ange déployées de part et d'autre du centre : un éventail de rémiges qui s'allongent vers le bout, des couvertures arrondies près des épaules"""
    m = mask_image()
    d = ImageDraw.Draw(m)

    def plume(x, y, angle, length, width):
        ux, uy = math.cos(angle), math.sin(angle)
        nx, ny = -uy, ux
        side = []
        for k in range(25):
            t = k / 24
            w = width * math.sin(math.pi * min(1.0, t * 1.15)) ** 0.6
            side.append((ux * length * t, uy * length * t, nx * w, ny * w))
        pts = [(x + a + c, y + b + e) for a, b, c, e in side] + [(x + a - c, y + b - e) for a, b, c, e in reversed(side)]
        d.polygon(pts, fill=255, outline=0, width=6)

    for mirror in (-1, 1):
        rx, ry = BIG * (0.5 + 0.07 * mirror), BIG * 0.70

        def at(deg):
            # Angle mesuré vers la gauche pour l'aile gauche, reflété pour la droite
            a = math.radians(deg)
            return math.atan2(math.sin(a), math.cos(a) * -mirror)

        for k in range(10):
            t = k / 9
            plume(rx, ry, at(178 + 70 * t), BIG * (0.36 + 0.16 * t), BIG * 0.035)
        for k in range(7):
            t = k / 6
            plume(rx, ry, at(182 + 64 * t), BIG * (0.2 + 0.06 * t), BIG * 0.045)
    return from_mask(m, 2.0)


def halo():
    """Auréole : un anneau fin très net dans un halo doux"""
    x, y = grid()
    r = np.hypot(x, y)
    ring = np.exp(-(((r - 0.78) / 0.035) ** 2))
    glow = np.exp(-(((r - 0.78) / 0.16) ** 2)) * 0.45
    return white(np.maximum(ring, glow))


def sunburst():
    """Soleil : un disque plein et des rayons triangulaires, longs et courts en alternance"""
    m = mask_image()
    d = ImageDraw.Draw(m)
    c = BIG / 2
    for i in range(16):
        a = i * math.tau / 16
        L = BIG * (0.49 if i % 2 == 0 else 0.36)
        w = math.tau / 16 * 0.32
        r0 = BIG * 0.2
        d.polygon([(c + math.cos(a - w) * r0, c + math.sin(a - w) * r0), (c + math.cos(a) * L, c + math.sin(a) * L), (c + math.cos(a + w) * r0, c + math.sin(a + w) * r0)], fill=255)
    d.ellipse([c - BIG * 0.21, c - BIG * 0.21, c + BIG * 0.21, c + BIG * 0.21], fill=255)
    d.ellipse([c - BIG * 0.16, c - BIG * 0.16, c + BIG * 0.16, c + BIG * 0.16], outline=120, width=10)
    return from_mask(m, 1.5)


def shield_crest():
    """Écu de chevalier : bord épais, croix au centre"""
    m = mask_image()
    d = ImageDraw.Draw(m)
    c = BIG / 2
    def shape(inset):
        pts = [(BIG * 0.14 + inset, BIG * 0.08 + inset), (BIG * 0.86 - inset, BIG * 0.08 + inset)]
        for i in range(21):
            t = i / 20
            x = BIG * 0.86 - inset - (BIG * 0.36 - inset) * t
            y = BIG * 0.45 + (BIG * 0.48 - inset * 1.4) * math.sin(t * math.pi / 2)
            pts.append((x, y))
        pts += [(2 * c - x, y) for (x, y) in reversed(pts[2:])]
        return pts
    d.polygon(shape(0), fill=255)
    d.polygon(shape(55), fill=90)
    d.rectangle([c - 34, BIG * 0.18, c + 34, BIG * 0.80], fill=255)
    d.rectangle([BIG * 0.28, BIG * 0.34, BIG * 0.72, BIG * 0.42], fill=255)
    return from_mask(m, 1.5)


def arrow():
    """Flèche, pointe en bas (une flèche qui tombe) : pointe en losange, hampe, empennage"""
    m = mask_image()
    d = ImageDraw.Draw(m)
    c = BIG / 2
    d.polygon([(c, BIG * 0.02), (c + 60, BIG * 0.16), (c + 18, BIG * 0.18), (c - 18, BIG * 0.18), (c - 60, BIG * 0.16)], fill=255)
    d.rectangle([c - 12, BIG * 0.16, c + 12, BIG * 0.94], fill=255)
    for side in (-1, 1):
        d.polygon([(c, BIG * 0.70), (c + side * 70, BIG * 0.80), (c + side * 70, BIG * 0.96), (c, BIG * 0.88)], fill=200)
    return from_mask(m.transpose(Image.FLIP_TOP_BOTTOM), 1.5)


def gear():
    """Engrenage : couronne de douze dents carrées, moyeu percé, quatre rayons : Ingénieur"""
    x, y = grid()
    r = np.hypot(x, y)
    a = np.arctan2(y, x)
    teeth = (np.cos(a * 12) > 0.15).astype(np.float32)
    outer = np.where(teeth > 0, 0.92, 0.76)
    rim = (r < outer) & (r > 0.56)
    spokes = (r < 0.58) & (r > 0.2) & ((np.abs(np.sin(a * 2)) < 0.17))
    hub = (r < 0.24) & (r > 0.1)
    m = Image.fromarray(((rim | spokes | hub) * 255).astype(np.uint8), "L")
    return from_mask(m, 2.0)


def hunt_mark():
    """Marque du chasseur : un anneau épais, quatre crocs qui mordent vers le centre, un losange au cœur : Chasseur de monstres"""
    m = mask_image()
    d = ImageDraw.Draw(m)
    c = BIG / 2
    d.ellipse([c - BIG * 0.44, c - BIG * 0.44, c + BIG * 0.44, c + BIG * 0.44], outline=255, width=34)
    for k in range(4):
        a = math.radians(45 + 90 * k)
        w = math.radians(6)
        r0, r1 = BIG * 0.43, BIG * 0.2
        d.polygon([(c + math.cos(a - w) * r0, c + math.sin(a - w) * r0), (c + math.cos(a) * r1, c + math.sin(a) * r1), (c + math.cos(a + w) * r0, c + math.sin(a + w) * r0)], fill=255)
    d.polygon([(c, c - 110), (c + 60, c), (c, c + 110), (c - 60, c)], fill=255)
    return from_mask(m, 1.5)


def cross_slash():
    """Taille en croix : deux entailles effilées qui se croisent en X, la seconde un peu plus courte"""
    m = mask_image()
    d = ImageDraw.Draw(m)
    c = BIG / 2
    for angle, length, width in ((math.radians(-40), 0.48, 64), (math.radians(40), 0.42, 52)):
        ux, uy = math.cos(angle), math.sin(angle)
        nx, ny = -uy, ux
        pts = []
        for k in range(21):
            t = k / 20 * 2 - 1
            w = width * (1 - abs(t)) ** 0.8
            pts.append((c + ux * BIG * length * t + nx * w, c + uy * BIG * length * t + ny * w))
        for k in range(20, -1, -1):
            t = k / 20 * 2 - 1
            w = width * (1 - abs(t)) ** 0.8
            pts.append((c + ux * BIG * length * t - nx * w * 0.3, c + uy * BIG * length * t - ny * w * 0.3))
        d.polygon(pts, fill=255)
    return from_mask(m, 1.5)


def crossed_swords():
    """Deux épées croisées pointe en haut, gardes et pommeaux : Soldat"""
    m = mask_image()
    d = ImageDraw.Draw(m)
    c = BIG / 2
    for side in (-1, 1):
        a = math.radians(-90 + side * 38)
        ux, uy = math.cos(a), math.sin(a)
        nx, ny = -uy, ux

        def p(t, w):
            return (c + ux * BIG * t + nx * w, c + uy * BIG * t + ny * w)

        # Lame : de la garde à la pointe
        d.polygon([p(-0.14, 26), p(0.40, 26), p(0.47, 0), p(0.40, -26), p(-0.14, -26)], fill=255)
        d.line([p(-0.12, 0), p(0.40, 0)], fill=0, width=6)
        # Garde, poignée, pommeau
        d.polygon([p(-0.14, 90), p(-0.18, 90), p(-0.18, -90), p(-0.14, -90)], fill=255)
        d.polygon([p(-0.18, 16), p(-0.32, 16), p(-0.32, -16), p(-0.18, -16)], fill=255)
        x, y = p(-0.35, 0)
        d.ellipse([x - 30, y - 30, x + 30, y + 30], fill=255)
    return from_mask(m, 1.5)


def laurel():
    """Couronne de laurier : deux branches de feuilles en amande nouées en bas, ouvertes en haut : Champion"""
    m = mask_image()
    d = ImageDraw.Draw(m)
    c = BIG / 2
    R = BIG * 0.38
    for side in (-1, 1):
        # Tige : un arc ouvert d'un côté, feuilles de part et d'autre ; l'image est retournée à la fin
        pts = []
        for k in range(41):
            a = math.radians(110 + 150 * k / 40)
            pts.append((c + side * math.cos(a) * R * -1, c - math.sin(a) * R * -1))
        d.line(pts, fill=255, width=14)
        for k in range(11):
            t = k / 10
            a = math.radians(110 + 150 * t)
            bx, by = c + side * math.cos(a) * R * -1, c - math.sin(a) * R * -1
            for out in (-1, 1):
                r2 = R + out * BIG * 0.07
                ang = a + math.radians(9)
                tx, ty = c + side * math.cos(ang) * r2 * -1, c - math.sin(ang) * r2 * -1
                L = math.hypot(tx - bx, ty - by)
                ux, uy = (tx - bx) / L, (ty - by) / L
                nx, ny = -uy, ux
                w = 22 * (1.1 - 0.4 * t)
                leaf = []
                for j in range(13):
                    u = j / 12
                    ww = w * math.sin(math.pi * u)
                    leaf.append((bx + ux * L * 1.4 * u + nx * ww, by + uy * L * 1.4 * u + ny * ww))
                for j in range(12, -1, -1):
                    u = j / 12
                    ww = w * math.sin(math.pi * u)
                    leaf.append((bx + ux * L * 1.4 * u - nx * ww, by + uy * L * 1.4 * u - ny * ww))
                d.polygon(leaf, fill=255)
    return from_mask(m.transpose(Image.FLIP_TOP_BOTTOM), 1.5)


def blood_splat():
    """Éclaboussure : une tache au bord déchiqueté, des coulures qui partent du centre, des gouttes autour : Berserker"""
    rng = random.Random(7)
    m = mask_image()
    d = ImageDraw.Draw(m)
    c = BIG / 2
    pts = []
    for k in range(48):
        a = k / 48 * math.tau
        r = BIG * (0.17 + 0.05 * rng.random())
        pts.append((c + math.cos(a) * r, c + math.sin(a) * r))
    d.polygon(pts, fill=255)
    for k in range(11):
        a = rng.random() * math.tau
        L = BIG * (0.25 + 0.2 * rng.random())
        w = 18 + 16 * rng.random()
        ux, uy = math.cos(a), math.sin(a)
        nx, ny = -uy, ux
        d.polygon([(c + nx * w * 1.6, c + ny * w * 1.6), (c + ux * L + nx * w * 0.3, c + uy * L + ny * w * 0.3), (c + ux * L - nx * w * 0.3, c + uy * L - ny * w * 0.3), (c - nx * w * 1.6, c - ny * w * 1.6)], fill=255)
        ex, ey = c + ux * L, c + uy * L
        d.ellipse([ex - w * 0.8, ey - w * 0.8, ex + w * 0.8, ey + w * 0.8], fill=255)
    for k in range(16):
        a = rng.random() * math.tau
        r = BIG * (0.3 + 0.17 * rng.random())
        w = 8 + 14 * rng.random()
        x, y = c + math.cos(a) * r, c + math.sin(a) * r
        d.ellipse([x - w, y - w, x + w, y + w], fill=255)
    return from_mask(m, 2.0)


TEXTURES = {
    "soft": soft,
    "spark": spark,
    "flame": flame,
    "smoke": smoke,
    "shard": shard,
    "star": star,
    "rune": rune,
    "crack": crack,
    "scorch": scorch,
    "impactStar": impact_star,
    "shockLines": shock_lines,
    "holySigil": holy_sigil,
    "crossFlare": cross_flare,
    "lightRays": light_rays,
    "hammer": hammer,
    "skull": skull,
    "wisp": wisp,
    "necroSigil": necro_sigil,
    "hand": hand,
    "leaf": leaf,
    "clawMarks": claw_marks,
    "rootSigil": root_sigil,
    "feather": feather,
    "crescent": crescent,
    "kunai": kunai,
    "muzzleFlash": muzzle_flash,
    "reticle": reticle,
    "wings": wings,
    "halo": halo,
    "sunburst": sunburst,
    "shieldCrest": shield_crest,
    "arrow": arrow,
    "gear": gear,
    "huntMark": hunt_mark,
    "crossSlash": cross_slash,
    "crossedSwords": crossed_swords,
    "laurel": laurel,
    "bloodSplat": blood_splat,
}


def main():
    wanted = sys.argv[1:] or list(TEXTURES)
    for name in wanted:
        img = TEXTURES[name]().resize((OUT, OUT), Image.LANCZOS)
        img.save(DIR / f"{name}.png", optimize=True)
        print(f"{name}.png")


if __name__ == "__main__":
    main()
