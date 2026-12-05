//! Le banc d'essai des compétences (`skill_bench`) branché sur la partie : ordres du banc,
//! mannequins, arme en main, lancers, caméra et captures

use super::*;

impl App {
    /// Une image du banc d'essai des compétences, s'il tourne
    pub(super) fn drive_skill_bench(&mut self, dt: f32) {
        let Self { skill_bench, camera, generator, ui_state, skill_play, skill_effects, solo_creatures, creature_registry, state, .. } =
            self;
        let Some(bench) = skill_bench.as_mut() else { return };
        let catalog = herocraft_common::skills::skills();
        let block = herocraft_world::BlockGeometry::new(camera.base_radius as f64).block_height as f32;
        let up = camera.player_pos.normalize_or_zero();
        let (east, north) = herocraft_common::tangent_frame(up);
        let forward = north * camera.player_yaw.cos() + east * camera.player_yaw.sin();

        let current_form = skill_play.form_skill(None);
        let orders = bench.step(dt, |skill| {
            catalog.form_of_attack(skill).map(|f| f.id.clone()).filter(|form| current_form.as_deref() != Some(form.as_str()))
        });
        for line in orders.chat {
            ui_state.chat.inject(line);
        }
        if orders.reload {
            let count = herocraft_common::skills::reload_skills();
            let mut errors = skill_effects.reload();
            errors.extend(skill_play.reload_gestures());
            bench.reloaded(count, errors);
        }

        // Toujours au plus haut : vie, mana, endurance ; toutes les compétences au rang maximal
        let stats = &mut ui_state.player.stats;
        stats.hp = stats.max_hp;
        stats.mana = stats.max_mana;
        stats.stamina = stats.max_stamina;

        let skill = bench.skill().map(str::to_string);
        let def = skill.as_deref().and_then(|id| catalog.get(id));
        if orders.reset && !bench.placed {
            bench.placed = true;
            place_on_clear_ground(camera, generator, block);
            bench.home = Some(camera.player_pos);
        }
        // Après un bond, le héros revient à sa place : le cadre reste le même d'un lancer à l'autre
        if orders.reset
            && let Some(home) = bench.home
            && camera.player_pos.distance(home) > 0.3 * block
        {
            camera.teleport(home, generator);
            camera.target_distance = 3.0 * block;
            camera.distance = camera.target_distance;
        }
        if orders.reset {
            skill_play.bench_reset(solo_creatures);
            skill_effects.clear();
            for id in std::mem::take(&mut bench.dummies) {
                solo_creatures.despawn(id);
            }
            if let Some(species) = skill_bench::dummy_species(creature_registry) {
                for spot in skill_bench::dummy_spots(camera.player_pos, forward, up, block, skill_bench::dummy_distance(def)) {
                    let dir = spot.normalize_or_zero();
                    let feet = dir * camera.ground_radius_at(dir, generator);
                    bench.dummies.push(solo_creatures.spawn(species, feet));
                }
            }
            for learned in catalog.iter() {
                if let Some(wheel) = learned.wheel.as_ref() {
                    ui_state.player.stats.skills.insert(learned.id.clone(), wheel.max_rank);
                }
            }
            // La voie de la compétence, et l'arme qu'elle demande
            if let Some(def) = def {
                let class = skill_bench::player_class(&def.class);
                if let Some(legend) = ui_state.legend.as_mut() {
                    legend.class = class;
                }
                ui_state.player.stats.class = class;
                // L'arme demandée, sinon celle que le geste suppose : un tir à l'arc se montre l'arc en main
                let gesture_weapon = |c: &herocraft_common::skills::Cast| match c.animation.as_str() {
                    "bowShot" => Some(herocraft_common::WeaponKind::Bow),
                    "crossbowShot" => Some(herocraft_common::WeaponKind::Crossbow),
                    _ => None,
                };
                let wanted = def.cast.as_ref().and_then(|c| c.weapons.first().copied().or_else(|| gesture_weapon(c)));
                let weapon = wanted.as_ref().and_then(|kind| {
                    herocraft_common::items().iter().find(|s| s.weapon.as_ref().is_some_and(|w| w.kind == *kind)).map(|s| s.item())
                });
                ui_state.inventory = inventory::Inventory::bench_kit(weapon);
            }
        }
        if let Some(charged) = orders.begin_charge {
            skill_play.bench_ready();
            skill_play.begin_charge(Some(&charged));
        }
        if let Some(cast) = orders.cast {
            skill_play.bench_ready();
            // Visée : le mannequin du milieu, à hauteur de poitrine
            let middle = bench.dummies.get(bench.dummies.len() / 2).and_then(|id| solo_creatures.get(*id)).map(|c| c.position);
            let eye = camera.player_pos + up * (1.5 * block);
            let aimed = middle.unwrap_or(camera.player_pos + forward * (5.0 * block));
            let aim = (aimed + up * block - eye).normalize_or(forward);
            if let Err(reason) = skill_play.request(&cast, &mut ui_state.player.stats, aim, Some(aimed), None) {
                bench.refused(format!("{} : {reason}", skill_name(&cast)));
            }
        }
        state.capture_requests.extend(orders.captures);

        // Caméra fixe de trois quarts, jamais sous le relief
        // Elle suit le héros à mi-chemin de sa place : une ruée ou un bond ne sort pas du cadre les
        // mannequins qu'il vise
        let feet = bench.home.map_or(camera.player_pos, |home| home.lerp(camera.player_pos, 0.5));
        let (mut eye, target) = bench.camera_view(feet, forward, up, block);
        let ground = camera.ground_radius_at(eye.normalize_or_zero(), generator) + 0.5 * block;
        if eye.length() < ground {
            eye = eye.normalize_or_zero() * ground;
        }
        camera.cinematic = Some(camera::CinematicView { eye, target, up, fov: 50f32.to_radians() });
        // Le relief se détaille autour de l'œil du banc, quelle que soit la vraie caméra du jeu
        camera.lod_focus = Some(eye);
        if camera.target_distance > camera.base_radius {
            camera.set_view(3.0, None, None);
        }
        ui_state.bench_panel = Some(bench.panel());
    }
}

/// Pose le héros sur le terrain dégagé le plus proche (sans arbre devant la caméra), en
/// cherchant en cercles de plus en plus larges autour de son point de départ
fn place_on_clear_ground(camera: &mut camera::OrbitCamera, generator: &herocraft_world::PlanetWorldGenerator, block: f32) {
    let geometry = herocraft_world::BlockGeometry::new(camera.base_radius as f64);
    let start = camera.player_pos;
    let up = start.normalize_or_zero();
    let (east, north) = herocraft_common::tangent_frame(up);
    let yaw = camera.player_yaw;
    let forward_at = |pos: glam::Vec3| {
        let up = pos.normalize_or_zero();
        let (east, north) = herocraft_common::tangent_frame(up);
        (north * yaw.cos() + east * yaw.sin(), up)
    };
    let block_id = |p: glam::Vec3| {
        let point = glam::DVec3::new(p.x as f64, p.y as f64, p.z as f64);
        geometry.block_at_point(point).map(|pos| generator.block_at(pos.face, pos.x, pos.y, pos.z))
    };
    let obstacle = |p: glam::Vec3| block_id(p).is_some_and(|id| id.is_liquid() || (!id.is_air() && !id.is_plant()));
    let water = |p: glam::Vec3| block_id(p).is_some_and(|id| id.is_liquid());
    let ground = |dir: glam::Vec3| camera.ground_radius_at(dir, generator);
    for ring in 0..12 {
        let steps = if ring == 0 { 1 } else { 8 };
        for k in 0..steps {
            let angle = k as f32 / steps as f32 * std::f32::consts::TAU;
            let offset = (north * angle.cos() + east * angle.sin()) * (ring as f32 * 24.0 * block);
            let dir = (start + offset).normalize_or_zero();
            let feet = dir * ground(dir);
            let (forward, up) = forward_at(feet);
            if skill_bench::arena_is_clear(feet, forward, up, block, ground, obstacle, water) {
                if ring > 0 {
                    log::info!("Banc d'essai : terrain dégagé à {} blocs du départ", ring * 24);
                }
                camera.teleport(feet, generator);
                camera.target_distance = 3.0 * block;
                camera.distance = camera.target_distance;
                return;
            }
        }
    }
    log::warn!("Banc d'essai : aucun terrain dégagé trouvé autour du départ");
}
