"""Icônes d'armure en 32 × 32, dessinées selon une grammaire fixe.

- La pièce se lit à la silhouette : capuche ou casque (tête), buste à manches (torse), paire de
  jambes vue de face (jambes), paire de bottes vue de profil (pieds).
- Le poids se lit à la matière et à l'épaisseur : léger (`Mail`) = mailles souples et cuir,
  contour fin ; moyen (`Scale`) = écailles et rivets ; lourd (`Plate`) = plaques pleines, reflet
  franc et contour épais, silhouette plus large.
- Le matériau ne change que la palette.

Essai : seulement les pièces de fer pour l'instant.
    python3 tools/icones_armures.py            # écrit assets/items/icones/iron*.png
    python3 tools/icones_armures.py planche.png  # et une planche agrandie pour comparer
"""
import sys
from pathlib import Path

from PIL import Image, ImageDraw

N = 32
ICONES = Path(__file__).resolve().parent.parent / "assets" / "items" / "icones"

# Palettes : contour, ombre, base, clair, éclat
MATERIAUX = {
    "iron": {"contour": (24, 26, 34), "ombre": (78, 86, 102), "base": (136, 146, 164), "clair": (186, 196, 212), "eclat": (238, 243, 250)},
}
CUIR = {"ombre": (84, 50, 28), "base": (128, 82, 46), "clair": (168, 116, 70)}
VISAGE = (36, 26, 26)


class Icone:
    def __init__(self, pal):
        self.pal = pal
        self.masque = Image.new("1", (N, N), 0)
        self.d = ImageDraw.Draw(self.masque)
        self.px = {}  # couleurs posées par-dessus la base

    # --- Formes (masque) ---------------------------------------------------------------------
    def poly(self, pts):
        self.d.polygon(pts, fill=1)

    def rect(self, x0, y0, x1, y1):
        self.d.rectangle((x0, y0, x1, y1), fill=1)

    def ellipse(self, x0, y0, x1, y1):
        self.d.ellipse((x0, y0, x1, y1), fill=1)

    def dedans(self, x, y):
        return 0 <= x < N and 0 <= y < N and self.masque.getpixel((x, y))

    # --- Détails (couleurs) ------------------------------------------------------------------
    def poser(self, x, y, c):
        if self.dedans(x, y):
            self.px[(x, y)] = c

    def zone(self, x0, y0, x1, y1, c):
        for y in range(y0, y1 + 1):
            for x in range(x0, x1 + 1):
                self.poser(x, y, c)

    def ligne(self, x0, y0, x1, y1, c):
        n = max(abs(x1 - x0), abs(y1 - y0), 1)
        for i in range(n + 1):
            self.poser(round(x0 + (x1 - x0) * i / n), round(y0 + (y1 - y0) * i / n), c)

    def mailles(self, x0, y0, x1, y1):
        """Anneaux de mailles : un point sombre sur deux, décalé d'un rang à l'autre"""
        for y in range(y0, y1 + 1):
            for x in range(x0, x1 + 1):
                if y % 2 == 0 and (x + y // 2) % 2 == 0:
                    self.poser(x, y, self.pal["ombre"])
                elif y % 2 == 1 and (x + y // 2) % 2 == 1:
                    self.poser(x, y, self.pal["clair"])

    def ecailles(self, x0, y0, x1, y1):
        """Écailles en rangs décalés : un arc sombre en bas, un reflet en haut de chacune"""
        for y in range(y0, y1 + 1):
            rang = (y - y0) // 3
            for x in range(x0, x1 + 1):
                u = (x - x0 + (2 if rang % 2 else 0)) % 4
                v = (y - y0) % 3
                if v == 2 and u in (1, 2):
                    self.poser(x, y, self.pal["ombre"])
                elif v == 2 or (v == 1 and u in (0, 3)):
                    self.poser(x, y, self.pal["ombre"] if u in (0, 3) else self.pal["base"])
                elif v == 0 and u in (1, 2):
                    self.poser(x, y, self.pal["clair"])

    def rivet(self, x, y):
        self.poser(x, y, self.pal["eclat"])
        self.poser(x + 1, y + 1, self.pal["ombre"])

    # --- Rendu -------------------------------------------------------------------------------
    def rendre(self, epais=1):
        pal = self.pal
        img = Image.new("RGBA", (N, N), (0, 0, 0, 0))
        for y in range(N):
            for x in range(N):
                if not self.dedans(x, y):
                    continue
                c = self.px.get((x, y))
                if c is None:
                    # Volume : clair en haut à gauche, sombre en bas à droite
                    if not self.dedans(x - 1, y) or not self.dedans(x, y - 1):
                        c = pal["clair"]
                    elif not self.dedans(x + 1, y) or not self.dedans(x, y + 1):
                        c = pal["ombre"]
                    else:
                        c = pal["base"]
                img.putpixel((x, y), (*c, 255))
        # Contour, d'un ou deux texels
        bord = set()
        for _ in range(epais):
            ajout = set()
            for y in range(N):
                for x in range(N):
                    if img.getpixel((x, y))[3] or (x, y) in bord:
                        continue
                    if any(0 <= x + dx < N and 0 <= y + dy < N and (img.getpixel((x + dx, y + dy))[3] or (x + dx, y + dy) in bord)
                           for dx, dy in ((1, 0), (-1, 0), (0, 1), (0, -1))):
                        ajout.add((x, y))
            bord |= ajout
        for x, y in bord:
            img.putpixel((x, y), (*pal["contour"], 255))
        return img


# --- Tête ----------------------------------------------------------------------------------------

def tete_legere(t):
    """Capuche de mailles : capuchon rond qui retombe sur les épaules, visage dans l'ouverture"""
    t.ellipse(8, 3, 23, 20)
    t.poly([(8, 13), (23, 13), (28, 26), (26, 28), (5, 28), (3, 26)])
    t.mailles(3, 3, 28, 28)
    t.zone(4, 27, 27, 28, CUIR["base"])  # ourlet de cuir
    for x in range(11, 21):
        for y in range(9, 21):
            if ((x - 15.5) / 5) ** 2 + ((y - 14.5) / 6) ** 2 <= 1:
                t.poser(x, y, VISAGE)
    return t.rendre(1)


def tete_moyenne(t):
    """Camail : bassinet rond à nasal, rivets, et pan d'écailles sur la nuque et les épaules"""
    t.ellipse(7, 3, 24, 22)
    t.poly([(7, 14), (24, 14), (27, 27), (4, 27)])
    t.ecailles(4, 16, 27, 27)
    t.zone(9, 11, 22, 18, VISAGE)  # ouverture du visage
    t.zone(15, 9, 16, 18, t.pal["clair"])  # nasal
    t.zone(7, 10, 24, 10, t.pal["ombre"])  # bandeau
    for x in (9, 13, 18, 22):
        t.rivet(x, 9)
    return t.rendre(1)


def tete_lourde(t):
    """Heaume : cylindre fermé, fente de vision, arête centrale et trous d'aération"""
    t.poly([(8, 5), (10, 3), (21, 3), (23, 5), (24, 24), (27, 28), (4, 28), (7, 24)])
    t.zone(9, 12, 22, 13, t.pal["contour"])  # fente
    t.zone(15, 4, 16, 27, t.pal["clair"])
    t.zone(15, 12, 16, 13, t.pal["contour"])
    for x, y in ((19, 17), (21, 17), (19, 19), (21, 19), (20, 21)):
        t.poser(x, y, t.pal["contour"])
    t.zone(5, 25, 26, 25, t.pal["ombre"])  # gorgerin
    t.zone(9, 6, 10, 10, t.pal["eclat"])
    return t.rendre(2)


# --- Torse ---------------------------------------------------------------------------------------

def torse_leger(t):
    """Haubert de mailles : buste droit, manches courtes souples, col en V, ceinture de cuir"""
    t.poly([(10, 4), (21, 4), (28, 9), (28, 17), (23, 17), (23, 28), (8, 28), (8, 17), (3, 17), (3, 9)])
    t.mailles(3, 4, 28, 28)
    t.ligne(13, 4, 15, 9, VISAGE)
    t.ligne(18, 4, 16, 9, VISAGE)
    t.zone(14, 4, 17, 5, VISAGE)
    t.zone(15, 6, 16, 8, VISAGE)
    t.zone(8, 21, 23, 22, CUIR["base"])
    t.zone(15, 21, 16, 22, t.pal["eclat"])  # boucle
    return t.rendre(1)


def torse_moyen(t):
    """Brigandine : buste couvert d'écailles, mancherons, colonnes de rivets et ceinture"""
    t.poly([(10, 3), (21, 3), (27, 7), (28, 14), (24, 15), (24, 28), (7, 28), (7, 15), (3, 14), (4, 7)])
    t.ecailles(4, 6, 27, 27)
    t.zone(13, 3, 18, 5, VISAGE)
    t.zone(7, 22, 24, 23, CUIR["base"])
    for y in (8, 12, 16):
        t.rivet(10, y)
        t.rivet(20, y)
    return t.rendre(1)


def torse_lourd(t):
    """Cuirasse : larges spalières, plastron bombé à arête, lames de tassette"""
    t.poly([(8, 7), (23, 7), (24, 19), (22, 29), (9, 29), (7, 19)])
    t.ellipse(1, 4, 12, 15)
    t.ellipse(19, 4, 30, 15)
    t.zone(13, 5, 18, 7, VISAGE)
    t.zone(15, 8, 16, 20, t.pal["clair"])
    t.zone(11, 9, 12, 14, t.pal["eclat"])
    t.zone(3, 6, 5, 7, t.pal["eclat"])
    t.zone(21, 6, 23, 7, t.pal["eclat"])
    t.ligne(2, 11, 11, 11, t.pal["ombre"])
    t.ligne(20, 11, 29, 11, t.pal["ombre"])
    for y in (22, 25):
        t.zone(8, y, 23, y, t.pal["ombre"])
    return t.rendre(2)


# --- Jambes --------------------------------------------------------------------------------------

def jambes_legeres(t):
    """Braies de mailles : ceinture de cuir, deux jambes souples un peu évasées"""
    t.rect(8, 3, 23, 8)
    t.poly([(8, 8), (15, 8), (15, 28), (7, 28)])
    t.poly([(16, 8), (23, 8), (24, 28), (16, 28)])
    t.mailles(7, 6, 24, 28)
    t.zone(8, 3, 23, 5, CUIR["base"])
    t.zone(8, 27, 24, 28, CUIR["ombre"])
    for y in range(9, 29):
        t.poser(15, y, t.pal["contour"])
        t.poser(16, y, t.pal["contour"])
    return t.rendre(1)


def jambes_moyennes(t):
    """Chausses d'écailles : jambes droites, genouillères rivetées"""
    t.rect(8, 3, 23, 7)
    t.poly([(8, 7), (15, 7), (14, 28), (8, 28)])
    t.poly([(16, 7), (23, 7), (23, 28), (17, 28)])
    t.ecailles(8, 6, 23, 28)
    t.zone(8, 3, 23, 5, CUIR["base"])
    for x in (10, 19):
        t.zone(x - 1, 15, x + 3, 17, t.pal["clair"])
        t.rivet(x + 1, 16)
    for y in range(8, 29):
        t.poser(15, y, t.pal["contour"])
        t.poser(16, y, t.pal["contour"])
    return t.rendre(1)


def jambes_lourdes(t):
    """Grèves : cuissots, genouillères rondes saillantes, jambières pleines"""
    t.rect(6, 3, 25, 8)
    t.poly([(6, 8), (15, 8), (14, 29), (7, 29)])
    t.poly([(16, 8), (25, 8), (24, 29), (17, 29)])
    t.ellipse(5, 14, 14, 21)
    t.ellipse(17, 14, 26, 21)
    for y in range(9, 30):
        t.poser(15, y, t.pal["contour"])
        t.poser(16, y, t.pal["contour"])
    t.zone(6, 6, 25, 6, t.pal["ombre"])
    t.zone(8, 16, 10, 17, t.pal["eclat"])
    t.zone(20, 16, 22, 17, t.pal["eclat"])
    t.zone(7, 12, 14, 12, t.pal["ombre"])
    t.zone(17, 12, 24, 12, t.pal["ombre"])
    t.zone(9, 23, 10, 28, t.pal["clair"])
    t.zone(19, 23, 20, 28, t.pal["clair"])
    return t.rendre(2)


# --- Pieds (profil) ------------------------------------------------------------------------------

def botte(t, haut, x0=6, x1=17, bout=28):
    """Une botte de profil, talon à gauche, pointe vers la droite"""
    t.poly([(x0, haut), (x1, haut), (x1, 17), (bout - 4, 20), (bout, 23), (bout, 28), (x0, 28)])


def pieds_legers(t):
    """Bottine : basse et souple, tige de mailles, laçage et semelle de cuir"""
    botte(t, 13, bout=27)
    t.mailles(5, 13, 28, 25)
    t.zone(5, 26, 28, 28, CUIR["base"])
    t.zone(5, 13, 18, 14, CUIR["base"])
    for y in (17, 20, 23):
        t.ligne(14, y, 16, y - 1, CUIR["clair"])
    return t.rendre(1)


def pieds_moyens(t):
    """Botte : tige haute couverte d'écailles, revers de cuir riveté, talon marqué"""
    botte(t, 4)
    t.ecailles(5, 8, 28, 25)
    t.zone(5, 4, 18, 7, CUIR["base"])
    t.rivet(8, 5)
    t.rivet(14, 5)
    t.zone(5, 26, 28, 28, t.pal["ombre"])
    t.zone(6, 26, 9, 28, CUIR["ombre"])
    return t.rendre(1)


def pieds_lourds(t):
    """Soleret : tige de plaques évasée, cheville ronde, pointe articulée en lames"""
    t.poly([(4, 3), (19, 3), (18, 7), (18, 16), (27, 21), (29, 28), (5, 28), (6, 7)])
    t.ellipse(8, 12, 15, 19)
    t.zone(5, 7, 18, 7, t.pal["ombre"])
    for x in (19, 22, 25):
        t.ligne(x, 18 + (x - 19) // 2, x, 27, t.pal["ombre"])
    t.zone(9, 9, 10, 11, t.pal["eclat"])
    t.zone(10, 14, 11, 15, t.pal["eclat"])
    t.zone(6, 26, 29, 27, t.pal["ombre"])
    return t.rendre(2)


PIECES = {
    "Helmet": {"Mail": tete_legere, "Scale": tete_moyenne, "Plate": tete_lourde},
    "Chestplate": {"Mail": torse_leger, "Scale": torse_moyen, "Plate": torse_lourd},
    "Leggings": {"Mail": jambes_legeres, "Scale": jambes_moyennes, "Plate": jambes_lourdes},
    "Boots": {"Mail": pieds_legers, "Scale": pieds_moyens, "Plate": pieds_lourds},
}
POIDS = ["Mail", "Scale", "Plate"]


def main():
    icones = {}
    for materiau, pal in MATERIAUX.items():
        for piece, formes in PIECES.items():
            for poids in POIDS:
                nom = f"{materiau}{poids}{piece}"
                icones[nom] = formes[poids](Icone(pal))
                icones[nom].save(ICONES / f"{nom}.png")
    if len(sys.argv) > 1:
        # Planche : une ligne par poids, une colonne par pièce, à x4 sur fond d'inventaire
        z, m = 4, 12
        c = N * z + m
        planche = Image.new("RGB", (c * len(PIECES) + m, c * len(POIDS) + m), (92, 58, 34))
        for materiau in MATERIAUX:
            for col, piece in enumerate(PIECES):
                for row, poids in enumerate(POIDS):
                    i = icones[f"{materiau}{poids}{piece}"].resize((N * z, N * z), Image.NEAREST)
                    planche.paste(i, (m + col * c, m + row * c), i)
        planche.save(sys.argv[1])


if __name__ == "__main__":
    main()
