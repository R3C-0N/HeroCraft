"""Icônes 16 × 16 des deux briquets, dessinées au pixel.

Pierre et silex : un galet gris, un éclat de silex et deux étincelles.
Briquet en acier : un briquet à friction (anneau d'acier ouvert) et son silex.
Le silex et l'acier reprennent les couleurs des icônes `flint` et `steelIngot`.

    python3 tools/icones_briquets.py
"""

from pathlib import Path

from PIL import Image

PALETTE = {
    # Galet
    "a": (64, 62, 60), "b": (104, 100, 95), "c": (146, 141, 133), "d": (188, 183, 173),
    # Silex (icône flint)
    "k": (16, 20, 25), "m": (58, 67, 78), "n": (94, 107, 120), "o": (150, 164, 176),
    # Acier (icône steelIngot)
    "s": (21, 26, 31), "t": (60, 70, 83), "u": (122, 137, 152), "v": (222, 232, 242),
    # Étincelles
    "y": (255, 226, 110), "r": (255, 150, 40),
}

ICONS = {
    "flintAndStone": [
        "................",
        "..........k.....",
        ".........kmk....",
        "........kmnmk...",
        ".......kmnonmk..",
        ".......kmnnmmk..",
        "..y.r...kmmmk...",
        "...y.....kkk....",
        ".r..y...........",
        "....aaaa........",
        "..aabccbaa......",
        ".abccdccbba.....",
        ".abcddcccba.....",
        ".aabcccbbaa.....",
        "..aaabbaaa......",
        "....aaaa........",
    ],
    "steelLighter": [
        "................",
        ".....k..........",
        "....kmk.........",
        "...kmnmk........",
        "..kmnonmk.......",
        "..kmnnnmk.......",
        "...kkkkk..y.r...",
        "..........r.y...",
        "...ssssssssss...",
        "..stuuuuuuuuts..",
        ".stuvvvvvvvvuts.",
        ".stussssssssuts.",
        ".sts........sts.",
        ".sts........sts.",
        "..ss........ss..",
        "................",
    ],
}


def main() -> None:
    out = Path(__file__).resolve().parent.parent / "assets" / "items" / "icones"
    for name, rows in ICONS.items():
        assert len(rows) == 16 and all(len(r) == 16 for r in rows), name
        image = Image.new("RGBA", (16, 16), (0, 0, 0, 0))
        for y, row in enumerate(rows):
            for x, ch in enumerate(row):
                if ch != ".":
                    image.putpixel((x, y), PALETTE[ch] + (255,))
        image.save(out / f"{name}.png")
        print(out / f"{name}.png")


if __name__ == "__main__":
    main()
