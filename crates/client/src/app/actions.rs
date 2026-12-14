//! Actions déclenchées par les boutons de l'interface et les raccourcis du clavier (`UiAction`)

use super::*;

impl App {
    /// Applique une action des boutons egui ou du clavier
    pub(super) fn apply_action(&mut self, action: UiAction, event_loop: &EventLoopTarget) {
        match action {
            UiAction::PreviewSound => self.audio.preview(&self.ui_state.audio_settings),
            UiAction::Vision(true) if self.vision.is_none() => self.enter_vision(),
            UiAction::Vision(false) => self.leave_vision(),
            UiAction::Vision(true) => {}
            UiAction::VoidCreator(target) => {
                self.cinematics.request_skip();
                if self.vision.is_some() && self.net.is_none() && self.hosted.is_none() {
                    self.leave_vision();
                }
                if let Some(mut old_vc) = self.void_creator.take() {
                    void_creator::restore_planet_stone(
                        &mut old_vc,
                        &mut self.camera,
                        &self.generator,
                        &mut self.lod_manager,
                        &mut self.void_sites,
                        &mut self.state,
                        &mut self.client_weather,
                    );
                }
                let mut vc = void_creator::VoidCreator::new();
                if let Some(t) = target {
                    vc.jump_to_phase(Some(&t.as_arg()));
                }
                self.camera.release_inputs();
                self.camera.cinematic = None;
                self.ui_state.in_main_menu = false;
                self.state.set_menu_diorama_mode(false);
                self.state.spell_lights = [[0.0; 4]; 8];
                self.ui_state.set_inventory_open(false);
                self.ui_state.set_skills_open(false);
                self.ui_state.set_map_open(false);
                self.ui_state.trade = None;
                self.ui_state.creator = None;
                self.ui_state.chat.close();
                self.ui_state.set_settings_open(false);
                let void_world = vc.uses_void_world();
                self.void_creator = Some(vc);
                self.state.set_void_mode(void_world);
            }
            UiAction::LegendSealed => self.seal_legend(),
            UiAction::Respawn => self.respawn(),
            UiAction::ResumeGame => {
                self.ui_state.set_settings_open(false);
                info!("Bouton cliqué : Reprise de la partie.");
            }
            UiAction::QuitGame => {
                if !self.ui_state.in_main_menu {
                    self.save_before_exit();
                    self.ui_state.inventory.save();
                    self.ui_state.player.save();
                }
                info!("Bouton cliqué : Fermeture du jeu.");
                write_profile_report();
                crate::shaders::save_pipeline_cache();
                event_loop.exit();
            }
            UiAction::PlaySoloWorld => self.play_solo_world(),
            UiAction::DeleteSoloWorld => self.delete_solo_world(),
            UiAction::CreateServer if self.ui_state.multiplayer.status != NetStatus::Solo => {}
            UiAction::CreateServer => self.create_server(),
            UiAction::ReturnToMainMenu => self.return_to_main_menu(),
            UiAction::ReplayGenesis => {
                self.camera.cinematic = None;
                self.state.set_menu_diorama_mode(false);
                self.state.spell_lights = [[0.0; 4]; 8];
                self.cinematics.notify(&herocraft_common::cinematics::GameEvent::new(cinematic::LAUNCH_EVENT));
            }
            UiAction::ToggleVsync => {
                let vsync = self.ui_state.video_settings.vsync;
                self.state.set_vsync(vsync);
                info!("Paramètre V-Sync mis à jour : {}", if vsync { "ACTIVÉE" } else { "DÉSACTIVÉE" });
            }
            UiAction::ToggleFullscreen => {
                let is_fs = self.ui_state.video_settings.fullscreen;
                if is_fs {
                    self.window.set_fullscreen(Some(winit::window::Fullscreen::Borderless(None)));
                } else {
                    self.window.set_fullscreen(None);
                }
                info!("Paramètre Plein Écran mis à jour : {}", if is_fs { "ACTIVÉ" } else { "DÉSACTIVÉ" });
            }
            UiAction::SetLodDistance => {
                self.lod_manager.set_distance_preset(self.ui_state.video_settings.lod_distance);
                self.lod_manager.set_precision(self.ui_state.video_settings.lod_precision);
                info!("Paramètre Distance LOD mis à jour : {:?}", self.ui_state.video_settings.lod_distance);
            }
            UiAction::SetLodPrecision => {
                self.lod_manager.set_precision(self.ui_state.video_settings.lod_precision);
                info!("Paramètre Précision LOD mis à jour : {:?}", self.ui_state.video_settings.lod_precision);
            }
            UiAction::SetFpsLimit => {
                info!("Paramètre Limite FPS mis à jour : {:?}", self.ui_state.video_settings.fps_limit);
            }
            UiAction::GenerateNewPlanet if self.ui_state.multiplayer.status != NetStatus::Solo => {
                info!("Nouvelle planète impossible en ligne : la planète est celle du serveur.");
            }
            UiAction::OpenToLan | UiAction::JoinServer if self.ui_state.multiplayer.status != NetStatus::Solo => {}
            UiAction::OpenToLan => self.open_to_lan(),
            UiAction::JoinServer => self.join_server(),
            UiAction::LeaveServer => self.leave_server(),
            UiAction::GenerateNewPlanet => self.generate_new_planet(),
            UiAction::ToggleGroundCamera => {
                self.camera.toggle_view(&self.generator);
                info!(
                    "Bouton cliqué : Transition vers {}",
                    if self.camera.target_distance <= self.camera.base_radius {
                        "Vue Première Personne (FPS)"
                    } else {
                        "Vue Satellite (Orbite)"
                    }
                );
            }
            UiAction::ToggleAutoRotate => {
                self.camera.auto_rotate = !self.camera.auto_rotate;
                self.ui_state.set_auto_rotate(self.camera.auto_rotate);
                info!("Auto-rotation = {}", self.camera.auto_rotate);
            }
            UiAction::ResetCamera => {
                self.camera.reset();
                info!("Vue réinitialisée.");
            }
            UiAction::ToggleTectonics => {
                let filter = self.ui_state.active_filter();
                self.lod_manager.set_filter(filter);
                self.lod_manager.update(self.camera.lod_eye(), &self.generator, 0.0, None);
                self.state.sync_lod_meshes(&self.lod_manager);
                info!("Filtre de visualisation sélectionné : {:?}", filter);
            }
        }
    }

    fn find_vision_entry(&self, culture: herocraft_world::Culture) -> Option<herocraft_world::VisionEntry> {
        let geometry = herocraft_world::BlockGeometry::new(self.camera.base_radius as f64);
        if let Some(entry) = geometry
            .block_at_point(self.camera.player_pos.as_dvec3())
            .and_then(|at| self.generator.vision_entry(at.face, at.x, at.z, VISION_TEMPLE_BLOCKS, culture))
        {
            return Some(entry);
        }
        let mid = herocraft_world::FACE_BLOCKS / 2;
        herocraft_common::PlanetFace::ALL
            .into_iter()
            .find_map(|face| self.generator.vision_entry(face, mid, mid, herocraft_world::FACE_BLOCKS, culture))
    }

    /// Prépare dans le portail de la Brèche le vrai champ de bataille de la Vision (ville assiégée + soldats figés, figé à 8h).
    pub(super) fn prepare_vision_portal(&mut self) {
        // Survie et créatif : pas de vision, la Brèche ne montre que le paysage
        if self.net.is_some() || self.hosted.is_some() || !self.ui_state.rules.mode.has_visions() {
            let Self { void_creator, camera, generator, lod_manager, state, client_weather, .. } = self;
            if let Some(vc) = void_creator.as_mut() {
                void_creator::ensure_portal_vista(vc, camera, generator, lod_manager, state, client_weather);
            }
            return;
        }
        let Some(culture) = self.void_creator.as_ref().map(|vc| vc.selected_culture()) else { return };
        let Some(entry) = self.find_vision_entry(culture) else {
            let Self { void_creator, camera, generator, lod_manager, state, client_weather, .. } = self;
            if let Some(vc) = void_creator.as_mut() {
                void_creator::ensure_portal_vista(vc, camera, generator, lod_manager, state, client_weather);
            }
            return;
        };

        let geometry = herocraft_world::BlockGeometry::new(self.camera.base_radius as f64);
        let block = geometry.block_height as f32;
        let feet = geometry.corner(entry.feet.face, entry.feet.x as f64 + 0.5, entry.feet.y as f64, entry.feet.z as f64 + 0.5).as_vec3();

        if self.vision.is_none() {
            save_terrain_edits(&self.lod_manager);
            let back = self.camera.player_pos;
            switch_epoch(
                Some(entry.holder),
                feet,
                Some(back),
                &mut self.vision,
                &mut self.generator,
                &mut self.lod_manager,
                &mut self.camera,
                &mut self.state,
            );
            self.camera.teleport(feet, &self.generator);
            if self.tutorial.is_none() {
                self.tutorial = begin_vision_tutorial(
                    feet,
                    &self.camera,
                    &self.generator,
                    &mut self.lod_manager,
                    &mut self.ui_state,
                    Some((&mut self.solo_creatures, &self.creature_registry)),
                );
            }
        }

        let up = feet.normalize_or_zero();
        let (east, north) = herocraft_common::tangent_frame(up);
        let gate_yaw = self.tutorial.as_ref().and_then(|t| t.charge.as_ref()).map(|c| c.facing_gate(feet)).unwrap_or(0.0);
        self.camera.player_yaw = gate_yaw;
        let forward = (north * gate_yaw.cos() + east * gate_yaw.sin()).normalize_or(north);
        let right = forward.cross(up).normalize_or(east);

        self.client_weather.model.forced = Some(herocraft_world::WeatherKind::Clear);
        self.client_weather.sample = None;
        self.state.clear_time_freeze();
        if let Some(t_8h) = herocraft_world::sky::time_for_local_hour(self.state.simulated_time, up, 8.0) {
            self.state.simulated_time = t_8h;
            if let Some(vc) = self.void_creator.as_mut() {
                vc.frozen_sun_time = Some(t_8h);
            }
        }

        let back_dir = (feet - forward * (9.0 * block)).normalize_or(up);
        let back_r = self.camera.ground_radius_at(back_dir, &self.generator);
        let muster_r = feet.length();
        let vista_base = feet + up * (back_r - muster_r).max(0.0);

        self.camera.lod_focus = Some(feet);
        self.lod_manager.warm_ground_view(feet, &self.generator);
        for _ in 0..32 {
            self.state.sync_lod_meshes(&self.lod_manager);
            if !self.state.has_pending_lod_uploads() {
                break;
            }
        }

        if let Some(vc) = self.void_creator.as_mut() {
            vc.portal_vista = Some(void_creator::PortalVista { center: vista_base, up, forward, right, block });
        }
    }

    /// Entre dans la vision du temple le plus proche, s'il y en a un
    fn enter_vision(&mut self) {
        if !self.ui_state.rules.mode.has_visions() {
            return;
        }
        let culture = self
            .ui_state
            .legend
            .as_ref()
            .and_then(|l| herocraft_world::Culture::from_espece_id(&l.appearance.espece))
            .unwrap_or(herocraft_world::Culture::Humains);
        let entry = self.find_vision_entry(culture);
        let Self {
            camera,
            generator,
            lod_manager,
            vision,
            state,
            tutorial,
            ui_state,
            solo_creatures,
            creature_registry,
            cinematics,
            block_interaction,
            ..
        } = self;
        let geometry = herocraft_world::BlockGeometry::new(camera.base_radius as f64);
        match entry {
            Some(entry) => {
                info!(
                    "Vision du temple {:?} ({}, {}), tenu par les {}.",
                    entry.site.face,
                    entry.site.center().0,
                    entry.site.center().1,
                    entry.holder.name()
                );
                // Les blocs du présent sont enregistrés avant de les mettre de côté
                save_terrain_edits(lod_manager);
                let feet =
                    geometry.corner(entry.feet.face, entry.feet.x as f64 + 0.5, entry.feet.y as f64, entry.feet.z as f64 + 0.5).as_vec3();
                let back = camera.player_pos;
                switch_epoch(Some(entry.holder), feet, Some(back), vision, generator, lod_manager, camera, state);
                if tutorial.is_none() {
                    *tutorial =
                        begin_vision_tutorial(feet, camera, generator, lod_manager, ui_state, Some((solo_creatures, creature_registry)));
                    state.sync_lod_meshes(lod_manager);
                }
                if let Some(yaw) = tutorial.as_ref().and_then(|t| t.charge.as_ref()).map(|c| c.facing_gate(feet)) {
                    camera.player_yaw = yaw;
                }
                cinematics.notify(&herocraft_common::cinematics::GameEvent::new(cinematic::VISION_ENTERED));
                block_interaction.invalidate();
            }
            None => ui_state.chat.error("No temple nearby"),
        }
    }

    /// Fin de la vision : retour au présent, là où le joueur l'avait quitté
    fn leave_vision(&mut self) {
        let Self {
            vision,
            generator,
            lod_manager,
            camera,
            state,
            tutorial,
            ui_state,
            solo_creatures,
            skill_effects,
            block_interaction,
            ..
        } = self;
        if let Some(back) = vision.as_ref().and_then(|v| v.back) {
            switch_epoch(None, back, None, vision, generator, lod_manager, camera, state);
            // Le souvenir achevé : il revient dans un nuage de fumée violette
            if end_vision_tutorial(tutorial, ui_state, solo_creatures) {
                let feet = camera.player_pos;
                skill_effects.start(
                    ["shadowSmoke", "mistCloud"]
                        .into_iter()
                        .map(|effect| skill_play::VisualCue {
                            effect: effect.into(),
                            anchor: herocraft_common::skills::Anchor::Feet,
                            caster: None,
                            point: feet,
                            creature: None,
                            aim: glam::Vec3::ZERO,
                            hold: None,
                            area_blocks: 1.0,
                            travel: None,
                            delay: 0.0,
                            projectile: None,
                            style: Default::default(),
                        })
                        .collect(),
                );
                ui_state.chat.info("Tu reviens au présent sans souvenir de la bataille. Mais sa force est restée en toi, et un éclat du cristal brille dans ton sac.");
            }
            block_interaction.invalidate();
        }
    }

    /// Légende scellée dans le créateur : enregistrée, et apprise du serveur en ligne
    fn seal_legend(&mut self) {
        let Self { ui_state, hosted, current_seed, net, camera, .. } = self;
        let Some(legend) = ui_state.take_sealed_legend() else { return };
        let online = ui_state.multiplayer.status != NetStatus::Solo && hosted.is_none();
        let file = legend_file(*current_seed, online);
        if let Err(e) = save_legend(&file, &legend) {
            warn!("Légende non enregistrée dans {} : {}", file.display(), e);
        }
        if let Some(client) = net.as_mut() {
            client.send_legend(&legend);
        }
        info!(
            "Légende scellée : {} ({} · {}, {:.2} m).",
            legend.appearance.nom,
            legend.appearance.species().nom,
            legend.class.label(),
            legend.appearance.taille
        );
        // Le créateur reste ouvert sur « Entrer dans le monde »
        let creator = ui_state.creator.take();
        ui_state.set_legend(Some(legend));
        ui_state.creator = creator;
        camera.hero_height = hero_height(ui_state);
    }

    /// Légende achevée dans le Créateur du Néant : enregistrement, sync serveur et entrée en vision
    pub(super) fn complete_void_creator(&mut self, legend: herocraft_common::hero::Legend) {
        let online = self.ui_state.multiplayer.status != NetStatus::Solo && self.hosted.is_none();
        let file = legend_file(self.current_seed, online);
        if let Err(e) = save_legend(&file, &legend) {
            warn!("Légende non enregistrée dans {} : {}", file.display(), e);
        }
        if let Some(client) = self.net.as_mut() {
            client.send_legend(&legend);
        }
        info!(
            "Légende forgée dans le Néant : {} ({} · {}, {:.2} m).",
            legend.appearance.nom,
            legend.appearance.species().nom,
            legend.class.label(),
            legend.appearance.taille
        );
        self.ui_state.set_legend(Some(legend));
        self.camera.hero_height = hero_height(&self.ui_state);
        self.state.set_portal_active(false);
        self.state.set_void_mode(false);
        self.camera.cinematic = None;
        self.camera.lod_focus = None;
        self.client_weather.model.forced = None;
        self.client_weather.sample = None;
        self.audio.reset_player();
        if !online && !self.ui_state.in_main_menu {
            if self.vision.is_some() {
                if self.tutorial.is_none() {
                    let feet = self.camera.player_pos;
                    self.tutorial = begin_vision_tutorial(
                        feet,
                        &self.camera,
                        &self.generator,
                        &mut self.lod_manager,
                        &mut self.ui_state,
                        Some((&mut self.solo_creatures, &self.creature_registry)),
                    );
                    self.state.sync_lod_meshes(&self.lod_manager);
                }
                let feet = self.camera.player_pos;
                if let Some(yaw) = self.tutorial.as_ref().and_then(|t| t.charge.as_ref()).map(|c| c.facing_gate(feet)) {
                    self.camera.player_yaw = yaw;
                }
                self.camera.teleport(feet, &self.generator);
                self.cinematics.notify(&herocraft_common::cinematics::GameEvent::new(cinematic::VISION_ENTERED));
                self.block_interaction.invalidate();
            } else {
                self.enter_vision();
            }
        }
    }

    /// Réapparition après la mort : au point d'apparition, ou dans le souvenir au dernier point
    /// franchi
    fn respawn(&mut self) {
        let Self { ui_state, net, tutorial, camera, generator, audio, .. } = self;
        ui_state.player.respawn();
        if let Some(client) = net.as_mut() {
            client.send_respawn();
        }
        // Tombé dans le souvenir : il se relève au dernier point franchi
        let checkpoint = tutorial.as_ref().and_then(|t| t.assault.as_ref()).and_then(|a| a.checkpoint());
        match checkpoint {
            Some(dir) => {
                let dir = dir.normalize_or_zero();
                camera.player_pos = dir * camera.ground_radius_at(dir, generator);
                camera.sync_orbit_to_ground();
            }
            None => camera.spawn_on_ground(generator),
        }
        audio.reset_player();
        info!("Réapparition au point d'apparition.");
    }

    /// Ouvre la partie solo au réseau local : un serveur démarre ici sur le monde solo, et le jeu
    /// s'y connecte
    fn open_to_lan(&mut self) {
        // Le serveur reprend la sauvegarde du monde : elle est d'abord mise à jour
        self.save_solo_world();
        self.solo_seed = self.current_seed;
        let pseudo = self.ui_state.multiplayer.pseudo.trim().to_string();
        let save_dir = std::path::PathBuf::from(solo_save_dir(self.current_seed));
        match HostedServer::start(self.current_seed, save_dir, &pseudo, self.ui_state.rules) {
            Ok(host) => {
                let addr = format!("127.0.0.1:{}", host.port);
                self.ui_state.multiplayer.status = NetStatus::Connecting(addr.clone());
                self.ui_state.multiplayer.notice = None;
                self.pending_join = Some(PendingJoin::start(addr, pseudo));
                self.hosted = Some(host);
            }
            Err(e) => {
                warn!("{e:#}");
                self.ui_state.multiplayer.notice = Some(format!("{e:#}"));
            }
        }
    }

    /// Rejoint le serveur choisi sur la page Multijoueur (connexion menée en tâche de fond)
    fn join_server(&mut self) {
        if !self.ui_state.in_main_menu {
            self.save_solo_world();
            self.solo_seed = self.current_seed;
        }
        let addr = network::server_address(&self.ui_state.multiplayer.join_target);
        let pseudo = self.ui_state.multiplayer.pseudo.trim().to_string();
        info!("Connexion au serveur {} en tant que « {} »...", addr, pseudo);
        self.ui_state.multiplayer.status = NetStatus::Connecting(addr.clone());
        self.ui_state.multiplayer.notice = None;
        self.pending_join = Some(PendingJoin::start(addr, pseudo));
    }

    /// Quitte la partie en ligne (ou arrête celle ouverte ici) : retour à la partie solo
    fn leave_server(&mut self) {
        let Self {
            tutorial,
            ui_state,
            solo_creatures,
            vision,
            generator,
            lod_manager,
            current_seed,
            net,
            pending_join,
            hosted,
            state,
            solo_seed,
            camera,
            creature_registry,
            solo_fields,
            solo_fires,
            creatures_seed,
            client_weather,
            dropped_items,
            block_interaction,
            window,
            ..
        } = self;
        end_vision_tutorial(tutorial, ui_state, solo_creatures);
        if vision.take().is_some() {
            *generator = generator.with_epoch(herocraft_world::Epoch::Present);
            lod_manager.clear(*current_seed);
        }
        if let Some(mut client) = net.take() {
            client.disconnect();
        }
        *pending_join = None;
        // Le serveur ouvert ici s'arrête en enregistrant le monde solo
        let was_hosting = hosted.take().is_some();
        state.set_player_outlines(&[]);
        ui_state.name_tags.clear();
        let edits = solo_terrain(*solo_seed);
        // Le serveur ouvert ici a pu faire vivre (et tuer) les bêtes du monde
        // solo : elles sont reprises de la sauvegarde qu'il vient d'écrire
        *solo_creatures = solo_creature_world(camera.base_radius as f64, *solo_seed, creature_registry);
        *solo_fields = solo_fields_of(*solo_seed);
        *solo_fires = solo_fires_of(*solo_seed);
        *creatures_seed = *solo_seed;
        if was_hosting && *current_seed == *solo_seed {
            // Même planète : le joueur reste où il est, avec les blocs des autres
            ui_state.player = player_stats::PlayerStats::load_or_default(Some(progress_file(*solo_seed)));
            // La voie vient de la légende, que la progression n'enregistre pas
            let legend = ui_state.legend.take();
            ui_state.set_legend(legend);
            camera.set_terrain(edits.clone());
            lod_manager.set_terrain_edits(edits);
            // Le serveur a enregistré son horloge dans le monde solo
            let clock = herocraft_world::SkyClock::load(solo_save_dir(*solo_seed));
            state.simulated_time = clock.time as f32;
            client_weather.model.forced = clock.forced;
        } else {
            *current_seed = *solo_seed;
            switch_planet(*current_seed, false, edits, generator, lod_manager, camera, state, ui_state, client_weather);
            dropped_items.clear();
        }
        // Les règles redeviennent celles du monde solo (celles du serveur quitté s'en vont)
        if let Some(rules) = saves::solo_world_rules(*solo_seed) {
            ui_state.set_rules(rules);
        }
        block_interaction.invalidate();
        ui_state.multiplayer.status = NetStatus::Solo;
        window.set_title(WINDOW_TITLE);
        info!("Retour à la partie solo (planète #{}).", current_seed);
    }

    /// Nouvelle planète solo : celle demandée par `/planet <graine>`, sinon une graine au hasard
    fn generate_new_planet(&mut self) {
        end_vision_tutorial(&mut self.tutorial, &mut self.ui_state, &mut self.solo_creatures);
        self.vision = None;
        self.save_solo_world();
        self.current_seed = self.next_planet_seed.take().unwrap_or_else(herocraft_world::random_seed);
        let edits = solo_terrain(self.current_seed);
        let Self { current_seed, generator, lod_manager, camera, state, ui_state, client_weather, dropped_items, .. } = self;
        switch_planet(*current_seed, false, edits, generator, lod_manager, camera, state, ui_state, client_weather);
        dropped_items.clear();
        info!("Nouvelle planète générée ! (Graine: #{})", current_seed);
    }

    /// Charge ou crée la partie solo sélectionnée dans Single player et entre dans le monde
    fn play_solo_world(&mut self) {
        let seed = self.ui_state.singleplayer.selected_seed;
        let name = self.ui_state.singleplayer.selected_name.take();
        let new_rules = self.ui_state.singleplayer.selected_rules.take();
        let rules = saves::touch_solo_world(seed, name.as_deref(), new_rules);
        self.ui_state.set_rules(rules);
        self.enter_solo_world(seed);
        info!("Entrée dans la partie solo #{seed}.");
    }

    /// Entre dans un monde solo à partir de sa graine
    fn enter_solo_world(&mut self, seed: u64) {
        end_vision_tutorial(&mut self.tutorial, &mut self.ui_state, &mut self.solo_creatures);
        self.vision = None;
        self.current_seed = seed;
        self.solo_seed = seed;
        self.creatures_seed = seed;
        let edits = solo_terrain(seed);
        self.solo_creatures = solo_creature_world(self.camera.base_radius as f64, seed, &self.creature_registry);
        self.solo_fields = solo_fields_of(seed);
        self.solo_fires = solo_fires_of(seed);
        let Self { current_seed, generator, lod_manager, camera, state, ui_state, client_weather, dropped_items, .. } = self;
        switch_planet(*current_seed, false, edits, generator, lod_manager, camera, state, ui_state, client_weather);
        dropped_items.clear();
        self.block_interaction.invalidate();
        self.ui_state.in_main_menu = false;
        self.ui_state.set_settings_open(false);
        self.ui_state.multiplayer.status = NetStatus::Solo;
        self.ui_state.multiplayer.notice = None;
        self.camera.cinematic = None;
        self.camera.auto_rotate = false;
        self.state.set_menu_diorama_mode(false);
        self.state.spell_lights = [[0.0; 4]; 8];
        self.window.set_title(WINDOW_TITLE);
    }

    /// Supprime une sauvegarde solo demandée depuis la page Single player
    fn delete_solo_world(&mut self) {
        let Some(seed) = self.ui_state.singleplayer.delete_seed.take() else { return };
        if let Err(e) = saves::delete_solo_world(seed) {
            warn!("Suppression de la partie #{seed} impossible : {e}");
            self.ui_state.singleplayer.notice = Some(format!("Suppression impossible : {e}"));
        } else {
            self.ui_state.singleplayer.notice = None;
            info!("Partie solo #{seed} supprimée.");
        }
        self.ui_state.singleplayer.refresh();
    }

    /// Crée et démarre un serveur depuis la page Multiplayer du menu principal, puis s'y connecte
    fn create_server(&mut self) {
        let trimmed_port = self.ui_state.multiplayer.host_port.trim();
        let port = if trimmed_port.is_empty() {
            None
        } else {
            match trimmed_port.parse::<u16>().ok().filter(|&p| p > 0) {
                Some(p) => Some(p),
                None => {
                    self.ui_state.multiplayer.notice = Some("Port invalide (1–65535).".into());
                    return;
                }
            }
        };
        let pseudo = self.ui_state.multiplayer.pseudo.trim().to_string();
        let seed = saves::parse_seed_input(&self.ui_state.multiplayer.host_seed);
        let name_input = self.ui_state.multiplayer.host_name.trim();
        let server_name = if name_input.is_empty() { format!("Monde de {pseudo}") } else { name_input.to_string() };
        let rules = saves::touch_solo_world(seed, Some(&server_name), Some(self.ui_state.multiplayer.host_rules));
        self.ui_state.set_rules(rules);
        self.solo_seed = seed;
        self.current_seed = seed;
        let save_dir = std::path::PathBuf::from(solo_save_dir(seed));
        match HostedServer::start_with(seed, save_dir, &server_name, port, rules) {
            Ok(host) => {
                let addr = format!("127.0.0.1:{}", host.port);
                self.ui_state.multiplayer.status = NetStatus::Connecting(addr.clone());
                self.ui_state.multiplayer.notice = None;
                self.pending_join = Some(PendingJoin::start(addr, pseudo));
                self.hosted = Some(host);
            }
            Err(e) => {
                warn!("{e:#}");
                self.ui_state.multiplayer.notice = Some(format!("{e:#}"));
            }
        }
    }

    /// Enregistre ou quitte le serveur et revient au menu principal
    fn return_to_main_menu(&mut self) {
        let was_online = self.net.is_some() || self.hosted.is_some() || self.ui_state.multiplayer.status != NetStatus::Solo;
        if !was_online && self.vision.is_some() {
            self.leave_vision();
        }
        end_vision_tutorial(&mut self.tutorial, &mut self.ui_state, &mut self.solo_creatures);
        self.vision = None;
        if let Some(mut client) = self.net.take() {
            client.disconnect();
        }
        self.pending_join = None;
        self.hosted = None;
        if !was_online {
            self.save_solo_world();
            self.ui_state.inventory.save();
            self.ui_state.player.save();
        }
        self.state.set_player_outlines(&[]);
        self.ui_state.name_tags.clear();
        self.ui_state.set_inventory_open(false);
        self.ui_state.set_skills_open(false);
        self.ui_state.set_map_open(false);
        self.ui_state.trade = None;
        self.ui_state.creator = None;
        if let Some(mut old_vc) = self.void_creator.take() {
            void_creator::restore_planet_stone(
                &mut old_vc,
                &mut self.camera,
                &self.generator,
                &mut self.lod_manager,
                &mut self.void_sites,
                &mut self.state,
                &mut self.client_weather,
            );
        }
        self.state.set_void_mode(false);
        self.ui_state.chat.close();
        self.ui_state.set_settings_open(false);
        self.ui_state.in_main_menu = true;
        self.ui_state.menu_page = MenuPage::Main;
        self.ui_state.singleplayer.refresh();
        self.ui_state.multiplayer.status = NetStatus::Solo;
        self.ui_state.multiplayer.notice = None;
        self.camera.cinematic = None;
        self.camera.reset();
        self.camera.auto_rotate = true;
        self.state.set_menu_diorama_mode(true);
        self.window.set_title(WINDOW_TITLE);
        info!("Retour au menu principal.");
    }
}
