//! Entrées de la fenêtre : fermeture, taille, focus, souris, molette et clavier

use super::*;

impl App {
    /// Fermeture de la fenêtre : la partie est enregistrée (hors menu principal), puis le jeu quitte
    pub(super) fn close(&mut self, event_loop: &EventLoopTarget) {
        if !self.ui_state.in_main_menu {
            self.save_before_exit();
            self.ui_state.set_inventory_open(false);
            self.ui_state.inventory.save();
            self.ui_state.player.save();
        }
        write_profile_report();
        crate::shaders::save_pipeline_cache();
        event_loop.exit();
    }

    /// Périphérique GPU perdu (pilote planté, carte réinitialisée) : plus rien ne s'affichera.
    /// Plutôt qu'une fenêtre figée, la partie est enregistrée, le joueur prévenu, et le jeu quitte
    pub(super) fn gpu_lost(&mut self, event_loop: &EventLoopTarget) {
        const MESSAGE: &str = "La carte graphique a cessé de répondre (périphérique GPU perdu).\n\n\
            La partie a été enregistrée. Relancez le jeu ; si cela se reproduit, mettez à jour le pilote \
            graphique et joignez la console (herocraft_client) au signalement.";
        log::error!("{}", MESSAGE.replace('\n', " "));
        self.close(event_loop);
        show_error_box("HeroCraft : carte graphique perdue", MESSAGE);
    }

    /// Fenêtre redimensionnée, ou passée sur un écran d'une autre densité de pixels
    pub(super) fn resize(&mut self, physical_size: PhysicalSize<u32>, scale_factor: f64) {
        self.state.resize(physical_size);
        self.ui_state.set_scale_factor(scale_factor as f32);
        self.ui_state.set_screen_size(physical_size.width as f32, physical_size.height as f32);
        self.camera.aspect = physical_size.width as f32 / physical_size.height.max(1) as f32;
    }

    pub(super) fn focus_changed(&mut self, focused: bool) {
        self.window_focused = focused;
        if !focused {
            // Alt+Tab : les relâchements de touches n'arriveront pas
            keyboard_hook::set_capture(None);
            self.camera.release_inputs();
            if let Some(vc) = &mut self.void_creator {
                vc.clear_inputs();
            }
            self.zoom_modifier_held = false;
            self.is_dragging = false;
        }
    }

    /// Clic souris : glisser pour tourner la planète en vue satellite (curseur visible).
    /// Souris capturée, les clics restent libres pour l'interaction avec les blocs.
    pub(super) fn mouse_input(&mut self, btn_state: ElementState, button: MouseButton) {
        // Changé en bête : le clic gauche et le clic droit lancent ses deux attaques
        if self.cinematics.is_playing() {
            // Cinématique : les clics ne touchent ni les blocs ni les bêtes
        } else if let Some(vc) = &mut self.void_creator {
            if btn_state == ElementState::Pressed
                && button == MouseButton::Left
                && !self.ui_state.in_main_menu
                && !self.ui_state.is_settings_open
                && !self.ui_state.chat.open
                && (self.cursor_captured || !self.ui_state.ctx.is_pointer_over_egui())
            {
                vc.handle_primary_click();
            }
            return;
        } else if let Some(attacks) = self.ui_state.beast_attacks.as_ref().filter(|_| self.cursor_captured) {
            if btn_state == ElementState::Pressed {
                match button {
                    MouseButton::Left => self.ui_state.skill_casts.push(attacks[0].clone()),
                    MouseButton::Right => self.ui_state.skill_casts.push(attacks[1].clone()),
                    _ => {}
                }
            }
        } else if self.cursor_captured {
            self.click_in_world(button, btn_state == ElementState::Pressed);
        }
        if !self.cursor_captured && matches!(button, MouseButton::Left | MouseButton::Right) {
            let ui_state = &self.ui_state;
            let is_over_ui = ui_state.in_main_menu
                || ui_state.is_settings_open
                || ui_state.chat.open
                || ui_state.ctx.is_pointer_over_egui()
                || ui_state.ctx.egui_wants_pointer_input();
            self.is_dragging = btn_state == ElementState::Pressed && !is_over_ui;
        }
    }

    /// Clic souris capturée : un habitant à qui parler, un établi à ouvrir, une bête à dépecer ou à
    /// nourrir, une Pierre du Néant à toucher, un aliment à manger, ou le bloc visé à casser ou poser
    fn click_in_world(&mut self, button: MouseButton, pressed: bool) {
        let Self {
            camera,
            block_interaction,
            creature_views,
            creature_registry,
            net,
            solo_creatures,
            solo_talks,
            ui_state,
            generator,
            lod_manager,
            audio,
            stone_events,
            dropped_items,
            solo_fields,
            solo_fires,
            state,
            ..
        } = self;
        // Pose appliquée et remaillée sur-le-champ : le bloc change dans la frame qui
        // suit le clic. Le clic gauche (casse, coup à une bête) avance à chaque frame.
        // Clic droit sur un habitant ou un voyageur : ses échanges s'ouvrent
        let villager = (pressed && button == MouseButton::Right)
            .then(|| aimed_creature(camera, block_interaction, creature_views, creature_registry))
            .flatten()
            .and_then(|id| {
                match net.as_ref() {
                    Some(client) => client.villager_card(id).cloned(),
                    None => solo_creatures.villager_card(id).cloned(),
                }
                .map(|card| (id, card))
            });
        if let Some((id, card)) = villager.as_ref().filter(|(_, card)| card.chats_only()) {
            // Rien à échanger : il répond dans le chat, que lisent les joueurs proches
            match net.as_mut() {
                Some(client) => client.send_talk_to_villager(*id),
                None => {
                    let (speaker, line) = solo_talks.say(*id, card, solo_creatures);
                    ui_state.chat.villager(&speaker, &line);
                }
            }
        } else if let Some((id, card)) = villager {
            camera.release_inputs();
            block_interaction.reset();
            ui_state.open_trade(id, card);
        } else if let Some(action) = block_interaction.on_mouse_button(button, pressed) {
            block_interaction.update_target(camera, generator, &lod_manager.terrain_edits().clone());
            // Clic droit sur un établi : il s'ouvre (accroupi, on pose contre lui)
            let station =
                block_interaction.aimed_station().filter(|_| action == block_interaction::BlockAction::Place && !camera.is_crouching());
            // Clic droit sur une bête morte, couteau ou dague en main : on la dépèce
            let knife = action == block_interaction::BlockAction::Place
                && ui_state.inventory.slot(ui_state.inventory.selected()).is_some_and(|s| s.item.can_skin());
            let corpse = if knife { aimed_corpse(camera, block_interaction, creature_views, creature_registry) } else { None };
            // Clic droit sur une bête vivante avec sa nourriture en main : elle la mange
            let fed = corpse.is_none()
                && action == block_interaction::BlockAction::Place
                && station.is_none()
                && feed_aimed_creature(
                    camera,
                    block_interaction,
                    creature_views,
                    creature_registry,
                    net.as_mut(),
                    solo_creatures,
                    ui_state,
                    audio,
                );
            // Une Pierre du Néant en main : le joueur la touche
            let stone = void_stones::held_stone(&ui_state.inventory)
                .filter(|_| action == block_interaction::BlockAction::Place && station.is_none() && !fed && corpse.is_none());
            // Sinon, un aliment en main : le joueur le mange
            let food =
                ui_state.inventory.selected_food().filter(|_| action == block_interaction::BlockAction::Place && station.is_none() && !fed);
            // Un briquet en main : chaque coup a sa chance d'allumer le bloc visé
            let lighter = ui_state.inventory.selected_item().and_then(|i| i.ignition_chance()).filter(|_| {
                action == block_interaction::BlockAction::Place && station.is_none() && !fed && corpse.is_none() && stone.is_none()
            });
            if let Some(chance) = lighter {
                audio.block_hit(audio::synth::Material::Stone, &ui_state.audio_settings);
                if let Some((target, before)) = block_interaction.target().map(|hit| (hit.block, hit.before))
                    && strike_succeeds(chance)
                {
                    match net.as_mut() {
                        Some(client) => client.send_ignite(target, before),
                        None => {
                            solo_fires.ignite(generator, lod_manager.terrain_edits(), target, before);
                        }
                    }
                }
            } else if let Some(item) = stone {
                void_stones::touch(item, stone_events);
            } else if let Some(id) = corpse {
                skin_creature(id, net.as_mut(), solo_creatures, dropped_items, camera);
                audio.block_placed(audio::synth::Material::Dirt, 0.0, &ui_state.audio_settings);
            } else if fed {
            } else if let Some(at) = station {
                camera.release_inputs();
                block_interaction.reset();
                ui_state.open_station(at);
            } else if let Some((item, satiety)) = food {
                if ui_state.player.eat(satiety) {
                    ui_state.inventory.consume_selected();
                    audio.eat(&ui_state.audio_settings);
                    if let Some(client) = net.as_mut() {
                        client.send_eat(item);
                    }
                }
            } else {
                let changes = block_interaction.apply(action, camera, generator, lod_manager, &mut ui_state.inventory);
                for &(pos, block, previous) in &changes {
                    block_sound(audio, Some(previous), block, 0.0, &ui_state.audio_settings);
                    drop_broken_block(dropped_items, camera, pos, block, previous);
                    match net.as_mut() {
                        Some(client) => client.send_block_change(pos, block),
                        None => solo_fields.observe(pos, block),
                    }
                }
                if !changes.is_empty() {
                    state.sync_lod_meshes(lod_manager);
                }
            }
        }
    }

    /// Déplacement curseur visible (survol des boutons UI et rotation de la planète)
    pub(super) fn cursor_moved(&mut self, position: PhysicalPosition<f64>) {
        if self.is_dragging
            && !self.cursor_captured
            && !self.ui_state.in_main_menu
            && !self.ui_state.is_settings_open
            && !self.ui_state.screen_open()
        {
            let dx = (position.x - self.last_mouse_pos.0) as f32;
            let dy = (position.y - self.last_mouse_pos.1) as f32;
            self.camera.orbit(dx, dy);
        }
        self.last_mouse_pos = (position.x, position.y);
    }

    /// Molette : zoom continu FPS <-> TPS <-> Orbite avec la touche de zoom (Alt) maintenue,
    /// sinon case de la barre d'objets. En vue satellite, la molette seule zoome.
    pub(super) fn mouse_wheel(&mut self, delta: MouseScrollDelta) {
        let ui_state = &mut self.ui_state;
        let wants_zoom = if self.cursor_captured {
            self.zoom_modifier_held
        } else {
            !(ui_state.in_main_menu
                || ui_state.is_settings_open
                || ui_state.screen_open()
                || ui_state.chat.open
                || ui_state.ctx.is_pointer_over_egui()
                || ui_state.ctx.egui_wants_pointer_input())
        };

        if self.cursor_captured && !self.zoom_modifier_held && ui_state.beast_attacks.is_none() {
            // Molette vers le haut : case précédente (vers la gauche)
            self.hotbar_scroll -= match delta {
                MouseScrollDelta::LineDelta(_x, y) => y,
                MouseScrollDelta::PixelDelta(pos) => pos.y as f32 / 40.0,
            };
            let steps = self.hotbar_scroll.trunc();
            if steps != 0.0 {
                ui_state.inventory.scroll(steps as i32);
                self.hotbar_scroll -= steps;
            }
        } else if wants_zoom {
            let zoom_delta = match delta {
                MouseScrollDelta::LineDelta(_x, y) => y,
                MouseScrollDelta::PixelDelta(pos) => (pos.y as f32) * 0.04,
            };
            self.camera.zoom(zoom_delta);
        }
    }

    /// Touches clavier : actions attribuées dans Échap > Commandes
    pub(super) fn keyboard_input(&mut self, key_state: ElementState, key_code: KeyCode, logical_key: &Key, repeat: bool) {
        let ui_state = &mut self.ui_state;
        let is_pressed = key_state == ElementState::Pressed;

        // Apprend le caractère de la touche selon la disposition du clavier (AZERTY…)
        if is_pressed && !self.modifiers.intersects(ModifiersState::SHIFT | ModifiersState::CONTROL | ModifiersState::ALT) {
            ui_state.controls.learn_label(key_code, logical_key);
        }

        if self.cinematics.is_playing() {
            // Cinématique : le joueur ne fait que la regarder, ou la passer
            let skip_key = matches!(key_code, KeyCode::Escape | KeyCode::Space | KeyCode::Enter | KeyCode::NumpadEnter);
            if skip_key && is_pressed && !repeat {
                self.cinematics.request_skip();
            }
        } else if is_pressed
            && !repeat
            && !ui_state.chat.open
            && let Some(bench) = self.skill_bench.as_mut()
            && bench.key(key_code, self.modifiers.contains(ModifiersState::SHIFT))
        {
            // Banc d'essai des compétences : ses touches (F5 à F8, F11, F12)
        } else if key_code == KeyCode::F12 && is_pressed && !repeat {
            // Capture d'écran (Maj : avec l'interface)
            let with_ui = self.modifiers.contains(ModifiersState::SHIFT);
            let path = crate::capture::path_for(&crate::capture::timestamp_name());
            self.state.capture_requests.push(crate::capture::CaptureRequest { path, with_ui });
        } else if key_code == KeyCode::F10 && is_pressed && !repeat && !ui_state.chat.open {
            // Les 10 dernières secondes de jeu écrites dans replays/, pour les revoir (/replay play)
            self.diag.save_requested = true;
        } else if key_code == KeyCode::F8 && is_pressed && !repeat && !ui_state.chat.open {
            // Rafale de captures : planche et GIF au rythme réel
            self.diag.burst_requested = true;
        } else if key_code == KeyCode::Escape && is_pressed && ui_state.chat.open {
            // Échap referme d'abord le chat
            ui_state.chat.close();
        } else if let Some(vc) = self.void_creator.as_mut().filter(|_| !ui_state.in_main_menu) {
            let egui_typing = ui_state.ctx.egui_wants_keyboard_input();
            if key_code == KeyCode::Escape
                && is_pressed
                && !ui_state.is_settings_open
                && (vc.is_fountain_open() || matches!(vc.phase, crate::void_creator::VoidPhase::RiftNamePrompt))
            {
                vc.handle_key(key_code, true, repeat, &ui_state.controls, egui_typing);
            } else if key_code == KeyCode::Escape && is_pressed {
                let _ = ui_state.handle_escape();
                vc.clear_inputs();
            } else if !ui_state.is_settings_open && !ui_state.chat.open {
                if is_pressed
                    && !repeat
                    && !egui_typing
                    && ui_state.controls.action_for(key_code) == Some(Action::OpenChat)
                    && !matches!(vc.phase, crate::void_creator::VoidPhase::StoneZoom { .. })
                {
                    vc.clear_inputs();
                    ui_state.chat.open();
                } else {
                    vc.handle_key(key_code, is_pressed, repeat, &ui_state.controls, egui_typing);
                }
            }
        } else if key_code == KeyCode::Escape && is_pressed {
            // Touche Échap : annule une saisie de touche, ouvre le menu de pause,
            // remonte d'un sous-menu ou referme le menu
            let new_open = ui_state.handle_escape();

            // Réinitialise les touches de déplacement pour éviter tout glissement fantôme
            self.camera.release_inputs();
            self.zoom_modifier_held = false;

            info!("Touche [Échap] : Menu de pause {} ({:?})", if new_open { "OUVERT" } else { "FERMÉ" }, ui_state.menu_page);
        } else if ui_state.rebinding.is_some() {
            // Page Commandes : la touche pressée remplace celle de l'action choisie
            if is_pressed {
                ui_state.finish_rebind(key_code);
            }
        } else if key_code == KeyCode::F9 && is_pressed {
            write_profile_report();
        } else if ui_state.in_main_menu {
            // Menu principal : seules Échap et la saisie d'une touche agissent
        } else if ui_state.creator_open() {
            // Créateur de légende : le clavier ne sert qu'à écrire le nom
        } else if ui_state.chat.open {
            // Chat ouvert : les touches vont à la saisie (egui), pas au joueur
        } else if ui_state.trade.is_some() {
            // Échanges avec un habitant : la touche de l'inventaire les referme aussi
            if is_pressed && !repeat && ui_state.controls.action_for(key_code) == Some(Action::OpenInventory) {
                ui_state.trade = None;
            }
        } else if ui_state.inventory_open {
            // Écran d'inventaire : seule sa touche le referme, sauf pendant la saisie
            // d'une recherche dans les recettes
            let typing = ui_state.ctx.egui_wants_keyboard_input();
            let action = if is_pressed && !repeat && !typing { ui_state.controls.action_for(key_code) } else { None };
            if action == Some(Action::OpenInventory) {
                ui_state.set_inventory_open(false);
            } else if action == Some(Action::DropItem)
                && ui_state.inventory.held().is_none()
                && let Some(slot) = ui_state.hovered_slot
            {
                // Jeter (Ctrl + Jeter : toute la pile) l'objet de la case sous le curseur
                let all = self.modifiers.contains(ModifiersState::CONTROL);
                ui_state.thrown.extend(ui_state.inventory.take_from_slot(slot, all));
            }
        } else if ui_state.skills_open {
            // Roue des compétences : sa touche la referme
            if is_pressed && !repeat && ui_state.controls.action_for(key_code) == Some(Action::OpenSkills) {
                ui_state.set_skills_open(false);
            }
        } else if ui_state.map_open {
            // Carte : sa touche la referme
            if is_pressed && !repeat && ui_state.controls.action_for(key_code) == Some(Action::OpenMap) {
                ui_state.set_map_open(false);
            }
        } else if !ui_state.is_settings_open {
            // En jeu normal (menu fermé) : barre d'objets (1 à 9, hors chiffres pris par une action), déplacements et
            // raccourcis selon les touches attribuées
            // Une touche attribuée à une action (compétences sur &, é, ") passe avant la case de la barre
            let Some(action) = ui_state.controls.action_for(key_code) else {
                if let Some(slot) = input::hotbar_slot_for(key_code)
                    && is_pressed
                    && ui_state.beast_attacks.is_none()
                {
                    ui_state.inventory.select(slot);
                }
                return;
            };
            game_key(
                action,
                is_pressed,
                is_pressed && !repeat,
                &mut self.camera,
                ui_state,
                &mut self.pending_actions,
                &mut self.jump_tap,
                &mut self.zoom_modifier_held,
                self.modifiers.contains(ModifiersState::CONTROL),
            );
        }
    }

    /// Mouvement brut de la souris : oriente le regard quand le curseur est capturé
    pub(super) fn mouse_motion(&mut self, delta: (f64, f64)) {
        herocraft_common::prof_scope!("boucle::mouvement_souris");
        if self.cursor_captured && !self.cinematics.is_playing() {
            let controls = &self.ui_state.controls;
            if let Some(vc) = &mut self.void_creator {
                vc.handle_mouse_motion(delta.0 as f32, delta.1 as f32, controls.mouse_sensitivity, controls.invert_y);
            } else {
                let step = input::LOOK_RADIANS_PER_COUNT * controls.mouse_sensitivity;
                let pitch_sign = if controls.invert_y { 1.0 } else { -1.0 };
                self.camera.look(delta.0 as f32 * step, delta.1 as f32 * step * pitch_sign);
                // Ce que la souris demande : les détecteurs n'attendent pas plus de rotation
                self.diag.look_input += (delta.0.abs() + delta.1.abs()) as f32 * step;
            }
        }
    }
}

/// Boîte d'erreur du système, bloquante (Windows) ; ailleurs, la console suffit
#[cfg(windows)]
fn show_error_box(title: &str, text: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MB_SETFOREGROUND, MB_TOPMOST, MessageBoxW};
    let wide = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
    let (title, text) = (wide(title), wide(text));
    // SAFETY: deux chaînes UTF-16 terminées par un zéro, vivantes pendant tout l'appel
    unsafe {
        MessageBoxW(0, text.as_ptr(), title.as_ptr(), MB_OK | MB_ICONERROR | MB_SETFOREGROUND | MB_TOPMOST);
    }
}

#[cfg(not(windows))]
fn show_error_box(_title: &str, _text: &str) {}

/// Un coup de briquet allume-t-il ? Tirage sur l'horloge : pas besoin d'un vrai générateur pour
/// une étincelle
fn strike_succeeds(chance: f32) -> bool {
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.subsec_nanos());
    let mut h = nanos.wrapping_mul(0x9e37_79b9);
    h ^= h >> 15;
    h = h.wrapping_mul(0x85eb_ca6b);
    h ^= h >> 13;
    (h as f32 / u32::MAX as f32) < chance
}
