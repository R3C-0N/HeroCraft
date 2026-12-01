use super::*;
use crate::cubed_sphere::PlanetDescriptor;
use crate::edits::TerrainEdits;
use herocraft_common::PlayerId;

fn generator() -> PlanetWorldGenerator {
    PlanetWorldGenerator::new(PlanetDescriptor { seed: 2026, ..Default::default() })
}

#[test]
fn names_follow_what_the_appearance_shows() {
    let registry = herocraft_common::professions();
    let smith = registry.get(registry.find("forgeron").unwrap()).unwrap();
    let mut rng = StdRng::seed_from_u64(7);
    let (mut women, mut men) = (0, 0);
    for i in 0..200 {
        let culture = Culture::ALL[i % 4];
        let card = card_for(culture, smith, String::new(), &mut rng);
        let feminine = looks_feminine(&card.appearance);
        assert_eq!(card.appearance.nom, card.name);
        if feminine {
            women += 1;
            assert_eq!(card.profession, "Forgeronne");
            if card.appearance.espece != "nain" {
                assert_eq!(card.appearance.barbe, "aucune", "{}", card.name);
            }
        } else {
            men += 1;
            assert_eq!(card.profession, "Forgeron");
            assert!(MASCULINE_HAIR.contains(&card.appearance.coiffure.as_str()), "{}", card.appearance.coiffure);
        }
    }
    assert!(women > 60 && men > 60, "{women} femmes, {men} hommes");
    // Les mêmes tirages donnent des noms différents selon le sexe
    let (mut a, mut b) = (StdRng::seed_from_u64(1), StdRng::seed_from_u64(1));
    let she: Vec<String> = (0..20).map(|_| random_name(Culture::Humains, true, &mut a)).collect();
    let he: Vec<String> = (0..20).map(|_| random_name(Culture::Humains, false, &mut b)).collect();
    assert_ne!(she, he);
}

#[test]
fn the_nav_grid_finds_a_way_around_a_wall() {
    let mut nav = NavGrid::new(Rect::new(0, 0, 20, 20));
    nav.set_rect(Rect::new(10, 0, 11, 18), true);
    let path = nav.path((2, 2), (17, 2)).unwrap();
    assert_eq!(*path.last().unwrap(), (17, 2));
    // Il passe par le trou au bout du mur
    assert!(path.iter().any(|c| c.1 >= 18), "{path:?}");
    // Chaque tronçon est praticable en ligne droite
    let mut from = (2, 2);
    for &c in &path {
        assert!(nav.line_clear(from, c), "{from:?} → {c:?}");
        from = c;
    }
    nav.set_rect(Rect::new(10, 18, 11, 20), true);
    assert!(nav.path((2, 2), (17, 2)).is_none());
}

#[test]
fn a_route_follows_the_road_from_either_end() {
    let road = Road::for_tests(PlanetFace::PosX, (0, 0), (30, 0), vec![(0.5, 0.5), (15.5, 0.5), (30.5, 0.5)]);
    let forth = route_along(&road, (0, 0));
    let back = route_along(&road, (30, 0));
    assert_eq!((forth[0], *forth.last().unwrap()), ((0, 0), (30, 0)));
    assert_eq!((back[0], *back.last().unwrap()), ((30, 0), (0, 0)));
    assert!(forth.len() >= 10);
}

/// Une ville ou un village de la graine 2026, et les pieds d'un joueur à son centre
fn settlement(generator: &PlanetWorldGenerator) -> (Settlement, Vec3) {
    // Le plus petit établissement de la face : une capitale compterait des centaines d'habitants
    let face = PlanetFace::PosY;
    let mut found: Option<&Settlement> = None;
    for rz in 0..crate::structures::REGIONS_PER_FACE {
        for rx in 0..crate::structures::REGIONS_PER_FACE {
            if let Some(s) = generator.structures.region_settlement(generator, face, rx, rz)
                && found.is_none_or(|f| s.pieces.len() < f.pieces.len())
            {
                found = Some(s);
            }
        }
    }
    let s = found.expect("aucun établissement sur la face");
    let geometry = BlockGeometry::new(generator.base_radius());
    let edits = TerrainEdits::new(None);
    let mut query = TerrainQuery::new(generator, &edits);
    let feet = feet_at(&geometry, &mut query, face, s.center, None).unwrap();
    (s.clone(), feet)
}

#[test]
fn residents_have_homes_jobs_and_a_culture() {
    let generator = generator();
    let (s, _) = settlement(&generator);
    let registry = Arc::new(CreatureRegistry::load_default());
    let mut villages = Villages::new(1, &registry);
    assert!(villages.enabled);
    villages.found_town(&s, &generator);
    let key = (s.face, s.center.0, s.center.1);
    let town = &villages.towns[&key];
    assert!(!town.homes.is_empty());
    let residents: Vec<&Person> = villages.people.iter().filter(|p| matches!(p.role, Role::Resident { .. })).collect();
    assert!(residents.len() >= town.homes.len(), "{} habitants pour {} maisons", residents.len(), town.homes.len());
    // Des gardes, des gens de métier, et d'autres sans métier
    assert!(residents.iter().any(|p| p.guard));
    assert!(residents.iter().any(|p| !p.card.profession.is_empty() && !p.guard));
    assert!(residents.iter().any(|p| p.card.profession.is_empty()));
    // Chaque porte de maison mène à la place
    for home in &town.homes {
        assert!(town.nav.path(home.out, town.plaza).is_some(), "maison en {:?} coupée de la place", home.out);
    }
    // Le même établissement donne les mêmes habitants
    let mut again = Villages::new(1, &registry);
    again.found_town(&s, &generator);
    let names =
        |v: &Villages| v.people.iter().filter(|p| matches!(p.role, Role::Resident { .. })).map(|p| p.card.name.clone()).collect::<Vec<_>>();
    assert_eq!(names(&villages), names(&again));
}

#[test]
fn residents_walk_the_streets_by_day_and_go_home_at_night() {
    let generator = generator();
    let edits = TerrainEdits::new(None);
    let (s, feet) = settlement(&generator);
    let registry = Arc::new(CreatureRegistry::load_default());
    let mut world = CreatureWorld::new(generator.base_radius(), 2026, registry.clone());
    world.set_sun_dir(feet.normalize());
    world.tick(0.05, &generator, &edits, &[feet]);
    let key = (s.face, s.center.0, s.center.1);
    assert!(world.villages.towns[&key].active);
    let humanoids = |w: &CreatureWorld| w.creatures().iter().filter(|c| c.managed && w.villager_card(c.id).is_some()).count();
    let out = humanoids(&world);
    assert!(out > 3, "{out} habitants dehors en plein jour");
    let start: Vec<(CreatureId, Vec3)> = world.creatures().iter().filter(|c| c.managed).map(|c| (c.id, c.position)).collect();
    for _ in 0..600 {
        world.tick(0.1, &generator, &edits, &[feet]);
    }
    let block = world.geometry().block_height as f32;
    let moved = start
        .iter()
        .filter(|(id, p)| world.creatures().iter().find(|c| c.id == *id).is_some_and(|c| c.position.distance(*p) > 2.0 * block))
        .count();
    assert!(moved > 0, "personne n'a bougé en une minute");
    // La nuit tombe : ils rentrent (sauf les gardes de nuit et les voyageurs)
    world.set_sun_dir(-feet.normalize());
    for _ in 0..1800 {
        world.tick(0.1, &generator, &edits, &[feet]);
    }
    let residents_out = world
        .creatures()
        .iter()
        .filter(|c| c.managed)
        .filter(|c| world.villager_card(c.id).is_some_and(|card| card.origin.starts_with("Habitant") && card.profession != "Garde"))
        .count();
    assert!(residents_out <= out / 4, "{residents_out} habitants encore dehors la nuit (sur {out})");
    let indoors = world.villages.people.iter().filter(|p| p.task == Task::Indoors).count();
    assert!(indoors > 0);
    // Au matin, ils ressortent
    world.set_sun_dir(feet.normalize());
    for _ in 0..100 {
        world.tick(0.1, &generator, &edits, &[feet]);
    }
    assert!(humanoids(&world) > out / 2);
}

#[test]
fn killing_a_resident_is_announced_with_the_town_and_the_guards_hunt_the_killer() {
    let generator = generator();
    let edits = TerrainEdits::new(None);
    let (s, feet) = settlement(&generator);
    let registry = Arc::new(CreatureRegistry::load_default());
    let mut world = CreatureWorld::new(generator.base_radius(), 2026, registry.clone());
    world.set_sun_dir(feet.normalize());
    world.tick(0.05, &generator, &edits, &[feet]);
    let name = town_name(&s);
    let (id, herd, position, card) = world
        .creatures()
        .iter()
        .filter(|c| c.managed && c.is_alive())
        .find_map(|c| {
            world
                .villager_card(c.id)
                .filter(|card| card.origin.starts_with("Habitant") && card.profession != "Garde")
                .map(|card| (c.id, c.herd, c.position, card.clone()))
        })
        .expect("un habitant dehors");
    assert!(card.origin.ends_with(&name), "{} / {name}", card.origin);
    // Le premier coup est signalé à son auteur, une fois, avec la ville
    assert!(world.hit_by(id, position, PlayerId(5)));
    let assaults = world.take_assaults();
    assert_eq!(assaults.len(), 1);
    let warning = assaults[0].warning();
    assert!(warning.contains(&card.name) && warning.contains(&name) && warning.contains("gardes"), "{warning}");
    while world.hit_by(id, position, PlayerId(5)) {}
    assert!(world.take_assaults().is_empty(), "averti à chaque coup");
    let murders = world.take_murders();
    assert_eq!(murders.len(), 1);
    assert_eq!(murders[0].town.as_deref(), Some(name.as_str()));
    let line = murders[0].announce("Mat");
    println!("{line}");
    assert!(line.starts_with(&format!("Mat a tué {}", card.name)) && line.contains(&name) && line.contains("gardes"), "{line}");
    assert!(world.is_wanted(PlayerId(5), herd));
    assert!(world.take_murders().is_empty(), "annoncé deux fois");
}

/// Une ville fortifiée de la graine 2026
fn walled_town(generator: &PlanetWorldGenerator) -> Settlement {
    for face in PlanetFace::ALL {
        for rz in 0..crate::structures::REGIONS_PER_FACE {
            for rx in 0..crate::structures::REGIONS_PER_FACE {
                if let Some(s) = generator
                    .structures
                    .region_settlement(generator, face, rx, rz)
                    .filter(|s| s.size == Some(crate::structures::TownSize::PetiteVille))
                {
                    return s.clone();
                }
            }
        }
    }
    panic!("aucune petite ville fortifiée");
}

#[test]
fn guards_each_hold_their_own_post_beside_a_gate() {
    let generator = generator();
    let s = walled_town(&generator);
    let town = Town::new(&s);
    // Les portes du rempart (pas les passages sous le chemin de ronde, qui les doublent en dedans)
    let gates: Vec<Rect> =
        s.pieces.iter().filter_map(|p| if let Piece::Gate { rect, walk: false, .. } = p { Some(*rect) } else { None }).collect();
    let openings: Vec<Rect> = s.pieces.iter().filter_map(|p| if let Piece::Gate { rect, .. } = p { Some(*rect) } else { None }).collect();
    let posts = &town.work[&Workplace::Rempart];
    assert!(posts.len() >= gates.len() * 2 - 1, "{} postes pour {} portes", posts.len(), gates.len());
    for (k, post) in posts.iter().enumerate() {
        assert!(town.nav.walkable(post.cell));
        // Chacun le sien, et tout près d'une porte
        assert!(posts[..k].iter().all(|p| p.cell != post.cell), "deux gardes sur {:?}", post.cell);
        let near = gates.iter().any(|g| g.expand(4).contains(post.cell.0, post.cell.1));
        assert!(near, "poste {:?} loin des portes", post.cell);
        // À côté du passage, pas dedans : les gardes ne bouchent pas la porte
        assert!(openings.iter().all(|g| !g.contains(post.cell.0, post.cell.1)), "poste {:?} dans le passage", post.cell);
    }
    // Les gardes ont chacun un poste, et un garde désœuvré y retourne au lieu de patrouiller
    let registry = Arc::new(CreatureRegistry::load_default());
    let mut villages = Villages::new(1, &registry);
    villages.found_town(&s, &generator);
    let guards: Vec<Spot> = villages
        .people
        .iter()
        .filter(|p| p.guard)
        .filter_map(|p| match p.role {
            Role::Resident { work, .. } => work,
            _ => None,
        })
        .collect();
    assert!(!guards.is_empty());
    for (k, g) in guards.iter().enumerate() {
        assert!(guards[..k].iter().all(|o| o.cell != g.cell), "deux gardes au même poste");
    }
}

#[test]
fn guards_stay_at_the_gates_by_day() {
    let generator = generator();
    let edits = TerrainEdits::new(None);
    let s = walled_town(&generator);
    let geometry = BlockGeometry::new(generator.base_radius());
    let mut query = TerrainQuery::new(&generator, &edits);
    let feet = feet_at(&geometry, &mut query, s.face, s.center, None).unwrap();
    let registry = Arc::new(CreatureRegistry::load_default());
    let mut world = CreatureWorld::new(generator.base_radius(), 2026, registry.clone());
    world.set_sun_dir(feet.normalize());
    // Une petite ville est plus grande que l'ancien bourg : les gardes ont plus de chemin à faire
    for _ in 0..1800 {
        world.tick(0.1, &generator, &edits, &[feet]);
    }
    let block = geometry.block_height as f32;
    // Presque tous à leur poste (dans une ville plus grande, l'un d'eux peut être encore en chemin)
    let (mut checked, mut at_post) = (0, 0);
    for p in world.villages.people.iter().filter(|p| p.guard) {
        let (Some(id), Role::Resident { work: Some(post), .. }) = (p.creature, &p.role) else { continue };
        let Some(c) = world.creatures().iter().find(|c| c.id == id).filter(|c| !c.is_hunting()) else { continue };
        let at = cell_dir(&geometry, s.face, post.cell) * c.position.length();
        let off = at.distance(c.position) / block;
        if off < 4.0 {
            at_post += 1;
        }
        checked += 1;
    }
    assert!(at_post >= 4 && at_post * 4 >= checked * 3, "{at_post} gardes sur {checked} à leur poste");
}

/// Dans une capitale de plusieurs centaines d'habitants, seuls quelques dizaines ont un corps à la
/// fois : les autres travaillent chez eux et sortent à tour de rôle
#[test]
fn a_capital_animates_only_a_few_residents_at_a_time() {
    let generator = generator();
    let edits = TerrainEdits::new(None);
    let capital = generator.structures.capital(&generator).expect("une capitale");
    let s =
        generator.structures.region_settlement(&generator, capital.face, capital.region.0, capital.region.1).expect("la capitale").clone();
    let geometry = BlockGeometry::new(generator.base_radius());
    let mut query = TerrainQuery::new(&generator, &edits);
    let feet = feet_at(&geometry, &mut query, s.face, s.center, None).unwrap();
    let registry = Arc::new(CreatureRegistry::load_default());
    let mut world = CreatureWorld::new(generator.base_radius(), 2026, registry.clone());
    world.set_sun_dir(feet.normalize());
    let key = (s.face, s.center.0, s.center.1);
    let homes = |w: &CreatureWorld| w.villages.towns[&key].homes.len();
    let mut most = 0;
    for k in 0..600 {
        world.tick(0.1, &generator, &edits, &[feet]);
        if k == 0 {
            assert!(world.villages.towns[&key].active);
        }
        let out = world
            .villages
            .people
            .iter()
            .filter(|p| !p.guard && p.creature.is_some() && matches!(p.role, Role::Resident { town, .. } if town == key))
            .count();
        most = most.max(out);
    }
    let residents = world.villages.people.iter().filter(|p| matches!(p.role, Role::Resident { town, .. } if town == key)).count();
    println!("{residents} habitants, au plus {most} dehors à la fois");
    assert!(residents > 400, "{residents} habitants");
    assert!(most > 10 && most <= outdoor_cap(homes(&world)), "{most} habitants dehors");
    // Et ils tournent : certains sont rentrés travailler chez eux pendant que d'autres sortaient
    let indoors_by_day = world
        .villages
        .people
        .iter()
        .filter(|p| p.task == Task::Indoors && matches!(p.role, Role::Resident { town, .. } if town == key))
        .count();
    assert!(indoors_by_day > residents / 2);
}

#[test]
fn residents_near_a_player_always_have_a_body_by_day() {
    let generator = generator();
    let edits = TerrainEdits::new(None);
    let capital = generator.structures.capital(&generator).expect("une capitale");
    let s =
        generator.structures.region_settlement(&generator, capital.face, capital.region.0, capital.region.1).expect("la capitale").clone();
    let geometry = BlockGeometry::new(generator.base_radius());
    let mut query = TerrainQuery::new(&generator, &edits);
    let registry = Arc::new(CreatureRegistry::load_default());
    let mut world = CreatureWorld::new(generator.base_radius(), 2026, registry.clone());
    let key = (s.face, s.center.0, s.center.1);
    let centre = feet_at(&geometry, &mut query, s.face, s.center, None).unwrap();
    world.set_sun_dir(centre.normalize());
    // On fonde la ville depuis le centre, puis le joueur va dans un quartier du bord, loin du centre
    world.tick(0.1, &generator, &edits, &[centre]);
    let far = |c: Cell| ((c.0 - s.center.0).pow(2) + (c.1 - s.center.1).pow(2)) as f32;
    let edge = world.villages.towns[&key].homes.iter().map(|h| h.out).max_by(|a, b| far(*a).total_cmp(&far(*b))).unwrap();
    let feet = feet_at(&geometry, &mut query, s.face, edge, None).unwrap();
    println!("joueur à {:.0} blocs du centre", far(edge).sqrt());
    assert!(far(edge).sqrt() > ACTIVE_RANGE_BLOCKS, "le bord doit être hors de portée du centre");
    let mut world = CreatureWorld::new(generator.base_radius(), 2026, registry);
    world.set_sun_dir(feet.normalize());
    for _ in 0..300 {
        world.tick(0.1, &generator, &edits, &[feet]);
    }
    assert!(world.villages.towns[&key].active, "la capitale s'éveille quand on arrive par ses quartiers");
    let town = &world.villages.towns[&key];
    let near: Vec<&Person> = world
        .villages
        .people
        .iter()
        .filter(|p| matches!(p.role, Role::Resident { town: t, home, .. } if t == key && far_from(town.homes[home].door, edge) < 20.0))
        .collect();
    let bodies = near.iter().filter(|p| p.creature.is_some()).count();
    println!("{bodies} / {} voisins du joueur ont un corps", near.len());
    assert!(!near.is_empty());
    assert!(bodies * 10 >= near.len() * 9, "{bodies} / {} voisins ont un corps", near.len());
}

fn far_from(a: Cell, b: Cell) -> f32 {
    (((a.0 - b.0).pow(2) + (a.1 - b.1).pow(2)) as f32).sqrt()
}

#[test]
fn a_gathering_gives_everyone_a_free_block_of_their_own() {
    let generator = generator();
    let edits = TerrainEdits::new(None);
    let (s, feet) = settlement(&generator);
    let registry = Arc::new(CreatureRegistry::load_default());
    let mut world = CreatureWorld::new(generator.base_radius(), 2026, registry.clone());
    world.set_sun_dir(feet.normalize());
    world.tick(0.05, &generator, &edits, &[feet]);
    let key = (s.face, s.center.0, s.center.1);
    let mut villages = std::mem::take(&mut world.villages);
    let out: Vec<usize> = (0..villages.people.len())
        .filter(|&i| villages.people[i].creature.is_some() && matches!(villages.people[i].role, Role::Resident { town, .. } if town == key))
        .collect();
    assert!(out.len() > 3, "{} habitants dehors", out.len());
    // Tous se rendent au rassemblement l'un après l'autre : chacun reçoit sa colonne
    let mut cells = Vec::new();
    for &i in &out {
        let spot = villages.gathering_spot(i, key, &world).expect("rassemblement plein");
        assert!(!cells.contains(&spot.cell), "{:?} donnée deux fois", spot.cell);
        assert!(villages.towns[&key].gathering.contains(&spot.cell));
        cells.push(spot.cell);
        villages.people[i].destination = Some(spot);
        villages.people[i].task = Task::Going(Goal::Wander);
    }
    world.villages = villages;
}

#[test]
fn travellers_follow_the_roads_far_from_players() {
    let generator = generator();
    let (s, _) = settlement(&generator);
    let registry = Arc::new(CreatureRegistry::load_default());
    let mut villages = Villages::new(3, &registry);
    let roads = roads_from(&generator, &s);
    assert!(!roads.is_empty(), "établissement sans chemin");
    let mut rng = StdRng::seed_from_u64(5);
    let route = route_along(roads[0], s.center);
    let len = route.len();
    villages.add_traveller(s.face, s.center, other_end(roads[0], s.center), route, 0, None, &mut rng);
    let i = villages.people.len() - 1;
    let mut world = CreatureWorld::new(generator.base_radius(), 2026, registry.clone());
    let edits = TerrainEdits::new(None);
    let mut query = TerrainQuery::new(&generator, &edits);
    let mut arrived = false;
    for _ in 0..(len as f32 * ROUTE_SPACING as f32 / 1.5 / 0.5) as usize + 20 {
        villages.think_traveller(i, &mut world, &mut query, &generator, 0.5);
        if let Role::Traveller(t) = &villages.people[i].role
            && t.visiting.is_some()
        {
            arrived = true;
            break;
        }
    }
    assert!(arrived, "le voyageur n'est jamais arrivé");
}
