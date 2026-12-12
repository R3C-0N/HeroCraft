#!/usr/bin/env python3
"""Génère les modèles texels (glTF + PNG) des armes, gantelets et équipements pour les 15 statues
de l'Arène de la Roue (`assets/skills/models/`).

Chaque modèle est greffé sur les os du héros (`greffes.PIVOTS`, `1 texel = 0.05625` bloc) et peint
dans un motif de pierre sculptée / métal runique cohérent avec l'esthétique texel des statues.
"""
import pathlib
import sys

HERE = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(HERE))

from greffes import HERO_TEXEL, graft  # noqa: E402

OUT = HERE.parents[1] / "assets/skills/models"


def runic_gauntlets():
    """Sorcier élémentaire : DEUX gantelets runiques massifs (un à chaque main / avant-bras)."""
    m = graft("runicGauntlets", ["rightForearm", "rightHand", "leftForearm", "leftHand"])
    stone, dark, trim, rune = "#8d8a9a", "#585668", "#b9b4c8", "#a8e6ff"
    for side, s in (("right", -1), ("left", 1)):
        x = s * 6
        # Brassard renforcé sur l'avant-bras
        m.box(
            side + "Forearm",
            (x - 2.9, 14.5, -2.9),
            (x + 2.9, 19.6, 2.9),
            stone,
            "stone",
            {"sides": [("row", 1, trim), ("row", 3, rune), ("rect", 2, 2, 2, 2, rune)]},
        )
        # Gantelet massif englobant le poing + protège-jointures
        m.box(
            side + "Hand",
            (x - 3.3, 10.6, -3.4),
            (x + 3.3, 15.2, 3.6),
            dark,
            "stone",
            {"front": [("rect", 1, 1, 4, 2, rune)], "sides": [("row", 0, trim), ("px", 2, 2, rune)]},
        )
        # Gemme/anneau de canalisation sur le dos du gantelet
        m.box(
            side + "Hand",
            (x - 1.6, 11.4, 3.4),
            (x + 1.6, 14.0, 4.4),
            rune,
            "flat",
        )
    return m


def druid_totem_belt():
    """Druide : petit totem catalyseur sculpté accroché à la ceinture (pas d'arme en main)."""
    m = graft("druidTotemBelt", ["torso"])
    wood, bark, moss, vine = "#7b6c5c", "#52463a", "#88b67c", "#9da494"
    # Ceinture tressée
    m.box("torso", (-4.3, 11.8, -2.5), (4.3, 13.4, 2.5), bark, "stone", {"front": [("rect", 3, 0, 2, 2, moss)]})
    # Petit totem sculpté pendant sur la hanche gauche (+x)
    m.box("torso", (3.8, 7.6, -1.6), (6.0, 12.6, 1.6), wood, "stone", {"front": [("row", 1, vine), ("px", 1, 2, moss), ("row", 3, vine)]})
    # Petits bois/cornes sculptés au sommet du totem
    m.box("torso", (3.4, 12.4, -0.8), (4.2, 14.0, 0.8), moss, "plain")
    m.box("torso", (5.6, 12.4, -0.8), (6.4, 14.0, 0.8), moss, "plain")
    return m


def warhammer():
    """Marteau de guerre lourd tenu en main droite."""
    m = graft("warhammer", ["rightHand"])
    stone, iron, gold = "#9694a2", "#676a78", "#c8b27c"
    x = -6
    # Manche long
    m.box("rightHand", (x - 0.8, 10.5, -1.5), (x + 0.8, 12.1, 16.0), "#6b5d50", "stone")
    # Tête du marteau à l'avant (+Z)
    m.box("rightHand", (x - 4.4, 8.8, 13.5), (x + 4.4, 14.2, 18.8), stone, "stone", {"sides": [("row", 1, gold)], "front": [("rect", 1, 1, 6, 3, iron)]})
    m.box("rightHand", (x - 5.2, 9.6, 14.4), (x + 5.2, 13.4, 17.8), iron, "metal")
    return m


def heavy_shield():
    """Pavois sculpté porté au bras/main gauche (+X)."""
    m = graft("heavyShield", ["leftHand", "leftForearm"])
    stone, rim, crest = "#888c9a", "#b6b4c4", "#cbb57a"
    x = 6
    m.box("leftForearm", (x + 2.2, 10.0, -4.6), (x + 3.8, 22.0, 4.6), stone, "stone", {
        "left": [("row", 0, rim), ("row", 11, rim), ("col", 0, rim), ("col", 8, rim), ("rect", 3, 4, 3, 4, crest)]
    })
    m.box("leftHand", (x + 3.5, 13.0, -1.6), (x + 4.5, 19.0, 1.6), crest, "stone")
    return m


def longsword():
    """Épée longue ciselée dans la main droite."""
    m = graft("longsword", ["rightHand"])
    steel, hilt, gem = "#b4bac6", "#c6ae70", "#7bd8ff"
    x = -6
    # Poignée + pommeau
    m.box("rightHand", (x - 0.6, 11.2, -3.5), (x + 0.6, 12.6, 3.0), "#554c46", "stone")
    # Garde
    m.box("rightHand", (x - 3.0, 10.8, 3.0), (x + 3.0, 13.0, 4.4), hilt, "metal", {"front": [("px", 2, 1, gem)]})
    # Lame longue vers +Z
    m.box("rightHand", (x - 1.1, 11.2, 4.4), (x + 1.1, 12.6, 24.5), steel, "stone", {"top": [("col", 1, "#d8dee8")]})
    m.box("rightHand", (x - 0.6, 11.4, 24.5), (x + 0.6, 12.4, 27.5), steel, "metal")
    return m


def scepter(ident="scepter", bone="rightHand", x=-6):
    """Sceptre / bâton vertical tenu par le poing (y=12) le long de Y (comme lichStaff)."""
    m = graft(ident, [bone])
    rod, ring, crystal = "#78728a", "#c8b27a", "#9ce8ff"
    m.box(bone, (x - 0.7, 2.0, -0.7), (x + 0.7, 26.5, 0.7), rod, "stone")
    m.box(bone, (x - 1.8, 26.0, -1.6), (x + 1.8, 27.8, 1.6), ring, "metal")
    m.box(bone, (x - 2.6, 27.5, -0.7), (x - 1.6, 31.8, 0.7), ring, "stone")
    m.box(bone, (x + 1.6, 27.5, -0.7), (x + 2.6, 31.8, 0.7), ring, "stone")
    m.box(bone, (x - 1.3, 28.2, -1.3), (x + 1.3, 31.4, 1.3), crystal, "flat")
    return m


def soul_lantern():
    """Lanterne d'âme sculptée suspendue à la main gauche (+X)."""
    m = graft("soulLantern", ["leftHand"])
    iron, soul = "#4d4c5c", "#7df59e"
    x = 6
    m.box("leftHand", (x - 0.6, 10.2, 1.5), (x + 0.6, 13.6, 3.0), iron, "metal")
    m.box("leftHand", (x - 2.2, 3.5, 0.2), (x + 2.2, 10.2, 4.6), iron, "stone", {"sides": [("rect", 1, 2, 2, 3, soul)]})
    m.box("leftHand", (x - 1.3, 4.8, 1.1), (x + 1.3, 8.8, 3.7), soul, "flat")
    return m


def lute():
    """Luth de pierre gravé tenu contre le torse / main gauche."""
    m = graft("lute", ["leftHand"])
    body, neck, strings = "#a68a6a", "#78624d", "#e4d8c0"
    x = 6
    # Caisse arrondie en blocs
    m.box("leftHand", (x - 4.2, 9.0, 0.8), (x + 1.2, 16.5, 4.2), body, "stone", {"front": [("rect", 1, 2, 3, 3, "#4e3e32"), ("col", 2, strings)]})
    # Manche vers le haut/gauche
    m.box("leftHand", (x + 0.8, 12.0, 1.4), (x + 2.6, 26.0, 3.2), neck, "stone", {"front": [("col", 0, strings), ("col", 1, strings)]})
    return m


def longbow():
    """Grand arc vertical centré sur le poing (y=12, axe Z -> haut quand le bras vise devant à +86° X)."""
    m = graft("longbow", ["leftHand"])
    wood, limb, string = "#8c7a66", "#b8aa96", "#d8d4cc"
    x = 6
    m.box("leftHand", (x - 0.7, 10.6, -2.5), (x + 0.7, 12.6, 2.5), wood, "stone")
    m.box("leftHand", (x - 0.6, 11.4, 2.5), (x + 0.6, 13.4, 10.5), limb, "stone")
    m.box("leftHand", (x - 0.6, 13.2, 10.0), (x + 0.6, 15.2, 16.5), limb, "stone")
    m.box("leftHand", (x - 0.6, 11.4, -10.5), (x + 0.6, 13.4, -2.5), limb, "stone")
    m.box("leftHand", (x - 0.6, 13.2, -16.5), (x + 0.6, 15.2, -10.0), limb, "stone")
    m.box("leftHand", (x - 0.25, 14.8, -15.8), (x + 0.25, 15.4, 15.8), string, "flat")
    m.box("leftHand", (x - 0.4, -0.5, -0.4), (x + 0.4, 15.3, 0.4), wood, "plain")
    m.box("leftHand", (x - 1.0, -3.2, -0.9), (x + 1.0, -0.3, 0.9), "#c4cad6", "metal")
    return m


def hand_crossbow(ident, bone, x):
    """Arbalète de poing orientée vers l'avant (-Y quand le bras vise devant à +86° X)."""
    m = graft(ident, [bone])
    wood, steel = "#74685e", "#a2a8b6"
    # Fût vers -Y (pointe vers l'avant quand le bras est horizontal)
    m.box(bone, (x - 0.9, 1.5, 0.0), (x + 0.9, 13.0, 2.0), wood, "stone")
    # Arc d'acier transverse en bout de fût (côté -Y)
    m.box(bone, (x - 5.4, 1.8, 0.4), (x + 5.4, 3.4, 1.6), steel, "metal")
    # Carreau engagé pointant vers -Y
    m.box(bone, (x - 0.4, 0.0, 1.8), (x + 0.4, 10.5, 2.5), "#d8d4cc", "stone")
    return m


def saber():
    """Sabre courbe de la Lame du Vent (main droite)."""
    m = graft("saber", ["rightHand"])
    blade, guard = "#c5ccd8", "#9cb6c8"
    x = -6
    m.box("rightHand", (x - 0.5, 11.4, -3.0), (x + 0.5, 12.6, 2.5), "#545862", "stone")
    m.box("rightHand", (x - 1.6, 11.0, 2.5), (x + 1.6, 13.0, 3.6), guard, "metal")
    m.box("rightHand", (x - 0.6, 11.5, 3.6), (x + 0.6, 12.9, 15.5), blade, "stone")
    m.box("rightHand", (x - 0.5, 12.4, 15.0), (x + 0.5, 14.0, 23.5), blade, "metal")
    return m


def battle_axe():
    """Grande hache de bataille à double tranchant (main droite)."""
    m = graft("battleAxe", ["rightHand"])
    shaft, blade, edge = "#6e5c4c", "#8e93a2", "#cfd4de"
    x = -6
    m.box("rightHand", (x - 0.8, 11.0, -7.0), (x + 0.8, 12.6, 22.0), shaft, "stone")
    m.box("rightHand", (x - 1.4, 7.4, 14.2), (x + 1.4, 16.4, 21.8), blade, "stone")
    m.box("rightHand", (x - 1.7, 6.2, 15.0), (x + 1.7, 17.6, 22.8), edge, "metal")
    return m


def tinker_kit():
    """Équipement d'ingénieur : grosse clé mécanique en main droite + réservoir dorsal sur le torse."""
    m = graft("tinkerKit", ["rightHand", "torso"])
    brass, steel, copper = "#b89b62", "#9298a4", "#9c6b4e"
    x = -6
    # Clé mécanique
    m.box("rightHand", (x - 0.7, 11.2, -3.0), (x + 0.7, 12.5, 12.5), steel, "stone")
    m.box("rightHand", (x - 2.4, 10.8, 12.2), (x + 2.4, 13.0, 16.5), brass, "metal", {"top": [("rect", 1, 2, 2, 2, "#353238")]})
    # Réservoir alchimique / vapeur sur le dos
    m.box("torso", (-3.8, 13.5, -5.2), (3.8, 22.5, -2.0), copper, "stone", {"back": [("row", 2, brass), ("row", 6, brass)]})
    m.box("torso", (-1.5, 22.5, -4.4), (1.5, 25.5, -2.8), brass, "metal")
    return m


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    models = [
        runic_gauntlets(),
        druid_totem_belt(),
        warhammer(),
        heavy_shield(),
        longsword(),
        scepter(),
        scepter("scepterL", "leftHand", 6),
        soul_lantern(),
        lute(),
        longbow(),
        hand_crossbow("handCrossbowR", "rightHand", -6),
        hand_crossbow("handCrossbowL", "leftHand", 6),
        saber(),
        battle_axe(),
        tinker_kit(),
    ]
    for m in models:
        m.export(OUT / f"{m.ident}.gltf", OUT / f"{m.ident}.png")
    print(f"Generated {len(models)} statue graft models in {OUT}")


if __name__ == "__main__":
    main()
