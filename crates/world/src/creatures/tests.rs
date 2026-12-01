use super::*;
use crate::cubed_sphere::PlanetDescriptor;
use crate::edits::FACE_BLOCKS;
use std::collections::HashSet;

fn registry() -> Arc<CreatureRegistry> {
    Arc::new(CreatureRegistry::load_default())
}

fn generator() -> PlanetWorldGenerator {
    PlanetWorldGenerator::new(PlanetDescriptor { seed: 4242, ..Default::default() })
}

/// Une colonne d'herbe de la face +Z, et les pieds d'une créature posée dessus
fn grass_column(generator: &PlanetWorldGenerator, edits: &TerrainEdits) -> (BlockPos, Vec3) {
    let geometry = BlockGeometry::new(generator.base_radius());
    let mut query = TerrainQuery::new(generator, edits);
    // Dans les prairies et les forêts, où vivent les bêtes de tous les tests
    (16..FACE_BLOCKS - 16)
        .step_by(23)
        .flat_map(|x| (16..FACE_BLOCKS - 16).step_by(23).map(move |z| (x, z)))
        .filter(|&(x, z)| matches!(generator.sample_block_column(PlanetFace::PosZ, x, z).biome, BiomeType::Plains | BiomeType::Forest))
        .find_map(|(x, z)| {
            let feet = surface_feet(&geometry, &mut query, PlanetFace::PosZ, x, z)?;
            let top = query.support_top(PlanetFace::PosZ, x, z, WORLD_HEIGHT - 1);
            // Terrain plat autour : les voisines à la même hauteur
            let flat = [(1, 0), (-1, 0), (0, 1), (0, -1), (2, 0), (-2, 0), (0, 2), (0, -2)]
                .iter()
                .all(|(dx, dz)| query.support_top(PlanetFace::PosZ, x + dx, z + dz, WORLD_HEIGHT - 1) == top);
            flat.then_some((BlockPos::new(PlanetFace::PosZ, x, top, z), feet))
        })
        .expect("une colonne d'herbe sur terrain plat")
}

fn altitude(geometry: &BlockGeometry, p: Vec3) -> f32 {
    ((p.length() as f64 - geometry.base_radius) / geometry.block_height) as f32
}

#[test]
fn the_zones_around_a_player_are_populated_and_creatures_walk_on_the_ground() {
    let generator = generator();
    let edits = TerrainEdits::new(None);
    let geometry = BlockGeometry::new(generator.base_radius());
    let (_, player) = grass_column(&generator, &edits);
    let mut world = CreatureWorld::new(generator.base_radius(), 77, registry());
    // Une minute de jeu à 20 images par seconde
    let mut starts = HashMap::new();
    for _ in 0..1200 {
        world.tick(0.05, &generator, &edits, &[player]);
        for c in world.creatures() {
            starts.entry(c.id).or_insert(c.position);
        }
    }
    assert!(!world.creatures().is_empty(), "aucune créature n'est apparue");
    let mut query = TerrainQuery::new(&generator, &edits);
    let mut moved = 0;
    for c in world.creatures() {
        let block = c.position.distance(player) / geometry.block_height as f32;
        assert!(block <= CREATURE_RANGE_BLOCKS + ZONE_BLOCKS as f32 * 2.0 + SLEEP_MARGIN_BLOCKS, "{} à {block} blocs", c.species);
        // Debout sur le sol de sa colonne (ou en train d'y tomber), jamais dedans
        let column = geometry.block_at_point(c.position.as_dvec3()).unwrap();
        let alt = altitude(&geometry, c.position);
        let ground = query.support_top(column.face, column.x, column.z, (alt + 1.0).floor() as i32 - 1) as f32;
        assert!(alt >= ground - 1e-3, "{} enfoncée dans le sol ({alt} < {ground})", c.species);
        assert!(!query.block(BlockPos { y: (alt + 1e-2).floor() as i32, ..column }).is_solid(), "{} dans un bloc ({alt})", c.species);
        if starts[&c.id].distance(c.position) > geometry.block_height as f32 {
            moved += 1;
        }
    }
    assert!(moved > 0, "aucune créature n'a bougé");
}

#[test]
fn creatures_fall_asleep_far_from_every_player() {
    let generator = generator();
    let edits = TerrainEdits::new(None);
    let (_, feet) = grass_column(&generator, &edits);
    let mut world = CreatureWorld::new(generator.base_radius(), 1, registry());
    world.populate = false;
    let sheep = world.registry().find("vache").unwrap();
    world.spawn(sheep, feet);
    world.tick(0.05, &generator, &edits, &[feet]);
    assert_eq!(world.creatures().len(), 1);
    world.tick(0.05, &generator, &edits, &[-feet]);
    assert!(world.creatures().is_empty());
}

#[test]
fn a_wall_stops_a_creature_and_a_hole_makes_it_fall() {
    let generator = generator();
    let edits = TerrainEdits::new(None);
    let geometry = BlockGeometry::new(generator.base_radius());
    let (ground, feet) = grass_column(&generator, &edits);
    let mut world = CreatureWorld::new(generator.base_radius(), 3, registry());
    world.populate = false;
    let boar = world.registry().find("sanglier").unwrap();
    world.spawn(boar, feet);
    // Le joueur reste hors de la vue du sanglier, qui le chargerait
    let (east, _) = tangent_frame(feet.normalize());
    let player = feet - east * 30.0 * geometry.block_height as f32;

    // Mur de deux blocs tout autour : le sanglier ne passe pas, quel que soit son cap
    for (dx, dz) in [(-1, -1), (-1, 0), (-1, 1), (0, -1), (0, 1), (1, -1), (1, 0), (1, 1)] {
        for dy in 0..2 {
            assert!(edits.set_block(
                &generator,
                BlockPos { x: ground.x + dx, y: ground.y + dy, z: ground.z + dz, ..ground },
                BlockId::STONE
            ));
        }
    }
    for _ in 0..600 {
        world.tick(0.05, &generator, &edits, &[player]);
    }
    let c = &world.creatures()[0];
    assert_eq!(geometry.block_at_point(c.position.as_dvec3()).map(|p| (p.x, p.z)), Some((ground.x, ground.z)));

    // Le sol creusé sous lui : il tombe d'un bloc
    assert!(edits.set_block(&generator, BlockPos { y: ground.y - 1, ..ground }, BlockId::AIR));
    for _ in 0..40 {
        world.tick(0.05, &generator, &edits, &[player]);
    }
    let alt = altitude(&geometry, world.creatures()[0].position);
    assert!((alt - (ground.y - 1) as f32).abs() < 1e-2, "altitude {alt} au lieu de {}", ground.y - 1);
}

#[test]
fn a_launched_beast_flies_stunned_then_a_slam_hurts_it_on_landing() {
    let generator = generator();
    let edits = TerrainEdits::new(None);
    let geometry = BlockGeometry::new(generator.base_radius());
    let (ground, feet) = grass_column(&generator, &edits);
    let mut world = CreatureWorld::new(generator.base_radius(), 3, registry());
    world.populate = false;
    let cow = world.registry().find("cow").or_else(|| world.registry().find("vache")).unwrap();
    world.spawn(cow, feet);
    let id = world.creatures()[0].id;
    let (east, _) = tangent_frame(feet.normalize());
    let player = feet - east * 30.0 * geometry.block_height as f32;
    let health = |w: &CreatureWorld| w.creatures()[0].health;
    let full = health(&world);

    // Projetée à 4 blocs : elle monte, étourdie tant qu'elle vole
    world.launch(id, 4.0);
    let mut peak = 0.0f32;
    for _ in 0..12 {
        world.tick(0.05, &generator, &edits, &[player]);
        peak = peak.max(altitude(&geometry, world.creatures()[0].position) - ground.y as f32);
        assert!(world.creatures()[0].stun > 0.0, "étourdie en vol");
    }
    assert!((3.5..4.5).contains(&peak), "montée à {peak} blocs");
    assert!(world.is_airborne(id));

    // Rabattue : elle tombe aussitôt et prend le coup à l'atterrissage
    world.slam(id, PlayerId(9), 20.0);
    for _ in 0..10 {
        world.tick(0.05, &generator, &edits, &[player]);
    }
    assert!(!world.is_airborne(id), "posée au sol");
    let alt = altitude(&geometry, world.creatures()[0].position);
    assert!((alt - ground.y as f32).abs() < 0.05, "altitude {alt}");
    let lost = full - health(&world);
    assert!(lost >= 20.0, "le coup rabattu blesse : {lost} points");
}

/// Cap qui mène du centre de la colonne `from` vers celui de `to`
fn yaw_towards(geometry: &BlockGeometry, from: Vec3, to: BlockPos) -> f32 {
    let target = geometry.corner(to.face, to.x as f64 + 0.5, to.y as f64, to.z as f64 + 0.5).as_vec3();
    let up = from.normalize();
    let (east, north) = tangent_frame(up);
    let d = target - from;
    d.dot(east).atan2(d.dot(north)).rem_euclid(TAU)
}

#[test]
fn a_creature_turns_progressively() {
    let generator = generator();
    let edits = TerrainEdits::new(None);
    let (_, feet) = grass_column(&generator, &edits);
    // Le joueur assez loin pour qu'elles ne le remarquent pas, et ne le bousculent pas
    let far = feet + tangent_frame(feet.normalize()).0 * 20.0 * BlockGeometry::new(generator.base_radius()).block_height as f32;
    let mut world = CreatureWorld::new(generator.base_radius(), 5, registry());
    world.populate = false;
    let cow = world.registry().find("vache").unwrap();
    world.spawn(cow, feet);
    let c = &mut world.creatures[0];
    (c.yaw, c.target_yaw, c.timer) = (0.2, 0.2 + PI * 0.9, 100.0);

    let mut yaws = vec![0.2];
    for _ in 0..30 {
        world.tick(0.05, &generator, &edits, &[far]);
        yaws.push(world.creatures()[0].yaw);
    }
    for pair in yaws.windows(2) {
        let turn = angle_between(pair[0], pair[1]);
        assert!((0.0..=TURN_SPEED * 0.05 + 1e-4).contains(&turn), "demi-tour d'un coup : {turn} rad en une image");
    }
    assert!(angle_between(*yaws.last().unwrap(), 0.2 + PI * 0.9).abs() < 1e-3, "cap jamais atteint");
}

#[test]
fn a_creature_jumps_onto_a_step() {
    let generator = generator();
    let edits = TerrainEdits::new(None);
    let geometry = BlockGeometry::new(generator.base_radius());
    let (ground, feet) = grass_column(&generator, &edits);
    let mut world = CreatureWorld::new(generator.base_radius(), 9, registry());
    world.populate = false;
    let boar = world.registry().find("sanglier").unwrap();
    world.spawn(boar, feet);
    // Une marche d'un bloc devant (un mur derrière en ferait un cul-de-sac, qu'il contournerait)
    let step = BlockPos { x: ground.x + 1, ..ground };
    assert!(edits.set_block(&generator, step, BlockId::STONE));
    let c = &mut world.creatures[0];
    c.yaw = yaw_towards(&geometry, feet, step);
    (c.target_yaw, c.walking, c.timer) = (c.yaw, true, 100.0);
    // Le joueur reste hors de la vue du sanglier, qui le chargerait
    let (east, _) = tangent_frame(feet.normalize());
    let feet = feet - east * 30.0 * geometry.block_height as f32;

    let base = ground.y as f32;
    let (mut highest, mut midair, mut on_step) = (base, 0, false);
    for _ in 0..80 {
        world.tick(0.05, &generator, &edits, &[feet]);
        let position = world.creatures()[0].position;
        let alt = altitude(&geometry, position);
        highest = highest.max(alt);
        if alt > base + 0.05 && (alt - base - 1.0).abs() > 0.05 {
            midair += 1;
        }
        let column = geometry.block_at_point(position.as_dvec3()).unwrap();
        on_step |= (column.x, column.z) == (step.x, step.z) && (alt - (base + 1.0)).abs() < 1e-2;
    }
    assert!(on_step, "il n'est pas monté sur la marche");
    assert!(highest > base + 1.05, "pas de saut au-dessus de la marche ({highest})");
    assert!(midair >= 3, "montée d'un coup, sans saut ({midair} images en l'air)");
}

#[test]
fn the_action_follows_what_the_creature_does() {
    let generator = generator();
    let edits = TerrainEdits::new(None);
    let (_, feet) = grass_column(&generator, &edits);
    let mut world = CreatureWorld::new(generator.base_radius(), 13, registry());
    let cow = world.registry().find("vache").unwrap();
    let species = world.registry().get(cow).unwrap().clone();
    let id = world.spawn(cow, feet);
    assert_eq!(world.creatures()[0].state().action, CreatureAction::Repos);

    // À l'arrêt, elle prend les inactivités de sa fiche, chacune le temps prévu. Le joueur se
    // tient loin : la vache, placide, s'arrêterait sinon pour le regarder.
    let (east, _) = tangent_frame(feet.normalize());
    let far = feet + east * 30.0 * BlockGeometry::new(generator.base_radius()).block_height as f32;
    let mut seen = std::collections::HashSet::new();
    let mut walked = false;
    for _ in 0..6000 {
        world.tick(0.05, &generator, &edits, &[far]);
        let c = &world.creatures()[0];
        match c.state().action {
            CreatureAction::Pause(i) => {
                let (_, rule) = species.pauses().nth(i as usize).expect("inactivité de la fiche");
                assert!(c.timer <= rule.duree[1] + 1e-3);
                seen.insert(i);
            }
            CreatureAction::Marche => walked = true,
            other => assert_eq!(other, CreatureAction::Repos),
        }
    }
    assert!(walked, "elle n'a jamais marché");
    assert!(seen.len() >= 3, "trop peu d'inactivités ({seen:?})");

    // Frappée, elle court
    assert!(world.hit(id, world.creatures()[0].position - east));
    assert_eq!(world.creatures()[0].state().action, CreatureAction::Course);
}

#[test]
fn a_hit_hurts_pushes_and_finally_kills() {
    let generator = generator();
    let edits = TerrainEdits::new(None);
    let geometry = BlockGeometry::new(generator.base_radius());
    let (_, feet) = grass_column(&generator, &edits);
    let mut world = CreatureWorld::new(generator.base_radius(), 11, registry());
    world.populate = false;
    let rabbit = world.registry().find("lapin").unwrap();
    let id = world.spawn(rabbit, feet);
    assert!(!world.hit(CreatureId(id.0 + 1), feet), "pas de créature à toucher");

    // Frappée depuis l'ouest : elle rougit et part vers l'est
    let (east, _) = tangent_frame(feet.normalize());
    let attacker = feet - east * 2.0 * geometry.block_height as f32;
    assert!(world.hit(id, attacker));
    assert_eq!(world.creatures()[0].state().hurt, 1.0);
    for _ in 0..10 {
        world.tick(0.05, &generator, &edits, &[feet]);
    }
    let c = &world.creatures()[0];
    let moved = (c.position - feet).dot(east) / geometry.block_height as f32;
    assert!(moved > 0.5, "recul de {moved} bloc seulement");
    assert!(c.state().hurt < 1.0 && c.state().death == 0.0);

    // Assez de coups : elle bascule, puis disparaît
    let health = world.registry().get(rabbit).unwrap().health;
    let hits = (health / PLAYER_HIT_DAMAGE).ceil() as usize;
    for _ in 1..hits - 1 {
        assert!(world.hit(id, attacker));
    }
    assert_eq!(world.skin(id), None, "une bête vivante ne se dépèce pas");
    assert!(world.hit(id, attacker));
    assert!(world.creatures()[0].state().death > 0.0);
    assert!(!world.hit(id, attacker), "une bête morte ne se frappe plus");
    for _ in 0..((CREATURE_DEATH_TIME / 0.05) as usize + 2) {
        world.tick(0.05, &generator, &edits, &[feet]);
    }
    // Elle reste à terre, couchée, jusqu'à ce qu'on la dépèce
    assert_eq!(world.creatures()[0].state().death, 1.0);
    let at = world.creatures()[0].position;
    let (species, feet_at) = world.skin(id).expect("bête morte à dépecer");
    assert_eq!((species, feet_at), (rabbit, at));
    assert!(world.creatures().is_empty());
    assert_eq!(world.skin(id), None, "déjà dépecée");
}

/// Une bête morte qu'on ne dépèce pas disparaît au bout de `CORPSE_TIME`
#[test]
fn an_unskinned_corpse_disappears_after_a_while() {
    let generator = generator();
    let edits = TerrainEdits::new(None);
    let (_, feet) = grass_column(&generator, &edits);
    let mut world = CreatureWorld::new(generator.base_radius(), 11, registry());
    world.populate = false;
    let rabbit = world.registry().find("lapin").unwrap();
    let id = world.spawn(rabbit, feet);
    while world.hit(id, feet) {}
    let mut elapsed = 0.0;
    while elapsed < CORPSE_TIME - 1.0 {
        world.tick(MAX_STEP, &generator, &edits, &[feet]);
        elapsed += MAX_STEP;
    }
    assert_eq!(world.creatures().len(), 1, "encore à terre après {elapsed} s");
    for _ in 0..((2.0 / MAX_STEP) as usize + 2) {
        world.tick(MAX_STEP, &generator, &edits, &[feet]);
    }
    assert!(world.creatures().is_empty());
}

/// Distance dans le plan tangent entre deux pieds, en blocs
fn planar_blocks(geometry: &BlockGeometry, a: Vec3, b: Vec3) -> f32 {
    let up = a.normalize();
    let d = b - a;
    (d - up * d.dot(up)).length() / geometry.block_height as f32
}

/// Une créature de l'espèce `id` posée sur l'herbe, et un joueur à `blocks` blocs à l'est d'elle
fn creature_and_player(id: &str, blocks: f32, seed: u64) -> (PlanetWorldGenerator, TerrainEdits, BlockGeometry, CreatureWorld, Vec3) {
    let generator = generator();
    let edits = TerrainEdits::new(None);
    let geometry = BlockGeometry::new(generator.base_radius());
    let (_, feet) = grass_column(&generator, &edits);
    let mut world = CreatureWorld::new(generator.base_radius(), seed, registry());
    let species = world.registry().find(id).unwrap();
    world.spawn(species, feet);
    let (east, _) = tangent_frame(feet.normalize());
    let player = feet + east * blocks * geometry.block_height as f32;
    (generator, edits, geometry, world, player)
}

#[test]
fn bundled_species_have_their_temperament() {
    let registry = registry();
    let temperament = |id: &str| registry.get(registry.find(id).unwrap()).unwrap().temperament;
    for id in ["lapin", "cerf", "faisan"] {
        assert_eq!(temperament(id), Temperament::Craintif, "{id}");
    }
    assert_eq!(temperament("vache"), Temperament::Placide);
}

#[test]
fn a_shy_creature_flees_an_approaching_player() {
    let (generator, edits, geometry, mut world, player) = creature_and_player("lapin", 4.0, 13);
    let start = planar_blocks(&geometry, world.creatures()[0].position, player);
    let mut fled = false;
    for _ in 0..40 {
        world.tick(0.05, &generator, &edits, &[player]);
        fled |= world.creatures()[0].walking && world.creatures()[0].panic > 0.0;
    }
    let end = planar_blocks(&geometry, world.creatures()[0].position, player);
    assert!(fled, "le lapin n'a pas détalé");
    assert!(end > start + 1.5, "le lapin ne s'est pas éloigné ({start} → {end} blocs)");
}

#[test]
fn a_crouching_player_can_approach_a_shy_creature() {
    let (generator, edits, geometry, mut world, player) = creature_and_player("lapin", 5.0, 29);
    let c = &mut world.creatures[0];
    (c.walking, c.timer) = (false, 100.0);
    let start = world.creatures()[0].position;
    let crouching = PlayerPresence { feet: player, crouching: true, holding: None, hidden: false };
    for _ in 0..40 {
        world.tick_with_presences(0.05, &generator, &edits, &[crouching]);
    }
    let c = &world.creatures()[0];
    assert!(c.panic == 0.0 && !c.walking, "le lapin a remarqué le joueur accroupi à 5 blocs");
    assert!(planar_blocks(&geometry, start, c.position) < 0.1);

    // Accroupi tout près, il finit par le remarquer
    let (east, _) = tangent_frame(c.position.normalize());
    let close =
        PlayerPresence { feet: c.position + east * 2.0 * geometry.block_height as f32, crouching: true, holding: None, hidden: false };
    world.tick_with_presences(0.05, &generator, &edits, &[close]);
    assert!(world.creatures()[0].panic > 0.0, "le lapin ne fuit pas un joueur accroupi à 2 blocs");
}

#[test]
fn a_placid_creature_stops_and_watches_the_player() {
    let (generator, edits, geometry, mut world, player) = creature_and_player("vache", 4.0, 17);
    let c = &mut world.creatures[0];
    (c.yaw, c.target_yaw, c.walking, c.timer) = (PI, PI, true, 100.0);
    for _ in 0..40 {
        world.tick(0.05, &generator, &edits, &[player]);
    }
    let c = &world.creatures()[0];
    assert!(!c.walking, "la vache continue sa promenade");
    let up = c.position.normalize();
    let (east, north) = tangent_frame(up);
    let d = player - c.position;
    let towards = d.dot(east).atan2(d.dot(north));
    assert!(angle_between(c.yaw, towards).abs() < 0.05, "la vache ne regarde pas le joueur");
    assert!(planar_blocks(&geometry, c.position, player) > 3.0, "la vache est venue vers le joueur");
}

#[test]
fn a_curious_creature_follows_the_player_and_keeps_its_distance() {
    // Aucune espèce livrée n'est curieuse : le chien l'est le temps du test
    let species = registry()
        .iter()
        .cloned()
        .map(|mut s| {
            if s.id == "chien" {
                s.temperament = Temperament::Curieux;
            }
            s
        })
        .collect();
    let registry = Arc::new(CreatureRegistry::from_species(species, Default::default()));
    let (generator, edits, geometry, _, player) = creature_and_player("chien", 10.0, 19);
    let mut world = CreatureWorld::new(generator.base_radius(), 19, registry);
    let (_, feet) = grass_column(&generator, &edits);
    world.spawn(world.registry().find("chien").unwrap(), feet);
    let mut closest = f32::MAX;
    for _ in 0..120 {
        world.tick(0.05, &generator, &edits, &[player]);
        closest = closest.min(planar_blocks(&geometry, world.creatures()[0].position, player));
    }
    let end = planar_blocks(&geometry, world.creatures()[0].position, player);
    assert!(end < 6.0, "le chien n'a pas suivi le joueur ({end} blocs)");
    assert!(closest > 2.0, "le chien colle le joueur ({closest} blocs)");
    assert!(!world.creatures()[0].walking, "le chien ne s'arrête pas près du joueur");
}

#[test]
fn an_indifferent_creature_ignores_the_player() {
    let (generator, edits, _, mut world, player) = creature_and_player("lezard", 2.0, 23);
    let c = &mut world.creatures[0];
    (c.walking, c.timer) = (false, 100.0);
    for _ in 0..20 {
        world.tick(0.05, &generator, &edits, &[player]);
    }
    let c = &world.creatures()[0];
    assert!(!c.walking && c.panic == 0.0, "le lézard réagit au joueur");
}

#[test]
fn animals_sleep_outside_their_hours_and_wake_up_when_their_time_comes() {
    let generator = generator();
    let edits = TerrainEdits::new(None);
    let (_, feet) = grass_column(&generator, &edits);
    // Le joueur assez loin pour qu'elles ne le remarquent pas, et ne le bousculent pas
    let far = feet + tangent_frame(feet.normalize()).0 * 20.0 * BlockGeometry::new(generator.base_radius()).block_height as f32;
    let up = feet.normalize();
    let mut world = CreatureWorld::new(generator.base_radius(), 3, registry());
    let cow = world.registry().find("vache").unwrap();
    let wolf = world.registry().find("loup").unwrap();
    let cow_id = world.spawn(cow, feet);
    let wolf_id = world.spawn(wolf, feet);
    let get = |world: &CreatureWorld, id| world.creatures().iter().find(|c| c.id == id).map(|c| (c.is_sleeping(), c.position)).unwrap();

    // Minuit : le soleil sous les pieds. La vache s'endort et ne bouge plus, le loup veille.
    world.set_sun_dir(-up);
    for _ in 0..400 {
        world.tick(0.05, &generator, &edits, &[far]);
    }
    let (cow_sleeping, at) = get(&world, cow_id);
    assert!(cow_sleeping, "la vache ne dort pas la nuit");
    assert!(!get(&world, wolf_id).0, "le loup dort la nuit");
    for _ in 0..400 {
        world.tick(0.05, &generator, &edits, &[far]);
    }
    assert!(get(&world, cow_id).1.distance(at) < 1e-3, "la vache bouge en dormant");

    // Un coup la réveille
    world.hit(cow_id, feet + up * 10.0);
    assert!(!get(&world, cow_id).0, "frappée, la vache dort encore");

    // Midi : la vache est réveillée, le loup dort
    world.set_sun_dir(up);
    for _ in 0..600 {
        world.tick(0.05, &generator, &edits, &[far]);
    }
    assert!(!get(&world, cow_id).0, "la vache dort en plein jour");
    assert!(get(&world, wolf_id).0, "le loup ne dort pas en plein jour");
}

#[test]
fn animals_shelter_from_storms_and_bears_hibernate() {
    use crate::weather::{Season, WeatherKind, WeatherModel};
    let generator = generator();
    let edits = TerrainEdits::new(None);
    let (_, feet) = grass_column(&generator, &edits);
    // Le joueur assez loin pour qu'elles ne le remarquent pas, et ne le bousculent pas
    let far = feet + tangent_frame(feet.normalize()).0 * 20.0 * BlockGeometry::new(generator.base_radius()).block_height as f32;
    let up = feet.normalize();
    let mut world = CreatureWorld::new(generator.base_radius(), 3, registry());
    let cow = world.spawn(world.registry().find("vache").unwrap(), feet);
    let bear = world.spawn(world.registry().find("ours").unwrap(), feet + up * 0.01);
    let sleeping = |world: &CreatureWorld, id| world.creatures().iter().find(|c| c.id == id).unwrap().is_sleeping();
    let run = |world: &mut CreatureWorld| {
        for _ in 0..600 {
            world.tick(0.05, &generator, &edits, &[far]);
        }
    };
    // Midi, en plein orage : la vache se couche
    world.set_sun_dir(up);
    let mut model = WeatherModel::new(3);
    model.forced = Some(WeatherKind::Storm);
    let lat = (up.y as f64).clamp(-1.0, 1.0).asin();
    // Saison chaude à cette latitude : l'ours ne dort que pour l'orage
    let summer = crate::weather::time_for_season(0.0, if lat >= 0.0 { Season::Summer } else { Season::Winter });
    world.set_climate(&model, summer);
    run(&mut world);
    assert!(sleeping(&world, cow), "la vache reste debout sous l'orage");
    // Beau temps : elle se relève
    model.forced = Some(WeatherKind::Clear);
    world.set_climate(&model, summer);
    run(&mut world);
    assert!(!sleeping(&world, cow), "la vache dort par beau temps");
    assert!(!sleeping(&world, bear), "l'ours dort en été");
    // L'hiver, l'ours hiberne là où les saisons sont marquées
    let winter = crate::weather::time_for_season(0.0, if lat >= 0.0 { Season::Winter } else { Season::Summer });
    world.set_climate(&model, winter);
    run(&mut world);
    if crate::weather::season_strength(lat) > 0.3 {
        assert!(sleeping(&world, bear), "l'ours ne dort pas l'hiver");
    }
    assert!(!sleeping(&world, cow), "la vache hiberne");
}

#[test]
fn guards_go_after_the_killer_of_a_villager_and_no_one_else() {
    let generator = generator();
    let edits = TerrainEdits::new(None);
    let geometry = BlockGeometry::new(generator.base_radius());
    let block = geometry.block_height as f32;
    let (_, feet) = grass_column(&generator, &edits);
    let up = feet.normalize();
    let (east, north) = tangent_frame(up);
    let mut world = CreatureWorld::new(generator.base_radius(), 9, registry());
    let (villager, guard) = (world.registry().find("villageois").unwrap(), world.registry().find("garde").unwrap());
    let herd = 77;
    let victim = world.spawn_managed(villager, feet + east * 2.0 * block, 0.0, herd);
    let guard_id = world.spawn_managed(guard, feet, 0.0, herd);
    // Le meurtrier (clé 1) est plus loin du garde que le passant (clé 2)
    let killer = feet + east * 3.0 * block;
    let bystander = feet - north * 2.0 * block;
    let presences = [PlayerPresence::standing(killer), PlayerPresence::standing(bystander)];
    let mut hits = Vec::new();
    for _ in 0..40 {
        hits.extend(world.tick_players(0.05, &generator, &edits, &presences, &[PlayerId(1), PlayerId(2)]));
    }
    assert!(hits.is_empty(), "le garde frappe sans raison");
    while world.hit_by(victim, killer, PlayerId(1)) {}
    assert!(world.is_wanted(PlayerId(1), herd) && !world.is_wanted(PlayerId(2), herd));
    // Hors des villages, la victime n'a pas de fiche : rien à annoncer
    assert!(world.take_murders().is_empty());
    for _ in 0..400 {
        hits.extend(world.tick_players(0.05, &generator, &edits, &presences, &[PlayerId(1), PlayerId(2)]));
    }
    assert!(hits.iter().any(|h| h.creature_id == guard_id && h.player == 0), "le garde laisse filer le meurtrier");
    assert!(hits.iter().all(|h| h.player == 0), "le garde frappe le passant");
}

#[test]
fn a_hit_guard_strikes_back_at_the_striker_only() {
    let generator = generator();
    let edits = TerrainEdits::new(None);
    let geometry = BlockGeometry::new(generator.base_radius());
    let block = geometry.block_height as f32;
    let (_, feet) = grass_column(&generator, &edits);
    let (east, north) = tangent_frame(feet.normalize());
    let mut world = CreatureWorld::new(generator.base_radius(), 9, registry());
    let guard = world.registry().find("garde").unwrap();
    let herd = 79;
    let guard_id = world.spawn_managed(guard, feet, 0.0, herd);
    // Le passant (clé 2) est plus près du garde que celui qui le frappe (clé 1)
    let striker = feet + east * 3.0 * block;
    let bystander = feet - north * 1.5 * block;
    assert!(world.hit_by(guard_id, striker, PlayerId(1)));
    assert!(world.is_wanted(PlayerId(1), herd) && !world.is_wanted(PlayerId(2), herd));
    let presences = [PlayerPresence::standing(striker), PlayerPresence::standing(bystander)];
    let mut hits = Vec::new();
    for _ in 0..200 {
        hits.extend(world.tick_players(0.05, &generator, &edits, &presences, &[PlayerId(1), PlayerId(2)]));
    }
    assert!(hits.iter().any(|h| h.player == 0), "le garde ne riposte pas");
    assert!(hits.iter().all(|h| h.player == 0), "le garde frappe le passant");
}

#[test]
fn guards_only_engage_close_and_give_up_after_thirty_blocks() {
    let generator = generator();
    let edits = TerrainEdits::new(None);
    let geometry = BlockGeometry::new(generator.base_radius());
    let block = geometry.block_height as f32;
    let (_, feet) = grass_column(&generator, &edits);
    let up = feet.normalize();
    let (east, _) = tangent_frame(up);
    let mut world = CreatureWorld::new(generator.base_radius(), 9, registry());
    let (villager, guard) = (world.registry().find("villageois").unwrap(), world.registry().find("garde").unwrap());
    let herd = 78;
    let victim = world.spawn_managed(villager, feet, 0.0, herd);
    let guard_id = world.spawn_managed(guard, feet - east * 15.0 * block, 0.0, herd);
    while world.hit_by(victim, feet, PlayerId(1)) {}
    let hunting = |world: &CreatureWorld| world.creatures().iter().find(|c| c.id == guard_id).unwrap().is_hunting();
    // À quinze blocs, il ne bouge pas
    let far = [PlayerPresence::standing(feet)];
    for _ in 0..40 {
        world.tick_players(0.05, &generator, &edits, &far, &[PlayerId(1)]);
    }
    assert!(!hunting(&world), "le garde attaque de trop loin");
    let start = world.creatures().iter().find(|c| c.id == guard_id).unwrap().position;
    // Le meurtrier passe à huit blocs puis s'enfuit bien plus vite que lui
    let mut player = start + east * 8.0 * block;
    let mut gave_up = None;
    for frame in 0..1200 {
        player += east * 2.6 * block * 0.05;
        world.tick_players(0.05, &generator, &edits, &[PlayerPresence::standing(player)], &[PlayerId(1)]);
        let c = world.creatures().iter().find(|c| c.id == guard_id).unwrap();
        let gone = c.position.distance(start) / block;
        assert!(gone < 34.0, "le garde poursuit à {gone} blocs");
        if frame > 20 && !c.is_hunting() && gave_up.is_none() {
            gave_up = Some(gone);
        }
    }
    // Il lâche au bout de sa laisse (ou quand le meurtrier sort de sa vue)
    let gone = gave_up.expect("le garde n'a jamais lâché");
    assert!(gone > 5.0, "il a lâché à {gone} blocs");
}

/// Plus grand écart au centre d'un troupeau, en blocs
fn herd_spread(world: &CreatureWorld, geometry: &BlockGeometry, herd: u64) -> f32 {
    let members: Vec<Vec3> = world.creatures().iter().filter(|c| c.herd == herd).map(|c| c.position).collect();
    let center = members.iter().copied().sum::<Vec3>() / members.len() as f32;
    members.iter().map(|p| p.distance(center) / geometry.block_height as f32).fold(0.0, f32::max)
}

#[test]
fn a_herd_stays_together() {
    let generator = generator();
    let edits = TerrainEdits::new(None);
    let geometry = BlockGeometry::new(generator.base_radius());
    let (_, feet) = grass_column(&generator, &edits);
    let mut world = CreatureWorld::new(generator.base_radius(), 5, registry());
    let sheep = world.registry().find("mouflon").unwrap();
    let herd = world.spawn_in_herd(sheep, feet, None).0;
    for _ in 0..4 {
        world.spawn_in_herd(sheep, feet, Some(herd));
    }
    // Trois minutes : sans cohésion, leurs errances au hasard les auraient dispersées
    let mut worst: f32 = 0.0;
    for frame in 0..3600 {
        world.tick(0.05, &generator, &edits, &[feet]);
        if frame >= 600 {
            worst = worst.max(herd_spread(&world, &geometry, herd));
        }
    }
    assert_eq!(world.creatures().iter().filter(|c| c.herd == herd).count(), 5);
    assert!(worst < 16.0, "troupeau dispersé : une bête à {worst} blocs du centre");
}

#[test]
fn a_hit_alarms_the_herd_less_than_the_victim() {
    let generator = generator();
    let edits = TerrainEdits::new(None);
    let geometry = BlockGeometry::new(generator.base_radius());
    let (_, feet) = grass_column(&generator, &edits);
    let mut world = CreatureWorld::new(generator.base_radius(), 9, registry());
    let sheep = world.registry().find("mouflon").unwrap();
    let victim = world.spawn_in_herd(sheep, feet, None);
    let mates = [world.spawn_in_herd(sheep, feet, Some(victim.0)), world.spawn_in_herd(sheep, feet, Some(victim.0))];
    let stranger = world.spawn(sheep, feet);
    let (east, _) = tangent_frame(feet.normalize());
    assert!(world.hit(victim, feet - east * 2.0 * geometry.block_height as f32));

    let get =
        |world: &CreatureWorld, id: CreatureId| world.creatures().iter().find(|c| c.id == id).map(|c| (c.panic, c.panic_speed)).unwrap();
    assert_eq!(get(&world, victim), (PANIC_TIME, PANIC_SPEED));
    for &mate in &mates {
        let (panic, speed) = get(&world, mate);
        assert!(panic > 0.0 && panic < PANIC_TIME && speed < PANIC_SPEED, "voisine : fuite {panic} s à {speed}");
    }
    assert_eq!(get(&world, stranger).0, 0.0, "une bête d'un autre troupeau ne s'affole pas");

    // Les voisines se calment avant la victime
    for _ in 0..((ALARM_TIME / 0.05) as usize + 2) {
        world.tick(0.05, &generator, &edits, &[feet]);
    }
    assert!(mates.iter().all(|&m| get(&world, m).0 <= 0.0), "les voisines fuient encore");
    assert!(get(&world, victim).0 > 0.0, "la victime s'est calmée trop tôt");
}

/// Plateau de pierre en plein ciel au-dessus d'une colonne d'herbe, de `dx` blocs de part et
/// d'autre en x et `dz` en z : ses bords sont des falaises. Renvoie le bloc central du plancher.
fn sky_platform(generator: &PlanetWorldGenerator, edits: &TerrainEdits, dx: i32, dz: i32) -> BlockPos {
    let (ground, _) = grass_column(generator, edits);
    let floor = BlockPos { y: ground.y + 24, ..ground };
    for x in -dx..=dx {
        for z in -dz..=dz {
            assert!(edits.set_block(generator, BlockPos { x: floor.x + x, z: floor.z + z, ..floor }, BlockId::STONE));
        }
    }
    floor
}

/// Pieds posés sur le plancher `floor`, décalés de (x, z) colonnes
fn feet_on(geometry: &BlockGeometry, floor: BlockPos, x: i32, z: i32) -> Vec3 {
    geometry.corner(floor.face, (floor.x + x) as f64 + 0.5, (floor.y + 1) as f64, (floor.z + z) as f64 + 0.5).as_vec3()
}

/// Fait marcher la créature `0` droit vers la colonne `to`, sans changer d'humeur
fn walk_towards(world: &mut CreatureWorld, geometry: &BlockGeometry, to: BlockPos) {
    let c = &mut world.creatures[0];
    c.yaw = yaw_towards(geometry, c.position, to);
    (c.target_yaw, c.walking, c.timer) = (c.yaw, true, 1000.0);
}

#[test]
fn a_creature_walks_around_a_wall() {
    let generator = generator();
    let edits = TerrainEdits::new(None);
    let geometry = BlockGeometry::new(generator.base_radius());
    let floor = sky_platform(&generator, &edits, 6, 4);
    // Mur de cinq blocs de large et deux de haut en travers, avec un passage de chaque côté
    for z in -2..=2 {
        for y in 1..=2 {
            assert!(edits.set_block(&generator, BlockPos { x: floor.x + 2, y: floor.y + y, z: floor.z + z, ..floor }, BlockId::STONE));
        }
    }
    let feet = feet_on(&geometry, floor, -3, 0);
    let mut world = CreatureWorld::new(generator.base_radius(), 13, registry());
    let lizard = world.registry().find("lezard").unwrap();
    world.spawn(lizard, feet);
    walk_towards(&mut world, &geometry, BlockPos { x: floor.x + 6, ..floor });

    let mut passed = false;
    for _ in 0..400 {
        world.tick(0.05, &generator, &edits, &[feet]);
        let position = world.creatures()[0].position;
        let alt = altitude(&geometry, position);
        assert!((alt - (floor.y + 1) as f32).abs() < 0.6, "tombée du plateau ({alt})");
        let column = geometry.block_at_point(position.as_dvec3()).unwrap();
        passed |= column.x >= floor.x + 3 && (alt - (floor.y + 1) as f32).abs() < 1e-2;
    }
    assert!(passed, "le lézard n'a pas contourné le mur");
}

#[test]
fn creatures_never_walk_off_a_cliff() {
    let generator = generator();
    let edits = TerrainEdits::new(None);
    let geometry = BlockGeometry::new(generator.base_radius());
    let floor = sky_platform(&generator, &edits, 4, 4);
    let feet = feet_on(&geometry, floor, 0, 0);
    let mut world = CreatureWorld::new(generator.base_radius(), 17, registry());
    let mut ids = Vec::new();
    for (name, x, z) in [("vache", -2, 0), ("lapin", 2, 2), ("sanglier", 0, -2)] {
        let species = world.registry().find(name).unwrap();
        ids.push(world.spawn(species, feet_on(&geometry, floor, x, z)));
    }
    // Deux minutes de promenade, toujours droit vers le bord quand elles repartent
    for i in 0..2400 {
        if i % 100 == 0 {
            for c in world.creatures.iter_mut().filter(|c| ids.contains(&c.id)) {
                (c.walking, c.timer) = (true, 4.0);
            }
        }
        world.tick(0.05, &generator, &edits, &[feet]);
        // Celles qui apparaissent d'elles-mêmes sur le sol, plus bas, ne comptent pas
        for c in world.creatures().iter().filter(|c| ids.contains(&c.id)) {
            let alt = altitude(&geometry, c.position);
            assert!((alt - (floor.y + 1) as f32).abs() < 0.6, "{} tombée du plateau ({alt})", c.species);
        }
    }
}

#[test]
fn a_fleeing_creature_swims_across_water() {
    let generator = generator();
    let edits = TerrainEdits::new(None);
    let geometry = BlockGeometry::new(generator.base_radius());
    let floor = sky_platform(&generator, &edits, 7, 3);
    // Un ruisseau de trois blocs en travers du plateau
    for x in 0..=2 {
        for z in -3..=3 {
            assert!(edits.set_block(&generator, BlockPos { x: floor.x + x, z: floor.z + z, ..floor }, BlockId::WATER));
        }
    }
    let feet = feet_on(&geometry, floor, -4, 0);
    let mut world = CreatureWorld::new(generator.base_radius(), 19, registry());
    let cow = world.registry().find("vache").unwrap();
    world.spawn(cow, feet);
    walk_towards(&mut world, &geometry, BlockPos { x: floor.x + 7, ..floor });
    world.creatures[0].panic = 100.0;

    let (mut swam, mut across) = (false, false);
    for _ in 0..300 {
        world.tick(0.05, &generator, &edits, &[feet]);
        let c = &world.creatures()[0];
        let column = geometry.block_at_point(c.position.as_dvec3()).unwrap();
        if c.swimming {
            swam = true;
            // Le corps est à moitié dans l'eau, les pieds restent à la surface
            assert!(c.state().position.length() < c.position.length());
        }
        across |= column.x >= floor.x + 3 && !c.swimming;
    }
    assert!(swam, "la vache n'est pas entrée dans l'eau");
    assert!(across, "la vache n'a pas traversé le ruisseau");
}

#[test]
fn a_creature_in_water_swims_to_the_shore() {
    let generator = generator();
    let edits = TerrainEdits::new(None);
    let geometry = BlockGeometry::new(generator.base_radius());
    let floor = sky_platform(&generator, &edits, 7, 4);
    // Un bassin sur tout le plateau sauf sa bordure est
    for x in -7..=4 {
        for z in -4..=4 {
            assert!(edits.set_block(&generator, BlockPos { x: floor.x + x, z: floor.z + z, ..floor }, BlockId::WATER));
        }
    }
    let feet = feet_on(&geometry, floor, -5, 0);
    let mut world = CreatureWorld::new(generator.base_radius(), 23, registry());
    let sheep = world.registry().find("vache").unwrap();
    world.spawn(sheep, feet);
    // Tournée vers l'ouest, loin de la rive
    walk_towards(&mut world, &geometry, BlockPos { x: floor.x - 7, ..floor });
    world.creatures[0].timer = 3.0;

    for _ in 0..600 {
        world.tick(0.05, &generator, &edits, &[feet]);
    }
    let c = &world.creatures()[0];
    let column = geometry.block_at_point(c.position.as_dvec3()).unwrap();
    assert!(column.x >= floor.x + 5 && !c.swimming, "le mouton est resté à l'eau (colonne {})", column.x - floor.x);
    assert!((altitude(&geometry, c.position) - (floor.y + 1) as f32).abs() < 1e-2);
}

/// `count` bêtes de l'espèce `id` sur une colonne d'herbe plate, et un joueur à `blocks` blocs à
/// l'est d'elles
fn beasts_and_player(id: &str, count: usize, blocks: f32, seed: u64) -> (PlanetWorldGenerator, TerrainEdits, CreatureWorld, Vec3, Vec3) {
    let generator = generator();
    let edits = TerrainEdits::new(None);
    let geometry = BlockGeometry::new(generator.base_radius());
    let (_, feet) = grass_column(&generator, &edits);
    let mut world = CreatureWorld::new(generator.base_radius(), seed, registry());
    let species = world.registry().find(id).unwrap();
    for _ in 0..count {
        world.spawn(species, feet);
    }
    let (east, _) = tangent_frame(feet.normalize());
    let player = feet + east * blocks * geometry.block_height as f32;
    (generator, edits, world, feet, player)
}

/// Coups portés au joueur en `seconds` secondes de jeu
fn hits_over(
    world: &mut CreatureWorld,
    generator: &PlanetWorldGenerator,
    edits: &TerrainEdits,
    player: Vec3,
    seconds: f32,
) -> Vec<PlayerHit> {
    (0..(seconds / 0.05) as usize).flat_map(|_| world.tick(0.05, generator, edits, &[player])).collect()
}

#[test]
fn a_summoned_turret_appears_then_shoots_the_monster_in_range() {
    let (generator, edits, mut world, feet, _) = beasts_and_player("rampant", 1, 0.0, 31);
    let block = world.block_size();
    let (east, north) = tangent_frame(feet.normalize());
    // Le monstre est à huit blocs de la tourelle, le joueur loin des deux
    let turret_feet = feet + north * 8.0 * block;
    let player = feet - east * 40.0 * block;
    let monster = world.creatures()[0].id;
    let turret = world.summon(world.registry().find("ballisticTurret").unwrap(), turret_feet, 0.0, PlayerId(9));
    let action = |w: &CreatureWorld, id| w.creatures().iter().find(|c| c.id == id).map(|c| c.action());
    assert!(matches!(action(&world, turret), Some(CreatureAction::Apparition(0))), "elle apparaît d'abord");
    let health = world.creatures().iter().find(|c| c.id == monster).unwrap().health;
    let mut shots = Vec::new();
    for _ in 0..80 {
        world.tick(0.05, &generator, &edits, &[player]);
        shots.extend(world.take_shots());
    }
    assert!(!matches!(action(&world, turret), Some(CreatureAction::Apparition(_))), "en place");
    assert!(shots.iter().any(|s| s.creature_id == turret), "la tourelle n'a pas tiré");
    let hurt = world.creatures().iter().find(|c| c.id == monster).is_none_or(|c| c.health < health);
    assert!(hurt, "le monstre n'a pas été touché");
}

#[test]
fn a_jaw_trap_snaps_on_the_monster_that_steps_on_it_then_vanishes() {
    let (generator, edits, mut world, feet, _) = beasts_and_player("rampant", 1, 0.0, 33);
    let block = world.block_size();
    let (east, _) = tangent_frame(feet.normalize());
    let player = feet - east * 40.0 * block;
    let monster = world.creatures()[0].id;
    // Assez solide pour survivre aux mâchoires
    world.creature_mut(monster).unwrap().health = 100.0;
    let health = 100.0;
    let trap = world.summon(world.registry().find("jawTrap").unwrap(), feet, 0.0, PlayerId(9));
    let mut shots = Vec::new();
    let mut stunned = false;
    for _ in 0..30 {
        world.tick(0.05, &generator, &edits, &[player]);
        shots.extend(world.take_shots());
        stunned |= world.creatures().iter().any(|c| c.id == monster && c.stun > 0.0);
    }
    assert!(shots.iter().any(|s| s.creature_id == trap), "le piège ne s'est pas déclenché");
    assert!(world.creatures().iter().all(|c| c.id != trap), "le piège déclenché est resté");
    assert!(world.creatures().iter().find(|c| c.id == monster).is_none_or(|c| c.health < health), "le monstre n'a rien pris");
    assert!(stunned, "le monstre n'a pas été immobilisé");
    // Puis il saigne, sans reculer
    let after = world.creatures().iter().find(|c| c.id == monster).unwrap().health;
    for _ in 0..60 {
        world.tick(0.05, &generator, &edits, &[player]);
    }
    let bled = world.creatures().iter().find(|c| c.id == monster).unwrap().health;
    assert!(bled <= after - 10.0, "le monstre n'a pas saigné ({after} -> {bled})");
}

#[test]
fn a_volcanic_rune_bursts_into_fire_when_a_monster_walks_on_it() {
    let (generator, edits, mut world, feet, _) = beasts_and_player("rampant", 1, 0.0, 41);
    let block = world.block_size();
    let (east, _) = tangent_frame(feet.normalize());
    let player = feet - east * 40.0 * block;
    let monster = world.creatures()[0].id;
    world.creature_mut(monster).unwrap().health = 100.0;
    let rune = world.summon(world.registry().find("volcanicRune").unwrap(), feet, 0.0, PlayerId(9));
    let mut shots = Vec::new();
    for _ in 0..30 {
        world.tick(0.05, &generator, &edits, &[player]);
        shots.extend(world.take_shots());
    }
    assert!(shots.iter().any(|s| s.creature_id == rune), "la rune n'a pas éclaté");
    assert!(world.creatures().iter().all(|c| c.id != rune), "la rune éclatée est restée");
    assert!(world.creatures().iter().find(|c| c.id == monster).unwrap().health <= 100.0 - 12.0);
}

#[test]
fn an_eradication_trap_drops_three_mines_around_its_prey() {
    let (generator, edits, mut world, feet, _) = beasts_and_player("rampant", 1, 0.0, 43);
    let block = world.block_size();
    let (east, _) = tangent_frame(feet.normalize());
    let player = feet - east * 40.0 * block;
    let monster = world.creatures()[0].id;
    world.creature_mut(monster).unwrap().health = 500.0;
    let trap = world.summon(world.registry().find("eradicationTrap").unwrap(), feet, 0.0, PlayerId(9));
    let mine = world.registry().find("shrapnelMine").unwrap();
    let mut spawned = Vec::new();
    let mut shots = Vec::new();
    for _ in 0..30 {
        world.tick(0.05, &generator, &edits, &[player]);
        spawned.extend(world.take_spawned());
        shots.extend(world.take_shots());
    }
    assert!(shots.iter().any(|s| s.creature_id == trap), "le piège ne s'est pas refermé");
    assert_eq!(spawned.len(), 3, "trois mines larguées");
    assert!(spawned.iter().all(|&(summoner, _, seconds)| summoner == PlayerId(9) && seconds > 0.0));
    let mines: Vec<herocraft_common::CreatureId> = spawned.iter().map(|s| s.1).collect();
    assert!(mines.iter().all(|id| world.creatures().iter().find(|c| c.id == *id).is_none_or(|c| c.species == mine)));
    // Le monstre immobilisé les déclenche
    for _ in 0..40 {
        world.tick(0.05, &generator, &edits, &[player]);
        shots.extend(world.take_shots());
    }
    assert!(mines.iter().any(|id| shots.iter().any(|s| s.creature_id == *id)), "aucune mine n'a explosé");
    assert!(world.creatures().iter().find(|c| c.id == monster).is_none_or(|c| c.health <= 500.0 - 12.0 - 25.0));
}

#[test]
fn a_piercing_shot_hits_every_monster_along_its_line() {
    let (generator, edits, mut world, feet, _) = beasts_and_player("rampant", 0, 0.0, 47);
    let block = world.block_size();
    let (east, north) = tangent_frame(feet.normalize());
    let player = feet - east * 40.0 * block;
    let rampant = world.registry().find("rampant").unwrap();
    let near = world.spawn(rampant, feet + north * 6.0 * block);
    let far = world.spawn(rampant, feet + north * 8.0 * block);
    for id in [near, far] {
        let c = world.creature_mut(id).unwrap();
        c.health = 1000.0;
        c.stun = 100.0;
    }
    world.summon(world.registry().find("executionTurret").unwrap(), feet, 0.0, PlayerId(9));
    for _ in 0..60 {
        world.tick(0.05, &generator, &edits, &[player]);
    }
    let hp = |w: &CreatureWorld, id| w.creatures().iter().find(|c| c.id == id).unwrap().health;
    assert!(hp(&world, near) < 1000.0 && hp(&world, far) < 1000.0, "les deux monstres alignés sont touchés");
}

#[test]
fn a_wall_in_the_line_of_fire_stops_the_shot_and_takes_it() {
    let (generator, edits, mut world, feet, _) = beasts_and_player("rampant", 0, 0.0, 61);
    let block = world.block_size();
    let (east, north) = tangent_frame(feet.normalize());
    let player = feet - east * 40.0 * block;
    let rampant = world.registry().find("rampant").unwrap();
    let target = world.spawn(rampant, feet + north * 8.0 * block);
    {
        let c = world.creature_mut(target).unwrap();
        c.health = 1000.0;
        c.stun = 100.0;
    }
    // Une barricade sauvage (pas invoquée) entre la tourelle et le monstre, en travers du tir
    let wall = world.spawn(world.registry().find("portableBarricade").unwrap(), feet + north * 4.0 * block);
    world.creature_mut(wall).unwrap().yaw = 0.0;
    let turret = world.summon(world.registry().find("ballisticTurret").unwrap(), feet, 0.0, PlayerId(9));
    world.creature_mut(turret).unwrap().appearing = 0.0;
    let mut events = Vec::new();
    for _ in 0..60 {
        world.tick(0.05, &generator, &edits, &[player]);
        events.extend(world.take_projectile_events());
    }
    let hp = |w: &CreatureWorld, id| w.creatures().iter().find(|c| c.id == id).map_or(0.0, |c| c.health);
    assert_eq!(hp(&world, target), 1000.0, "le mur a arrêté les carreaux");
    assert!(hp(&world, wall) < 150.0, "le mur a encaissé");
    assert!(
        events.iter().any(|e| matches!(e, herocraft_common::ProjectileEvent::End { reason: herocraft_common::ProjectileEnd::Blocked, .. }))
    );
}

#[test]
fn a_skill_shot_stops_on_the_ground_unless_it_goes_through_terrain() {
    let (generator, edits, mut world, feet, _) = beasts_and_player("rampant", 0, 0.0, 73);
    let block = world.block_size();
    let up = feet.normalize();
    let shot = |through_terrain| SkillShot {
        caster: PlayerId(1),
        tag: 5,
        skill: "piercingArrow".into(),
        from: feet + up * 2.0 * block,
        direction: -up,
        speed: 40.0,
        range: 10.0,
        radius: 0.5,
        pierce: 0,
        bounces: 0,
        bounce_range: 0.0,
        through_terrain,
        through_obstacles: false,
        size: herocraft_common::ProjectileSize::Small,
    };
    let far = feet + up * 500.0 * block;
    world.launch_skill_shot(shot(false));
    for _ in 0..10 {
        world.tick(0.05, &generator, &edits, &[far]);
    }
    match world.take_contacts().as_slice() {
        [SkillContact::Over { reason, at, .. }] => {
            assert_eq!(*reason, herocraft_common::ProjectileEnd::Terrain);
            assert!((at.length() - feet.length()).abs() < 1.5 * block, "arrêté au sol");
        }
        other => panic!("{other:?}"),
    }
    world.launch_skill_shot(shot(true));
    for _ in 0..10 {
        world.tick(0.05, &generator, &edits, &[far]);
    }
    assert!(matches!(world.take_contacts().as_slice(), [SkillContact::Over { reason: herocraft_common::ProjectileEnd::Range, .. }]));
}

/// Un registre où le rampant tire de loin, pour les tests des tirs ennemis
fn shooting_registry() -> Arc<CreatureRegistry> {
    let base = CreatureRegistry::load_default();
    let mut species: Vec<CreatureSpecies> = base.iter().cloned().collect();
    let rampant = species.iter_mut().find(|s| s.id == "rampant").unwrap();
    let attack = rampant.attack.as_mut().unwrap();
    attack.shot = Some(serde_json::from_str(r#"{ "range": 20, "speed": 25, "damage": 7 }"#).unwrap());
    attack.cooldown = 0.5;
    Arc::new(CreatureRegistry::from_species(species, PathBuf::new()))
}

#[test]
fn a_summoned_wall_shields_the_player_from_enemy_shots_and_the_mantle_deflects_them() {
    let generator = generator();
    let edits = TerrainEdits::new(None);
    let (_, feet) = grass_column(&generator, &edits);
    let mut world = CreatureWorld::new(generator.base_radius(), 67, shooting_registry());
    world.populate = false;
    let block = world.block_size();
    let (_, north) = tangent_frame(feet.normalize());
    let shooter = world.spawn(world.registry().find("rampant").unwrap(), feet + north * 12.0 * block);
    {
        let c = world.creature_mut(shooter).unwrap();
        c.anger = 1000.0;
        c.health = 1000.0;
    }
    let player = feet;
    // À découvert, il est touché
    let open: Vec<PlayerHit> = (0..80).flat_map(|_| world.tick(0.05, &generator, &edits, &[player])).collect();
    assert!(!open.is_empty(), "le tireur touche le joueur à découvert");
    // Derrière un mur d'os invoqué, plus rien ne passe
    let wall = world.summon(world.registry().find("boneWall").unwrap(), feet + north * 3.0 * block, 0.0, PlayerId(0));
    world.creature_mut(wall).unwrap().appearing = 0.0;
    world.creature_mut(wall).unwrap().health = 10_000.0;
    let covered: Vec<PlayerHit> = (0..80).flat_map(|_| world.tick(0.05, &generator, &edits, &[player])).collect();
    assert!(covered.is_empty(), "le mur arrête les tirs : {} coups", covered.len());
    world.dismiss(wall);
    // Sous le Manteau de Zéphyr, les petits tirs sont déviés
    world.set_guards(vec![PlayerGuard { key: PlayerId(0), front: None, deflect: Some(herocraft_common::ProjectileSize::Small) }]);
    let mut events = Vec::new();
    let mut deflected = Vec::new();
    for _ in 0..80 {
        deflected.extend(world.tick(0.05, &generator, &edits, &[player]));
        events.extend(world.take_projectile_events());
    }
    assert!(deflected.is_empty(), "le manteau dévie les tirs : {} coups", deflected.len());
    assert!(events.iter().any(|e| matches!(e, herocraft_common::ProjectileEvent::Turn { .. })), "un tir a été dévié");
    // Une garde de face arrête les tirs qui viennent de devant, pas ceux de dos
    world.set_guards(vec![PlayerGuard { key: PlayerId(0), front: Some((north, 0.5)), deflect: None }]);
    let front: Vec<PlayerHit> = (0..80).flat_map(|_| world.tick(0.05, &generator, &edits, &[player])).collect();
    assert!(front.is_empty(), "la garde arrête les tirs de face");
    world.set_guards(vec![PlayerGuard { key: PlayerId(0), front: Some((-north, 0.5)), deflect: None }]);
    let back: Vec<PlayerHit> = (0..80).flat_map(|_| world.tick(0.05, &generator, &edits, &[player])).collect();
    assert!(!back.is_empty(), "de dos, la garde ne protège pas");
}

#[test]
fn a_furnace_wall_burns_the_beast_that_bites_it() {
    let generator = generator();
    let edits = TerrainEdits::new(None);
    let (_, feet) = grass_column(&generator, &edits);
    let mut world = CreatureWorld::new(generator.base_radius(), 71, registry());
    world.populate = false;
    let block = world.block_size();
    let (east, north) = tangent_frame(feet.normalize());
    let wall = world.summon(world.registry().find("furnaceBarricade").unwrap(), feet + north * 1.5 * block, 0.0, PlayerId(0));
    world.creature_mut(wall).unwrap().appearing = 0.0;
    let wolf = world.spawn(world.registry().find("rampant").unwrap(), feet);
    world.creature_mut(wolf).unwrap().health = 1000.0;
    let player = feet - east * 60.0 * block;
    for _ in 0..100 {
        world.tick(0.05, &generator, &edits, &[player]);
    }
    let hp = |w: &CreatureWorld, id| w.creatures().iter().find(|c| c.id == id).map_or(0.0, |c| c.health);
    assert!(hp(&world, wall) < 150.0, "le monstre a frappé le mur");
    assert!(hp(&world, wolf) < 1000.0, "le mur l'a brûlé en retour");
}

#[test]
fn a_hasted_turret_shoots_faster_and_a_shield_absorbs_its_wounds() {
    let (generator, edits, mut world, feet, _) = beasts_and_player("rampant", 0, 0.0, 53);
    let block = world.block_size();
    let (east, north) = tangent_frame(feet.normalize());
    let player = feet - east * 40.0 * block;
    // Pressée de 100 %, elle recharge deux fois plus vite
    let hasted = world.summon(world.registry().find("ballisticTurret").unwrap(), player + north * 3.0 * block, 0.0, PlayerId(9));
    let plain = world.summon(world.registry().find("ballisticTurret").unwrap(), player - north * 3.0 * block, 0.0, PlayerId(9));
    world.haste(hasted, 1.0, 100.0);
    for id in [hasted, plain] {
        let c = world.creature_mut(id).unwrap();
        c.appearing = 0.0;
        c.attack_cooldown = 1.0;
    }
    for _ in 0..5 {
        world.tick(0.05, &generator, &edits, &[player]);
    }
    let cooldown = |w: &CreatureWorld, id| w.creatures().iter().find(|c| c.id == id).unwrap().attack_cooldown;
    assert!((cooldown(&world, plain) - 0.75).abs() < 1e-4, "{}", cooldown(&world, plain));
    assert!((cooldown(&world, hasted) - 0.5).abs() < 1e-4);
    // Le bouclier encaisse d'abord
    let turret = world.summon(world.registry().find("ballisticTurret").unwrap(), feet, 0.0, PlayerId(9));
    world.shield(turret, 30.0, 10.0);
    let before = world.creatures().iter().find(|c| c.id == turret).unwrap().health;
    // (des coups qui percent toute son armure, pour compter juste)
    world.wound_with(turret, feet, PlayerId(1), 20.0, DamageKind::Physical, 1.0);
    assert_eq!(world.creatures().iter().find(|c| c.id == turret).unwrap().health, before);
    world.wound_with(turret, feet, PlayerId(1), 20.0, DamageKind::Physical, 1.0);
    assert_eq!(world.creatures().iter().find(|c| c.id == turret).unwrap().health, before - 10.0);
}

#[test]
fn the_magnetic_trap_drags_beasts_to_its_center() {
    // Une vache, qui ne s'approcherait pas d'elle-même (un monstre, lui, irait mordre le piège)
    let (generator, edits, mut world, feet, _) = beasts_and_player("vache", 1, 0.0, 36);
    let block = world.block_size();
    let (east, _) = tangent_frame(feet.normalize());
    let player = feet - east * 40.0 * block;
    let monster = world.creatures()[0].id;
    let trap_feet = feet + east * 3.0 * block;
    world.summon(world.registry().find("magneticTrap").unwrap(), trap_feet, 0.0, PlayerId(9));
    for _ in 0..40 {
        world.tick(0.05, &generator, &edits, &[player]);
    }
    let distance = world.creatures().iter().find(|c| c.id == monster).unwrap().position.distance(trap_feet) / block;
    assert!(distance < 1.5, "la vache est restée à {distance} blocs du piège");
}

#[test]
fn a_stone_wall_stops_the_monster_but_creatures_walk_over_a_trap() {
    // Le joueur à sept blocs à l'est, un mur de pierre en travers à mi-chemin
    let (generator, edits, mut world, feet, player) = beasts_and_player("rampant", 1, 7.0, 34);
    let block = world.block_size();
    let (east, north) = tangent_frame(feet.normalize());
    let monster = world.creatures()[0].id;
    world.summon(world.registry().find("stoneWall").unwrap(), feet + east * 3.5 * block, std::f32::consts::FRAC_PI_2, PlayerId(9));
    let mut closest = f32::MIN;
    for _ in 0..80 {
        world.tick(0.05, &generator, &edits, &[player]);
        let Some(c) = world.creatures().iter().find(|c| c.id == monster) else { break };
        let d = (c.position - feet) / block;
        if d.dot(north).abs() < 2.4 {
            closest = closest.max(d.dot(east));
        }
    }
    assert!(closest > 1.5, "le monstre ne s'est pas approché du mur ({closest})");
    assert!(closest < 3.5 - 0.62 - 0.4, "le monstre a traversé le mur ({closest})");

    // Un piège (résistance 0) ne gêne personne
    let trap = world.registry().get(world.registry().find("jawTrap").unwrap()).unwrap().collider();
    assert_eq!(trap.resistance, 0.0);
}

#[test]
fn two_beasts_on_the_same_spot_are_pushed_apart() {
    let (generator, edits, mut world, feet, _) = beasts_and_player("vache", 2, 0.0, 35);
    let block = world.block_size();
    let (east, _) = tangent_frame(feet.normalize());
    let player = feet - east * 60.0 * block;
    for _ in 0..40 {
        world.tick(0.05, &generator, &edits, &[player]);
    }
    let [a, b] = [0, 1].map(|i| world.creatures()[i].position);
    assert!(a.distance(b) / block > 0.5, "les deux vaches restent l'une dans l'autre ({})", a.distance(b) / block);
}

#[test]
fn the_death_knight_draws_the_monster_away_from_the_player() {
    let (generator, edits, mut world, feet, player) = beasts_and_player("rampant", 1, 2.0, 32);
    let block = world.block_size();
    let (_, north) = tangent_frame(feet.normalize());
    let knight = world.summon(world.registry().find("deathKnight").unwrap(), feet + north * 4.5 * block, 0.0, PlayerId(9));
    let health = world.creatures().iter().find(|c| c.id == knight).unwrap().health;
    let hits = hits_over(&mut world, &generator, &edits, player, 4.0);
    assert!(hits.is_empty(), "le monstre s'en est pris au joueur malgré la provocation");
    assert!(world.creatures().iter().find(|c| c.id == knight).is_none_or(|c| c.health < health), "le chevalier n'a pas été attaqué");
}

#[test]
fn a_wolf_pack_attacks_the_player_but_a_lone_wolf_flees() {
    let (generator, edits, mut world, _, player) = beasts_and_player("loup", 3, 2.0, 21);
    let hits = hits_over(&mut world, &generator, &edits, player, 5.0);
    let wolf = world.registry().find("loup").unwrap();
    let damage = world.registry().get(wolf).unwrap().attack.as_ref().unwrap().damage;
    assert!(!hits.is_empty(), "la meute n'a pas attaqué");
    assert!(hits.iter().all(|h| h.player == 0 && h.species == wolf && h.damage == damage));
    // Les trois loups posés (d'autres bêtes ont pu apparaître plus loin entre-temps)
    assert!(world.creatures().iter().filter(|c| c.id <= CreatureId(3)).all(|c| c.is_hunting()));

    // Seul, il n'ose pas, et s'enfuit quand on le frappe
    let (generator, edits, mut world, feet, player) = beasts_and_player("loup", 1, 2.0, 22);
    assert!(hits_over(&mut world, &generator, &edits, player, 5.0).is_empty(), "un loup seul a attaqué");
    let id = world.creatures()[0].id;
    assert!(world.hit(id, feet));
    assert!(world.creatures()[0].panic > 0.0, "le loup seul ne fuit pas");
}

#[test]
fn a_hit_wolf_rallies_its_pack() {
    let (generator, edits, mut world, feet, player) = beasts_and_player("loup", 3, 2.0, 23);
    let id = world.creatures()[0].id;
    assert!(world.hit(id, feet));
    assert!(world.creatures().iter().all(|c| c.anger > 0.0 && c.panic <= 0.0), "la meute ne riposte pas");
    assert!(!hits_over(&mut world, &generator, &edits, player, 5.0).is_empty());
}

#[test]
fn a_bear_attacks_only_once_provoked() {
    let (generator, edits, mut world, feet, player) = beasts_and_player("ours", 1, 2.0, 24);
    assert!(hits_over(&mut world, &generator, &edits, player, 5.0).is_empty(), "l'ours a attaqué sans raison");
    let id = world.creatures()[0].id;
    assert!(world.hit(id, feet));
    assert_eq!(world.creatures()[0].panic, 0.0, "l'ours frappé fuit au lieu de riposter");
    assert!(!hits_over(&mut world, &generator, &edits, player, 5.0).is_empty(), "l'ours frappé ne riposte pas");
}

#[test]
fn a_peaceful_creature_never_attacks() {
    let (generator, edits, mut world, feet, player) = beasts_and_player("vache", 3, 1.0, 25);
    let id = world.creatures()[0].id;
    world.hit(id, feet);
    assert!(hits_over(&mut world, &generator, &edits, player, 5.0).is_empty());
}

#[test]
fn a_boar_aims_then_charges() {
    let (generator, edits, mut world, _, player) = beasts_and_player("sanglier", 1, 5.0, 26);
    world.tick(0.05, &generator, &edits, &[player]);
    assert!(matches!(world.creatures()[0].charge, Charge::Aiming(_)), "{:?}", world.creatures()[0].charge);
    assert!(!world.creatures()[0].walking, "il vise sans bouger");
    for _ in 0..((CHARGE_AIM / 0.05) as usize + 1) {
        world.tick(0.05, &generator, &edits, &[player]);
    }
    let charge = world.creatures()[0].charge;
    assert!(matches!(charge, Charge::Running(_) | Charge::Resting(_)), "pas de charge : {charge:?}");
}

#[test]
fn wolves_hunt_their_prey() {
    // Joueur hors de vue : les loups s'occupent du lapin posé à côté d'eux
    let (generator, edits, mut world, feet, _) = beasts_and_player("loup", 3, 0.0, 27);
    let geometry = BlockGeometry::new(generator.base_radius());
    let (east, _) = tangent_frame(feet.normalize());
    let player = feet - east * 40.0 * geometry.block_height as f32;
    let rabbit = world.registry().find("lapin").unwrap();
    let id = world.spawn(rabbit, feet);
    let health = world.registry().get(rabbit).unwrap().health;
    let mut bitten = false;
    for _ in 0..600 {
        assert!(world.tick(0.05, &generator, &edits, &[player]).is_empty(), "le joueur est trop loin pour être mordu");
        bitten |= world.creatures().iter().find(|c| c.id == id).is_none_or(|c| c.health < health);
    }
    assert!(bitten, "le lapin n'a jamais été mordu");
}

#[test]
fn a_striking_creature_plays_its_attack_animation() {
    let (generator, edits, mut world, _, player) = beasts_and_player("loup", 3, 2.0, 21);
    let mut struck = false;
    for _ in 0..100 {
        let hits = world.tick(0.05, &generator, &edits, &[player]);
        for hit in hits {
            let c = world.creatures().iter().find(|c| c.id == hit.creature_id).unwrap();
            assert_eq!(c.state().action, CreatureAction::Attaque, "le loup mord sans animation d'attaque");
            struck = true;
        }
    }
    assert!(struck, "la meute n'a pas attaqué");
    // Les loups qui poursuivent courent
    let actions: Vec<_> = world.creatures().iter().filter(|c| c.is_hunting() && c.walking).map(|c| c.state().action).collect();
    assert!(actions.iter().all(|a| *a == CreatureAction::Course), "{actions:?}");
}

/// Identifiant, espèce et position de chaque bête éveillée, triés
fn snapshot(world: &CreatureWorld) -> Vec<(CreatureId, usize, Vec3)> {
    let mut v: Vec<_> = world.creatures().iter().map(|c| (c.id, c.species, c.position)).collect();
    v.sort_by_key(|c| c.0);
    v
}

/// Un point de la face +Z, à `blocks` blocs du centre le long de x, sur le relief
fn feet_at(generator: &PlanetWorldGenerator, edits: &TerrainEdits, x: i32, z: i32) -> Vec3 {
    let geometry = BlockGeometry::new(generator.base_radius());
    let mut query = TerrainQuery::new(generator, edits);
    let top = query.support_top(PlanetFace::PosZ, x, z, WORLD_HEIGHT - 1);
    geometry.corner(PlanetFace::PosZ, x as f64 + 0.5, top as f64, z as f64 + 0.5).as_vec3()
}

#[test]
fn the_population_depends_only_on_the_world_seed() {
    let generator = generator();
    let edits = TerrainEdits::new(None);
    let (_, player) = grass_column(&generator, &edits);
    let mut a = CreatureWorld::new(generator.base_radius(), 77, registry());
    let mut b = CreatureWorld::new(generator.base_radius(), 77, registry());
    a.tick(0.0, &generator, &edits, &[player]);
    b.tick(0.0, &generator, &edits, &[player]);
    assert!(!a.creatures().is_empty());
    assert_eq!(snapshot(&a), snapshot(&b));
    let mut c = CreatureWorld::new(generator.base_radius(), 78, registry());
    c.tick(0.0, &generator, &edits, &[player]);
    assert_ne!(snapshot(&a), snapshot(&c), "une autre graine, une autre population");
}

#[test]
fn nothing_appears_after_the_first_population() {
    let generator = generator();
    let edits = TerrainEdits::new(None);
    let (_, player) = grass_column(&generator, &edits);
    let mut world = CreatureWorld::new(generator.base_radius(), 77, registry());
    world.tick(0.05, &generator, &edits, &[player]);
    let first: HashSet<CreatureId> = world.creatures().iter().map(|c| c.id).collect();
    assert!(!first.is_empty());
    // Une minute plus tard, aucune nouvelle bête
    for _ in 0..1200 {
        world.tick(0.05, &generator, &edits, &[player]);
        assert!(world.creatures().iter().all(|c| first.contains(&c.id)), "une bête est apparue");
    }
    // Toutes tuées : le voisinage reste vide, même après un aller-retour au loin
    let ids: Vec<herocraft_common::CreatureId> = world.creatures().iter().map(|c| c.id).collect();
    for id in ids {
        while world.hit(id, player) {}
        assert!(world.skin(id).is_some());
    }
    assert!(world.creatures().is_empty());
    world.tick(0.05, &generator, &edits, &[-player]);
    world.tick(0.05, &generator, &edits, &[player]);
    assert!(world.creatures().is_empty(), "une bête est revenue");
    for _ in 0..200 {
        world.tick(0.05, &generator, &edits, &[player]);
    }
    assert!(world.creatures().is_empty());
}

#[test]
fn sleeping_creatures_wake_up_where_they_were() {
    let generator = generator();
    let edits = TerrainEdits::new(None);
    let (_, player) = grass_column(&generator, &edits);
    let mut world = CreatureWorld::new(generator.base_radius(), 77, registry());
    for _ in 0..200 {
        world.tick(0.05, &generator, &edits, &[player]);
    }
    let before = snapshot(&world);
    assert!(!before.is_empty());
    // Le joueur part à l'autre bout de la planète : tout s'endort ; il revient : tout se réveille
    world.tick(0.0, &generator, &edits, &[-player]);
    assert!(world.creatures().iter().all(|c| c.position.distance(-player) < player.length()));
    world.tick(0.0, &generator, &edits, &[player]);
    let after = snapshot(&world);
    for bête in &before {
        assert!(after.iter().any(|a| a.0 == bête.0 && a.2.distance(bête.2) < 1e-3), "bête {} perdue ou déplacée", bête.0);
    }
}

#[test]
fn a_creature_that_wanders_off_sleeps_in_its_new_zone() {
    let generator = generator();
    let edits = TerrainEdits::new(None);
    let geometry = BlockGeometry::new(generator.base_radius());
    let (ground, feet) = grass_column(&generator, &edits);
    let mut world = CreatureWorld::new(generator.base_radius(), 5, registry());
    world.populate = false;
    let cow = world.registry().find("vache").unwrap();
    let id = world.spawn(cow, feet);
    world.tick(0.0, &generator, &edits, &[feet]);
    // Elle s'éloigne hors des zones éveillées : elle s'endort dans la sienne, pas ailleurs
    let far = (CREATURE_RANGE_BLOCKS + ZONE_BLOCKS as f32 * 3.0 + SLEEP_MARGIN_BLOCKS) as i32;
    let x = if ground.x + far < crate::edits::FACE_BLOCKS { ground.x + far } else { ground.x - far };
    let away = feet_at(&generator, &edits, x, ground.z);
    world.creatures[0].position = away;
    world.tick(0.0, &generator, &edits, &[feet]);
    assert!(world.creatures().is_empty());
    let zone = ZoneKey::of_column(PlanetFace::PosZ, x, ground.z);
    assert!(world.sleeping[&zone].iter().any(|c| c.id == id));
    // Le joueur la rejoint : elle est là
    world.tick(0.0, &generator, &edits, &[away]);
    let c = world.creatures().iter().find(|c| c.id == id).expect("la vache a disparu");
    assert!(c.position.distance(away) < geometry.block_height as f32 * 1e-3);
}

#[test]
fn the_population_is_saved_and_reloaded() {
    let generator = generator();
    let edits = TerrainEdits::new(None);
    let (_, player) = grass_column(&generator, &edits);
    let dir = std::env::temp_dir().join(format!("herocraft_creatures_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut world = CreatureWorld::with_save_dir(generator.base_radius(), 77, registry(), &dir);
    for _ in 0..100 {
        world.tick(0.05, &generator, &edits, &[player]);
    }
    // Une bête tuée avant l'enregistrement
    let killed = world.creatures()[0].id;
    while world.hit(killed, player) {}
    for _ in 0..((CREATURE_DEATH_TIME / 0.05) as usize + 2) {
        world.tick(0.05, &generator, &edits, &[player]);
    }
    // Une bête morte encore à terre n'est pas enregistrée : elle ne revient pas
    let before: Vec<_> = snapshot(&world).into_iter().filter(|c| c.0 != killed).collect();
    world.save().unwrap();

    let mut reloaded = CreatureWorld::with_save_dir(generator.base_radius(), 77, registry(), &dir);
    reloaded.tick(0.0, &generator, &edits, &[player]);
    let after = snapshot(&reloaded);
    assert!(after.iter().all(|c| c.0 != killed), "la bête tuée est revenue");
    assert_eq!(before.len(), after.len());
    for (b, a) in before.iter().zip(&after) {
        assert_eq!((b.0, b.1), (a.0, a.1));
        assert!(b.2.distance(a.2) < 1e-3);
    }
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn fed_animals_get_tamed_then_breed_a_growing_young() {
    let generator = generator();
    let edits = TerrainEdits::new(None);
    let geometry = BlockGeometry::new(generator.base_radius());
    let (_, feet) = grass_column(&generator, &edits);
    let mut world = CreatureWorld::new(generator.base_radius(), 9, registry());
    world.populate = false;
    let cow = world.registry().find("vache").unwrap();
    let wheat = items().find("ble").unwrap();
    let (east, _) = tangent_frame(feet.normalize());
    let a = world.spawn(cow, feet);
    let b = world.spawn(cow, feet + east * 4.0 * geometry.block_height as f32);

    // Pas sa nourriture : refusé
    assert_eq!(world.feed(a, items().find("carotte").unwrap()), Feeding::Refused);
    // Quelques repas l'apprivoisent
    for id in [a, b] {
        let mut meals = 0;
        loop {
            meals += 1;
            match world.feed(id, wheat) {
                Feeding::Taming => assert!(meals < 60, "une chance sur trois à chaque repas"),
                Feeding::Tamed => break,
                other => panic!("{other:?}"),
            }
        }
    }
    assert!(world.creatures().iter().all(|c| c.tamed && c.mood() & MOOD_TAMED != 0 && c.mood() & MOOD_HEARTS != 0));
    // Apprivoisées : un repas de plus les rend amoureuses, pas deux
    assert_eq!(world.feed(a, wheat), Feeding::InLove);
    assert_eq!(world.feed(a, wheat), Feeding::Refused);
    assert_eq!(world.feed(b, wheat), Feeding::InLove);

    // Elles se rejoignent et donnent un petit, petit et apprivoisé
    let far = feet - east * 30.0 * geometry.block_height as f32;
    for _ in 0..400 {
        world.tick(0.05, &generator, &edits, &[far]);
        if world.creatures().len() == 3 {
            break;
        }
    }
    assert_eq!(world.creatures().len(), 3, "aucun petit n'est né");
    let young = world.creatures().iter().find(|c| c.is_young()).expect("un petit");
    assert!(young.tamed && (young.scale() - NEWBORN_SCALE).abs() < 0.05);
    assert_eq!(young.state().scale, young.scale());
    let young = young.id;
    // Les parents ne veulent plus manger pour un moment
    assert_eq!(world.feed(a, wheat), Feeding::Refused);
    // Nourri, le petit grandit plus vite, puis devient adulte
    let before = world.creatures().iter().find(|c| c.id == young).unwrap().scale();
    assert_eq!(world.feed(young, wheat), Feeding::Grew);
    assert!(world.creatures().iter().find(|c| c.id == young).unwrap().scale() > before);
    world.creatures.iter_mut().find(|c| c.id == young).unwrap().age = Some(1e9);
    world.tick(0.05, &generator, &edits, &[far]);
    assert!(!world.creatures().iter().find(|c| c.id == young).unwrap().is_young());

    // Apprivoisement et âge sont gardés quand la zone s'endort
    let sleeping = world.sleeping_creature(&world.creatures()[0]).unwrap();
    assert!(sleeping.tamed);
}

#[test]
fn holding_its_food_lures_a_shy_animal() {
    let generator = generator();
    let edits = TerrainEdits::new(None);
    let geometry = BlockGeometry::new(generator.base_radius());
    let (_, feet) = grass_column(&generator, &edits);
    let mut world = CreatureWorld::new(generator.base_radius(), 11, registry());
    world.populate = false;
    let rabbit = world.registry().find("lapin").unwrap();
    world.spawn(rabbit, feet);
    let (east, _) = tangent_frame(feet.normalize());
    let player = feet + east * 6.0 * geometry.block_height as f32;
    let distance = |w: &CreatureWorld| w.creatures()[0].position.distance(player) / geometry.block_height as f32;
    // Mains vides : le lapin fuit
    let empty = PlayerPresence::standing(player);
    for _ in 0..40 {
        world.tick_with_presences(0.05, &generator, &edits, &[empty]);
    }
    assert!(distance(&world) > 6.5, "le lapin devait fuir ({} blocs)", distance(&world));
    // Une carotte en main : il approche
    let start = distance(&world);
    let lure = PlayerPresence { holding: items().find("carotte"), ..empty };
    for _ in 0..200 {
        world.tick_with_presences(0.05, &generator, &edits, &[lure]);
    }
    assert!(distance(&world) < start.min(LURE_RADIUS_BLOCKS) - 1.0, "le lapin devait approcher ({start} puis {} blocs)", distance(&world));
}

#[test]
fn a_meal_tames_one_time_in_three() {
    let generator = generator();
    let edits = TerrainEdits::new(None);
    let (_, feet) = grass_column(&generator, &edits);
    let mut world = CreatureWorld::new(generator.base_radius(), 13, registry());
    world.populate = false;
    let cow = world.registry().find("vache").unwrap();
    let wheat = items().find("ble").unwrap();
    let tamed = (0..600).filter(|_| {
        let id = world.spawn(cow, feet);
        world.feed(id, wheat) == Feeding::Tamed
    });
    let tamed = tamed.count();
    assert!((150..250).contains(&tamed), "{tamed} vaches apprivoisées sur 600 au premier repas");
}

#[test]
fn a_tame_pheasant_lays_eggs_but_not_a_wild_one() {
    let generator = generator();
    let edits = TerrainEdits::new(None);
    let (_, feet) = grass_column(&generator, &edits);
    let mut world = CreatureWorld::new(generator.base_radius(), 17, registry());
    world.populate = false;
    let pheasant = world.registry().find("faisan").unwrap();
    let egg = items().find("oeufFaisan").expect("l'œuf de faisan");
    let wild = world.spawn(pheasant, feet);
    let tame = world.spawn(pheasant, feet);
    world.creatures.iter_mut().find(|c| c.id == tame).unwrap().tamed = true;
    // Pas d'œuf avant 5 minutes ; avant 10, un seul, de la bête apprivoisée, à ses pieds
    for c in world.creatures.iter_mut() {
        c.lay_in = c.lay_in.min(300.0);
    }
    world.creatures.iter_mut().find(|c| c.id == wild).unwrap().lay_in = 1.0;
    world.rear(299.0);
    assert!(world.take_laid().is_empty(), "rien avant l'heure, et rien de la bête sauvage");
    world.rear(2.0);
    let laid = world.take_laid();
    assert_eq!(laid.len(), 1);
    assert_eq!(laid[0].1, egg);
    let at = world.creatures().iter().find(|c| c.id == tame).unwrap().position;
    assert!(laid[0].0.distance(at) < 1e-3);
    assert!(world.take_laid().is_empty());
    // Elle repond plus tard, entre 5 et 10 minutes après
    let next = world.creatures().iter().find(|c| c.id == tame).unwrap().lay_in;
    assert!((300.0..=600.0).contains(&next), "{next}");
}
#[test]
fn an_invisible_player_is_ignored_and_a_blind_monster_loses_him() {
    let (generator, edits, mut world, _, player) = beasts_and_player("rampant", 1, 3.0, 41);
    let hidden = PlayerPresence { hidden: true, ..PlayerPresence::standing(player) };
    let hits: Vec<PlayerHit> = (0..80).flat_map(|_| world.tick_with_presences(0.05, &generator, &edits, &[hidden])).collect();
    assert!(hits.is_empty(), "le monstre a frappé un joueur invisible");
    assert!(!world.creatures()[0].is_hunting(), "le monstre poursuit un joueur invisible");

    // Aveuglé, il ne voit pas le joueur à trois blocs
    let (generator, edits, mut world, _, player) = beasts_and_player("rampant", 1, 3.0, 42);
    let monster = world.creatures()[0].id;
    world.blind(monster, 10.0);
    assert!(world.is_blind(monster));
    world.tick(0.05, &generator, &edits, &[player]);
    assert!(!world.creatures()[0].is_hunting(), "le monstre aveuglé a vu le joueur");
}

#[test]
fn a_taunted_monster_chases_its_provoker() {
    // Un ours ne s'en prend à personne sans raison ; provoqué par le joueur 7, il le poursuit
    let (generator, edits, mut world, _, player) = beasts_and_player("ours", 1, 2.0, 43);
    let bear = world.creatures()[0].id;
    world.taunt(bear, PlayerId(7), 5.0);
    let presences = [PlayerPresence::standing(player)];
    let hits: Vec<PlayerHit> = (0..80).flat_map(|_| world.tick_players(0.05, &generator, &edits, &presences, &[PlayerId(7)])).collect();
    assert!(!hits.is_empty(), "l'ours provoqué n'a pas attaqué");
}

#[test]
fn some_beasts_slow_or_stun_the_player_they_hit() {
    let (generator, edits, mut world, _, player) = beasts_and_player("gorgone", 1, 1.0, 44);
    let hits = hits_over(&mut world, &generator, &edits, player, 5.0);
    let mut stats = herocraft_common::CharacterStats::new(herocraft_common::PlayerClass::Adventurer);
    world.afflict(hits.first().expect("la gorgone n'a pas frappé"), &mut stats, &[]);
    assert!(stats.slow > 0.0 && stats.slow_time > 0.0, "la gorgone ne ralentit pas");
    assert!(stats.status_speed() < 1.0);

    let brute = world.registry().find("brute").unwrap();
    let hit = PlayerHit { player: 0, creature_id: CreatureId(0), species: brute, damage: 1.0, kind: DamageKind::Physical };
    world.afflict(&hit, &mut stats, &[]);
    assert!(stats.is_stunned() && stats.status_speed() == 0.0, "la brute n'étourdit pas");
    stats.tick_status(1.0);
    assert!(!stats.is_stunned(), "l'étourdissement ne passe pas");
}

#[test]
fn a_charging_brute_knocks_the_player_back_unless_immune() {
    let (generator, edits, mut world, _, player) = beasts_and_player("brute", 1, 1.0, 44);
    let hits = hits_over(&mut world, &generator, &edits, player, 8.0);
    let hit = hits.first().expect("la brute n'a pas frappé");
    let (direction, speed) = world.knockback(hit, player).expect("la brute repousse");
    let from = world.position(hit.creature_id).unwrap();
    assert!(direction.dot(player - from) > 0.0 && speed > 0.0, "le recul éloigne de la bête");
    let mut stats = herocraft_common::CharacterStats::new(herocraft_common::PlayerClass::Adventurer);
    world.afflict(hit, &mut stats, &[Status::Stun]);
    assert!(!stats.is_stunned(), "immunisé, il n'est pas étourdi");
}

#[test]
fn id_index_and_spatial_grid_stay_consistent() {
    let (generator, edits, mut world, _origin, player) = beasts_and_player("loup", 0, 1.0, 45);
    let species = world.registry().find("loup").unwrap();
    let block = world.block_size();
    let up = player.normalize();
    let (east, north) = tangent_frame(up);

    // Ajoute plusieurs créatures à des distances connues, y compris à cheval sur des cellules de 32 blocs
    let mut ids = Vec::new();
    for d in [0.0, 15.0, 32.0, 65.0, 110.0] {
        let feet = (player + east * (d * block) + north * (5.0 * block)).normalize() * player.length();
        ids.push(world.spawn(species, feet));
    }
    assert_eq!(world.creatures().len(), ids.len());
    for &id in &ids {
        assert!(world.contains(id));
        assert_eq!(world.get(id).map(|c| c.id), Some(id));
    }

    // iter_near doit correspondre exactement au filtrage linéaire
    let range = 66.0 * block;
    let mut near_spatial: Vec<u64> = world.iter_near(player, range).map(|c| c.id.0).collect();
    near_spatial.sort_unstable();
    let mut near_linear: Vec<u64> = world.creatures().iter().filter(|c| c.position.distance(player) <= range).map(|c| c.id.0).collect();
    near_linear.sort_unstable();
    assert_eq!(near_spatial, near_linear);

    // Suppression via despawn + skin après mort : id_index reste synchrone pour les autres
    world.despawn(ids[1]);
    assert!(!world.contains(ids[1]));
    assert!(world.get(ids[1]).is_none());

    // Tue ids[0] et dépèce
    world.wound(ids[0], player, PlayerId(1), 10_000.0);
    assert!(world.skin(ids[0]).is_some());
    assert!(!world.contains(ids[0]));

    // Après un tick complet, la grille spatiale et l'index restent exacts
    world.tick(0.05, &generator, &edits, &[player]);
    for c in world.creatures() {
        assert_eq!(world.get(c.id).map(|x| x.id), Some(c.id));
    }
    let mut after_spatial: Vec<u64> = world.iter_near(player, range).map(|c| c.id.0).collect();
    after_spatial.sort_unstable();
    let mut after_linear: Vec<u64> = world.creatures().iter().filter(|c| c.position.distance(player) <= range).map(|c| c.id.0).collect();
    after_linear.sort_unstable();
    assert_eq!(after_spatial, after_linear);
}
