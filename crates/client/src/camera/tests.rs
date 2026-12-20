use super::physics::*;
use super::*;

#[test]
fn test_view_mode_thresholds() {
    let mut cam = OrbitCamera { effective_distance: 0.0, ..Default::default() };
    assert_eq!(cam.view_mode(), CameraViewMode::FirstPerson);

    cam.effective_distance = 0.04;
    assert_eq!(cam.view_mode(), CameraViewMode::FirstPerson);

    cam.effective_distance = 0.1;
    assert_eq!(cam.view_mode(), CameraViewMode::ThirdPerson);

    cam.effective_distance = cam.base_radius;
    assert_eq!(cam.view_mode(), CameraViewMode::ThirdPerson);

    cam.effective_distance = cam.base_radius + 0.1;
    assert_eq!(cam.view_mode(), CameraViewMode::SatelliteOrbit);

    cam.effective_distance = 6.6 * cam.base_radius;
    assert_eq!(cam.view_mode(), CameraViewMode::SatelliteOrbit);
}

#[test]
fn test_local_frame_orthonormality() {
    let cam = OrbitCamera::default();
    let (up, east, north) = cam.local_frame();

    assert!((up.length() - 1.0).abs() < 1e-4);
    assert!((east.length() - 1.0).abs() < 1e-4);
    assert!((north.length() - 1.0).abs() < 1e-4);

    assert!(up.dot(east).abs() < 1e-4);
    assert!(up.dot(north).abs() < 1e-4);
    assert!(east.dot(north).abs() < 1e-4);
}

#[test]
fn test_matrices_finite_in_all_modes() {
    let mut cam = OrbitCamera::default();
    let scale = herocraft_world::block_scale(cam.base_radius as f64) as f32;
    let eye_height = 0.065 * scale;
    for &dist in &[0.0, 0.05, 1.0, 10.0, 25.0, 50.0, 165.0, 330.0] {
        cam.distance = dist;
        cam.effective_distance = dist;
        cam.effective_eye =
            if dist <= 0.05 { cam.player_pos + Vec3::Y * eye_height } else { cam.player_pos + Vec3::Y * eye_height + Vec3::Z * dist };
        let mat = cam.build_view_projection_matrix();
        for col in 0..4 {
            for row in 0..4 {
                assert!(!mat.col(col)[row].is_nan(), "NaN at distance {}", dist);
                assert!(!mat.col(col)[row].is_infinite(), "Inf at distance {}", dist);
            }
        }
    }
}

#[test]
fn test_camera_never_penetrates_ground() {
    let desc = herocraft_world::PlanetDescriptor { seed: 2026, ..Default::default() };
    let world_gen = PlanetWorldGenerator::new(desc);
    let mut cam = OrbitCamera::new(6.6 * crate::camera::DEFAULT_RADIUS, crate::camera::DEFAULT_RADIUS, &world_gen);

    // Test à différentes distances (FPS, TPS court, TPS long, Transition, Satellite)
    // et sous différents angles de tangage (regard en l'air, vers le sol, etc.)
    for &dist in &[0.0, 0.5, 2.0, 5.0, 15.0, 25.0, 45.0, 165.0] {
        for &pitch in &[-1.4, -0.7, 0.0, 0.7, 1.4] {
            cam.distance = dist;
            cam.player_pitch = pitch;
            cam.update_camera_bounds(&world_gen);

            let ground_r = cam.ground_radius_at(cam.effective_eye, &world_gen);
            assert!(
                cam.effective_eye.length() >= ground_r + 0.02,
                "Camera went underground! Eye radius {}, ground radius {} at dist {}, pitch {}",
                cam.effective_eye.length(),
                ground_r,
                dist,
                pitch
            );
        }
    }
}

#[test]
fn the_wheel_stops_just_behind_the_hero_between_fps_and_tps() {
    let mut cam = OrbitCamera::default();
    let close = TPS_CLOSE_BLOCKS * cam.eye_height_standing() / 1.7;
    cam.target_distance = 0.0;
    cam.zoom(-1.0);
    assert!((cam.target_distance - close).abs() < 1e-6, "sortie du FPS à {}", cam.target_distance);
    cam.zoom(-1.0);
    cam.zoom(-1.0);
    cam.zoom(-1.0);
    assert!((cam.target_distance - 1.2).abs() < 1e-6);
    cam.zoom(1.0);
    cam.zoom(1.0);
    cam.zoom(1.0);
    assert!((cam.target_distance - close).abs() < 1e-6, "arrêt derrière le héros à {}", cam.target_distance);
    cam.zoom(1.0);
    assert_eq!(cam.target_distance, 0.0);
}

#[test]
fn test_camera_smooth_zoom_transition() {
    let desc = herocraft_world::PlanetDescriptor { seed: 2026, ..Default::default() };
    let world_gen = PlanetWorldGenerator::new(desc);
    let mut cam = OrbitCamera::new(6.6 * crate::camera::DEFAULT_RADIUS, crate::camera::DEFAULT_RADIUS, &world_gen);

    // Au départ en orbite
    let start = 6.6 * crate::camera::DEFAULT_RADIUS;
    assert_eq!(cam.target_distance, start);
    assert_eq!(cam.distance, start);

    // Déclenchement d'une transition vers le sol (FPS)
    cam.transition_to_ground(&world_gen);
    assert_eq!(cam.target_distance, 0.0);
    assert_eq!(cam.distance, start); // La distance ne se téléporte pas !

    // Simulation de quelques frames
    let mut intermediate_distances = Vec::new();
    for _ in 0..60 {
        cam.update(0.016, &world_gen);
        intermediate_distances.push(cam.distance);
    }

    // Vérification de la continuité et de la progression fluide
    assert!(intermediate_distances[0] < start, "Camera should start descending");
    assert!(intermediate_distances[10] < intermediate_distances[0]);
    assert!(intermediate_distances[30] < intermediate_distances[10]);
    let final_d = intermediate_distances.last().copied().unwrap();
    assert!(final_d < 0.01 * start, "Camera should have approached ground: final_d={}", final_d);
}

fn ground_test_camera() -> (OrbitCamera, PlanetWorldGenerator) {
    let desc = herocraft_world::PlanetDescriptor { seed: 2026, ..Default::default() };
    let world_gen = PlanetWorldGenerator::new(desc);
    let mut cam = OrbitCamera::new(6.6 * crate::camera::DEFAULT_RADIUS, crate::camera::DEFAULT_RADIUS, &world_gen);
    cam.spawn_on_ground(&world_gen);
    cam.update(0.016, &world_gen);
    (cam, world_gen)
}

#[test]
fn test_jump_leaves_ground_and_lands() {
    let (mut cam, world_gen) = ground_test_camera();
    let ground = cam.player_pos.length();
    assert!(cam.is_grounded);

    cam.jump_requested = true;
    let mut peak = ground;
    let mut airborne = 0;
    for _ in 0..120 {
        cam.update(0.016, &world_gen);
        peak = peak.max(cam.player_pos.length());
        airborne += usize::from(!cam.is_grounded);
    }
    assert!(peak > ground + 0.01, "le saut doit décoller du sol (pic {} sol {})", peak, ground);
    assert!(cam.is_grounded, "le joueur doit être retombé");
    // Un saut franchit un bloc sans en franchir deux, et dure un peu plus d'une demi-seconde
    let height = (peak - ground) / cam.block_height();
    assert!((1.1..1.6).contains(&height), "saut de {height} blocs");
    let seconds = airborne as f32 * 0.016;
    assert!((0.5..0.85).contains(&seconds), "{seconds} s en l'air");
}

#[test]
fn test_fall_is_measured_from_the_peak() {
    let (mut cam, world_gen) = ground_test_camera();
    let block = herocraft_world::BlockGeometry::new(cam.base_radius as f64).block_height as f32;
    // Un saut sur place ne blesse pas
    cam.jump_requested = true;
    for _ in 0..240 {
        cam.update(0.016, &world_gen);
    }
    let jump = cam.take_landing().expect("le saut retombe au sol");
    assert!(jump < herocraft_common::SAFE_FALL_BLOCKS, "saut de {jump} blocs");
    assert_eq!(cam.take_landing(), None);

    // Lâché 12 blocs au-dessus du sol : chute d'environ 12 blocs
    let up = cam.player_pos.normalize();
    cam.player_pos += up * 12.0 * block;
    cam.is_grounded = false;
    for _ in 0..240 {
        cam.update(0.016, &world_gen);
    }
    let fall = cam.take_landing().expect("la chute se termine au sol");
    assert!((fall - 12.0).abs() < 0.5, "chute de {fall} blocs");

    // En vol, se poser n'est pas une chute
    cam.toggle_flight();
    cam.ascend_held = true;
    for _ in 0..60 {
        cam.update(0.016, &world_gen);
    }
    cam.ascend_held = false;
    cam.descend_held = true;
    for _ in 0..600 {
        cam.update(0.016, &world_gen);
    }
    assert!(cam.is_grounded && !cam.is_flying);
    assert_eq!(cam.take_landing(), None);
}

#[test]
fn test_crouching_slows_walking_and_lowers_the_eyes() {
    let (mut cam, world_gen) = ground_test_camera();
    let walk = |cam: &mut OrbitCamera| {
        let start = cam.player_pos;
        cam.move_forward = true;
        for _ in 0..30 {
            cam.update(0.016, &world_gen);
        }
        cam.move_forward = false;
        cam.player_pos.distance(start)
    };
    let standing_eye = cam.eye_height();
    let standing = walk(&mut cam);

    cam.descend_held = true;
    cam.is_sprinting = true;
    assert!(cam.is_crouching());
    let crouching = walk(&mut cam);
    assert!(crouching < standing * 0.5, "accroupi, il avance presque aussi vite ({crouching} contre {standing})");
    assert!(cam.eye_height() < standing_eye * 0.9, "les yeux ne descendent pas");
    assert!(!cam.is_running(), "accroupi, il ne sprinte pas");

    // En vol, Descendre descend au lieu de s'accroupir
    cam.descend_held = false;
    cam.toggle_flight();
    cam.descend_held = true;
    assert!(!cam.is_crouching());
}

#[test]
fn test_flight_climbs_hovers_and_lands() {
    let (mut cam, world_gen) = ground_test_camera();
    let ground = cam.player_pos.length();

    cam.toggle_flight();
    assert!(cam.is_flying);

    // Saut maintenu : montée sans gravité
    cam.ascend_held = true;
    for _ in 0..30 {
        cam.update(0.016, &world_gen);
    }
    cam.ascend_held = false;
    let altitude = cam.player_pos.length();
    assert!(altitude > ground + 0.05, "le vol doit monter");

    // Rien de maintenu : le joueur plane
    for _ in 0..30 {
        cam.update(0.016, &world_gen);
    }
    assert!((cam.player_pos.length() - altitude).abs() < 1e-3, "le vol ne doit pas retomber");

    // Descendre jusqu'au sol met fin au vol
    cam.descend_held = true;
    for _ in 0..300 {
        cam.update(0.016, &world_gen);
    }
    assert!(!cam.is_flying, "se poser doit terminer le vol");
    assert!(cam.is_grounded);
}

/// Joueur sur une aire plate de 9×9 blocs taillée autour de ses pieds, collisions par blocs actives.
/// Renvoie aussi l'altitude (en blocs) du dessus de l'aire.
fn voxel_test_camera() -> (OrbitCamera, PlanetWorldGenerator, Arc<TerrainEdits>, i32) {
    let world_gen = PlanetWorldGenerator::new(herocraft_world::PlanetDescriptor { seed: 2026, ..Default::default() });
    let mut cam = OrbitCamera::new(6.6 * crate::camera::DEFAULT_RADIUS, crate::camera::DEFAULT_RADIUS, &world_gen);
    let edits = Arc::new(TerrainEdits::new(None));
    cam.set_terrain(edits.clone());
    cam.spawn_on_ground(&world_gen);
    let geometry = herocraft_world::BlockGeometry::new(cam.base_radius as f64);
    // Au milieu de son bloc : le trou de 3 × 3 blocs creusé autour couvre toute son empreinte
    let (pos, frac) = geometry.locate(cam.player_pos.as_dvec3()).unwrap();
    cam.player_pos = geometry.corner(pos.face, pos.x as f64 + 0.5, pos.y as f64 + frac[1], pos.z as f64 + 0.5).as_vec3();
    let floor = ((cam.player_pos.length() as f64 - geometry.base_radius) / geometry.block_height).round() as i32;
    for (dx, dz) in (-4..=4).flat_map(|i| (-4..=4).map(move |j| (i as f32, j as f32))) {
        let column = cell_at(&cam, dx, dz, 0);
        for y in floor - 3..floor {
            edits.set_block(&world_gen, herocraft_world::BlockPos { y, ..column }, herocraft_common::BlockId::STONE);
        }
        for y in floor..floor + 6 {
            edits.set_block(&world_gen, herocraft_world::BlockPos { y, ..column }, herocraft_common::BlockId::AIR);
        }
    }
    for _ in 0..30 {
        cam.update(0.016, &world_gen);
    }
    (cam, world_gen, edits, floor)
}

/// Bloc décalé de (avant, droite) blocs des pieds du joueur, à l'altitude `y`
fn cell_at(cam: &OrbitCamera, forward: f32, right: f32, y: i32) -> herocraft_world::BlockPos {
    let geometry = herocraft_world::BlockGeometry::new(cam.base_radius as f64);
    let (_, f, r, _) = cam.look_vectors();
    let h = geometry.block_height as f32;
    let p = cam.player_pos + (f * forward + r * right) * h;
    herocraft_world::BlockPos { y, ..geometry.block_at_point(p.as_dvec3()).unwrap() }
}

fn altitude_blocks(cam: &OrbitCamera) -> f32 {
    let h = herocraft_world::BlockGeometry::new(cam.base_radius as f64).block_height as f32;
    (cam.player_pos.length() - cam.base_radius) / h
}

fn fill(
    cam: &OrbitCamera,
    world_gen: &PlanetWorldGenerator,
    edits: &TerrainEdits,
    forwards: &[f32],
    ys: &[i32],
    block: herocraft_common::BlockId,
) {
    for &f in forwards {
        for r in [-1.0, 0.0, 1.0] {
            for &y in ys {
                edits.set_block(world_gen, cell_at(cam, f, r, y), block);
            }
        }
    }
}

fn walk(cam: &mut OrbitCamera, world_gen: &PlanetWorldGenerator, seconds: f32) {
    cam.move_forward = true;
    for _ in 0..(seconds / 0.016) as usize {
        cam.update(0.016, world_gen);
    }
    cam.move_forward = false;
    for _ in 0..60 {
        cam.update(0.016, world_gen);
    }
}

#[test]
fn a_skill_dash_carries_the_player_forward() {
    let (mut cam, world_gen, _, _) = voxel_test_camera();
    let h = herocraft_world::BlockGeometry::new(cam.base_radius as f64).block_height as f32;
    let (_, forward, _, _) = cam.look_vectors();
    let start = cam.player_pos;
    cam.launch(3.0, 0.0, 0.0, 0.3);
    for _ in 0..40 {
        cam.update(0.016, &world_gen);
    }
    let ahead = (cam.player_pos - start).dot(forward) / h;
    assert!((ahead - 3.0).abs() < 0.3, "ruée de {ahead} blocs");
}

#[test]
fn a_skill_teleport_lands_on_the_nearest_free_spot_and_turns_the_view() {
    let (mut cam, world_gen, edits, floor) = voxel_test_camera();
    let geometry = herocraft_world::BlockGeometry::new(cam.base_radius as f64);
    let h = geometry.block_height as f32;
    let (_, forward, _, _) = cam.look_vectors();
    let centre = |p: herocraft_world::BlockPos| geometry.corner(p.face, p.x as f64 + 0.5, p.y as f64, p.z as f64 + 0.5).as_vec3();
    // Une place libre, trois blocs devant : il y est, le regard tourné vers l'arrière
    let free = centre(cell_at(&cam, 3.0, 0.0, floor));
    assert!(cam.skill_teleport(free, -forward, &world_gen));
    assert!(cam.player_pos.distance(free) < 1e-3);
    let (_, now_forward, _, _) = cam.look_vectors();
    assert!(now_forward.dot(-forward) > 0.99, "regard vers l'arrière");
    for _ in 0..60 {
        cam.update(0.016, &world_gen);
    }
    assert_eq!(cam.take_landing(), None, "une téléportation n'est pas une chute");

    // Dans un pilier de pierre : à côté, à deux blocs au plus
    let pillar = cell_at(&cam, 2.0, 0.0, floor);
    for y in floor..floor + 3 {
        edits.set_block(&world_gen, herocraft_world::BlockPos { y, ..pillar }, herocraft_common::BlockId::STONE);
    }
    let inside = centre(pillar);
    assert!(cam.skill_teleport(inside, forward, &world_gen));
    let landed = geometry.block_at_point(cam.player_pos.as_dvec3()).unwrap();
    assert!((landed.x, landed.z) != (pillar.x, pillar.z), "pas dans le pilier");
    assert!(cam.player_pos.distance(inside) <= (TELEPORT_SLACK + 1.1) * h);
}

#[test]
fn a_grapple_pulls_the_player_up_onto_a_ledge() {
    let (mut cam, world_gen, edits, floor) = voxel_test_camera();
    let geometry = herocraft_world::BlockGeometry::new(cam.base_radius as f64);
    // Un mur de trois blocs de haut, trois blocs devant
    fill(&cam, &world_gen, &edits, &[3.0], &[floor, floor + 1, floor + 2], herocraft_common::BlockId::STONE);
    let wall = cell_at(&cam, 3.0, 0.0, floor + 2);
    // Accroché au haut de sa face, côté joueur
    let anchor = geometry.corner(wall.face, wall.x as f64 + 0.5, wall.y as f64 + 0.9, wall.z as f64 + 0.5).as_vec3();
    let (_, forward, _, _) = cam.look_vectors();
    let anchor = anchor - forward * 0.45 * geometry.block_height as f32;
    cam.pull(anchor, 25.0, 0.0, true);
    for _ in 0..120 {
        cam.update(0.016, &world_gen);
    }
    let on = geometry.block_at_point(cam.player_pos.as_dvec3()).unwrap();
    assert_eq!((on.x, on.z), (wall.x, wall.z), "hissé sur le mur");
    assert!((altitude_blocks(&cam) - (floor + 3) as f32).abs() < 0.1, "debout dessus : {}", altitude_blocks(&cam));
    assert!(cam.take_landing().unwrap_or(0.0) < 1.0);
}

#[test]
fn a_hover_lifts_the_player_and_lets_him_down_unhurt() {
    let (mut cam, world_gen, _, floor) = voxel_test_camera();
    cam.hover(2.0, 0.5);
    for _ in 0..40 {
        cam.update(0.016, &world_gen);
    }
    assert!((altitude_blocks(&cam) - (floor + 2) as f32).abs() < 0.1, "en l'air : {}", altitude_blocks(&cam));
    for _ in 0..120 {
        cam.update(0.016, &world_gen);
    }
    assert!((altitude_blocks(&cam) - floor as f32).abs() < 0.1, "redescendu");
    assert_eq!(cam.take_landing(), None, "sans chute");
}

#[test]
fn a_summoned_wall_cannot_be_walked_through() {
    let (mut cam, world_gen, _, _) = voxel_test_camera();
    let h = herocraft_world::BlockGeometry::new(cam.base_radius as f64).block_height as f32;
    let (_, forward, _, _) = cam.look_vectors();
    let start = cam.player_pos;
    let (east, north) = tangent_frame(start.normalize());
    // Un mur de pierre à deux blocs devant, en travers du chemin
    let wall = herocraft_common::Collider {
        shape: herocraft_common::CollisionShape::Box,
        half_width: 2.6,
        half_length: 0.6,
        height: 3.0,
        resistance: 1.0,
    };
    let yaw = forward.dot(east).atan2(forward.dot(north));
    cam.obstacles = vec![(start + forward * 2.0 * h, yaw, wall, true)];
    walk(&mut cam, &world_gen, 1.5);
    let ahead = (cam.player_pos - start).dot(forward) / h;
    assert!(ahead > 0.8 && ahead < 2.0 - 0.6 - 0.3 + 0.05, "le joueur est passé à {ahead} blocs");
    // Sans le mur, il passe
    cam.obstacles.clear();
    walk(&mut cam, &world_gen, 0.5);
    assert!((cam.player_pos - start).dot(forward) / h > 2.0);
}

#[test]
fn test_voxel_player_stands_on_block_tops() {
    let (cam, _, _, floor) = voxel_test_camera();
    assert!(cam.is_grounded);
    assert!((altitude_blocks(&cam) - floor as f32).abs() < 1e-2, "pieds à {} au lieu de {}", altitude_blocks(&cam), floor);
}

#[test]
fn test_voxel_player_falls_into_a_dug_hole() {
    let (mut cam, world_gen, edits, floor) = voxel_test_camera();
    fill(&cam, &world_gen, &edits, &[-1.0, 0.0, 1.0], &[floor - 1, floor - 2], herocraft_common::BlockId::AIR);
    for _ in 0..60 {
        cam.update(0.016, &world_gen);
    }
    assert!(cam.is_grounded);
    assert!((altitude_blocks(&cam) - (floor - 2) as f32).abs() < 1e-2, "pieds à {}", altitude_blocks(&cam));
}

#[test]
fn test_voxel_one_block_step_needs_a_jump() {
    let (mut cam, world_gen, edits, floor) = voxel_test_camera();
    fill(&cam, &world_gen, &edits, &[1.5, 2.5, 3.5], &[floor], herocraft_common::BlockId::STONE);
    let start = cam.player_pos;
    walk(&mut cam, &world_gen, 1.0);
    let h = herocraft_world::BlockGeometry::new(cam.base_radius as f64).block_height as f32;
    let travelled = (cam.player_pos.normalize() - start.normalize()).length() * cam.base_radius / h;
    assert!(travelled < 1.5, "la marche doit arrêter le joueur ({} blocs parcourus)", travelled);
    assert!((altitude_blocks(&cam) - floor as f32).abs() < 1e-2, "pas de montée automatique : pieds à {}", altitude_blocks(&cam));
}

#[test]
fn test_voxel_slabs_are_climbed_without_jumping() {
    let (mut cam, world_gen, edits, floor) = voxel_test_camera();
    let slab = herocraft_common::blocks().find("plankSlab").unwrap();
    fill(&cam, &world_gen, &edits, &[1.5, 2.5, 3.5], &[floor], slab);
    walk(&mut cam, &world_gen, 0.45);
    assert!(cam.is_grounded);
    assert!((altitude_blocks(&cam) - (floor as f32 + 0.5)).abs() < 1e-2, "debout sur la dalle : pieds à {}", altitude_blocks(&cam));
}

#[test]
fn test_voxel_stairs_are_climbed_step_by_step() {
    let (mut cam, world_gen, edits, floor) = voxel_test_camera();
    let stairs = herocraft_common::blocks().find("plankStairs").unwrap();
    // Escalier tourné vers le joueur (marche basse devant lui), puis palier d'un bloc
    for r in [-1.0, 0.0, 1.0] {
        let pos = cell_at(&cam, 1.5, r, floor);
        edits.set_block(&world_gen, pos, stairs.with_rotation(facing(&cam, pos)));
    }
    fill(&cam, &world_gen, &edits, &[2.5, 3.5], &[floor], herocraft_common::BlockId::STONE);
    walk(&mut cam, &world_gen, 0.55);
    assert!((altitude_blocks(&cam) - (floor + 1) as f32).abs() < 1e-2, "en haut de l'escalier : pieds à {}", altitude_blocks(&cam));
}

/// Quarts de tour qui tournent l'avant d'une forme vers la caméra (comme à la pose)
fn facing(cam: &OrbitCamera, pos: herocraft_world::BlockPos) -> u8 {
    let geometry = herocraft_world::BlockGeometry::new(cam.base_radius as f64);
    let origin = geometry.corner(pos.face, pos.x as f64, pos.y as f64, pos.z as f64);
    let axis_x = (geometry.corner(pos.face, pos.x as f64 + 1.0, pos.y as f64, pos.z as f64) - origin).normalize();
    let axis_z = (geometry.corner(pos.face, pos.x as f64, pos.y as f64, pos.z as f64 + 1.0) - origin).normalize();
    let (_, forward, _, _) = cam.look_vectors();
    let (x, z) = (forward.as_dvec3().dot(axis_x), forward.as_dvec3().dot(axis_z));
    if z.abs() >= x.abs() {
        if z > 0.0 { 0 } else { 2 }
    } else if x < 0.0 {
        1
    } else {
        3
    }
}

/// Mur de pierre de 4 blocs devant le joueur, une échelle plaquée contre lui
fn ladder_test_camera() -> (OrbitCamera, PlanetWorldGenerator, i32) {
    let (cam, world_gen, edits, floor) = voxel_test_camera();
    let ys: Vec<i32> = (floor..floor + 4).collect();
    fill(&cam, &world_gen, &edits, &[2.5, 3.5], &ys, herocraft_common::BlockId::STONE);
    let ladder = herocraft_common::blocks().find("ladder").unwrap();
    for r in [-1.0, 0.0, 1.0] {
        for &y in &ys {
            let pos = cell_at(&cam, 1.5, r, y);
            edits.set_block(&world_gen, pos, ladder.with_rotation(facing(&cam, pos)));
        }
    }
    (cam, world_gen, floor)
}

#[test]
fn test_voxel_ladder_is_climbed_to_the_top_of_the_wall() {
    let (mut cam, world_gen, floor) = ladder_test_camera();
    // Pousser contre l'échelle fait monter, jusqu'à prendre pied sur le mur
    cam.move_forward = true;
    for _ in 0..300 {
        cam.update(0.016, &world_gen);
        if cam.is_grounded && altitude_blocks(&cam) > floor as f32 + 3.5 {
            break;
        }
    }
    cam.move_forward = false;
    for _ in 0..30 {
        cam.update(0.016, &world_gen);
    }
    assert!(cam.is_grounded);
    assert!((altitude_blocks(&cam) - (floor + 4) as f32).abs() < 1e-2, "en haut du mur : pieds à {}", altitude_blocks(&cam));
    assert!(cam.take_landing().unwrap_or(0.0) < 1.0, "l'échelle ne compte pas comme une chute");

    // Demi-tour : s'écarter du mur au-dessus de l'échelle fait descendre, sans chute
    cam.player_yaw += std::f32::consts::PI;
    walk(&mut cam, &world_gen, 0.3);
    cam.move_forward = true;
    for _ in 0..200 {
        cam.update(0.016, &world_gen);
        if altitude_blocks(&cam) < floor as f32 + 0.01 {
            break;
        }
    }
    cam.move_forward = false;
    assert!((altitude_blocks(&cam) - floor as f32).abs() < 1e-2, "redescendu : pieds à {}", altitude_blocks(&cam));
    assert!(cam.take_landing().unwrap_or(0.0) < 1.0, "descendre l'échelle ne doit pas faire chuter");
}

#[test]
fn test_voxel_player_hangs_on_a_ladder() {
    let (mut cam, world_gen, floor) = ladder_test_camera();
    // Contre l'échelle (pousser contre elle fait déjà monter un peu), puis Saut maintenu
    walk(&mut cam, &world_gen, 0.3);
    assert!(cam.collider.as_ref().is_some_and(|c| ladder_contact(c, &world_gen, cam.player_pos).is_some()), "contre l'échelle");
    let start = altitude_blocks(&cam);
    cam.ascend_held = true;
    cam.jump_requested = true;
    for _ in 0..25 {
        cam.update(0.016, &world_gen);
    }
    cam.ascend_held = false;
    let hanging = altitude_blocks(&cam);
    // ~`CLIMB_SPEED` blocs par seconde
    assert!((hanging - start - 0.4 * CLIMB_SPEED).abs() < 0.2, "monté de {} blocs en 0,4 s", hanging - start);
    // Rien d'appuyé : le joueur reste accroché
    for _ in 0..60 {
        cam.update(0.016, &world_gen);
    }
    assert!((altitude_blocks(&cam) - hanging).abs() < 1e-3, "accroché, il ne doit pas glisser");
    // Descendre maintenu : retour au sol
    cam.descend_held = true;
    for _ in 0..120 {
        cam.update(0.016, &world_gen);
    }
    assert!(
        cam.is_grounded && (altitude_blocks(&cam) - floor as f32).abs() < 1e-2,
        "au pied de l'échelle : pieds à {}",
        altitude_blocks(&cam)
    );
}

#[test]
fn test_voxel_jump_while_walking_climbs_a_step() {
    let (mut cam, world_gen, edits, floor) = voxel_test_camera();
    fill(&cam, &world_gen, &edits, &[1.5, 2.5, 3.5], &[floor], herocraft_common::BlockId::STONE);
    // Avance jusqu'à toucher la marche, puis saute sans lâcher la touche d'avance
    cam.move_forward = true;
    for _ in 0..60 {
        cam.update(0.016, &world_gen);
    }
    cam.jump_requested = true;
    let mut peak = 0.0_f32;
    for frame in 0..60 {
        // Lâche l'avance une fois au-dessus de la marche pour rester dessus
        cam.move_forward = frame < 20;
        cam.update(0.016, &world_gen);
        peak = peak.max(altitude_blocks(&cam));
    }
    assert!(peak > floor as f32 + 1.2, "le saut en marchant doit décoller (pic à {})", peak);
    assert!((altitude_blocks(&cam) - (floor + 1) as f32).abs() < 1e-2, "pieds à {}", altitude_blocks(&cam));
}

#[test]
fn test_voxel_jump_while_walking_on_flat_ground() {
    let (mut cam, world_gen, _, floor) = voxel_test_camera();
    cam.move_forward = true;
    cam.update(0.016, &world_gen);
    let start = cam.player_pos;
    cam.jump_requested = true;
    let mut peak = 0.0_f32;
    for _ in 0..20 {
        cam.update(0.016, &world_gen);
        peak = peak.max(altitude_blocks(&cam));
    }
    let h = herocraft_world::BlockGeometry::new(cam.base_radius as f64).block_height as f32;
    let travelled = (cam.player_pos.normalize() - start.normalize()).length() * cam.base_radius / h;
    assert!(peak > floor as f32 + 1.0, "le saut doit décoller (pic à {})", peak);
    assert!(travelled > 0.8, "le joueur doit avancer pendant le saut ({} blocs)", travelled);
}

#[test]
fn test_voxel_wall_stops_the_player() {
    let (mut cam, world_gen, edits, floor) = voxel_test_camera();
    let start = cam.player_pos;
    fill(&cam, &world_gen, &edits, &[2.0], &[floor, floor + 1], herocraft_common::BlockId::STONE);
    walk(&mut cam, &world_gen, 1.0);
    let h = herocraft_world::BlockGeometry::new(cam.base_radius as f64).block_height as f32;
    let travelled = (cam.player_pos.normalize() - start.normalize()).length() * cam.base_radius / h;
    assert!(travelled > 0.3 && travelled < 1.5, "le mur doit arrêter le joueur ({} blocs parcourus)", travelled);
    assert!((altitude_blocks(&cam) - floor as f32).abs() < 1e-2, "pieds à {}", altitude_blocks(&cam));
}

#[test]
fn test_voxel_ceiling_stops_a_jump() {
    let (mut cam, world_gen, edits, floor) = voxel_test_camera();
    fill(&cam, &world_gen, &edits, &[-1.0, 0.0, 1.0], &[floor + 2], herocraft_common::BlockId::STONE);
    cam.jump_requested = true;
    let mut peak = 0.0_f32;
    for _ in 0..120 {
        cam.update(0.016, &world_gen);
        peak = peak.max(altitude_blocks(&cam));
    }
    assert!(peak > floor as f32 + 0.05 && peak < floor as f32 + 0.5, "pic du saut à {} sous un plafond à {}", peak, floor + 2);
    assert!(cam.is_grounded);
}

#[test]
fn test_fall_accelerates_then_reaches_terminal_speed() {
    let (mut cam, world_gen) = ground_test_camera();
    let block = cam.block_height();
    let up = cam.player_pos.normalize();
    cam.player_pos += up * 200.0 * block;
    cam.is_grounded = false;
    let mut speeds = Vec::new();
    for _ in 0..150 {
        cam.update(0.016, &world_gen);
        speeds.push(-cam.vertical_velocity / block);
    }
    // La chute part de l'arrêt et accélère de `GRAVITY` blocs/s chaque seconde…
    assert!(speeds[0] < 1.0, "départ à {} blocs/s", speeds[0]);
    let gained = (speeds[30] - speeds[0]) / (30.0 * 0.016);
    assert!((gained - GRAVITY).abs() < 0.5, "accélération de {gained} blocs/s²");
    assert!(speeds.windows(2).take(90).all(|w| w[1] > w[0]), "la vitesse croît tant que la limite n'est pas atteinte");
    // …jusqu'à sa vitesse limite, qu'elle ne dépasse jamais
    assert!(speeds.iter().all(|&v| v <= TERMINAL_FALL_SPEED + 1e-3));
    assert!((speeds[149] - TERMINAL_FALL_SPEED).abs() < 1e-3, "vitesse finale {} blocs/s", speeds[149]);
}

#[test]
fn test_hurt_shakes_then_death_lays_the_view_down() {
    let (mut cam, world_gen) = ground_test_camera();
    assert_eq!(cam.view_roll(), 0.0);
    cam.hurt(1.0);
    cam.update(HURT_SHAKE_SECS * 0.5, &world_gen);
    assert!(cam.view_roll() > 0.5 * HURT_ROLL, "la vue penche ({})", cam.view_roll());
    cam.update(HURT_SHAKE_SECS, &world_gen);
    assert_eq!(cam.view_roll(), 0.0, "puis se redresse");

    // Mort : les entrées sont ignorées, la vue se couche
    let start = cam.player_pos;
    cam.is_dead = true;
    for _ in 0..60 {
        cam.move_forward = true;
        cam.jump_requested = true;
        cam.update(0.016, &world_gen);
    }
    assert!((cam.player_pos - start).length() < 1e-4, "un mort ne bouge plus");
    assert!((cam.view_roll() - DEATH_ROLL).abs() < 1e-3);
    assert!(cam.build_view_projection_matrix().is_finite());

    // Réapparition : debout
    cam.spawn_on_ground(&world_gen);
    assert!(!cam.is_dead);
    assert_eq!(cam.view_roll(), 0.0);
}

#[test]
fn test_look_clamps_pitch() {
    let mut cam = OrbitCamera::default();
    cam.look(0.5, 10.0);
    assert!((cam.player_yaw - 0.5).abs() < 1e-6);
    assert!((cam.player_pitch - 1.48).abs() < 1e-6);
    cam.look(0.0, -10.0);
    assert!((cam.player_pitch + 1.48).abs() < 1e-6);
}

#[test]
fn an_impact_shakes_the_view_then_calms_down() {
    let mut cam = OrbitCamera::default();
    let (up, _, _, look) = cam.look_vectors();
    assert_eq!(cam.impact_offset(look, up), Vec3::ZERO);
    cam.impact_shake(0.8);
    cam.tick_impact_shake(0.013);
    assert!(cam.impact_offset(look, up).length() > 0.0);
    // Une secousse plus faible ne remplace pas la plus forte
    cam.impact_shake(0.1);
    assert!(cam.impact_shake > 0.7);
    for _ in 0..60 {
        cam.tick_impact_shake(1.0 / 60.0);
    }
    assert_eq!(cam.impact_offset(look, up), Vec3::ZERO);
}

#[test]
fn crossing_the_north_pole_keeps_the_view_straight_ahead() {
    let mut cam = OrbitCamera::default();
    let radius = cam.base_radius;
    // Méridien de longitude 1 rad, de 0,05 rad avant le pôle à 0,05 rad après, en regardant le nord
    let at = |a: f32| Vec3::new(a.sin() * 1f32.cos(), a.cos(), a.sin() * 1f32.sin()) * radius;
    cam.player_pos = at(0.05);
    cam.player_yaw = 0.0;
    let mut previous = cam.look_vectors().1;
    let steps = 400;
    for i in 1..=steps {
        let from_up = cam.player_pos.normalize();
        cam.player_pos = at(0.05 - 0.1 * i as f32 / steps as f32);
        cam.carry_heading(from_up, previous);
        let forward = cam.look_vectors().1;
        assert!(forward.dot(previous) > 0.99, "le regard a pivoté au pas {i} : {}", forward.dot(previous));
        previous = forward;
    }
    // Passé le pôle, le joueur s'en éloigne : il regarde vers le sud
    assert!((cam.player_yaw.rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI).abs() < 0.05, "cap {}", cam.player_yaw);
}

/// Les directions de l'écran (ciel, perspective aérienne : `view_ray` dans common.wgsl) se lisent
/// dans l'inverse de la vue l'œil à l'origine, sans le plan lointain : à chaque cap, les coins de
/// l'écran donnent la direction exacte du monde (les cases noires aux coups de souris venaient
/// d'une direction fausse aux bords de l'écran)
#[test]
fn screen_directions_stay_exact_whatever_the_heading() {
    let (mut cam, _) = ground_test_camera();
    for step in 0..360 {
        cam.player_yaw = (step as f32).to_radians();
        cam.player_pitch = ((step % 60) as f32 - 30.0).to_radians();
        let world = cam.build_view_projection_matrix().as_dmat4();
        let inv = cam.build_view_rotation_projection_matrix().as_dmat4().inverse().as_mat4();
        let eye = cam.eye_position().as_dvec3();
        for (x, y) in [(-1.0, 1.0), (1.0, 1.0), (-1.0, -1.0), (1.0, -1.0), (0.0, 0.0)] {
            let dir = (inv * glam::Vec4::new(x, y, 0.0, 1.0)).truncate().normalize();
            // Le point du monde à 1000 unités dans cette direction retombe sur le même pixel
            let p = world * (eye + dir.as_dvec3() * 1000.0).extend(1.0);
            let (px, py) = (p.x / p.w, p.y / p.w);
            assert!(p.w > 0.0 && (px - x as f64).abs() < 1e-3 && (py - y as f64).abs() < 1e-3, "cap {step}° : ({x}, {y}) -> ({px}, {py})");
        }
    }
}
