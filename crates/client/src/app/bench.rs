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
        if orders.reset {
            skill_play.bench_reset(solo_creatures);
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
                let weapon = def.cast.as_ref().and_then(|c| c.weapons.first()).and_then(|kind| {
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
        let (mut eye, target) = bench.camera_view(camera.player_pos, forward, up, block);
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
