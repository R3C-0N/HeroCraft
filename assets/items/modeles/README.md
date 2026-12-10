# Agencement des modèles 3D sur le personnage (OreKind)

Ouvre `visualiseur_3D.html` dans un navigateur pour voir n'importe quelle combinaison d'armures et d'objets sur le pantin.
Il applique exactement les règles ci-dessous.
Tous les modèles y sont déjà intégrés. Pour tester des JSON modifiés, utilise « Charger des modèles JSON », « Charger un dossier… »
ou dépose les fichiers sur la vue : ils remplacent (ou ajoutent) les modèles du même `id`.

## Repère
- Unité = 1 texel du pantin (32 texels de haut).
- x : vers la gauche du pantin. Le bras droit occupe x 12..16 et le bras gauche x 0..4.
- y : vers le haut. Le sol est en y 0, la ceinture vers y 12, les épaules en y 24.
- z : vers l'avant (le pantin regarde vers +z). Le tronc occupe z 0..4.

## Format d'un modèle (JSON)
- `palette` : lettre → couleur.
- `cubes[]` : `from` / `to` (coins du cube), `bone` (os), `faces` (`up`, `down`, `south` = +z, `north` = −z, `east` = +x, `west` = −x).
  Chaque face est une grille de lettres, une lettre par texel ; `.` = transparent.
- `under` (armures) : couleur des vêtements de base couverts par la pièce.
- `upright: 1` (boucliers) : voir plus bas.

## Os
| Os | Comportement |
|---|---|
| `head`, `body`, `legL`, `legR`, `armL` | fixes sur le pantin |
| `armR` | bras droit : pivote quand un objet est tenu |
| `hand` | objet tenu : pivote avec le bras droit |

## Objet en main
- Quand la main droite tient un objet, le bras droit et tous les cubes `armR` et `hand` pivotent de **20° vers l'avant**
  autour de l'axe x passant par l'épaule (pivot **y = 22, z = 2**) :
  `y' = 22 + (y−22)·cos20 + (z−2)·sin20`, `z' = 2 + (z−2)·cos20 − (y−22)·sin20`.
- La poignée est dans le poing (x 14, y ≈ 13). Les outils et les armes pointent vers l'avant (+z).
- **Modèles `upright`** (boucliers) : ils ne pivotent pas. On applique seulement la translation du poing,
  c'est-à-dire la différence entre la position pivotée et la position de départ du point (14, 13, 2,6), soit environ +0,75 en y et +3 en z.
  Le bouclier reste ainsi vertical, face vers l'avant.

## Cas particuliers
- **Gantelets** : cubes `armR` sur l'avant-bras. Quand un gantelet est tenu, on masque les cubes de poignet de l'armure de torse,
  c'est-à-dire ceux dont le nom commence par `gantelet`, `sous_gant`, `bracelet`, `manchette`, `rune_poignet`, `lien_poignet`, `mitaine`, `gant_` ou `revers_gant`.
- **Flèches, carreaux, kit de bricoleur** : ceinture, carquois ou sacoche en os `body` (fixes, hanche droite).
  Seule la clé de serrage du kit est en `hand`.
- **Arcs** : couchés d'avant en arrière, ventre vers le bas, corde au-dessus.
- **Totems** : figurine couchée dans l'axe de la main, tête vers l'avant, visage vers l'extérieur (+x).
- **Capuches masquées** : variante `<Id>Masque` du casque, à afficher à la place du casque si l'option est choisie.
- **Sous-vêtement** : quand un torse ou des jambes sont portés, les vêtements de base qu'ils couvrent prennent la couleur `under`.

## Contenu
- `models/armor` : 147 modèles (dont 3 capuches masquées).
- `models/tools` : 55 modèles.
- `models/weapons` : 196 modèles.
