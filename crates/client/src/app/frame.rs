//! Une image du jeu, étape par étape

use super::*;

/// Durée de l'éclat de l'écran après un gros coup, en secondes
const SCREEN_FLASH_SECS: f32 = 0.22;
/// Temps que mettent les lignes de vitesse à s'éteindre, en secondes
const SPEED_LINES_FADE: f32 = 0.4;
/// Temps que met la séparation des couleurs d'un gros coup à s'effacer, en secondes
const ABERRATION_SECS: f32 = 0.3;
/// Durée de la mini-cinématique d'une ultime, en secondes
const ULTIMATE_CAM_SECS: f32 = 0.95;
/// Part de la mini-cinématique en gros plan ; le reste recule pour montrer le héros et ses cibles
const ULTIMATE_CLOSE_PART: f32 = 0.6;
/// Recul de la caméra d'ouverture quand l'ultime change le héros en bête géante
const ULTIMATE_GIANT_SCALE: f32 = 3.8;
/// Durée de l'onde qui déforme l'air après un gros coup, en secondes
const SHOCKWAVE_SECS: f32 = 0.45;
/// Teinte des bords de l'écran pendant une ultime : l'Étherium, violet
const ULTIMATE_TINT: [f32; 3] = [0.32, 0.06, 0.9];
/// Un éclair plus proche que ça du joueur (en blocs) met le feu là où il tombe, en solo
const BOLT_FIRE_BLOCKS: f32 = 200.0;

/// Ce que le réticule vise à cette image
#[derive(Default)]
struct Aim {
    /// La créature sous le réticule, qu'on frapperait
    creature: Option<herocraft_common::CreatureId>,
    /// L'habitant sous le réticule, sans bloc devant lui : on lit son nom
    looked_at: Option<herocraft_common::CreatureId>,
}

impl App {
    /// Une image : simulation du jeu, interface, puis rendu
    pub(super) fn redraw(&mut self, event_loop: &EventLoopTarget) {
        {
            herocraft_common::prof_scope!("frame");
            self.frame(event_loop);
        }
        herocraft_common::profiler::frame_mark();
    }

    /// Les étapes de l'image
    fn frame(&mut self, event_loop: &EventLoopTarget) {
        let (now, dt) = self.tick_clock();
        // Lecture d'une séquence : la durée de l'image enregistrée, et ses entrées
        let dt = self.diag_begin_frame(dt, event_loop);

        self.drive_benchmark(dt);
        self.replay_hooked_keys();
        self.update_screens_and_cursor();
        self.update_cinematics(dt);
        // Le feu de camp ne s'entend qu'au menu (qui le rallume à chaque image)
        self.audio.set_campfire(0.0, &self.ui_state.audio_settings);
        if self.frame_void_creator(now, dt, event_loop) {
            return;
        }
        if self.menu_scene_active() {
            self.frame_menu_scene(now, dt, event_loop);
            return;
        }
        self.state.set_menu_diorama_mode(false);
        self.drive_skill_bench(dt);
        self.update_player(dt);
        self.diag_after_player();
        self.update_screen_fx(dt);
        self.update_ultimate_camera(dt);
        self.update_weather_and_sky(dt);

        // Bloc visé par le réticule (souris capturée seulement) et bouton tenu enfoncé
        let (aim, mut terrain_edited) = self.update_aim(dt);
        terrain_edited |= self.poll_network();
        // Sommets des créatures dessinées à cette image (rapport du banc d'essai)
        let (edited, creature_vertices) = self.update_creatures(dt, aim.looked_at);
        terrain_edited |= edited;
        terrain_edited |= self.poll_pending_join();
        self.update_lan_browser(now);
        self.update_dropped_items(dt);
        self.dispatch_stone_events();
        {
            herocraft_common::prof_scope!("blocs::contour");
            // Une bête visée cache le contour et les fissures du bloc derrière elle
            self.state.set_block_outline(self.block_interaction.outline(&self.camera).filter(|_| aim.creature.is_none()));
            self.state.set_block_cracks(self.block_interaction.cracks(&self.camera).filter(|_| aim.creature.is_none()));
        }
        self.autosave();
        self.update_lod(dt, terrain_edited);

        // 1. Mise à jour de l'interface egui
        let ui_section = Instant::now();
        let (full_output, maybe_action) = self.update_ui();
        self.apply_skill_requests();
        for line in self.run_chat() {
            self.diag_command(&line);
        }
        self.cast_skills();

        // 2. Traitement des actions déclenchées par les boutons egui et le clavier
        self.pending_actions.extend(maybe_action);
        self.diag.cut |= !self.pending_actions.is_empty();
        for action in std::mem::take(&mut self.pending_actions) {
            herocraft_common::prof_scope!("frame::ui_action");
            self.apply_action(action, event_loop);
        }

        // 3. Tessellation egui et 4. rendu WGPU (3D + egui pass)
        self.render(full_output, ui_section);
        self.limit_fps();
        self.finish_frame(now, dt, creature_vertices, event_loop);
    }

    /// Boucle d'image dédiée au Créateur du Néant (zoom planète puis espace du Néant sur mesure)
    fn frame_void_creator(&mut self, now: Instant, dt: f32, event_loop: &EventLoopTarget) -> bool {
        if self.void_creator.is_none() {
            return false;
        }
        let in_void_world = {
            let Self { void_creator, camera, generator, lod_manager, void_sites, state, ui_state, audio, client_weather, .. } = self;
            let vc = void_creator.as_mut().unwrap();
            if !vc.uses_void_world() {
                void_creator::ensure_planet_stone(vc, camera, generator, lod_manager, void_sites, state, client_weather);
            }
            if !ui_state.is_settings_open && !ui_state.chat.open {
                vc.update(dt);
            }
            for cue in vc.drain_audio_cues() {
                match cue {
                    void_creator::VoidAudioCue::Chime => audio.void_chime(&ui_state.audio_settings),
                    void_creator::VoidAudioCue::TileStep => audio.void_tile(&ui_state.audio_settings),
                    void_creator::VoidAudioCue::Select => audio.void_select(&ui_state.audio_settings),
                    void_creator::VoidAudioCue::Rift => audio.void_rift(&ui_state.audio_settings),
                }
            }
            if let Some(void_creator::VoidCreatorEvent::Complete(legend)) = vc.take_event() {
                let mut vc = self.void_creator.take().unwrap();
                void_creator::restore_planet_stone(
                    &mut vc,
                    &mut self.camera,
                    &self.generator,
                    &mut self.lod_manager,
                    &mut self.void_sites,
                    &mut self.state,
                    &mut self.client_weather,
                );
                self.complete_void_creator(*legend);
                return false;
            }
            if vc.uses_void_world() {
                if vc.planet_crystal.is_some() {
                    void_creator::restore_planet_stone(vc, camera, generator, lod_manager, void_sites, state, client_weather);
                }
                true
            } else {
                camera.cinematic = vc.planet_zoom_view();
                false
            }
        };

        if in_void_world {
            self.state.set_void_mode(true);
            let wants_portal = self.void_creator.as_ref().is_some_and(|vc| vc.wants_portal_render());
            if wants_portal {
                if self.void_creator.as_ref().is_some_and(|vc| vc.portal_vista.is_none()) {
                    self.prepare_vision_portal();
                }
                let aspect = self.camera.aspect;
                let portal_view = self.void_creator.as_ref().and_then(|vc| vc.portal_planet_view(aspect));
                self.camera.lod_focus = self.void_creator.as_ref().and_then(|vc| vc.portal_vista.map(|v| v.center));
                self.camera.cinematic = portal_view;
                self.state.set_portal_active(portal_view.is_some());
                self.update_weather_and_sky(0.0);
                self.update_creatures(0.0, None);
                self.update_lod(dt, false);
            } else {
                self.state.set_portal_active(false);
            }
            let vc = self.void_creator.as_mut().unwrap();
            self.state.sync_void_creator(vc);
        } else {
            self.state.set_void_mode(false);
            self.state.set_portal_active(false);
            self.update_weather_and_sky(dt);
            let block = herocraft_world::BlockGeometry::new(self.camera.base_radius as f64).block_height as f32;
            let (time, engulf) = self.void_creator.as_ref().map_or((0.0, 0.0), |vc| (vc.time, vc.stone_zoom_engulf()));
            self.effect_quads.clear();
            self.void_sites.push_quads_with_engulf(time, self.camera.eye_position(), block, engulf, &mut self.effect_quads);
            self.state.update_effects(&self.effect_quads);
            self.update_lod(dt, false);
        }

        let ui_section = Instant::now();
        let (full_output, maybe_action) = {
            let Self { ui_state, void_creator, .. } = self;
            let vc = void_creator.as_mut().unwrap();
            ui_state.update_void_ui(|ctx| vc.draw_ui(ctx))
        };
        for line in self.run_chat() {
            self.diag_command(&line);
        }
        self.pending_actions.extend(maybe_action);
        for action in std::mem::take(&mut self.pending_actions) {
            herocraft_common::prof_scope!("frame::ui_action");
            self.apply_action(action, event_loop);
        }
        self.render(full_output, ui_section);
        self.limit_fps();
        self.finish_frame(now, dt, 0, event_loop);
        true
    }

    /// Vrai quand l'écran d'accueil/menus utilise la scène 3D préconstruite du campement
    fn menu_scene_active(&self) -> bool {
        self.ui_state.in_main_menu
            && !self.cinematics.is_playing()
            && self.bench.is_none()
            && self.skill_bench.is_none()
            && self.void_creator.is_none()
    }

    /// Une image de la scène 3D préconstruite des menus : réutilise les vrais shaders du jeu sans
    /// mailler la planète complète, et rend avant toute action quittant le menu (évite une image de
    /// transition avec `lod_manager` encore vide).
    fn frame_menu_scene(&mut self, now: Instant, dt: f32, event_loop: &EventLoopTarget) {
        herocraft_common::prof_scope!("frame_menu_scene");
        self.menu_scene.ensure_uploaded(&mut self.state, self.camera.base_radius);
        self.state.set_menu_diorama_mode(true);
        self.state.screen_fx = herocraft_render::post::ScreenFx::default();

        let w = self.ui_state.screen_width.max(1.0);
        let h = self.ui_state.screen_height.max(1.0);
        let cursor_norm = if self.ui_state.pointer_pos == egui::Pos2::ZERO {
            [0.0, 0.0]
        } else {
            [(self.ui_state.pointer_pos.x / w) * 2.0 - 1.0, (self.ui_state.pointer_pos.y / h) * 2.0 - 1.0]
        };

        if let Some((view, hero_seat, sky_time, lights)) = self.menu_scene.update(
            dt,
            self.ui_state.menu_page,
            self.ui_state.options_tab,
            cursor_norm,
            w / h,
            self.ui_state.menu_solo_hovered,
        ) {
            self.camera.cinematic = Some(view);
            self.camera.player_pos = hero_seat;
            self.camera.effective_distance = 0.0;
            self.state.simulated_time = sky_time;
            self.state.spell_lights = lights;
        }

        let mut clear_model = herocraft_world::WeatherModel::new(self.ui_state.current_seed);
        clear_model.forced = Some(herocraft_common::WeatherKind::Clear);
        self.state.update_cloud_weather(&clear_model);
        self.state.update_precipitation(None);
        // Ciel de nuit du jeu, en grand spectacle : aurores et étoiles filantes forcées
        let mut clear_visual = crate::weather::WeatherVisual::default();
        let show = crate::weather::SkyShow { meteors: true, aurora: true };
        (clear_visual.night_sky, clear_visual.night_extra[0]) = crate::weather::night_sky_uniform(self.state.simulated_time as f64, show);

        // Nuit du menu sans nuages, sous les aurores et la Voie lactée, éclairée comme en jeu
        let night = self.menu_scene.night_weight();
        let mut lighting = self.ui_state.lighting_settings;
        // L'heure du ciel est fixée par la scène : la Lune ne doit pas avancer entre deux images
        lighting.moon_speed = 0.0;
        let mut clouds = self.ui_state.cloud_settings;
        clouds.density *= 1.0 - night;
        self.state.update_camera(&self.camera, &lighting, &clouds, 0.0, &clear_visual);
        self.state.update_post(&self.ui_state.post_settings, 0.0);
        self.state.set_msaa(self.ui_state.video_settings.msaa);
        self.state.update_shadows(&self.camera, &self.ui_state.shadow_settings);
        self.state.update_atmosphere(&self.camera, &self.ui_state.atmosphere_settings, &lighting);

        self.state.begin_villagers();
        let creature_frame = self.menu_scene.push_models(&mut self.state);
        let creature_vertices = creature_frame.vertices.len() + creature_frame.skinned_vertices as usize;
        self.state.set_creature_frame(&creature_frame);

        self.menu_scene.push_effects(self.camera.eye_position(), &mut self.effect_quads);
        self.state.update_effects(&self.effect_quads);
        // Sons de la scène : feu de camp, hulotte, grillons, grondement de la Pierre
        self.audio.set_campfire(1.0, &self.ui_state.audio_settings);
        for sound in self.menu_scene.take_sounds() {
            let settings = &self.ui_state.audio_settings;
            match sound {
                crate::menu_scene::MenuSound::Owl => self.audio.owl(settings),
                crate::menu_scene::MenuSound::Crickets => self.audio.crickets(settings),
                crate::menu_scene::MenuSound::Rumble => self.audio.void_rumble(settings),
            }
        }

        // Feux de camp : les flammes des feux du jeu
        let fires = self.menu_scene.placed_fires();
        self.fire_visual.update_placed(dt, &fires, self.camera.eye_position());
        self.state.update_fires(&mut self.fire_visual);

        // Suivi de ressemblance : capture automatique de la scène (`--capture-menu`)
        if let Some(path) = crate::capture::menu_auto::due() {
            self.state.capture_requests.push(crate::capture::CaptureRequest { path, with_ui: false });
        }
        if crate::capture::menu_auto::should_exit() {
            crate::capture::wait_idle(std::time::Duration::from_secs(10));
            event_loop.exit();
        }

        let ui_section = Instant::now();
        let (full_output, maybe_action) = self.update_ui();
        self.render(full_output, ui_section);

        self.pending_actions.extend(maybe_action);
        for action in std::mem::take(&mut self.pending_actions) {
            herocraft_common::prof_scope!("frame::ui_action");
            self.apply_action(action, event_loop);
        }
        let _ = self.poll_pending_join();
        self.update_lan_browser(now);
        self.limit_fps();
        self.finish_frame(now, dt, creature_vertices, event_loop);
    }

    /// Temps écoulé depuis l'image précédente, et compteur FPS
    fn tick_clock(&mut self) -> (Instant, f32) {
        let now = Instant::now();
        let dt = now.duration_since(self.last_frame_time).as_secs_f32();
        self.last_frame_time = now;

        // Mesure et mise à jour du compteur FPS (rafraîchi toutes les 250 ms pour une lecture stable)
        self.fps_frame_count += 1;
        let fps_elapsed = now.duration_since(self.fps_timer).as_secs_f32();
        if fps_elapsed >= 0.25 {
            let current_fps = (self.fps_frame_count as f32 / fps_elapsed).round() as u32;
            self.ui_state.set_fps(current_fps);
            self.fps_frame_count = 0;
            self.fps_timer = now;
        }
        (now, dt)
    }

    /// Banc d'essai : réglages et entrées de la phase en cours
    fn drive_benchmark(&mut self, dt: f32) {
        let Self {
            bench,
            camera,
            ui_state,
            generator,
            lod_manager,
            solo_creatures,
            creature_animator,
            creature_registry,
            state,
            current_seed,
            ..
        } = self;
        if let Some(b) = bench.as_mut() {
            if let Some(start) = b.before_frame(dt, camera, ui_state, generator) {
                lod_manager.set_distance_preset(ui_state.video_settings.lod_distance);
                lod_manager.set_precision(ui_state.video_settings.lod_precision);
                if start.reset_creatures {
                    *solo_creatures =
                        herocraft_world::CreatureWorld::new(camera.base_radius as f64, *current_seed, creature_registry.clone());
                    *creature_animator = creatures::CreatureAnimator::default();
                }
                let block = herocraft_world::BlockGeometry::new(camera.base_radius as f64).block_height as f32;
                for (i, feet) in benchmark::stress_positions(camera.player_pos, block, start.extra_creatures).into_iter().enumerate() {
                    solo_creatures.spawn(i % creature_registry.len(), feet);
                }
            }
            state.simulated_time = b.sun_time;
        }
    }

    /// Effets d'écran des compétences : éclat d'un gros coup, bords teintés d'une ultime, lignes
    /// de vitesse d'une ruée ou d'un bond
    /// Mini-cinématique d'une ultime : la caméra quitte un instant le combat pour un plan bas,
    /// face au héros, qui tourne autour de lui, en format cinéma
    fn update_ultimate_camera(&mut self, dt: f32) {
        let Self { skill_play, camera, cinematics, generator, state, ultimate_cam, ultimate_seen, .. } = self;
        let started = skill_play.ultimate_started();
        if started.is_some() && started != *ultimate_seen {
            *ultimate_seen = started;
            *ultimate_cam = Some(0.0);
        }
        let Some(age) = ultimate_cam.as_mut() else { return };
        *age += dt;
        let t = *age / ULTIMATE_CAM_SECS;
        if t >= 1.0 || cinematics.is_playing() {
            *ultimate_cam = None;
            return;
        }
        let close = (t / ULTIMATE_CLOSE_PART).min(1.0);
        let ease = close * close * (3.0 - 2.0 * close);
        let block = herocraft_world::BlockGeometry::new(camera.base_radius as f64).block_height as f32;
        let up = camera.player_pos.normalize_or_zero();
        let (east, north) = herocraft_common::tangent_frame(up);
        let forward = north * camera.player_yaw.cos() + east * camera.player_yaw.sin();
        let side = forward.cross(up).normalize_or_zero();
        // Une ultime qui change le héros en bête géante (l'Avatar du Néant) : la caméra recule à
        // la mesure de la bête, sinon elle filme l'intérieur du modèle
        let giant =
            skill_play.local_play().and_then(|p| herocraft_common::skills::skills().get(&p.skill)).is_some_and(|d| d.form.is_some());
        let size = if giant { ULTIMATE_GIANT_SCALE } else { 1.0 };
        let head = camera.player_pos + up * (1.55 * size * block);
        // De trois quarts, près du héros : les cibles sont devant lui, la caméra reste à l'écart
        let angle = (75.0 - 30.0 * ease).to_radians();
        let distance = (2.2 + 0.5 * ease) * size * block;
        let mut eye = head + (forward * angle.cos() + side * angle.sin()) * distance + up * ((-0.9 + 1.1 * ease) * size * block);
        // Une bête géante : la caméra vise le milieu de son corps, pas sa tête
        let mut target = head - up * ((0.15 + 0.8 * (size - 1.0)) * block);
        // Puis la caméra tourne autour du héros, en montant d'abord (au-dessus des cibles), jusqu'au
        // dessus de son épaule : le héros et ce qu'il frappe
        let back = ((t - ULTIMATE_CLOSE_PART) / (1.0 - ULTIMATE_CLOSE_PART)).clamp(0.0, 1.0);
        let back = back * back * (3.0 - 2.0 * back);
        if back > 0.0 {
            let turn = (45.0 + 105.0 * back).to_radians();
            let lift = (back * 3.0).min(1.0);
            let around = forward * turn.cos() + side * turn.sin();
            eye = head + around * ((2.7 + 2.5 * back) * size * block) + up * ((0.2 + 3.3 * lift) * size * block);
            target = target.lerp(camera.player_pos + forward * (4.0 * block) + up * block, back);
        }
        let ground = camera.ground_radius_at(eye.normalize_or_zero(), generator) + 0.35 * block;
        if eye.length() < ground {
            eye = eye.normalize_or_zero() * ground;
        }
        let fov = (34.0 + 22.0 * ease + 6.0 * back).to_radians();
        camera.cinematic = Some(crate::camera::CinematicView { eye, target, up, fov });
        // Les bandes arrivent vite et repartent à la fin
        state.screen_fx.bars = ((t / 0.12).min(1.0)).min(((1.0 - t) / 0.15).min(1.0));
    }

    fn update_screen_fx(&mut self, dt: f32) {
        let Self {
            state, skill_play, camera, screen_flash, last_player_pos, fx_clock, ui_state, shockwave, impact_frame, aberration, ..
        } = self;
        let now = Instant::now();
        *fx_clock += dt;
        *screen_flash = (*screen_flash - dt / SCREEN_FLASH_SECS).max(0.0);
        // La couleur de la classe du coup, éclaircie
        let class = skill_play.local_play().and_then(|p| herocraft_common::skills::skills().get(&p.skill)).map(|d| d.class.clone());
        let tint = class.as_deref().and_then(crate::effects::class_tint).unwrap_or([1.0, 0.85, 0.6]);
        let flash_rgb = [0, 1, 2].map(|i| 0.75 + 0.25 * tint[i]);
        // Hors d'une ultime, l'éclair reste léger : plein, il délave l'image du coup
        let flash = *screen_flash * *screen_flash * if skill_play.ultimate_amount(now) > 0.0 { 1.0 } else { 0.45 };
        // Vitesse du héros, en blocs par seconde
        let block = herocraft_world::BlockGeometry::new(camera.base_radius as f64).block_height as f32;
        let speed = if dt > 0.0 { camera.player_pos.distance(*last_player_pos) / dt / block } else { 0.0 };
        *last_player_pos = camera.player_pos;
        let rushing = skill_play.local_play().is_some() && !ui_state.player.is_dead();
        // Le héros file pendant un geste, ou un gros coup vient de porter (traits d'impact)
        // Un bond se fait d'un coup (téléportation) : les traits restent un instant après lui
        let lines = if rushing { ((speed - 5.0) / 8.0).clamp(0.0, 1.0).max(*screen_flash * 0.9) } else { 0.0 };
        let lines = lines.max(state.screen_fx.speed_lines - dt / SPEED_LINES_FADE);
        let ultimate = skill_play.ultimate_amount(now);
        // L'onde d'un gros coup : un anneau qui s'élargit à l'écran autour du point frappé
        let mut wave = [0.0; 4];
        if let Some((at, age, strength)) = shockwave.as_mut() {
            *age += dt;
            let t = *age / SHOCKWAVE_SECS;
            let clip = camera.build_view_projection_matrix() * at.extend(1.0);
            if t < 1.0 && clip.w > 0.0 {
                let ndc = clip.truncate() / clip.w;
                let fade = (1.0 - t) * (1.0 - t);
                wave = [ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5, 0.05 + 0.7 * t.sqrt(), *strength * fade];
            }
            if t >= 1.0 {
                *shockwave = None;
            }
        }
        let impact = if impact_frame.0 > 0.0 { impact_frame.1 } else { 0.0 };
        // Pendant qu'un gros sort se prépare, le sol gronde
        let darken = skill_play.darkness(now);
        if darken > 0.0 {
            camera.impact_shake(0.07 * darken);
        }
        impact_frame.0 = (impact_frame.0 - dt).max(0.0);
        if impact_frame.0 <= 0.0 {
            impact_frame.1 = 0.0;
        }
        let split = *aberration;
        *aberration = (*aberration - dt / ABERRATION_SECS).max(0.0);
        state.screen_fx = herocraft_render::post::ScreenFx {
            wave,
            bars: 0.0,
            darken,
            impact_frame: impact,
            aberration: split,
            flash: [flash_rgb[0], flash_rgb[1], flash_rgb[2], flash],
            vignette: [ULTIMATE_TINT[0], ULTIMATE_TINT[1], ULTIMATE_TINT[2], ultimate * 0.85],
            speed_lines: lines,
            clock: *fx_clock,
        };
    }

    /// Touches prises aux autres programmes par le crochet clavier depuis l'image précédente
    fn replay_hooked_keys(&mut self) {
        let Self { ui_state, cinematics, camera, pending_actions, jump_tap, zoom_modifier_held, diag, .. } = self;
        for hooked in keyboard_hook::drain() {
            // Pendant une lecture, le joueur ne joue pas ; sinon la touche est enregistrée
            if diag.replaying() {
                continue;
            }
            diag.recorder.push(crate::diagnostic::InputEvent::Key { code: hooked.key, pressed: hooked.pressed, repeat: hooked.repeat });
            let in_game = !ui_state.in_main_menu
                && !ui_state.is_settings_open
                && !ui_state.screen_open()
                && !ui_state.chat.open
                && !cinematics.is_playing();
            if let (true, Some(action)) = (in_game, ui_state.controls.action_for(hooked.key)) {
                let first_press = hooked.pressed && !hooked.repeat;
                let ctrl = ui_state.controls.key(Action::Sprint) == winit::keyboard::KeyCode::ControlLeft && camera.is_sprinting;
                game_key(action, hooked.pressed, first_press, camera, ui_state, pending_actions, jump_tap, zoom_modifier_held, ctrl);
            }
        }
    }

    /// Écrans fermés hors du sol, créateur de légende à la première arrivée, souris capturée ou
    /// libérée
    fn update_screens_and_cursor(&mut self) {
        let Self {
            ui_state,
            camera,
            bench,
            window_focused,
            cursor_captured,
            window,
            is_dragging,
            cinematics,
            void_creator,
            classic_creator,
            ..
        } = self;
        // Souris capturée en jeu (au sol ou en 3e personne) ; le menu, la vue satellite
        // et la perte du focus la libèrent
        // L'inventaire ne s'ouvre qu'au sol
        if ui_state.screen_open() && camera.target_distance > camera.base_radius {
            ui_state.set_inventory_open(false);
            ui_state.set_skills_open(false);
            ui_state.trade = None;
            ui_state.set_map_open(false);
        }
        // Première arrivée au sol d'un héros sans légende : le créateur du Néant (ou classique) s'ouvre
        if bench.is_none()
            && !ui_state.in_main_menu
            && !cinematics.is_playing()
            && ui_state.legend.is_none()
            && void_creator.is_none()
            && !ui_state.creator_open()
            && camera.target_distance <= camera.base_radius
            && !ui_state.player.is_dead()
        {
            if *classic_creator {
                ui_state.open_creator();
            } else {
                *void_creator = Some(void_creator::VoidCreator::new());
            }
        }
        // Mort : la souris est libérée pour le bouton de réapparition
        // Banc d'essai : la souris reste libre (le jeu se pilote seul, la fenêtre peut
        // être déplacée sur un autre écran pendant la mesure)
        let want_capture = if let Some(vc) = void_creator.as_ref() {
            *window_focused
                && bench.is_none()
                && !ui_state.in_main_menu
                && !ui_state.is_settings_open
                && !ui_state.chat.open
                && vc.wants_cursor_capture()
        } else {
            *window_focused
                && bench.is_none()
                && !ui_state.in_main_menu
                && !cinematics.is_playing()
                && !ui_state.player.is_dead()
                && !ui_state.is_settings_open
                && !ui_state.screen_open()
                && !ui_state.chat.open
                && camera.target_distance <= camera.base_radius
        };
        if want_capture != *cursor_captured {
            *cursor_captured = want_capture;
            set_cursor_captured(window, want_capture);
            let controls = &ui_state.controls;
            keyboard_hook::set_capture(want_capture.then(|| keyboard_hook::interceptable(Action::ALL.map(|a| controls.key(a)))));
            ui_state.set_pointer_captured(want_capture);
            *is_dragging = false;
        }
    }

    /// Cinématique : elle tient la caméra, ferme les écrans et renvoie ses événements au jeu
    /// (changer d'époque à la fin de la vision…)
    fn update_cinematics(&mut self, dt: f32) {
        let Self {
            cinematics,
            current_seed,
            launch_announced,
            bench,
            camera,
            generator,
            state,
            vision_stone,
            ui_state,
            stone_events,
            net,
            pending_actions,
            block_interaction,
            ..
        } = self;
        if !ui_state.in_main_menu {
            cinematics.set_world(std::path::PathBuf::from(solo_save_dir(*current_seed)));
        }
        // Le lancement du jeu, une fois le monde chargé : la Genèse s'y joue (pas pendant
        // le banc d'essai)
        if !*launch_announced {
            *launch_announced = true;
            // `--sans-genese` : directement dans le monde ou le menu (scénarios de test)
            // `--replay` et `--parcours` aussi : la lecture commence une fois le joueur en jeu
            if bench.is_none() && !std::env::args().any(|a| matches!(a.as_str(), "--sans-genese" | "--replay" | "--parcours")) {
                cinematics.notify(&herocraft_common::cinematics::GameEvent::new(cinematic::LAUNCH_EVENT));
            }
        }
        let was_playing = cinematics.is_playing();
        for event in cinematics.update(dt, camera, generator) {
            info!("Événement de cinématique : {} {:?}", event.name, event.tags);
            state.time_frozen = cinematic::frozen_after(&event, state.time_frozen);
            if event.name == cinematic::VISION_ENDED {
                if let Some(item) = vision_stone.take() {
                    void_stones::absorb(item, &mut ui_state.inventory, stone_events);
                }
                // Fin de la vision : retour au présent
                match net.as_mut() {
                    Some(client) => client.send_vision(false),
                    None => pending_actions.push(UiAction::Vision(false)),
                }
            }
        }
        if was_playing && !cinematics.is_playing() && ui_state.in_main_menu {
            camera.cinematic = None;
            camera.reset();
            camera.auto_rotate = true;
        }
        // Cartes de papier de la cinématique (aucune sinon), et l'atlas de ses découpes
        state.prepare_cards(cinematics.card_sets());
        let (card_uniform, card_instances) = cinematics.cards(camera, state.card_layers());
        state.update_cards(&card_uniform, &card_instances);
        if cinematics.is_playing() && !was_playing {
            state.set_menu_diorama_mode(false);
            state.spell_lights = [[0.0; 4]; 8];
            ui_state.set_inventory_open(false);
            ui_state.set_skills_open(false);
            ui_state.set_map_open(false);
            ui_state.trade = None;
            ui_state.chat.close();
            block_interaction.reset();
        }
    }

    /// Caméra et joueur (compétences qui le déplacent, chute, jauges), puis son
    fn update_player(&mut self, dt: f32) {
        let Self {
            ui_state,
            camera,
            creature_views,
            creature_registry,
            skill_play,
            generator,
            audio,
            net,
            bench,
            probe,
            state,
            sky_check_in,
            sky_covered,
            client_weather,
            ..
        } = self;
        // Menu principal : seule l'orbite de présentation tourne en arrière-plan
        let section = Instant::now();
        if ui_state.in_main_menu {
            herocraft_common::prof_scope!("frame::camera_update");
            camera.update(dt, generator);
            probe.section("caméra et joueur", section);
            return;
        }
        // Mise à jour de la caméra uniquement si le menu n'est pas ouvert
        if !ui_state.is_settings_open {
            herocraft_common::prof_scope!("frame::camera_update");
            camera.obstacles = creatures::obstacles(creature_views, creature_registry);
            // Compétences : allure renforcée, ruée ou bond qui commence
            // Ralenti ou étourdi par une bête : moins vite, ou plus du tout, et sans sauter
            let missing = 1.0 - ui_state.player.stats.hp / ui_state.player.stats.max_hp.max(1.0);
            camera.buff_speed = skill_play.speed_factor(missing) * ui_state.player.stats.status_speed();
            if ui_state.player.stats.is_stunned() {
                camera.jump_requested = false;
            }
            if let Some((dash, leap, side, seconds)) = skill_play.take_motion() {
                camera.launch(dash, leap, side, seconds);
            }
            for motion in skill_play.take_moves(Instant::now()) {
                match motion {
                    skill_play::Motion::Hover { height, duration } => camera.hover(height, duration),
                    skill_play::Motion::Pull { to, speed, stop, hoist } => camera.pull(to, speed, stop, hoist),
                    skill_play::Motion::Teleport { feet, look } => {
                        camera.skill_teleport(feet, look, generator);
                    }
                }
            }
            // Relevé sur place par une compétence (Intervention Suprême) : l'écran de mort se ferme
            if camera.is_dead && !ui_state.player.is_dead() {
                camera.is_dead = false;
                audio.reset_player();
                info!("Relevé sur place.");
            }
            camera.update(dt, generator);
            // Jauges du joueur, chute terminée : dommages (signalés au serveur en
            // ligne), vue secouée et, si elle tue, écran de mort
            ui_state.player.tick(dt, camera);
            if let Some(blocks) = camera.take_landing() {
                if let Some(client) = net.as_mut() {
                    client.send_fall(blocks);
                }
                // Banc d'essai : le joueur ne se blesse pas
                if bench.is_none() {
                    let hurt = ui_state.player.fall(blocks);
                    show_wound(hurt, &format!("chute de {:.0} blocs", blocks), camera, ui_state, audio);
                }
            }
        }
        probe.section("caméra et joueur", section);
        {
            herocraft_common::prof_scope!("son");
            update_sound(audio, camera, generator, state, ui_state, dt, sky_check_in, sky_covered, client_weather.visual());
        }
    }

    /// Météo au joueur (lumière voilée, nuages, pluie ou neige autour de lui), puis ciel, ombres
    /// et atmosphère d'après la caméra
    fn update_weather_and_sky(&mut self, dt: f32) {
        let Self {
            camera,
            ui_state,
            client_weather,
            audio,
            state,
            column_tops,
            generator,
            net,
            void_creator,
            solo_fires,
            lod_manager,
            fireflies,
            glare_in,
            ..
        } = self;
        let ground = camera.distance <= camera.base_radius;
        let time_locked_8h = void_creator.as_ref().and_then(|vc| vc.frozen_sun_time);
        if let Some(t_8h) = time_locked_8h {
            state.simulated_time = t_8h;
        }
        {
            herocraft_common::prof_scope!("meteo");
            let weather_dt = if ui_state.is_settings_open || void_creator.is_some() { 0.0 } else { dt };
            client_weather.update(weather_dt, state.simulated_time as f64, camera.player_pos, camera.base_radius, ground);
            // Ciel de nuit : éblouissement par les lumières alentour (relu deux fois par seconde),
            // et les lucioles
            glare_in.0 -= dt;
            if glare_in.0 <= 0.0 {
                glare_in.0 = 0.5;
                glare_in.1 = camera.collider.as_ref().filter(|_| ground).map_or(0.0, |c| c.sky_glare(generator, camera.eye_position(), 12));
            }
            client_weather.set_glare(glare_in.1, dt);
            let sun_height = herocraft_world::sky::compute_sun_dir(state.simulated_time).dot(camera.player_pos.normalize_or_zero());
            let density = match (ground, client_weather.sample.as_ref()) {
                (true, Some(sample)) => crate::fireflies::firefly_density(sample, sun_height),
                _ => 0.0,
            };
            fireflies.update(weather_dt, density, camera.collider.as_ref(), generator, camera.player_pos, camera.base_radius);
            for loudness in client_weather.take_thunder() {
                audio.thunder(loudness, &ui_state.audio_settings);
            }
            // Éclair : il tombe sur le plus haut bloc de sa colonne ; tout près, en solo, il y met
            // le feu (en ligne, le serveur a sa propre foudre)
            if let Some(bolt) = client_weather.bolt.as_mut().filter(|b| b.ground_radius.is_none()) {
                let geometry = herocraft_world::BlockGeometry::new(camera.base_radius as f64);
                let at = geometry.block_at_point(bolt.dir.as_dvec3() * geometry.base_radius);
                let edits = lod_manager.terrain_edits();
                let top = at.map(|at| {
                    if net.is_none() && bolt.distance_blocks < BOLT_FIRE_BLOCKS {
                        solo_fires.lightning_strike(generator, edits, at.face, at.x, at.z).map_or(at.y, |hit| hit.y + 1)
                    } else {
                        herocraft_world::TerrainQuery::new(generator, edits).support_top(
                            at.face,
                            at.x,
                            at.z,
                            herocraft_world::WORLD_HEIGHT - 1,
                        )
                    }
                });
                let top =
                    top.unwrap_or_else(|| ((camera.player_pos.length() as f64 - geometry.base_radius) / geometry.block_height) as i32);
                bolt.ground_radius = Some((geometry.base_radius + top as f64 * geometry.block_height) as f32);
            }
            state.update_cloud_weather(&client_weather.model);
            let visual = *client_weather.visual();
            let raining = ground && visual.precipitation > 0.01;
            // Pluie, neige, sable qui vole, ou neige au sol : il faut le dessus des colonnes
            let precipitating = ground && (raining || visual.dust > 0.01 || visual.snow_cover > 0.01);
            if let Some(collider) = camera.collider.as_ref().filter(|_| precipitating)
                && let Some(columns) = column_tops.update(dt, collider, generator, camera.player_pos, camera.base_radius)
            {
                state.set_precipitation_columns(&columns);
            }
            let block = herocraft_world::BlockGeometry::new(camera.base_radius as f64).block_height as f32;
            state.update_precipitation(precipitating.then_some(precipitation::PrecipFrame {
                feet: camera.player_pos,
                block,
                intensity: if raining { visual.precipitation } else { 0.0 },
                snow: visual.snow,
                wind: visual.wind,
                time: client_weather.clock,
                dust: visual.dust,
                blizzard: visual.blizzard,
                snow_cover: visual.snow_cover,
            }));
        }
        let visual = *client_weather.visual();
        let mut lighting = visual.lighting(&ui_state.lighting_settings);
        // En ligne, le ciel suit l'horloge du serveur
        if net.is_some() {
            lighting.moon_speed = 1.0;
        }
        if void_creator.is_some() {
            lighting.moon_speed = 0.0;
        }
        state.update_camera(camera, &lighting, &ui_state.cloud_settings, ui_state.video_settings.flattening, &visual);
        state.update_post(&ui_state.post_settings, if ground { visual.overcast() } else { 0.0 });
        state.set_msaa(ui_state.video_settings.msaa);
        // Sous un ciel couvert, la lumière est diffuse : les ombres s'effacent, et leurs passes (avec
        // les rayons crépusculaires) sont coupées sous un ciel tout gris
        let mut shadow_settings = ui_state.shadow_settings;
        let overcast = if ground { visual.overcast() } else { 0.0 };
        shadow_settings.strength *= 1.0 - overcast;
        shadow_settings.cloud_strength *= 1.0 - overcast;
        shadow_settings.enabled &= overcast < 0.9;
        state.update_shadows(camera, &shadow_settings);
        state.update_atmosphere(camera, &ui_state.atmosphere_settings, &lighting);
    }

    /// L'arme en main, puis ce que vise le réticule (souris capturée seulement) : tir, coup à une
    /// créature ou bloc qui se casse. Rend ce qui est visé, et si des blocs ont changé.
    fn update_aim(&mut self, dt: f32) -> (Aim, bool) {
        let Self {
            skill_play,
            ui_state,
            cursor_captured,
            lod_manager,
            block_interaction,
            camera,
            generator,
            creature_views,
            creature_registry,
            strike_lock,
            net,
            audio,
            solo_creatures,
            tutorial,
            dropped_items,
            solo_fields,
            first_person_sway,
            ..
        } = self;
        let mut terrain_edited = false;
        // L'arme en main : sa cadence, son chargeur, ce qu'elle tire
        skill_play.hold(ui_state.inventory.selected_item(), ui_state.player.stats.class);
        ui_state.weapon_hud = skill_play.weapon_hud(ui_state.skill_charging.as_deref());
        let mut aim = Aim::default();
        if !*cursor_captured {
            block_interaction.reset();
            return (aim, terrain_edited);
        }
        let edits = lod_manager.terrain_edits().clone();
        block_interaction.update_target(camera, generator, &edits);
        let aimed = aimed_creature(camera, block_interaction, creature_views, creature_registry);
        aim.creature = aimed;
        // L'habitant sous le réticule, sans bloc devant lui : on lit son nom
        aim.looked_at = block_interaction.sight(camera, generator, &edits, villagers::NAME_TAG_BLOCKS as f64).and_then(|sight| {
            let (eye, dir, _) = camera.view_ray()?;
            let block = herocraft_world::BlockGeometry::new(camera.base_radius as f64).block_height as f32;
            creatures::aimed_creature(creature_views, creature_registry, eye, dir, sight, block).map(|(id, _)| id)
        });
        // Une bête devant le bloc visé : c'est elle qu'on frappe, au rythme des
        // coups, et le bloc derrière elle ne se fissure pas
        // Un habitant, un garde ou un voyageur ne se frappe que si le clic a commencé
        // sur lui : celui qui passe devant un bloc en train de casser n'est pas
        // frappé par mégarde (les gardes s'en prendraient au joueur)
        let fresh = block_interaction.take_fresh_press();
        if fresh {
            *strike_lock = aimed;
        }
        // Un arc ou une arbalète, et de quoi le charger : le clic gauche tire (l'arc
        // se bande tant qu'on tient le bouton et part au relâchement). Sans munition,
        // il frappe au corps à corps, d'un coup de crosse.
        let held = skill_play.held();
        let ammo = held.ammo.and_then(|kind| ui_state.inventory.find_ammo(kind));
        let shooting = held.is_ranged() && ammo.is_some();
        if let Some(ammo) = ammo.filter(|_| shooting) {
            block_interaction.pause_mining();
            let bow = held.kind == Some(herocraft_common::WeaponKind::Bow);
            if bow && fresh {
                skill_play.begin_charge(None);
                if let Some(client) = net.as_mut() {
                    client.send_begin_charge(None);
                }
            }
            let release = if bow { skill_play.is_charging(None) && !block_interaction.is_breaking_held() } else { fresh };
            if release {
                match skill_play.fire() {
                    Ok(fired) => {
                        ui_state.inventory.take_one(ammo);
                        let (up, _, _, aim) = camera.look_vectors();
                        let block = herocraft_world::BlockGeometry::new(camera.base_radius as f64).block_height as f32;
                        audio.block_hit(audio::synth::Material::Wood, &ui_state.audio_settings);
                        match net.as_mut() {
                            Some(client) => client.send_shoot(aim, ammo),
                            None => {
                                let damage = held.damage + herocraft_common::weapons::ammo_damage(ammo);
                                let hit = skill_play.solo_shoot(
                                    camera.player_pos,
                                    aim,
                                    damage,
                                    fired,
                                    solo_creatures,
                                    &mut ui_state.player.stats,
                                );
                                skill_play.show_shot(
                                    None,
                                    camera.eye_position(),
                                    hit.to + up * 0.8 * block,
                                    hit.target,
                                    hit.special.as_deref(),
                                    block,
                                );
                                announce_solo_crimes(solo_creatures, ui_state);
                            }
                        }
                    }
                    Err(error) => {
                        let weapon = held.item.map_or("Arme", |i| i.name());
                        ui_state.skill_notice = Some((format!("{weapon} : {}", error.message()), Instant::now()));
                    }
                }
            }
        }
        if !block_interaction.is_breaking_held() {
            *strike_lock = None;
        }
        let humanoid = |id: herocraft_common::CreatureId| {
            creature_views.iter().find(|v| v.id == id).is_some_and(|v| villagers::is_humanoid(v, creature_registry))
        };
        let striking =
            aimed.filter(|_| !shooting && block_interaction.is_breaking_held()).filter(|&id| *strike_lock == Some(id) || !humanoid(id));
        if let Some(id) = striking {
            block_interaction.pause_mining();
            if hit_creature(
                id,
                skill_play,
                camera,
                net.as_mut(),
                solo_creatures,
                &mut ui_state.player.stats,
                audio,
                &ui_state.audio_settings,
            ) {
                skill_play.solo_weapon_hit(id, solo_creatures, camera.player_pos, &mut ui_state.player.stats);
            }
            // Un habitant tué en solo : le chat l'annonce (en ligne, c'est le serveur)
            announce_solo_crimes(solo_creatures, ui_state);
        }
        // La roche à l'éclat ne cède qu'à la pioche
        let bare_hands =
            tutorial.as_ref().is_some_and(|t| t.blocks_mining(block_interaction.target().map(|h| h.block), &ui_state.inventory));
        if bare_hands {
            block_interaction.pause_mining();
        }
        // Le geste de l'objet tenu : minage de haut en bas sur un bloc, coup dans le vide, tant que
        // le clic gauche reste tenu ; parade au clic droit, bouclier en main
        if striking.is_none() && !shooting && block_interaction.is_breaking_held() {
            skill_play.swing_hold_attack(block_interaction.target().is_some(), crate::block_interaction::HIT_INTERVAL);
        }
        let shield = held.kind == Some(herocraft_common::WeaponKind::Shield);
        skill_play.swing_guard(shield && block_interaction.is_placing_held());
        let action = if striking.is_some() || shooting || bare_hands { None } else { block_interaction.tick(dt) };
        if let Some(block) = block_interaction.take_hit() {
            audio.block_hit(audio::synth::Material::of(block), &ui_state.audio_settings);
        }
        // L'objet tenu recule d'un coup sec quand son geste porte (bête frappée, bloc miné)
        if skill_play.take_swing_impact() {
            first_person_sway.kick(1.0);
        }
        first_person_sway.update(dt);
        if let Some(action) = action {
            for (pos, block, previous) in block_interaction.apply(action, camera, generator, lod_manager, &mut ui_state.inventory) {
                block_sound(audio, Some(previous), block, 0.0, &ui_state.audio_settings);
                drop_broken_block(dropped_items, camera, pos, block, previous);
                terrain_edited = true;
                match net.as_mut() {
                    Some(client) => client.send_block_change(pos, block),
                    None => solo_fields.observe(pos, block),
                }
            }
        }
        (aim, terrain_edited)
    }

    /// Partie en ligne : position envoyée, blocs des autres appliqués, autres joueurs affichés.
    /// Rend vrai si des blocs ont changé.
    fn poll_network(&mut self) -> bool {
        let Self {
            net,
            camera,
            ui_state,
            vision,
            generator,
            lod_manager,
            state,
            tutorial,
            cinematics,
            solo_creatures,
            block_interaction,
            audio,
            dropped_items,
            client_weather,
            skill_play,
            creature_registry,
            pending_actions,
            ..
        } = self;
        let mut terrain_edited = false;
        let Some(client) = net.as_mut() else { return terrain_edited };
        herocraft_common::prof_scope!("reseau");
        client.send_move(camera, ui_state.inventory.selected_item());
        client.send_equipment(ui_state.inventory.worn().into_iter().map(|i| i.0).collect());
        let mut lost = None;
        for event in client.poll() {
            match event {
                NetEvent::Vision { holder, feet } => {
                    switch_epoch(holder, feet, None, vision, generator, lod_manager, camera, state);
                    if holder.is_some() {
                        if tutorial.is_none() {
                            *tutorial = begin_vision_tutorial(feet, camera, generator, lod_manager, ui_state, None);
                            state.sync_lod_meshes(lod_manager);
                        }
                        cinematics.notify(&herocraft_common::cinematics::GameEvent::new(cinematic::VISION_ENTERED));
                    } else {
                        end_vision_tutorial(tutorial, ui_state, solo_creatures);
                    }
                    block_interaction.invalidate();
                    terrain_edited = true;
                }
                NetEvent::BlockChanged(pos, block) => {
                    let previous = lod_manager.terrain_edits().block(generator, pos);
                    if lod_manager.set_block(generator, pos, block) {
                        // Bloc changé par un autre joueur : entendu s'il est proche
                        let geometry = herocraft_world::BlockGeometry::new(camera.base_radius as f64);
                        let centre = geometry.block_corners(pos).iter().sum::<glam::DVec3>() / 8.0;
                        let distance = (centre.as_vec3() - camera.player_pos).length() / geometry.block_height as f32;
                        block_sound(audio, Some(previous), block, distance, &ui_state.audio_settings);
                        terrain_edited = true;
                        block_interaction.invalidate();
                    }
                }
                NetEvent::Stats(stats) => ui_state.player.sync(stats, camera),
                NetEvent::Hurt { damage, cause } => {
                    let hurt = ui_state.player.bitten(damage, None, &cause);
                    show_wound(hurt, &cause, camera, ui_state, audio);
                }
                NetEvent::Loot { position, items } => drop_loot(dropped_items, camera, position, &items),
                NetEvent::Laid { position, item } => lay_egg(dropped_items, camera, position, item),
                NetEvent::Chat { sender, message } if sender.is_empty() => ui_state.chat.server(&message),
                NetEvent::Chat { sender, message } => ui_state.chat.player(&sender, &message),
                NetEvent::VillagerSays { speaker, line } => ui_state.chat.villager(&speaker, &line),
                NetEvent::Clock { time, forced } => {
                    state.simulated_time = time as f32;
                    client_weather.model.forced = forced;
                }
                NetEvent::SkillCast { player_id, skill, rank, aim, aimed, fused, amplified } => {
                    skill_play.on_cast(player_id, client.player_id(), &skill, rank, aim, aimed, fused, amplified)
                }
                NetEvent::SkillRefused { skill, reason } => {
                    ui_state.skill_notice = Some((format!("{} : {reason}", skill_name(&skill)), Instant::now()));
                    skill_play.on_refused(&skill, &reason);
                }
                NetEvent::SkillMove(m) => skill_play.on_move(m),
                NetEvent::SkillHit { player_id, skill, rank, center, creatures, players, parried, contact } => {
                    let caster = (player_id != client.player_id()).then_some(player_id);
                    skill_play.on_hit(skill_play::Shown { caster, skill, rank, center, creatures, players, parried, contact });
                }
                NetEvent::SkillCooldown { skill, seconds } => skill_play.extend_cooldown(&skill, seconds),
                NetEvent::Pushed { direction, speed } => camera.push(direction, speed),
                NetEvent::PlayerShot { player_id, from, to, target, special } => {
                    let block = herocraft_world::BlockGeometry::new(camera.base_radius as f64).block_height as f32;
                    let up = from.normalize_or_zero();
                    let mine = player_id == client.player_id();
                    let start = if mine { camera.eye_position() } else { from + up * 1.5 * block };
                    skill_play.show_shot((!mine).then_some(player_id), start, to + up * 0.8 * block, target, special.as_deref(), block);
                }
                NetEvent::CreatureShots(shots) => skill_play.on_shots(&shots, creature_registry),
                NetEvent::Projectiles(events) => skill_play.on_projectiles(&events, creature_registry),
                NetEvent::Disconnected(reason) => lost = Some(reason),
            }
        }
        ui_state.chat.players = client.player_names();
        if let Some(reason) = lost {
            warn!("Déconnecté du serveur ({}) : retour à la partie solo.", reason);
            ui_state.multiplayer.notice = Some(format!("Déconnecté : {}", reason));
            pending_actions.push(UiAction::LeaveServer);
        } else {
            state.set_player_outlines(&client.remote_player_boxes(camera.base_radius));
            ui_state.name_tags = client.name_tags(camera, state.size.width as f32, state.size.height as f32);
        }
        terrain_edited
    }

    /// Connexion menée en tâche de fond : à son terme, la planète du serveur remplace la partie
    /// solo. Rend vrai si le terrain a changé.
    fn poll_pending_join(&mut self) -> bool {
        let Some(result) = self.pending_join.as_ref().and_then(|p| p.poll()) else { return false };
        let addr = self.pending_join.take().map(|p| p.addr).unwrap_or_default();
        let Self {
            tutorial,
            ui_state,
            solo_creatures,
            vision,
            generator,
            lod_manager,
            current_seed,
            hosted,
            camera,
            window,
            state,
            client_weather,
            dropped_items,
            block_interaction,
            net,
            ..
        } = self;
        match result {
            Ok(world) => {
                end_vision_tutorial(tutorial, ui_state, solo_creatures);
                if vision.take().is_some() {
                    *generator = generator.with_epoch(herocraft_world::Epoch::Present);
                    lod_manager.clear(*current_seed);
                }
                ui_state.set_rules(world.rules);
                let edits = Arc::new(herocraft_world::TerrainEdits::from_chunks(world.edited_chunks));
                if let Some(host) = hosted.as_ref().filter(|_| world.seed == *current_seed) {
                    // Notre propre partie : si l'on vient du menu principal, on entre sur la
                    // planète du serveur ; en partie déjà chargée, le joueur reste en place
                    if ui_state.in_main_menu {
                        switch_planet(*current_seed, false, edits, generator, lod_manager, camera, state, ui_state, client_weather);
                        dropped_items.clear();
                    } else {
                        camera.set_terrain(edits.clone());
                        lod_manager.set_terrain_edits(edits);
                    }
                    ui_state.multiplayer.status = NetStatus::Hosting { port: host.port };
                    // Le serveur tient désormais la progression : celle du solo
                    // est mise de côté jusqu'au retour
                    ui_state.player.save();
                    ui_state.player = player_stats::PlayerStats::load_or_default(None);
                    // La voie vient de la légende, que la progression n'enregistre pas
                    let legend = ui_state.legend.take();
                    ui_state.set_legend(legend);
                    window.set_title(&format!("HeroCraft — partie ouverte au réseau local (port {})", host.port));
                } else {
                    *current_seed = world.seed;
                    switch_planet(*current_seed, true, edits, generator, lod_manager, camera, state, ui_state, client_weather);
                    dropped_items.clear();
                    // De retour sur ce serveur : là où le joueur l'avait quitté
                    if let Some(spawn) = world.spawn_position {
                        camera.player_pos = spawn;
                        camera.sync_orbit_to_ground();
                    }
                    ui_state.multiplayer.status = NetStatus::Online(addr.clone());
                    window.set_title(&format!("HeroCraft — en ligne sur {}", addr));
                }
                ui_state.in_main_menu = false;
                ui_state.set_settings_open(false);
                camera.cinematic = None;
                camera.auto_rotate = false;
                state.set_menu_diorama_mode(false);
                state.spell_lights = [[0.0; 4]; 8];
                ui_state.multiplayer.notice = None;
                block_interaction.invalidate();
                let mut client = world.client;
                // Le serveur apprend la voie du héros (ses jauges en dépendent)
                if let Some(legend) = &ui_state.legend {
                    client.send_legend(legend);
                }
                camera.hero_height = hero_height(ui_state);
                *net = Some(client);
                true
            }
            Err(e) => {
                warn!("Connexion à {} impossible : {}", addr, e);
                ui_state.multiplayer.notice = Some(format!("Connexion impossible : {}", e));
                ui_state.multiplayer.status = NetStatus::Solo;
                *hosted = None;
                false
            }
        }
    }

    /// Page Multijoueur ouverte en solo : écoute des parties annoncées sur le réseau local
    fn update_lan_browser(&mut self, now: Instant) {
        let Self { ui_state, lan_browser, lan_retry_at, .. } = self;
        let browsing = (ui_state.is_settings_open || ui_state.in_main_menu)
            && ui_state.menu_page == MenuPage::Multiplayer
            && ui_state.multiplayer.status == NetStatus::Solo;
        if browsing {
            if lan_browser.is_none() && now >= *lan_retry_at {
                match LanBrowser::new() {
                    Ok(browser) => *lan_browser = Some(browser),
                    Err(e) => {
                        log::debug!("Recherche des parties du réseau local impossible : {}", e);
                        *lan_retry_at = now + std::time::Duration::from_secs(2);
                    }
                }
                ui_state.multiplayer.lan_search_ok = lan_browser.is_some();
            }
            if let Some(browser) = lan_browser.as_mut() {
                ui_state.multiplayer.lan_servers = browser
                    .poll()
                    .iter()
                    .map(|s| ui::LanEntry { name: s.name.clone(), addr: s.addr.to_string(), players: s.players })
                    .collect();
            }
        } else if lan_browser.is_some() {
            *lan_browser = None;
            ui_state.multiplayer.lan_servers.clear();
        }
    }

    /// Blocs tombés au sol : chute, ramassage par le joueur au sol (menu fermé), dessin
    fn update_dropped_items(&mut self, dt: f32) {
        let Self { camera, ui_state, dropped_items, generator, stone_events, state, game_start, .. } = self;
        if let Some(collider) = camera.collider.as_ref() {
            let h = collider.block_height();
            if !ui_state.is_settings_open {
                let on_ground = camera.target_distance <= camera.base_radius;
                let body = on_ground.then(|| camera.player_pos + camera.player_pos.normalize_or_zero() * 0.9 * h);
                // Objets jetés : ils partent de devant les yeux, dans la direction du regard
                let (up, _, _, look) = camera.look_vectors();
                let from = camera.player_pos + up * 1.5 * h + look * 0.5 * h;
                for stack in ui_state.thrown.drain(..) {
                    for _ in 0..stack.count {
                        dropped_items.throw(stack.item, from, look, h);
                    }
                }
                dropped_items.update(dt, generator, collider, body, &mut ui_state.inventory);
            }
            for event in dropped_items.take_stone_events() {
                stone_events.push(event);
            }
            if let Some(mesh) = dropped_items.take_mesh(h, game_start.elapsed().as_secs_f32()) {
                state.set_dropped_items(&mesh);
            }
        }
    }

    /// Pierres du Néant obtenues, touchées ou absorbées : le chat, la vision, le tutoriel et les
    /// cinématiques en sont avertis
    fn dispatch_stone_events(&mut self) {
        let Self { stone_events, ui_state, vision_stone, tutorial, net, camera, skill_effects, cinematics, .. } = self;
        for event in void_stones::dispatch(stone_events, &mut ui_state.chat) {
            // Une Pierre entière obtenue : la vision (`fin-de-la-vision`), puis
            // `vision_ended` la fait absorber
            if let herocraft_common::StoneEvent::Obtained { kind: herocraft_common::StoneKind::Whole, item, .. } = event {
                *vision_stone = Some(item);
            }
            // L'éclat du tutoriel ramassé : le soldat s'éveille en héros
            if let Some(assault) = tutorial.as_mut().and_then(|t| t.assault.as_mut()) {
                assault.on_stone(&event);
            }
            if tutorial.as_mut().is_some_and(|t| t.on_stone(&event)) {
                match net.as_mut() {
                    Some(client) => {
                        client.send_vision_awaken();
                        ui_state.chat.info("La force de l'éclat t'envahit : tes premières compétences s'ouvrent.");
                    }
                    None => {
                        let names = herocraft_common::vision::awaken(&mut ui_state.player.stats);
                        let stats = ui_state.player.stats.clone();
                        ui_state.skill_bar.fill_learned(&stats);
                        ui_state.chat.info(format!("La force de l'éclat t'envahit : {} s'ouvrent.", names.join(", ")));
                    }
                }
                let (_, forward, _, _) = camera.look_vectors();
                skill_effects.start(vec![skill_play::VisualCue {
                    effect: "eclatEveil".into(),
                    anchor: herocraft_common::skills::Anchor::Feet,
                    caster: None,
                    point: camera.player_pos,
                    creature: None,
                    aim: forward,
                    hold: None,
                    area_blocks: 1.0,
                    travel: None,
                    delay: 0.0,
                    projectile: None,
                    style: Default::default(),
                }]);
                cinematics.notify(&herocraft_common::cinematics::GameEvent::new(cinematic::VISION_AWAKENED).at(camera.player_pos));
            }
            if let Some(cinematic_event) = void_stones::cinematic_event(&event) {
                cinematics.notify(&cinematic_event);
            }
        }
    }

    /// Sauvegarde automatique toutes les 30 secondes (pas pendant le banc d'essai ni sur le menu principal)
    fn autosave(&mut self) {
        if self.last_autosave.elapsed().as_secs() >= 30 && self.bench.is_none() && self.skill_bench.is_none() && !self.ui_state.in_main_menu
        {
            save_terrain_edits(&self.lod_manager);
            if self.net.is_none() && self.hosted.is_none() {
                save_solo_creatures(&self.solo_creatures, &self.solo_fields, &self.solo_fires);
                save_sky_clock(self.current_seed, &self.state, &self.client_weather);
            }
            self.ui_state.inventory.save();
            self.last_autosave = Instant::now();
        }
    }

    /// Mise à jour adaptative du QuadTree LOD, et envoi de ses maillages au GPU
    fn update_lod(&mut self, dt: f32, terrain_edited: bool) {
        let section = Instant::now();
        {
            herocraft_common::prof_scope!("frame::lod_and_upload");
            if self.lod_manager.update(self.camera.lod_eye(), &self.generator, dt, None)
                || terrain_edited
                || self.state.has_pending_lod_uploads()
            {
                self.state.sync_lod_meshes(&self.lod_manager);
            }
        }
        self.probe.section("LOD et envoi au GPU", section);
    }

    /// L'interface egui de l'image : carte, recharges des compétences, cinématique. Rend ce
    /// qu'egui a dessiné et l'action d'un bouton cliqué.
    fn update_ui(&mut self) -> (egui::FullOutput, Option<UiAction>) {
        let Self { camera, ui_state, generator, skill_play, cinematics, .. } = self;
        let is_ground = camera.distance <= camera.base_radius;
        // Carte et boussole : position du joueur, demandes au fil de la carte
        ui_state.world_map.navigation =
            is_ground.then(|| world_map::Navigation { up: camera.player_pos.as_dvec3().normalize(), yaw: camera.player_yaw as f64 });
        let map_ctx = ui_state.ctx.clone();
        ui_state.world_map.pump(&map_ctx, generator, ui_state.map_open);
        let cooldown_now = Instant::now();
        for slot in 0..skill_bar::SKILL_SLOTS {
            ui_state.fusion_face = skill_play.fusion_face(&ui_state.player.stats);
            ui_state.skill_cooldowns[slot] = ui_state.skill_bar.get(slot).map_or((0.0, 0.0), |id| skill_play.cooldown(id, cooldown_now));
        }
        ui_state.cinematic = cinematics.overlay();
        ui_state.update_ui(is_ground)
    }

    /// Roue des compétences : point investi et expérience d'essai. En ligne, le serveur juge et
    /// renvoie les statistiques ; en solo, le jeu applique les mêmes règles et enregistre la
    /// progression.
    fn apply_skill_requests(&mut self) {
        let Self { ui_state, net, .. } = self;
        let skill_requests = std::mem::take(&mut ui_state.skill_requests);
        if skill_requests.experience > 0 && net.is_none() {
            let level = ui_state.player.stats.level;
            ui_state.player.stats.add_experience(skill_requests.experience);
            if ui_state.player.stats.level > level {
                info!("Niveau {} atteint : {} point(s) à investir.", ui_state.player.stats.level, ui_state.player.stats.skill_points);
            }
            ui_state.player.save();
        }
        if let Some(id) = skill_requests.learn {
            let wheel = &ui_state.skill_wheel;
            match wheel.learn(&mut ui_state.player.stats, &id) {
                Ok(rank) => {
                    info!("Compétence {id} au rang {rank}.");
                    let stats = ui_state.player.stats.clone();
                    ui_state.skill_bar.fill_learned(&stats);
                }
                Err(e) => warn!("Compétence {id} : {}.", e.message()),
            }
            match net.as_mut() {
                Some(client) => client.send_learn_skill(id),
                None => ui_state.player.save(),
            }
        }
    }

    /// Chat : message envoyé aux autres (en ligne) ou commande exécutée ici. Rend les commandes
    /// des outils de diagnostic (`/replay`, `/burst`…), exécutées ensuite.
    fn run_chat(&mut self) -> Vec<String> {
        let mut diag_lines = Vec::new();
        let Self {
            diag,
            command_file,
            ui_state,
            camera,
            generator,
            state,
            net,
            solo_creatures,
            creature_registry,
            current_seed,
            pending_actions,
            next_planet_seed,
            client_weather,
            cinematics,
            dropped_items,
            skill_bench,
            block_interaction,
            lod_manager,
            solo_fires,
            debug,
            ..
        } = self;
        // Commandes de test (`HEROCRAFT_COMMANDES=fichier`) : les lignes déposées dans
        // le fichier passent comme si elles avaient été tapées dans le chat
        if let Some(file) = command_file.as_ref()
            && let Some(text) = std::fs::read_to_string(file).ok().filter(|t| !t.trim().is_empty())
        {
            let _ = std::fs::write(file, "");
            for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
                ui_state.chat.inject(line.to_string());
            }
        }
        // Essais en cours : ce qu'ils demandent, ce qu'ils disent
        for action in debug.take_actions() {
            match action {
                crate::debug_run::DebugAction::Ignite { radius } => {
                    let geometry = herocraft_world::BlockGeometry::new(camera.base_radius as f64);
                    if let Some(feet) = geometry.block_at_point(camera.player_pos.as_dvec3()) {
                        let start = Instant::now();
                        let lit = solo_fires.ignite_area(generator, lod_manager.terrain_edits(), feet, radius);
                        debug.ignited(lit, start.elapsed());
                    }
                }
                crate::debug_run::DebugAction::Extinguish => solo_fires.clear(),
                crate::debug_run::DebugAction::BurningWall => {
                    // Quatre pas devant, face au joueur : 5 blocs de large, 4 de haut
                    let geometry = herocraft_world::BlockGeometry::new(camera.base_radius as f64);
                    let (_, forward, _, _) = camera.look_vectors();
                    let ahead = camera.player_pos + forward * 4.0 * geometry.block_height as f32;
                    if let Some(base) = geometry.block_at_point(ahead.as_dvec3()) {
                        let c = geometry.corner(base.face, base.x as f64, base.y as f64, base.z as f64);
                        let ex = (geometry.corner(base.face, base.x as f64 + 1.0, base.y as f64, base.z as f64) - c).normalize().as_vec3();
                        // Le mur court le long de l'axe du bloc le plus en travers du regard
                        let along_x = ex.dot(forward).abs() < 0.7;
                        let plank = herocraft_common::blocks().find("plank").unwrap_or(herocraft_common::BlockId::AIR);
                        let mut wall = Vec::new();
                        for j in 0..4 {
                            for i in -2..=2 {
                                let (dx, dz) = if along_x { (i, 0) } else { (0, i) };
                                wall.push(herocraft_world::BlockPos { x: base.x + dx, y: base.y + j, z: base.z + dz, ..base });
                            }
                        }
                        for &pos in &wall {
                            lod_manager.set_block(generator, pos, plank);
                        }
                        for pos in wall {
                            solo_fires.ignite(generator, lod_manager.terrain_edits(), pos, None);
                        }
                        block_interaction.invalidate();
                    }
                }
                crate::debug_run::DebugAction::ThreeFires => {
                    // Cinq pas devant : sol à gauche, mur de deux blocs au milieu, plafond à droite
                    let geometry = herocraft_world::BlockGeometry::new(camera.base_radius as f64);
                    let (_, forward, _, _) = camera.look_vectors();
                    let ahead = camera.player_pos + forward * 5.0 * geometry.block_height as f32;
                    if let Some(base) = geometry.block_at_point(ahead.as_dvec3()) {
                        use herocraft_world::BlockPos;
                        let c = geometry.corner(base.face, base.x as f64, base.y as f64, base.z as f64);
                        let ex = (geometry.corner(base.face, base.x as f64 + 1.0, base.y as f64, base.z as f64) - c).normalize().as_vec3();
                        let ez = (geometry.corner(base.face, base.x as f64, base.y as f64, base.z as f64 + 1.0) - c).normalize().as_vec3();
                        // En travers du regard (`across`), et vers le joueur (`back`)
                        let along_x = ex.dot(forward).abs() < 0.7;
                        let (across, back) = if along_x {
                            ((1, 0), (0, if ez.dot(forward) > 0.0 { -1 } else { 1 }))
                        } else {
                            ((0, 1), (if ex.dot(forward) > 0.0 { -1 } else { 1 }, 0))
                        };
                        let at = |i: i32, j: i32, k: i32| BlockPos {
                            x: base.x + across.0 * i + back.0 * k,
                            y: base.y + j,
                            z: base.z + across.1 * i + back.1 * k,
                            ..base
                        };
                        let stone = herocraft_common::blocks().find("stone").unwrap_or(herocraft_common::BlockId::AIR);
                        let air = herocraft_common::BlockId::AIR;
                        let mut blocks = Vec::new();
                        // Un sol de pierre dégagé sous les trois feux
                        for i in -6..=6 {
                            for k in -2..=2 {
                                blocks.push((at(i, -1, k), stone));
                                for j in 0..=3 {
                                    blocks.push((at(i, j, k), air));
                                }
                            }
                        }
                        for i in -1..=1 {
                            blocks.push((at(i, 0, 0), stone));
                            blocks.push((at(i, 1, 0), stone));
                        }
                        for i in 3..=5 {
                            for k in -1..=1 {
                                blocks.push((at(i, 2, k), stone));
                            }
                        }
                        let _ = lod_manager.set_blocks_later(generator, blocks);
                        let edits = lod_manager.terrain_edits();
                        // Au briquet : le bloc visé et la case d'où on le vise
                        for (target, before) in [
                            (at(-4, -1, 0), at(-4, 0, 0)),
                            (at(0, 0, 0), at(0, 0, 1)),
                            (at(0, 1, 0), at(0, 1, 1)),
                            (at(4, 2, 0), at(4, 1, 0)),
                        ] {
                            solo_fires.ignite(generator, edits, target, Some(before));
                        }
                        block_interaction.invalidate();
                    }
                }
            }
        }
        for reply in debug.take_replies() {
            ui_state.chat.info(reply);
        }
        // Captures écrites depuis l'image précédente
        for path in crate::capture::take_saved() {
            ui_state.chat.info(format!("Saved {}", path.display()));
        }
        for line in ui_state.chat.take_submitted() {
            if crate::diagnostic::is_command(&line) {
                diag_lines.push(line);
                continue;
            }
            // Enregistrée pour la séquence (F10) ; une commande peut déplacer la vue d'un coup
            diag.recorder.push(crate::diagnostic::InputEvent::Chat { line: line.clone() });
            diag.cut = true;
            // Ordres du banc d'essai des compétences (`/bench`, `/capture`, `/sheet`)
            if let Some(bench) = skill_bench.as_mut()
                && bench.take_command(&line)
            {
                continue;
            }
            // Une capture d'écran, hors du banc d'essai aussi
            if let Some(rest) = line.strip_prefix("/capture") {
                let with_ui = rest.split_whitespace().any(|a| a.eq_ignore_ascii_case("ui"));
                let name = rest
                    .split_whitespace()
                    .find(|a| !a.eq_ignore_ascii_case("ui"))
                    .map_or_else(crate::capture::timestamp_name, str::to_string);
                state.capture_requests.push(crate::capture::CaptureRequest { path: crate::capture::path_for(&name), with_ui });
                continue;
            }
            // Essais en jeu, avec les triches (`/debug`)
            if line.starts_with("/debug") && ui_state.rules.cheats {
                ui_state.chat.echo(&line);
                debug.command(&line, net.is_none());
                continue;
            }
            // Essais, avec les triches : le feu au bloc visé, ou sous les pieds du joueur
            if line.trim() == "/ignite" && ui_state.rules.cheats {
                ui_state.chat.echo(&line);
                let geometry = herocraft_world::BlockGeometry::new(camera.base_radius as f64);
                let feet = geometry.block_at_point(camera.player_pos.as_dvec3()).map(|p| herocraft_world::BlockPos { y: p.y - 1, ..p });
                let aimed = block_interaction.target().map(|hit| (hit.block, hit.before));
                if let Some((target, before)) = aimed.or(feet.map(|f| (f, None))) {
                    match net.as_mut() {
                        Some(client) => client.send_ignite(target, before),
                        None => {
                            solo_fires.ignite(generator, lod_manager.terrain_edits(), target, before);
                        }
                    }
                }
                continue;
            }
            if line.starts_with('/') {
                ui_state.chat.echo(&line);
                let result = commands::parse(&line).and_then(|command| {
                    let mut game = Game {
                        camera,
                        generator,
                        sky: state,
                        ui: ui_state,
                        net: net.as_mut(),
                        creatures: solo_creatures,
                        registry: creature_registry,
                        seed: *current_seed,
                        pending_actions,
                        next_planet_seed,
                        weather: client_weather,
                        cinematics,
                        dropped: dropped_items,
                    };
                    run_command(command, &mut game)
                });
                match result {
                    Ok(lines) => {
                        for reply in lines {
                            match reply.command {
                                Some(cmd) => ui_state.chat.link(reply.text, cmd),
                                None => ui_state.chat.info(reply.text),
                            }
                        }
                    }
                    Err(e) => ui_state.chat.error(e),
                }
            } else if let Some(client) = net.as_mut() {
                // Le serveur renvoie le message à tous, nous compris
                client.send_chat(&line);
            } else {
                let pseudo = ui_state.multiplayer.pseudo.trim().to_string();
                ui_state.chat.player(&pseudo, &line);
            }
        }
        if net.is_none() {
            ui_state.chat.players.clear();
        }
        diag_lines
    }

    /// Compétences qui se chargent, puis compétences lancées (touches de la barre, /cast)
    fn cast_skills(&mut self) {
        let Self { ui_state, skill_play, net, camera, block_interaction, generator, lod_manager, .. } = self;
        // Compétences qui se chargent : le serveur compte le temps tenu jusqu'au relâchement
        for skill in std::mem::take(&mut ui_state.skill_charges) {
            skill_play.begin_charge(Some(&skill));
            if let Some(client) = net.as_mut() {
                client.send_begin_charge(Some(&skill));
            }
        }
        // Compétences lancées : visée du regard, et du bloc visé s'il y en a un
        for skill in std::mem::take(&mut ui_state.skill_casts) {
            let (_, _, _, aim) = camera.look_vectors();
            // Un grappin vise plus loin que la main : jusqu'à sa portée
            let aimed = match skill_play::grapple_of(herocraft_common::skills::skills(), &skill)
                .filter(|g| g.to == herocraft_common::skills::GrappleTo::Block)
            {
                Some(grapple) => {
                    let rank = herocraft_common::skills::skills().rank(&ui_state.player.stats, &skill);
                    block_interaction
                        .hit_within(camera, generator, &lod_manager.terrain_edits().clone(), grapple.range.at(rank) as f64)
                        .map(|d| camera.eye_position() + aim * d)
                }
                None => block_interaction.target().map(|hit| camera.eye_position() + aim * hit.distance as f32),
            };
            let result = match net.as_mut() {
                Some(client) => skill_play.request(
                    &skill,
                    &mut ui_state.player.stats,
                    aim,
                    aimed,
                    Some(&mut |s: &str, aim, aimed| client.send_cast_skill(s, aim, aimed)),
                ),
                None => skill_play.request(&skill, &mut ui_state.player.stats, aim, aimed, None),
            };
            if let Err(reason) = result {
                ui_state.skill_notice = Some((format!("{} : {reason}", skill_name(&skill)), Instant::now()));
            }
        }
    }

    /// Tessellation egui, puis rendu WGPU (3D + egui pass)
    fn render(&mut self, mut full_output: egui::FullOutput, ui_section: Instant) {
        let Self { ui_state, state, probe, .. } = self;
        let full_output_ppp = full_output.pixels_per_point;
        let paint_jobs = {
            herocraft_common::prof_scope!("frame::egui_tessellate");
            ui_state.ctx.tessellate(full_output.shapes, full_output_ppp)
        };
        probe.section("interface", ui_section);
        let screen_descriptor =
            egui_wgpu::ScreenDescriptor { size_in_pixels: [state.size.width, state.size.height], pixels_per_point: full_output_ppp };

        match state.render(&paint_jobs, &screen_descriptor, &full_output.textures_delta) {
            Ok(_) => {}
            Err(renderer::FrameError::Lost) => state.resize(state.size),
            // Traité en fin d'image (`finish_frame`) : la partie est enregistrée et le jeu quitte
            Err(renderer::FrameError::DeviceLost) => {}
            Err(e) => log::debug!("Image sautée : {:?}", e),
        }
        // Les textures d'egui ont été appliquées par le rendu : la liste est vidée, sinon egui 0.37
        // s'arrête en debug à sa destruction (comme avant en release, une image sautée les perd)
        full_output.textures_delta.clear();
        let timings = state.render_timings;
        probe.push("rendu : attente d'une image libre", timings.acquire);
        probe.push("rendu : préparation", timings.prepare);
        probe.push("rendu : envoi au GPU", timings.submit);
        probe.push("rendu : présentation", timings.present);
    }

    /// Limiteur de framerate si V-Sync est désactivée
    fn limit_fps(&self) {
        if !self.ui_state.video_settings.vsync {
            let min_duration = match self.ui_state.video_settings.fps_limit {
                crate::ui::FpsLimitSetting::Fps60 => Some(std::time::Duration::from_millis(16)),
                crate::ui::FpsLimitSetting::Fps120 => Some(std::time::Duration::from_micros(8333)),
                crate::ui::FpsLimitSetting::Unlimited => None,
            };
            if let Some(target_dur) = min_duration {
                let frame_elapsed = self.last_frame_time.elapsed();
                if frame_elapsed < target_dur {
                    herocraft_common::prof_scope!("frame::fps_limiter_sleep");
                    std::thread::sleep(target_dur - frame_elapsed);
                }
            }
        }
    }

    /// Fin de l'image : à-coup signalé, phase du banc d'essai mesurée (et le jeu quitte à la fin
    /// du banc)
    fn finish_frame(&mut self, now: Instant, dt: f32, creature_vertices: usize, event_loop: &EventLoopTarget) {
        // À-coup : signalé dans la console avec ses étapes les plus longues, et gardé
        // quelques secondes à l'écran sous le compteur FPS
        if self.state.device_lost() && !event_loop.exiting() {
            self.gpu_lost(event_loop);
            return;
        }
        let record = self.probe.finish(now);
        self.diag_end_frame(dt, &record);
        let total_ms = record.total().as_secs_f32() * 1000.0;
        if total_ms >= benchmark::HITCH_MS {
            // Au plus un message par seconde : une machine très lente n'inonde pas la console
            if self.last_hitch_log.is_none_or(|t: Instant| t.elapsed().as_secs_f32() >= 1.0) {
                warn!("À-coup : image de {:.0} ms ({}).", total_ms, record.describe());
                self.last_hitch_log = Some(Instant::now());
            }
            self.ui_state.set_hitch(total_ms);
        }
        let fires = self.net.as_ref().map_or_else(|| self.solo_fires.len(), |client| client.fires().len());
        let facts = crate::debug_run::FrameFacts { fires, drawn: self.fire_visual.drawn(), triangles: self.fire_visual.triangles() };
        self.debug.after_frame(dt, &record, facts);
        if let Some(b) = self.bench.as_mut() {
            let shown = if self.net.is_none() { self.solo_creatures.creatures().len() } else { self.creature_views.len() };
            if b.after_frame(dt, &record, shown, creature_vertices) {
                info!("Banc d'essai terminé : rapport dans ./benchmark/.");
                write_profile_report();
                crate::shaders::save_pipeline_cache();
                event_loop.exit();
            }
        }
    }
}

/// En solo, les habitants tués et les attaques de village sont annoncés dans le chat (en ligne,
/// c'est le serveur)
pub(super) fn announce_solo_crimes(solo_creatures: &mut herocraft_world::CreatureWorld, ui_state: &mut UiState) {
    let name =
        ui_state.legend.as_ref().map(|l| l.appearance.nom.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| "Le joueur".to_string());
    for murder in solo_creatures.take_murders() {
        ui_state.chat.server(&murder.announce(&name));
    }
    for assault in solo_creatures.take_assaults() {
        ui_state.chat.server(&assault.warning());
    }
}
