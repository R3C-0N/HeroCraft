use super::blocks::block::*;
use super::blocks::*;
use super::buildings::*;
use super::geometry::*;
use super::map::*;
use super::planner::*;
use super::*;
use crate::cubed_sphere::PlanetDescriptor;
use herocraft_common::BlockId;

fn generator(seed: u64) -> PlanetWorldGenerator {
    PlanetWorldGenerator::new(PlanetDescriptor { seed, ..Default::default() })
}

fn all_settlements(generator: &PlanetWorldGenerator) -> Vec<&Settlement> {
    let mut found = Vec::new();
    for face in PlanetFace::ALL {
        for cz in 0..CELLS_PER_FACE {
            for cx in 0..CELLS_PER_FACE {
                if let Some(s) = generator.structures.cell(generator, face, cx, cz) {
                    found.push(s);
                }
            }
        }
    }
    found
}

#[test]
fn test_structure_blocks_have_sheets() {
    for (block, id) in block::get().all() {
        assert_eq!(herocraft_common::blocks().find(id), Some(block), "{id}");
    }
    assert!(herocraft_common::blocks().is_known(facing(b().plank_stairs, Side::West)));
    assert!(herocraft_common::blocks().is_known(facing(b().ladder, Side::East)));
}

/// Piller une ville ne doit rapporter ni minerai ni métal : aucun bloc posé par les structures
/// n'est un minerai ou un bloc de métal, ni ne se casse en l'un d'eux, et aucune recette ne
/// prend un ornement pour ingrédient
#[test]
fn test_structures_yield_no_ore_nor_metal() {
    let registry = herocraft_common::blocks();
    let precious = [
        "crystal",
        "goldBar",
        "ironPlate",
        "bronzePlate",
        "mithrilPlate",
        "copperPlate",
        "steelPlate",
        "diamondBar",
        "ironBar",
        "copperBar",
        "obsidian",
    ];
    let valuable =
        |id: &str| precious.contains(&id) || id.ends_with("Ore") || id.contains("Ornate") || id.contains("Plate") || id.ends_with("Bar");
    for (block, id) in block::get().all() {
        assert!(!valuable(id), "{id} est un minerai ou un métal");
        if let Some(drop) = registry.drop_of(block) {
            let dropped = registry.get(drop).unwrap();
            assert!(!valuable(&dropped.id), "{id} se casse en {}", dropped.id);
        }
    }
    // Les ornements ne figurent dans aucune fiche d'objet, de bloc ou d'établi, hors la leur
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets");
    let ornaments = ["ornementBronze", "ornementMithril", "ornementOr", "ornementFer", "cristalTaille"];
    let mut stack = vec![root];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(&dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|e| e == "json") {
                let text = std::fs::read_to_string(&path).unwrap();
                let own = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
                for o in ornaments.iter().filter(|&&o| o != own) {
                    assert!(!text.contains(&format!("\"{o}\"")), "{} cite {o}", path.display());
                }
            }
        }
    }
}

#[test]
fn test_houses_and_lamps_are_lit() {
    let generator = generator(2026);
    let settlements = all_settlements(&generator);
    let (mut houses, mut lamps) = (0, 0);
    for s in settlements.iter().filter(|s| s.culture.is_some()) {
        for piece in &s.pieces {
            match piece {
                Piece::House(h) if !matches!(h.usage, Use::Barn) => {
                    // Chaque étage a sa torche, posée sur le plancher, à l'intérieur des murs
                    let torches: Vec<_> = h.torches().collect();
                    assert!(torches.len() >= h.storeys as usize, "{h:?}");
                    for (x, level, z) in torches {
                        assert!(h.foot.contains(x, z) && !h.foot.on_edge(x, z));
                        assert_eq!(h.block(x, h.floor + level, z, h.floor), Some(b().torch), "{h:?}");
                        let below = h.block(x, h.floor + level - 1, z, h.floor).unwrap();
                        assert!(below.is_solid(), "torche posée sur {below:?}");
                    }
                    houses += 1;
                }
                Piece::Lamp { x, z, masonry } => {
                    // Le poteau est une barrière, la lumière au-dessus
                    let ground = 100;
                    assert!(piece.block(*x, ground + 1, *z, ground).unwrap().is_fence());
                    assert!(piece.block(*x, ground + LAMP_LIGHT, *z, ground).unwrap().light() > 0, "{masonry:?}");
                    lamps += 1;
                }
                _ => {}
            }
        }
        // Les lumières que le plan annonce sont bien celles qu'il pose
        let lights = s.lights(s.bounds, |_, _| 100);
        assert!(!lights.is_empty());
        for (x, y, z, block) in lights {
            assert_eq!(s.block(x, y, z, 100), Some(block));
        }
    }
    assert!(houses > 50 && lamps > 20, "{houses} maisons, {lamps} lampadaires");
}

#[test]
fn test_planet_has_towns_villages_and_ruins() {
    let mut grandes = 0;
    for seed in [2026, 1234567890] {
        let generator = generator(seed);
        let settlements = all_settlements(&generator);
        let count = |kind| settlements.iter().filter(|s| s.kind == kind).count();
        let (towns, villages, ruins) = (count(SettlementKind::Town), count(SettlementKind::Village), count(SettlementKind::Ruins));
        println!("graine {seed} : {towns} villes, {villages} villages, {ruins} ruines");
        assert!(towns >= 1, "aucune ville");
        assert!(villages >= 5, "seulement {villages} villages");
        assert!(ruins >= 5, "seulement {ruins} ruines");
        for s in &settlements {
            // Le plan reste dans sa case (une ville, dans sa région), donc sur sa face
            let (cx, cz) = (s.center.0.div_euclid(CELL), s.center.1.div_euclid(CELL));
            let home = if s.kind == SettlementKind::Town {
                let (rx, rz) = (cx.div_euclid(REGION_CELLS), cz.div_euclid(REGION_CELLS));
                Rect::sized(rx * REGION_BLOCKS, rz * REGION_BLOCKS, REGION_BLOCKS, REGION_BLOCKS)
            } else {
                Rect::sized(cx * CELL, cz * CELL, CELL, CELL)
            };
            assert!(
                home.contains(s.bounds.x0, s.bounds.z0) && home.contains(s.bounds.x1 - 1, s.bounds.z1 - 1),
                "{:?} sort de sa case",
                s.kind
            );
            assert!(s.top <= crate::edits::WORLD_HEIGHT);
        }
        // Une capitale, une seule, et des villes des deux autres tailles
        let sized = |z| settlements.iter().filter(|s| s.size == Some(z)).count();
        println!("  {} petites villes, {} grandes villes", sized(TownSize::PetiteVille), sized(TownSize::GrandeVille));
        assert_eq!(sized(TownSize::Capitale), 1, "une capitale par planète");
        assert!(sized(TownSize::PetiteVille) >= 1);
        grandes += sized(TownSize::GrandeVille);
    }
    assert!(grandes >= 1, "aucune grande ville");
}

#[test]
fn test_plans_do_not_depend_on_reading_order() {
    let a = generator(77);
    let b = generator(77);
    let first: Vec<_> = all_settlements(&a).iter().map(|s| (s.face, s.center, s.kind, s.pieces.len())).collect();
    // Lecture dans l'ordre inverse
    let mut second = Vec::new();
    for face in PlanetFace::ALL.iter().rev() {
        for cz in (0..CELLS_PER_FACE).rev() {
            for cx in (0..CELLS_PER_FACE).rev() {
                if let Some(s) = b.structures.cell(&b, *face, cx, cz) {
                    second.push((s.face, s.center, s.kind, s.pieces.len()));
                }
            }
        }
    }
    second.sort_by_key(|k| (face_index(k.0), k.1.1.div_euclid(CELL), k.1.0.div_euclid(CELL)));
    let mut first_sorted = first.clone();
    first_sorted.sort_by_key(|k| (face_index(k.0), k.1.1.div_euclid(CELL), k.1.0.div_euclid(CELL)));
    assert_eq!(first_sorted, second);
}

#[test]
fn test_chunks_single_blocks_and_support_agree_in_a_town() {
    use crate::edits::{BlockPos, TerrainEdits, TerrainQuery, WORLD_HEIGHT};
    use herocraft_common::PlanetChunkCoord;
    let generator = generator(2026);
    let town = all_settlements(&generator).into_iter().find(|s| s.kind == SettlementKind::Town).expect("une ville");
    let face = town.face;
    let edits = TerrainEdits::new(None);
    let mut query = TerrainQuery::new(&generator, &edits);
    // Le chunk du centre (la fontaine) et celui d'une tour d'angle, sur toute leur hauteur utile
    for (bx, bz) in [town.center, (town.bounds.x0 + 2, town.bounds.z0 + 2)] {
        let (cx, cz) = (bx.div_euclid(32), bz.div_euclid(32));
        let ground = generator.sample_block_column(face, bx, bz).elevation.floor() as i32;
        let mut structure_blocks = 0;
        for layer in (ground - 10).div_euclid(32)..=(town.top).div_euclid(32) {
            let chunk = generator.generate_chunk(&PlanetChunkCoord::new(face, cx, cz, layer));
            for z in (0..32).step_by(3) {
                for x in 0..32 {
                    for y in 0..32 {
                        let (gx, gy, gz) = (cx * 32 + x, layer * 32 + y, cz * 32 + z);
                        let block = generator.block_at(face, gx, gy, gz);
                        assert_eq!(chunk.get_voxel(x as u8, y as u8, z as u8), block, "({gx}, {gy}, {gz})");
                        if !block.is_air()
                            && !matches!(block, BlockId::STONE | BlockId::DIRT | BlockId::GRASS | BlockId::SAND | BlockId::WATER)
                        {
                            structure_blocks += 1;
                        }
                    }
                }
            }
        }
        assert!(structure_blocks > 100, "seulement {structure_blocks} blocs bâtis");
        // Le dessus porteur d'une colonne bâtie : le premier bloc non vide en descendant
        for (x, z) in [(bx, bz), (bx + 1, bz), (bx + 3, bz + 2)] {
            for from_y in [WORLD_HEIGHT - 1, town.top + 2, ground + 3, ground, ground - 3] {
                let naive = (0..=from_y)
                    .rev()
                    .find(|&y| crate::edits::bears(edits.block(&generator, BlockPos::new(face, x, y, z))))
                    .map_or(0, |y| y + 1);
                assert_eq!(query.support_top(face, x, z, from_y), naive, "({x}, {z}) depuis {from_y}");
            }
        }
    }
}

#[test]
fn test_no_vegetation_on_buildings_streets_and_fields() {
    let generator = generator(2026);
    let all: Vec<_> = all_settlements(&generator).into_iter().filter(|s| s.kind != SettlementKind::Ruins).collect();
    // La première ville et les cinq premiers villages
    let town = all.iter().copied().find(|s| s.kind == SettlementKind::Town);
    let settlements: Vec<_> = town.into_iter().chain(all.iter().copied().filter(|s| s.kind == SettlementKind::Village).take(5)).collect();
    assert!(settlements.iter().any(|s| s.kind == SettlementKind::Town));
    let mut checked = 0;
    for s in settlements {
        for piece in &s.pieces {
            let rect = piece.rect();
            for z in rect.z0..rect.z1 {
                for x in rect.x0..rect.x1 {
                    let column = generator.sample_block_column(s.face, x, z);
                    let ground = column.elevation.floor() as i32;
                    for y in ground - 1..ground + crate::vegetation::VEGETATION_SPAN {
                        let with = generator.column_block(&column, s.face, x, y, z);
                        let without = generator.column_block_without_vegetation(&column, s.face, x, y, z);
                        assert_eq!(with, without, "{} : végétation en ({x}, {y}, {z})", s.kind.name());
                    }
                    checked += 1;
                }
            }
        }
    }
    assert!(checked > 10_000);
}

#[test]
fn test_every_town_and_village_has_a_culture_that_shapes_it() {
    let generator = generator(2026);
    let all = all_settlements(&generator);
    let mut seen = std::collections::HashMap::new();
    for s in &all {
        if s.kind == SettlementKind::Ruins {
            assert_eq!(s.culture, None, "des ruines sans peuple");
            continue;
        }
        let culture = s.culture.expect("une culture par ville et village");
        *seen.entry(culture).or_insert(0) += 1;
        let masonry = Masonry::of(culture);
        for piece in &s.pieces {
            match piece {
                // La citadelle d'une capitale a des murs plus hauts, de la même pierre
                Piece::Rampart { masonry: m, .. }
                | Piece::Gate { masonry: m, .. }
                | Piece::Tower { masonry: m, .. }
                | Piece::Lamp { masonry: m, .. } => {
                    assert_eq!(
                        (m.wall, m.accent, m.cap, m.palisade),
                        (masonry.wall, masonry.accent, masonry.cap, masonry.palisade),
                        "{} {culture:?} : remparts d'une autre culture",
                        s.kind.name()
                    )
                }
                Piece::House(h) if h.usage == Use::Home && culture == Culture::ElfesDesBois => {
                    assert!(
                        h.style.roof.is_some_and(|r| [b().green_leaf, b().dark_leaf, b().light_leaf].contains(&r)),
                        "toit de feuillage elfe"
                    )
                }
                Piece::House(h) if h.usage == Use::Home && culture == Culture::HautsElfes => assert_eq!(h.style.wall, b().white_brick),
                Piece::House(h) if h.usage == Use::Home && culture == Culture::Nains => {
                    assert!([b().cut_stone, b().flint_brick, b().hard_stone].contains(&h.style.wall), "maison naine en {:?}", h.style.wall)
                }
                _ => {}
            }
        }
    }
    // Les dix peuples se partagent la planète
    assert_eq!(seen.len(), Culture::ALL.len(), "{seen:?}");
    // Le tirage est stable : la même graine redonne les mêmes cultures
    let again = generator2026_cultures();
    assert_eq!(again, all.iter().map(|s| s.culture).collect::<Vec<_>>());
}

#[test]
fn test_every_race_has_a_village_and_only_town_builders_have_towns() {
    for seed in [2026, 42, 7] {
        let generator = generator(seed);
        let all = all_settlements(&generator);
        for culture in Culture::ALL {
            assert!(
                all.iter().any(|s| s.kind == SettlementKind::Village && s.culture == Some(culture)),
                "graine {seed} : aucun village {culture:?}"
            );
        }
        for s in all.iter().filter(|s| s.kind == SettlementKind::Town) {
            assert!(s.culture.unwrap().builds_towns(), "graine {seed} : ville {:?}", s.culture);
        }
        // Chaque région réservée a bien son village, de sa race, dans la case choisie
        let pins = generator.structures.pins(&generator);
        assert_eq!(pins.len(), Culture::ALL.len());
        for pin in pins {
            let s = generator.structures.cell(&generator, pin.face, pin.cell.0, pin.cell.1).expect("le village réservé");
            assert_eq!((s.kind, s.culture), (SettlementKind::Village, Some(pin.culture)));
        }
    }
}

#[test]
fn test_race_villages_have_their_own_shape() {
    let generator = generator(2026);
    let all = all_settlements(&generator);
    let village = |c: Culture| all.iter().find(|s| s.kind == SettlementKind::Village && s.culture == Some(c)).unwrap();
    // Camp demi-orque : une arène et une palissade qu'aucun bâtiment ne touche
    let camp = village(Culture::DemiOrques);
    assert!(camp.pieces.iter().any(|p| matches!(p, Piece::Arena { .. })));
    let walls: Vec<Rect> =
        camp.pieces.iter().filter(|&p| matches!(p, Piece::Rampart { .. } | Piece::Gate { .. })).map(|p| p.rect()).collect();
    assert!(!walls.is_empty(), "une palissade");
    for piece in &camp.pieces {
        if matches!(piece, Piece::House(_) | Piece::Forge(_) | Piece::Arena { .. }) {
            assert!(walls.iter().all(|w| !w.intersects(&piece.rect())), "un bâtiment dans la palissade : {piece:?}");
        }
    }
    // Revenants et Hommes-bêtes sur pilotis ; Gnomes dans des buttes à porte basse
    for (culture, stilts) in [(Culture::Revenants, 2), (Culture::HommesBetes, 2)] {
        let homes: Vec<&House> = village(culture)
            .pieces
            .iter()
            .filter_map(|p| if let Piece::House(h) = p { (h.usage == Use::Home).then_some(h) } else { None })
            .collect();
        assert!(!homes.is_empty());
        assert!(homes.iter().all(|h| h.stilts == stilts), "{culture:?}");
    }
    let burrows = village(Culture::Gnomes)
        .pieces
        .iter()
        .filter(|p| matches!(p, Piece::House(h) if h.form == Form::Burrow && h.usage == Use::Home))
        .count();
    assert!(burrows >= 2);
    assert!(village(Culture::Revenants).pieces.iter().any(|p| matches!(p, Piece::Ossuary { .. })));
    assert!(village(Culture::Sylphes).pieces.iter().any(|p| matches!(p, Piece::Obelisk { .. })));
    assert!(village(Culture::Aasimars).pieces.iter().any(|p| matches!(p, Piece::Sanctuary { .. })));
    assert!(village(Culture::HommesBetes).pieces.iter().filter(|p| matches!(p, Piece::Totem { .. })).count() >= 4);
}

#[test]
fn test_burrow_has_a_room_a_low_door_and_grass_on_top() {
    let style = Style::village(Culture::Gnomes, BiomeType::Plains, &mut Dice(1));
    let mut house = House::home(Rect::sized(0, 0, 7, 6), 10, 1, Side::North, style);
    house.form = Form::Burrow;
    let (dx, dz) = house.door_column();
    let at = |x, y, z| house.block(x, y, z, 10).unwrap_or(BlockId::AIR);
    assert_eq!(at(dx, 10, dz), BlockId::AIR, "porte ouverte");
    assert_ne!(at(dx, 11, dz), BlockId::AIR, "porte d'un seul bloc");
    assert_eq!(at(dx, 10, dz - 1), BlockId::AIR, "tunnel dans le talus");
    let (cx, cz) = house.foot.center();
    for y in 10..13 {
        assert!(!at(cx, y, cz).is_solid() || at(cx, y, cz) == b().workbench || at(cx, y, cz) == b().furnace, "salle libre à {y}");
    }
    let top = (10..30).rev().find(|&y| at(cx, y, cz) != BlockId::AIR).unwrap();
    assert_eq!(at(cx, top, cz), GRASS);
    assert!(top >= 13);
}

fn generator2026_cultures() -> Vec<Option<Culture>> {
    let generator = generator(2026);
    all_settlements(&generator).into_iter().map(|s| s.culture).collect()
}

#[test]
fn test_most_residents_share_the_culture_of_their_town() {
    let generator = generator(2026);
    let all = all_settlements(&generator);
    let town = all.iter().find(|s| s.kind != SettlementKind::Ruins).unwrap();
    let home = town.culture.unwrap();
    let residents: Vec<Culture> = (0..400).map(|n| town.resident_culture(n)).collect();
    let natives = residents.iter().filter(|&&c| c == home).count();
    assert!((300..390).contains(&natives), "{natives} natifs sur 400");
    assert!(residents.iter().any(|&c| c != home), "quelques étrangers");
    assert_eq!(residents[17], town.resident_culture(17));
}

#[test]
fn test_spires_and_palisades_stand_on_towers() {
    for culture in Culture::ALL {
        let masonry = Masonry::of(culture);
        let rect = Rect::around(0, 0, 2);
        let tower = Piece::Tower { rect, floor: 50, masonry };
        let span = tower.span(50);
        assert!(span.end >= 50 + masonry.tower_top());
        let block = |x, y, z| tower.block(x, y, z, 50).unwrap_or(BlockId::AIR);
        assert_eq!(block(2, 50, 0), masonry.wall, "{culture:?}");
        assert_eq!(block(0, 50 + masonry.tower_height - 1, 0), masonry.deck);
        match masonry.spire {
            Some(spire) => assert_eq!(block(0, 50 + masonry.tower_height + 3, 0), spire, "{culture:?} : pointe"),
            None => assert!(block(0, 50 + masonry.tower_height + 1, 0).is_air()),
        }
        // Créneaux ou pieux, un sur deux
        let wall = Piece::Rampart { rect: Rect::sized(0, 0, 4, 1), masonry, walk: false };
        let top: Vec<bool> = (0..4).map(|x| wall.block(x, 50 + masonry.height, 0, 50).is_some()).collect();
        assert_eq!(top, [true, false, true, false]);
    }
}

#[test]
fn test_houses_have_walls_roof_and_open_door() {
    let generator = generator(2026);
    let village = all_settlements(&generator).into_iter().find(|s| s.kind == SettlementKind::Village).expect("un village");
    let house =
        village.pieces.iter().find_map(|p| if let Piece::House(h) = p { (h.usage == Use::Home).then_some(*h) } else { None }).unwrap();
    let face = village.face;
    let block = |x: i32, y: i32, z: i32| generator.block_at(face, x, y, z);
    let (dx, dz) = house.door_column();
    assert!(block(dx, house.floor, dz).is_air() && block(dx, house.floor + 1, dz).is_air(), "porte bouchée");
    assert!(!block(dx, house.floor - 1, dz).is_air(), "seuil manquant");
    let (cx, cz) = house.foot.center();
    // Plancher, air dedans, toit au-dessus
    assert!(!block(cx, house.floor - 1, cz).is_air());
    assert!(block(cx, house.floor + 1, cz).is_air() || house.storeys > 1);
    assert!((house.floor + house.wall_height()..house.top()).any(|y| !block(cx, y, cz).is_air()), "pas de toit");
    // Un coin du mur
    assert_eq!(block(house.foot.x0, house.floor, house.foot.z0), house.style.corner);
}

#[test]
fn test_towns_and_villages_have_varied_buildings() {
    let generator = generator(2026);
    let all = all_settlements(&generator);
    let usage = |s: &Settlement, u: Use| s.pieces.iter().filter(|p| matches!(p, Piece::House(h) if h.usage == u)).count();
    let towns: Vec<_> = all.iter().filter(|s| s.kind == SettlementKind::Town).collect();
    assert!(!towns.is_empty());
    for town in &towns {
        assert!(usage(town, Use::Church) >= 1, "une église par ville");
        assert!(town.pieces.iter().any(|p| matches!(p, Piece::TownHall { .. } | Piece::Keep { .. })), "ni hôtel de ville ni donjon");
        assert!(usage(town, Use::Tavern) >= 1, "pas de taverne");
        let stalls = town.pieces.iter().filter(|p| matches!(p, Piece::Stall(_))).count();
        assert!(stalls >= 4, "pas de marché : {stalls} étals dans {:?} {:?}", town.size, town.center);
    }
    let villages: Vec<_> = all.iter().filter(|s| s.kind == SettlementKind::Village).collect();
    for u in [Use::Church, Use::Tavern, Use::Barn] {
        assert!(villages.iter().any(|v| usage(v, u) > 0), "aucun village n'a de {u:?}");
    }
    assert!(villages.iter().any(|v| v.pieces.iter().any(|p| matches!(p, Piece::Forge(_)))), "aucune forge de village");
    let homes = || all.iter().flat_map(|s| &s.pieces).filter_map(|p| if let Piece::House(h) = p { Some(h) } else { None });
    assert!(homes().any(|h| h.roof == Roof::Hip), "pas de toit à quatre pans");
    assert!(homes().any(|h| h.chimney), "pas de cheminée");
    assert!(homes().any(|h| h.porch), "pas de porche");
}

#[test]
fn test_every_building_has_an_open_door_and_a_roof() {
    let generator = generator(2026);
    let all = all_settlements(&generator);
    let mut checked = 0;
    for s in all.iter().filter(|s| s.kind != SettlementKind::Ruins).take(8) {
        let block = |x: i32, y: i32, z: i32| generator.block_at(s.face, x, y, z);
        for piece in &s.pieces {
            let Piece::House(house) = piece else { continue };
            let (dx, dz) = house.door_column();
            let (ox, oz) = house.door.delta();
            for y in house.floor..house.floor + house.door_height() {
                assert!(block(dx, y, dz).is_air(), "{:?} : porte bouchée en ({dx}, {y}, {dz})", house.usage);
            }
            assert!(!block(dx, house.floor - 1, dz).is_air(), "{:?} : seuil manquant", house.usage);
            // Devant la porte, le passage est libre (un porche n'a de poteaux qu'aux angles)
            assert!(block(dx + ox, house.floor, dz + oz).is_air(), "{:?} : sortie bouchée", house.usage);
            // Une butte n'a ni angles ni murs droits : sa salle a trois blocs de haut
            let roof_from = match house.form {
                Form::Box => {
                    assert_eq!(block(house.foot.x0, house.floor, house.foot.z0), house.style.corner);
                    house.floor + house.wall_height()
                }
                Form::Burrow => house.floor + 3,
            };
            // Un toit au-dessus d'un coin intérieur
            let (cx, cz) = (house.foot.x0 + 1, house.foot.z0 + 1);
            assert!((roof_from..house.top()).any(|y| !block(cx, y, cz).is_air()), "{:?} : pas de toit", house.usage);
            if house.chimney {
                let (kx, kz) = house.chimney_column();
                assert!(!block(kx, house.top() - 1, kz).is_air(), "cheminée tronquée");
            }
            checked += 1;
        }
    }
    assert!(checked > 20, "{checked} bâtiments vérifiés");
}

/// Des échelles mènent au chemin de ronde : plat, libre au-dessus, ouvert sous les portes
#[test]
fn test_town_ramparts_have_ladders_up_to_a_wall_walk() {
    let generator = generator(2026);
    let towns: Vec<_> = all_settlements(&generator).into_iter().filter(|s| s.kind == SettlementKind::Town).collect();
    assert!(!towns.is_empty());
    let ladder = herocraft_common::blocks().find("ladder").unwrap();
    for town in towns {
        let block = |x: i32, y: i32, z: i32| generator.block_at(town.face, x, y, z);
        let ground = |x: i32, z: i32| generator.sample_block_column(town.face, x, z).elevation.floor() as i32;
        let mut ladders = 0;
        for piece in &town.pieces {
            match *piece {
                Piece::Ladder { x, z, back, top } => {
                    for y in ground(x, z)..top {
                        assert_eq!(block(x, y, z).kind(), ladder, "échelle interrompue en ({x}, {y}, {z})");
                    }
                    // Le mur derrière elle porte le chemin de ronde, libre jusqu'au ciel
                    let (dx, dz) = back.delta();
                    let (wx, wz) = (x + dx, z + dz);
                    assert!(block(wx, top - 1, wz).is_solid(), "pas de chemin de ronde derrière l'échelle ({x}, {z})");
                    for y in top..top + 2 {
                        assert!(block(wx, y, wz).is_air(), "chemin de ronde encombré en ({wx}, {y}, {wz})");
                    }
                    ladders += 1;
                }
                Piece::Gate { rect, masonry, walk: true } => {
                    for (x, z) in [(rect.x0, rect.z0), (rect.x1 - 1, rect.z1 - 1)] {
                        let g = ground(x, z);
                        assert!((g..g + 3).all(|y| block(x, y, z).is_air()), "porte bouchée sous le chemin de ronde");
                        assert!(block(x, g + masonry.height - 1, z).is_solid() && block(x, g + masonry.height, z).is_air());
                    }
                }
                _ => {}
            }
        }
        assert!(ladders >= 8, "seulement {ladders} échelles");
    }
}

#[test]
fn test_settlements_keep_their_distance() {
    for seed in [42, 2026] {
        let generator = generator(seed);
        let all = all_settlements(&generator);
        for (i, a) in all.iter().enumerate() {
            for b in &all[i + 1..] {
                if a.face == b.face {
                    assert!(
                        !a.bounds.expand(20).intersects(&b.bounds.expand(20)),
                        "graine {seed} : {:?} et {:?} trop proches",
                        a.center,
                        b.center
                    );
                }
            }
        }
    }
}

#[test]
fn test_towns_and_villages_are_minutes_apart() {
    let generator = generator(2026);
    let places: Vec<&Settlement> = all_settlements(&generator).into_iter().filter(|s| s.kind != SettlementKind::Ruins).collect();
    let mut nearest_gaps = Vec::new();
    for a in &places {
        let nearest = places
            .iter()
            .filter(|b| b.face == a.face && b.center != a.center)
            .map(|b| (((a.center.0 - b.center.0) as f64).powi(2) + ((a.center.1 - b.center.1) as f64).powi(2)).sqrt())
            .fold(f64::INFINITY, f64::min);
        if nearest.is_finite() {
            // Deux régions voisines : au moins 2 × REGION_MARGIN cases, moins les bords des plans
            assert!(nearest >= (2 * REGION_MARGIN * CELL - CELL) as f64, "{:?} à {nearest:.0} blocs de son voisin", a.center);
            nearest_gaps.push(nearest);
        }
    }
    nearest_gaps.sort_by(f64::total_cmp);
    let median = nearest_gaps[nearest_gaps.len() / 2];
    println!("{} villes et villages, écart médian au plus proche : {median:.0} blocs", places.len());
    assert!(places.len() >= 20, "seulement {} villes et villages", places.len());
    assert!((1300.0..3000.0).contains(&median), "écart médian {median:.0} blocs");
}
