# Effets visuels

Chaque fichier `*.json` de ce dossier décrit un effet visuel joué par une compétence : une onde au sol, une traînée de coup, une boule de feu, des paillettes de soin… Son nom (sans `.json`) en est l'identifiant, celui que cite le champ `visuals` d'une compétence. Les textures des particules et des formes sont rangées dans `textures/` : des images en niveaux de blanc, teintées par la couleur de la couche. Elles sont dessinées par `tools/textures_effets.py` (en 1024 px, réduites en 256 px) ; le jeu les charge en 256 px avec tous leurs niveaux de détail.

Un effet ne dit que **à quoi il ressemble**. **Où** et **quand** il se joue (main droite, pieds, cible touchée, projectile ; au début du geste, à l'impact…) est écrit dans la compétence qui l'utilise, si bien qu'un même effet sert à plusieurs compétences.

Le client seul lit ces fichiers : le serveur n'en a pas besoin. Le moteur qui les joue n'est pas encore écrit ; `tools/verifier_effets_gestes.py` vérifie déjà les fichiers.

Dans la compétence, un visuel peut aussi changer l'allure de son effet : `color` (`#RRGGBB`, la teinte qui remplace celle de l'effet ; `"none"` garde les couleurs d'origine même pour un effet `class_tint`), `scale` (taille multipliée) et `glow` (lueur multipliée). Le banc d'essai (`herocraft_client --banc-competences <compétence>`) rejoue une compétence en boucle et relit ces fichiers dès qu'ils changent.

## Exemple

```json
{
  "description": "Onde lumineuse qui court au sol jusqu'au bord de la zone.",
  "unit": "area",
  "layers": [
    {"shape": "ring", "on_ground": true, "duration": 0.45,
     "radius": [0.2, 1.0], "thickness": 0.3,
     "color": ["#FFE9A8", "#FFB54700"], "glow": 3},
    {"particles": {"count": 40, "origin": "ring", "origin_radius": 1.0, "direction": "outward",
     "speed": [1, 2.5], "gravity": -2, "life": [0.4, 0.8],
     "size": [0.08, 0.02], "color": ["#FFF2C0", "#FFB54700"], "glow": 2, "texture": "spark.png"},
     "delay": 0.3}
  ]
}
```

## Champs de l'effet

| Champ | Rôle |
|---|---|
| `description` | Ce que l'effet montre, pour s'y retrouver. |
| `class_tint` | `true` : l'effet prend la teinte de la classe de la compétence (`palettes/classes.json`), pour qu'une même onde soit dorée chez le Prêtre-guerrier et rouge chez le Berserker. La teinte garde la lumière de chaque couleur et la moitié de son blanc. |
| `unit` | `blocks` (par défaut) : les longueurs sont en blocs. `area` : elles sont des fractions de la taille de la zone de la compétence (son rayon, sa portée ou sa longueur) ; `radius: 1.0` finit alors exactement au bord de la zone, quel que soit le rang. |
| `layers` | Les couches, dessinées ensemble. Chacune est soit une **forme** (`shape`), soit des **particules** (`particles`). |

## Temps d'une couche

Ces champs se placent au niveau de la couche, à côté de `shape` ou de `particles`.

| Champ | Rôle |
|---|---|
| `delay` | Secondes avant que la couche commence (0 par défaut). |
| `duration` | Durée de la couche, en secondes. Les valeurs « au fil de la vie » vont de leur début à leur fin sur cette durée. |
| `loop` | `true` : la couche dure tant que le visuel dure (de `from` à `to` dans la compétence : la lueur d'une arme jusqu'à l'impact, le givre tant que la cible est ralentie). Une forme garde alors sa valeur de début ; des particules sont émises en continu. |
| `fade_in`, `fade_out` | Secondes d'apparition et de disparition en fondu, pour une couche en boucle. |

## Valeurs « au fil de la vie » et valeurs tirées au hasard

Une paire `[a, b]` se lit de deux façons selon le champ :
- **au fil de la vie** (`radius`, `thickness`, `size`, `length`, `width`, `color`) : la valeur passe de `a` à `b` pendant la vie de la couche ou de la particule ;
- **tirée au hasard** (`speed`, `life`, `spin` des particules) : chaque particule prend une valeur entre `a` et `b`.

Une valeur seule est constante. Une couleur s'écrit `#RRGGBB` ou `#RRGGBBAA` (l'opacité à la fin) : `["#FFE9A8", "#FFB54700"]` passe du jaune pâle à l'orange en s'effaçant.

`glow` multiplie la couleur. Au-dessus de 1, elle déborde dans le bloom du rendu HDR et luit : 1,5 pour une lueur douce, 3 à 5 pour le feu et la lumière sacrée. Sans `glow` (ou à 1), la couche ne brille pas : terre, fumée, rocher.

## Formes (`shape`)

| Forme | Paramètres | Exemple |
|---|---|---|
| `ring` | `radius`, `thickness`, `on_ground` ou `upright` | onde de choc, bord d'un dôme |
| `disc` | `radius`, `spin` (degrés par seconde), `texture`, `on_ground` ou `upright` | sceau au sol, portail |
| `arc` | `radius`, `angle` (degrés), `thickness`, `sweep` | traînée d'un coup de taille |
| `streak` | `length`, `width` | trait d'un estoc, droit devant |
| `dome` | `radius`, `pulse`, `spin` | bouclier : une demi-sphère en volume, transparente de face et vive sur son contour |
| `sphere` | `radius`, `spin` | bulle entière autour de l'ancre, cœur d'une singularité |
| `column` | `radius`, `height`, `taper` (rayon du sommet en part de la base), `spin` | colonne de lumière, monolithe, entonnoir de tornade (en volume, parcourue de bandes qui montent) |
| `spiral` | `radius`, `height`, `turns`, `strands` (rubans), `width`, `taper`, `spin`, `sweep` | rubans qui s'enroulent autour du corps ou d'une tornade |
| `lightning` | `length` (vers l'avant) ou `from_sky` et `height`, `width`, `strands` (branches), `flicker` (zigzags par seconde) | éclair ramifié |
| `sprite` | `size`, `texture`, `spin` | cœur d'une boule de feu, éclair d'un impact |
| `trail` | `width`, `life` (secondes de traînée gardées) | sillage d'un projectile, traînée d'une lame (un ruban qui suit le chemin de l'ancre et s'amincit) |

- `on_ground` : la forme est couchée sur le sol sous l'ancre. `upright` : elle est debout, face à la direction visée. Sinon elle est à plat dans le plan du regard (arc, traînée) ou face à la caméra (sprite).
- `sweep` (arc) : l'arc se dessine progressivement dans le sens du coup au lieu d'apparaître d'un bloc.
- `pulse` : la forme bat doucement à cette fréquence (en hertz).

## Particules (`particles`)

| Champ | Rôle |
|---|---|
| `count` | Nombre de particules lâchées d'un coup au début de la couche. |
| `rate` | Ou bien : particules par seconde, émises en continu (avec `loop` ou `duration`). |
| `origin` | D'où elles partent : `point`, `sphere`, `ring`, `disc` (au sol), `cylinder` (le long du corps), `line` (le long de l'arme). Un `ring` ou un `disc` d'origine est couché au sol, sauf avec `"upright": true` (debout face à la visée, comme un portail). |
| `origin_radius`, `origin_height`, `origin_length` | Taille de cette origine. |
| `direction` | `up`, `outward` (en s'éloignant du centre), `inward`, `forward` (vers la visée), `random`, ou `none` (immobiles). |
| `spread` | Ouverture du cône de départ autour de la direction, en degrés. |
| `speed`, `life` | Vitesse de départ (blocs par seconde) et durée de vie (secondes), tirées au hasard. |
| `gravity` | Accélération vers le bas, en blocs par seconde² ; négative, les particules montent (braises, fumée). |
| `drag` | Freinage : plus il est fort, plus vite elles s'arrêtent. |
| `size`, `color`, `glow`, `texture` | Taille (blocs) et couleur au fil de la vie, lueur, image. |
| `spin` | Rotation de chaque particule, en degrés par seconde, tirée au hasard. |
| `angle` | Angle de départ fixe de l'image, en degrés (0 : telle que dessinée) ; sinon tiré au hasard. Une flèche qui tombe garde ainsi la pointe en bas. |
| `orbit` | Les particules tournent autour de l'origine à cette vitesse (degrés par seconde) : étoiles d'étourdissement. |
| `offset` | Décalage `[gauche, haut, avant]` en blocs par rapport à l'ancre. |
| `cube` | `true` : de petits cubes pleins, éclairés par le soleil (débris de blocs) au lieu de taches. |
| `block_color` | `true` : la couleur est prise au bloc sous l'ancre (poussière d'herbe, de sable ou de neige) et `color` n'en garde que l'opacité. |

## Textures (`textures/`)

| Fichier | Allure |
|---|---|
| `soft.png` | tache ronde et floue : lueurs, cœurs de sorts |
| `spark.png` | point brillant à quatre rayons : étincelles |
| `crack.png` | fissures qui partent du centre : sol fendu |
| `scorch.png` | tache irrégulière au bord fondu : brûlure au sol |
| `impactStar.png` | étoile à huit branches pointues : impact façon anime |
| `shockLines.png` | traits de choc qui partent du bord, le centre vide : choc façon manga |
| `flame.png` | goutte de flamme |
| `smoke.png` | volute de fumée |
| `shard.png` | éclat en losange : terre, roche, glace |
| `star.png` | étoile à cinq branches : soin, étourdissement |
| `rune.png` | cercle de runes : sceaux, portails |
| `holySigil.png` | sceau sacré (hexagramme, rayons courts) : Prêtre-guerrier |
| `crossFlare.png` | éclat en croix, longue branche verticale : lumière sacrée qui frappe |
| `lightRays.png` | rayons de lumière qui partent du centre |
| `hammer.png` | silhouette de marteau de guerre |
| `skull.png` | crâne de face, regard mauvais : Nécromancien |
| `wisp.png` | feu follet : tête lumineuse et traînée qui ondule |
| `necroSigil.png` | sceau à crâne, anneau de pointes : Nécromancien |
| `hand.png` | main spectrale aux doigts crochus qui sort du sol |
| `leaf.png` | feuille, nervures creusées : Druide |
| `clawMarks.png` | trois griffures en biais |
| `rootSigil.png` | sceau de racines tressées, triskèle au centre : Druide |
| `feather.png` | plume effilochée |
| `crescent.png` | croissant fin et tranchant : trace d'une lame |
| `kunai.png` | kunai, pointe en haut |
| `muzzleFlash.png` | éclair de bouche d'une arme |
| `reticle.png` | viseur hexagonal |
| `wings.png` | paire d'ailes d'ange déployées : Chapelain |
| `halo.png` | auréole : anneau net dans un halo doux |
| `sunburst.png` | soleil à rayons pointus : Paladin |
| `shieldCrest.png` | écu de chevalier à croix |
| `arrow.png` | flèche, pointe en bas : flèche qui tombe |
| `gear.png` | engrenage : Ingénieur |
| `huntMark.png` | marque du chasseur, quatre crocs vers le centre : Chasseur de monstres |
| `crossSlash.png` | deux entailles croisées en X |
| `crossedSwords.png` | deux épées croisées : Soldat |
| `laurel.png` | couronne de laurier : Champion |
| `bloodSplat.png` | éclaboussure au bord déchiqueté : Berserker |

## Liste des effets

| Effet | Allure |
|---|---|
| `weaponGlow` | arme qui s'illumine |
| `slashArc` | traînée d'un coup de taille |
| `thrustStreak` | trait d'un estoc |
| `impactSpark` | étincelles au contact |
| `shockRing` | onde au sol qui s'étend |
| `groundBurst` | éclats de terre |
| `dustPuff` | poussière de ruée ou de réception |
| `shieldDome` | dôme protecteur |
| `auraRing` | cercle lumineux persistant |
| `healSparkles` | paillettes de soin montantes |
| `holyBeam` | colonne de lumière |
| `rayonDuNeant` | rayon violet géant au centre de la ville-souvenir (charge de la vision) |
| `eclatEveil` | éveil du héros : rayons de lumière et colonne violette (vision) |
| `runeCircle` | sceau magique au sol |
| `handFlame` | flamme dans la main |
| `fireOrb` | boule de feu en vol |
| `fireExplosion` | explosion de feu |
| `slowFrost` | givre sur la cible |
| `rockShard` | rocher projeté |
| `windBlades` | lames de vent |
| `poisonCloud` | nuage toxique |
| `shadowSmoke` | fumée d'ombre |
| `summonPortal` | portail d'invocation |
| `stunStars` | étoiles d'étourdissement |
| `arrowTrail` | traînée de flèche |
| `bloodSplash` | gerbe de sang |
| `etheriumAura` | halo d'Étherium des ultimes |
| `shapeshiftBurst` | éclatement d'une métamorphose |
| `voidRift` | déchirure du Néant au sol |
| `targetMark` | viseur sur une cible marquée |
| `tornado` | tornade |
| `roarWave` | onde d'un cri |
| `windSwirl` | tourbillon de vent autour du corps |
| `featherGust` | bourrasque de plumes |
| `cableLine` | câble lancé |
| `lightWall` | mur de lumière |
| `lightningArc` | arc électrique |
| `drainStream` | âme aspirée de la cible |
| `flameCone` | cône de flammes continu |
| `waterWhip` | fouet d'eau |
| `linkBeam` | lien lumineux |
| `spiritSkull` | crâne spectral en vol |
| `ghostHands` | mains spectrales sortant du sol |
| `castCircle` | cercle d'incantation à trois étages sous les pieds (accompagnement des gestes) |
| `bodyAura` | aura qui flambe autour du corps (accompagnement des gestes) |
| `chargeGather` | énergie aspirée vers la main ou l'arme avant le coup (accompagnement des gestes) |
| `eyeGlow` | les yeux qui s'allument (cris, invocations, ultimes) |
| `bladeTrail` | traînée de lumière derrière l'arme (accompagnement des coups d'arme) |
| `lightningStrike` | éclair ramifié qui tombe du ciel |
| `energyPillar` | monolithe d'énergie qui jaillit du sol, avec débris en cubes |
| `singularityCore` | sphère qui se resserre en aspirant la lumière |
| `groundCrack` | sol fendu sous un coup puissant, qui reste quelques secondes |
| `scorchMark` | brûlure laissée au sol par le feu ou la foudre |
| `impactStar` | étoile d'impact anguleuse et traits de choc sur une cible frappée fort (joué par le jeu) |
| `ultimateBuildup` | montée d'une ultime : air aspiré, cailloux soulevés, poussière qui roule vers le héros (joué par le jeu) |
| `impactShockwave` | onde de choc à l'échelle de l'écran, avec un mur de poussière |
| `afterimageStreak` | rémanence du corps pendant un bond ou une ruée |
| `holyImpact` | impact de lumière sacrée : croix, sceau, rai venu d'en haut (Prêtre-guerrier) |
| `radiantWave` | onde de rayons et de sceau au sol (Prêtre-guerrier) |
| `holySeal` | sceau sacré persistant au sol (Prêtre-guerrier) |
| `holyCastCircle` | cercle d'incantation sacré (Prêtre-guerrier) |
| `holyGather` | lumière aspirée vers l'arme, en croix (Prêtre-guerrier) |
| `holyDust` | poussière traversée de lumière (Prêtre-guerrier) |
| `judgmentSigil` | Jugement : sceau qui s'ouvre dans le ciel |
| `judgmentPillar` | Jugement : colonne de lumière qui s'abat sur la zone |
| `verdictCross` | Coup Vertueux : croix de lumière imprimée au sol |
| `condemnationSpears` | Condamnation : lances de lumière qui tombent en éventail |
| `bastionWall` | Bastion de Lumière : mur de lumière qui monte autour de la zone |
| `devotionHalo` | Aura de Dévotion : sceau sous les pieds |
| `hallowedRunes` | Marteau Sanctifié : sceaux qui tournent autour de l'arme |
| `purifyingTide` | Vague Purificatrice : marée de rayons et plumes de lumière |
| `hallowedHammerSlam` | Marteau Sanctifié : marteau de lumière qui tombe du ciel et frappe le sol |
| `soulImpact` | impact : crâne qui surgit, fumée noire, feux follets (Nécromancien) |
| `necroWave` | vague de fumée noire au liseré vert (Nécromancien) |
| `graveRift` | portail : sceau à crâne, ombre, colonne verte (Nécromancien) |
| `necroCastCircle` | cercle d'incantation à crâne (Nécromancien) |
| `soulGather` | âmes aspirées vers la main (Nécromancien) |
| `necroAura` | fumée noire et feux follets autour du corps (Nécromancien) |
| `soulMotes` | âmes qui reviennent au lanceur (Nécromancien) |
| `boneBurst` | os et terre qui jaillissent (Nécromancien) |
| `boneRise` | Serviteur squelette : os qui tournent, crâne qui flambe |
| `deathBrand` | Chevalier de la mort : éclair vert, flamme, grand crâne |
| `lichCrown` | Seigneur liche : couronne de crânes qui tourne |
| `wailRings` | Poltergeist : anneaux du cri du spectre |
| `soulVortex` | Tempête d'âmes : tourbillon de fumée, crânes et feux follets |
| `miasmaSkulls` | Miasme : crânes qui montent dans la brume |
| `legionRise` | Légion du Néant : armée d'âmes qui surgit de toute la zone |
| `poltergeistFlight` | Poltergeist : crâne hurlant qui file droit devant |
| `miasmaFog` | Miasme : brume verdâtre qui roule sur la zone |
| `wildImpact` | impact : griffures, feuilles arrachées, terre (Druide) |
| `clawRend` | grandes griffures qui restent un instant sur la cible (Druide) |
| `rootWave` | onde : sceau de racines, terre et feuilles (Druide) |
| `wildShift` | métamorphose : tourbillon de feuilles, sceau debout (Druide) |
| `druidCastCircle` | cercle d'incantation de racines et feuilles (Druide) |
| `natureAura` | feuilles et lumière autour du corps (Druide) |
| `leafGather` | feuilles aspirées vers la main (Druide) |
| `leafDust` | poussière et feuilles aux pieds (Druide) |
| `bearRunes` | Ours runique : sceau de racines qui bat, sol fendu |
| `stagBloom` | Grand Cerf : fleurs de lumière et feuilles sur son passage |
| `soulStream` | Siphon d'âme : flot de feux follets et de crânes qui revient vers le lanceur |
| `featherGale` | Plumes de bourrasque : ailes déployées et mur de plumes vers l'avant |
| `shadowCut` | impact : croissant de lame violet doublé d'encre (Voleur) |
| `shadowTrail` | traînée d'ombre d'un carreau (Voleur) |
| `shadowThrust` | estoc d'ombre et kunai de lumière (Voleur) |
| `shadowAura` | flamme noire qui s'arrache du corps (Voleur) |
| `shadowGather` | ombre aspirée, croissant qui tourne (Voleur) |
| `shadowCastCircle` | flaque d'ombre bordée de croissants (Voleur) |
| `shadowStep` | fumée noire aux pieds (Voleur) |
| `ambushCross` | Embuscade : deux croissants géants en X sur la cible |
| `kunaiVolley` | Barrage illusoire : volée de kunais d'ombre |
| `smokeBank` | Écran de fumée : banc de fumée noire sur la zone |
| `eclipse` | Éclipse du Néant : soleil noir et pluie de kunais |
| `tracerTrail` | traçante cyan qui crépite (Ranger) |
| `bulletHit` | impact : viseur qui se referme, éclat, ricochets (Ranger) |
| `muzzleBlast` | éclair de bouche, fumée, étincelles au départ d'un tir (Ranger) |
| `reticleCircle` | viseur hexagonal au sol (Ranger) |
| `rangerGather` | viseur qui se resserre sur l'arme (Ranger) |
| `rangerDust` | poussière et étincelles comme des douilles (Ranger) |
| `pulseRing` | onde hexagonale nette (Ranger) |
| `bulletRing` | Danse des balles : couronne de traçantes |
| `bulletRain` | Déluge du Néant : pluie de traçantes et viseurs au sol |
| `graceBeam` | Chapelain : trois auréoles qui descendent sur la cible, auréole au sol, plumes qui tombent |
| `haloWave` | Chapelain : auréoles qui s'élargissent jusqu'au bord de la zone, plumes du bord |
| `graceMotes` | Chapelain : auréole au-dessus de l'allié soigné, plumes et grains de lumière |
| `haloCircle` | Chapelain : cercle d'incantation, trois auréoles étagées et plumes |
| `morphVortex` | Druide : tourbillon de feuilles et lueur verte pendant que le héros rapetisse avant de devenir la bête (joué par toute forme complète) |
| `featherBolt` | Chapelain : projectile blanc cerclé d'une auréole, qui sème des plumes (Châtiment céleste) |
| `graceImpact` | Chapelain : éclat en croix, auréole, plumes arrachées |
| `graceDome` | Chapelain : dôme doux ourlé d'une auréole, plumes qui tombent |
| `angelWings` | Chapelain : ailes de lumière dans le dos et auréole (Intervention suprême, Égide divine, Nova sanctifiée, Aura de protection) |
| `solarBeam` | Paladin : soleil au-dessus de la cible, colonne drue, soleil au sol |
| `sunWave` | Paladin : soleil qui s'ouvre au sol jusqu'au bord de la zone, mur de braises |
| `sunImpact` | Paladin : soleil qui éclate sur la cible en tournant |
| `sunCircle` | Paladin : cercle d'incantation solaire, petit soleil au-dessus de la tête |
| `sunSeal` | Paladin : sceau solaire au sol (aussi la charge de l'Onde solaire) |
| `solarArc` | Paladin : taille dorée épaisse, liseré blanc, braises |
| `crestWard` | Paladin : écu de lumière dressé devant le héros (Éclat de bouclier, Garde scintillante, Forteresse du Néant) |
| `dawnCorona` | Paladin : soleil dans le dos du héros (Arme de l'aube, Forteresse du Néant, Courroux du juste) |
| `windArrowTrail` | Archer : trait vif dans une traînée d'air et filets de vent |
| `arrowImpact` | Archer : trait de choc, anneau d'air, échardes |
| `windDust` | Archer : poussière balayée par un coup de vent |
| `arrowStorm` | Archer : pluie de flèches sur toute la zone (Pluie de flèches, Déluge d'acier) |
| `deployPuff` | Ingénieur : engrenage au sol, poussière, étincelles de soudure et boulons (pose d'une tourelle, d'un piège) |
| `weldSpark` | Ingénieur : éclair de soudure, engrenage qui éclate, étincelles lourdes |
| `gearWave` | Ingénieur : engrenage qui s'ouvre au sol jusqu'au bord de la zone |
| `gearSeal` | Ingénieur : trois engrenages qui s'engrènent au sol (aussi la charge du Bastion d'Étherium) |
| `gearCircle` | Ingénieur : cercle d'incantation à engrenages, étincelles qui crépitent |
| `orbitalStrike` | Ingénieur : visée qui se verrouille, trait de feu du ciel, colonne brûlante (Éradication ciblée) |
| `hunterImpact` | Chasseur de monstres : taille en croix, gouttes sombres |
| `crimsonArc` | Chasseur de monstres : deux arcs parallèles rouges |
| `boltTrail` | Chasseur de monstres : sillage lourd d'un carreau |
| `huntStreak` | Chasseur de monstres : estoc rouge, choc de lignes au bout |
| `huntWave` | Chasseur de monstres : marque du chasseur qui s'ouvre au sol |
| `hunterDust` | Chasseur de monstres : poussière rasée d'une traînée rouge |
| `preyMark` | Chasseur de monstres : marque de la proie barrée d'une croix (Mise à mort) |
| `galeArc` | Lame du vent : arc net, arc d'air plus large, croissants qui filent |
| `galeCut` | Lame du vent : deux croissants qui se croisent sur la cible |
| `galeRing` | Lame du vent : anneau d'air au sol, filets de vent qui tournent |
| `galeBlades` | Lame du vent : grand croissant qui tournoie en vol, sillage de vent (remplace `windBlades`) |
| `galeStreak` | Lame du vent : estoc d'air dans une gaine de vent |
| `bladeCyclone` | Lame du vent : croissants qui tournent autour du corps (Tempête tranchante, Danse de l'ouragan) |
| `steelArc` | Soldat : arc large et lourd au fil blanc, étincelles qui tombent |
| `steelClash` | Soldat : étoile d'un choc d'acier, gerbe d'étincelles |
| `quakeRing` | Soldat : sol fendu jusqu'au bord de la zone, blocs qui sautent |
| `heavyDust` | Soldat et Champion : nuage de poussière épais, mottes |
| `warBanner` | Soldat : épées croisées au-dessus de la tête (Cri de ralliement, Maître de guerre du Néant) |
| `bronzeClash` | Champion : choc de bronze, anneau dressé, traits de choc |
| `laurelWave` | Champion : couronne de laurier qui s'ouvre au sol |
| `gladiusArc` | Champion : arc court et épais, onde au bout du coup |
| `lanceStreak` | Champion : estoc épais couleur bronze |
| `bronzeDome` | Champion : dôme de bronze sur une couronne de laurier |
| `laurelCrown` | Champion : couronne de laurier au-dessus de la tête (Cri de ralliement, Provocation) |
| `shieldRow` | Champion : trois grands écus de bronze dressés devant lui (Phalange, Mur vivant) |
| `rageImpact` | Berserker : éclaboussure rouge, étoile d'impact, gouttes lourdes |
| `ragingArc` | Berserker : arc rouge doublé d'ombre noire, gouttes |
| `bloodWave` | Berserker : éclaboussure qui s'étale au sol, fumée noire au bord |
| `rageDust` | Berserker : poussière et braises rouges |
| `rageAura` | Berserker : flammes rouges et noires qui montent du corps (aussi Frénésie moribonde, Entaille sanglante) |
| `rageRoar` | Berserker : anneaux rouges du hurlement, traits de choc |
| `tracerVolley` | Rafale : traçantes en éventail et éclairs de bouche (Ranger) |

| `steamBurst` | jet de vapeur |
| `lavaPool` | flaque de lave |
| `mistCloud` | brume au sol |
| `iceShards` | éclats de glace |
| `stoneWall` | roche et poussière d'un mur qui surgit |
| `boneWall` | os et terre d'un mur d'os qui surgit |
| `turretBolt` | carreau d'une tourelle en vol |
| `soulOrb` | orbe d'âme du Seigneur Liche en vol |
| `soulBlast` | explosion d'un orbe d'âme |
| `shadowBolt` | trait d'ombre du Barrage Illusoire |

## Accompagnement des gestes

`flourishes/gestures.json` donne, pour chaque geste du héros, des effets joués en plus des visuels de la compétence, avec les mêmes champs qu'un visuel (`effect`, `anchor`, `from`, `to`, `color`, `scale`, `glow`) : l'énergie qui se rassemble avant un coup, l'aura du corps, le cercle d'incantation, le regard qui s'allume. Ils prennent la teinte de la classe. Une compétence s'en passe avec `"flourish": false`. Une ultime garde son aura et son regard tant qu'elle dure.

## Vocabulaire des classes

Chaque classe a ses formes, pas seulement sa couleur. `palettes/vocabulary.json` donne, classe par classe, l'effet propre qui remplace un effet commun pour toutes ses compétences et les accompagnements de leurs gestes : chez le Prêtre-guerrier, `impactSpark` devient `holyImpact`, `shockRing` devient `radiantWave`, `castCircle` devient `holyCastCircle`… Une compétence garde en plus ses effets signature, qu'elle cite elle-même.
