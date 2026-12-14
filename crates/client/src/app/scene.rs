//! Ce qui vit et se dessine dans le monde : créatures, habitants, héros, effets des compétences,
//! Pierres du Néant et tutoriel de la vision

use super::frame::announce_solo_crimes;
use super::*;

/// Arrêt sur image le plus long, en secondes
const MAX_HITSTOP: f32 = 0.15;
/// Ralenti après un gros coup : sa durée (secondes) et la vitesse du temps pendant ce temps
const SLOWMO_SECS: f32 = 0.3;
const SLOWMO_SCALE: f32 = 0.3;
/// Durée de l'image d'impact façon anime, en secondes (deux ou trois images)
const IMPACT_FRAME_SECS: f32 = 0.06;
/// Force de l'image d'impact hors des ultimes : sous 0,5, le shader serre le contraste au lieu de dessiner à l'encre
const IMPACT_FRAME_SOFT: f32 = 0.18;

/// Une bête dessinée à la place d'un héros changé en bête (formes du Druide) : identifiant de
/// dessin, espèce, pieds, cap, attaque en cours et lueur blanche (au sortir de la métamorphose)
type BeastShape = (herocraft_common::CreatureId, String, glam::Vec3, f32, bool, f32);

impl App {
    /// Créatures : celles que le serveur montre en ligne, sinon celles de la partie solo, en pause
    /// avec le menu. Dessinées d'après le modèle de leur espèce. Rend si des blocs ont changé (les
    /// plantes poussent) et le nombre de sommets dessinés.
    pub(super) fn update_creatures(&mut self, dt: f32, looked_at: Option<herocraft_common::CreatureId>) -> (bool, usize) {
        herocraft_common::prof_scope!("creatures");
        let section = Instant::now();
        // Arrêt sur image après un coup porté : créatures, gestes et effets se figent un instant
        let frozen = self.hitstop > 0.0;
        self.hitstop = (self.hitstop - dt).max(0.0);
        // Puis un ralenti : le temps reprend doucement avant de repartir
        let slow = !frozen && self.slowmo > 0.0;
        if !frozen {
            self.slowmo = (self.slowmo - dt).max(0.0);
        }
        let scale = if frozen {
            0.0
        } else if slow {
            SLOWMO_SCALE
        } else {
            1.0
        };
        if scale < 1.0 {
            self.skill_play.hold_still(dt * (1.0 - scale));
            self.skill_effects.hold_still(dt * (1.0 - scale));
        }
        let terrain_edited = self.simulate_creatures(if self.net.is_none() { dt * scale } else { dt });
        self.probe.section("créatures : simulation", section);

        let section = Instant::now();
        let block = herocraft_world::BlockGeometry::new(self.camera.base_radius as f64).block_height as f32;
        let anim_dt = if self.ui_state.is_settings_open { 0.0 } else { dt * scale };
        let mut frame = self.build_beasts(dt, anim_dt, block);
        self.push_villagers(&mut frame, anim_dt, block, looked_at);
        self.tick_skills(anim_dt);
        let hero_anchors = self.push_heroes(&mut frame, anim_dt, block);
        self.update_skill_effects(anim_dt, block, hero_anchors);
        self.update_void_sites_and_tutorial(anim_dt, block);
        self.state.update_effects(&self.effect_quads);
        self.update_fires(dt);
        self.state.set_creature_frame(&frame);
        let creature_vertices = frame.vertices.len() + frame.skinned_vertices as usize;
        self.probe.section("créatures : animation et maillage", section);
        (terrain_edited, creature_vertices)
    }

    /// Les flammes des feux proches : ceux de la partie solo, ou ceux que montre le serveur
    fn update_fires(&mut self, dt: f32) {
        let fires = match self.net.as_ref() {
            Some(client) => client.fires().to_vec(),
            None => self.solo_fires.states(),
        };
        let geometry = herocraft_world::BlockGeometry::new(self.camera.base_radius as f64);
        // Champ de vision pour ne pas envoyer les feux hors de l'écran (pas en vue satellite, où
        // la planète est aplatie par le shader)
        let view_proj =
            (self.camera.view_mode() != crate::camera::CameraViewMode::SatelliteOrbit).then(|| self.camera.build_view_projection_matrix());
        let start = Instant::now();
        self.fire_visual.update(dt, &fires, &geometry, self.camera.eye_position(), view_proj);
        self.debug.fire_visual += start.elapsed();
        self.fire_visual.add_lights(&mut self.state.spell_lights);
        self.state.update_fires(&mut self.fire_visual);
    }

    /// Les créatures de l'image : reçues du serveur en ligne ; en solo, simulées ici (plantes
    /// semées, morsures et charges, tirs, œufs). Rend vrai si des blocs ont changé.
    fn simulate_creatures(&mut self, dt: f32) -> bool {
        let Self {
            bench,
            creature_views,
            net,
            creature_registry,
            creatures_seed,
            current_seed,
            solo_creatures,
            solo_fields,
            solo_fires,
            debug,
            camera,
            ui_state,
            state,
            client_weather,
            generator,
            lod_manager,
            block_interaction,
            skill_play,
            audio,
            dropped_items,
            ..
        } = self;
        let mut terrain_edited = false;
        let creature_mode = bench.as_ref().map_or(benchmark::CreatureMode::Full, |b| b.creature_mode());
        *creature_views = match net.as_ref() {
            Some(client) => client.creature_views(creature_registry),
            None => {
                if *creatures_seed != *current_seed {
                    *solo_creatures = solo_creature_world(camera.base_radius as f64, *current_seed, creature_registry);
                    *solo_fields = solo_fields_of(*current_seed);
                    *solo_fires = solo_fires_of(*current_seed);
                    *creatures_seed = *current_seed;
                }
                if !ui_state.is_settings_open && creature_mode != benchmark::CreatureMode::Off {
                    // L'heure du ciel règle le sommeil et les apparitions
                    solo_creatures.set_sun_dir(state.sun_dir());
                    // Sous l'orage les bêtes s'abritent, l'hiver les ours hibernent
                    solo_creatures.set_climate(&client_weather.model, state.simulated_time as f64);
                    let player = herocraft_world::PlayerPresence {
                        feet: camera.player_pos,
                        crouching: camera.is_crouching(),
                        holding: ui_state.inventory.selected_item(),
                        hidden: ui_state.player.stats.is_invisible() || ui_state.player.is_dead(),
                    };
                    // Les plantes semées poussent (le serveur s'en charge en ligne)
                    for (pos, block) in solo_fields.tick_in_weather(
                        dt,
                        generator,
                        lod_manager.terrain_edits(),
                        &client_weather.model,
                        state.simulated_time as f64,
                    ) {
                        terrain_edited |= lod_manager.set_block(generator, pos, block);
                        block_interaction.invalidate();
                    }
                    // Les feux brûlent et gagnent leurs voisins ; les blocs consumés changent
                    let start = Instant::now();
                    let burnt = solo_fires.tick(
                        dt,
                        generator,
                        lod_manager.terrain_edits(),
                        Some((&client_weather.model, state.simulated_time as f64)),
                    );
                    debug.fire_sim += start.elapsed();
                    // Remaillés en tâche de fond, une fois par colonne : un grand feu en consume
                    // des dizaines par image
                    if !burnt.is_empty() {
                        for (pos, block) in lod_manager.set_blocks_later(generator, burnt) {
                            terrain_edited = true;
                            solo_fields.observe(pos, block);
                        }
                        block_interaction.invalidate();
                    }
                    // Morsures et charges des bêtes agressives
                    // Le temps figé de la vision ralentit aussi les bêtes
                    let hits =
                        solo_creatures.tick_with_presences(dt * state.time_scale(), generator, lod_manager.terrain_edits(), &[player]);
                    // Banc d'essai : les bêtes ne blessent pas le joueur
                    for hit in hits.into_iter().filter(|_| bench.is_none()) {
                        let (_, facing, _, _) = camera.look_vectors();
                        let outcome = skill_play.solo_resolve_hit(
                            solo_creatures,
                            camera.player_pos,
                            facing,
                            ui_state.inventory.protection() as f32,
                            !ui_state.player.is_dead(),
                            &hit,
                            &mut ui_state.player.stats,
                        );
                        if let Some((direction, speed)) = outcome.push {
                            camera.push(direction, speed);
                        }
                        let cause = herocraft_world::creature_attack_cause(solo_creatures, hit.species).to_string();
                        let hurt = ui_state.player.bitten(outcome.damage, Some(hit.kind), &cause);
                        // Tombé sous un effet à la mort : la nova part, il se relève
                        if ui_state.player.is_dead() {
                            skill_play.solo_last_stand(solo_creatures, camera.player_pos, &mut ui_state.player.stats);
                        }
                        show_wound(hurt, &cause, camera, ui_state, audio);
                    }
                    // Tirs des tourelles, du bastion et de la liche
                    let shots = solo_creatures.take_shots();
                    if !shots.is_empty() {
                        skill_play.on_shots(&shots, creature_registry);
                    }
                    let projectiles = solo_creatures.take_projectile_events();
                    if !projectiles.is_empty() {
                        skill_play.on_projectiles(&projectiles, creature_registry);
                    }
                    // Œufs pondus par les bêtes apprivoisées, laissés à leurs pieds
                    for (feet, item) in solo_creatures.take_laid() {
                        lay_egg(dropped_items, camera, feet, item);
                    }
                }
                match creature_mode {
                    benchmark::CreatureMode::Full | benchmark::CreatureMode::Stress => solo_creatures
                        .creatures()
                        .iter()
                        .filter(|c| !c.is_hidden())
                        .map(|c| creatures::CreatureView::new(Some(c.species), &c.state()))
                        .collect(),
                    benchmark::CreatureMode::SimulationOnly | benchmark::CreatureMode::Off => Vec::new(),
                }
            }
        };
        // Les copies (leurres, ombres d'Étherium) se dessinent à l'allure qu'elles imitent
        for view in creature_views.iter_mut().filter(|v| v.copy.is_some()) {
            *view = skill_models::drawn_as(view, creature_registry);
        }
        terrain_edited
    }

    /// Les bêtes d'après leur modèle, avec celles des héros changés en bête (formes du Druide).
    /// Rend l'image des créatures à compléter.
    fn build_beasts(&mut self, dt: f32, anim_dt: f32, block: f32) -> creatures::CreatureFrame {
        let Self {
            creature_views,
            creature_registry,
            skill_play,
            net,
            camera,
            ui_state,
            block_interaction,
            form_feet,
            creature_animator,
            creature_models,
            state,
            ..
        } = self;
        // Les habitants et les voyageurs se dessinent avec le corps des héros (`push_villagers`)
        let mut beasts: Vec<creatures::CreatureView> =
            creature_views.iter().filter(|v| !villagers::is_humanoid(v, creature_registry)).copied().collect();
        // Héros changés en bête (formes du Druide) : la bête à leur place
        skill_play.me = net.as_ref().map_or(skill_play::SOLO_PLAYER, |c| c.player_id());
        let third_person = camera.view_mode() == camera::CameraViewMode::ThirdPerson;
        // La métamorphose : la bête paraît une fois la silhouette de lumière du héros changée
        let local_morph = skill_play.morph(None);
        let local_form = local_morph.form.clone().filter(|_| ui_state.legend.is_some());
        // Changé en bête : les clics lancent ses attaques, l'inventaire se ferme
        let attacks = skill_play
            .form_skill(None)
            .and_then(|s| herocraft_common::skills().get(&s))
            .and_then(|d| <[String; 2]>::try_from(d.form_attacks.clone()).ok());
        if attacks.is_some() && ui_state.beast_attacks.is_none() {
            ui_state.set_inventory_open(false);
            block_interaction.reset();
        }
        ui_state.beast_attacks = attacks;
        let mut shapes: Vec<BeastShape> = Vec::new();
        if let Some(form) = local_form.clone().filter(|_| third_person) {
            shapes.push((
                herocraft_common::CreatureId(u64::MAX),
                form,
                camera.player_pos,
                camera.player_yaw,
                skill_play.form_attacking(None),
                local_morph.glow,
            ));
        }
        if let Some(client) = net.as_ref() {
            for (id, feet, yaw, _) in client.remote_heroes() {
                let morph = skill_play.morph(Some(id));
                if let Some(form) = morph.form {
                    let id_beast = herocraft_common::CreatureId(u64::MAX - 1 - id.0);
                    shapes.push((id_beast, form, feet, yaw, skill_play.form_attacking(Some(id)), morph.glow));
                }
            }
        }
        form_feet.retain(|id, _| shapes.iter().any(|s| s.0 == *id));
        for (id, form, feet, yaw, attacking, glow) in &shapes {
            let speed = form_feet.insert(*id, *feet).map_or(0.0, |last| last.distance(*feet) / block / dt.max(1e-3));
            let action = if *attacking {
                herocraft_common::CreatureAction::Attaque
            } else if speed > 4.0 {
                herocraft_common::CreatureAction::Course
            } else if speed > 0.3 {
                herocraft_common::CreatureAction::Marche
            } else {
                herocraft_common::CreatureAction::Repos
            };
            beasts.push(creatures::CreatureView {
                id: *id,
                species: creature_registry.find(form),
                feet: *feet,
                yaw: *yaw,
                hurt: 0.0,
                death: 0.0,
                action,
                scale: 1.0,
                mood: 0,
                summoner: None,
                copy: None,
                tint: None,
                glow: *glow,
            });
        }
        creature_animator.update(&beasts, creature_registry, creature_models, anim_dt, block);
        creatures::build_frame(
            &beasts,
            creature_registry,
            creature_models,
            creature_animator,
            block,
            if state.gpu_skinning() { creatures::Skinning::Gpu } else { creatures::Skinning::Cpu },
            Some(camera.eye_position()),
        )
    }

    /// Les habitants, les gardes et les voyageurs avec le corps des héros, et les noms à afficher
    /// au-dessus des têtes
    fn push_villagers(
        &mut self,
        frame: &mut creatures::CreatureFrame,
        anim_dt: f32,
        block: f32,
        looked_at: Option<herocraft_common::CreatureId>,
    ) {
        let Self { villager_animator, creature_views, creature_registry, state, net, solo_creatures, ui_state, camera, .. } = self;
        villager_animator.update(creature_views, creature_registry, anim_dt, block);
        state.begin_villagers();
        let card_of = |id: herocraft_common::CreatureId| match net.as_ref() {
            Some(client) => client.villager_card(id).cloned(),
            None => solo_creatures.villager_card(id).cloned(),
        };
        // Un leurre copie le héros de son lanceur, le nôtre ou celui d'un autre joueur
        let me = net.as_ref().map_or(skill_play::SOLO_PLAYER, |c| c.player_id());
        let my_look = ui_state.legend.as_ref().map(|l| l.appearance.clone());
        let hero_of = |id: herocraft_common::PlayerId| {
            if id == me { my_look.clone() } else { net.as_ref().and_then(|c| c.remote_appearance(id)).cloned() }
        };
        villagers::push_villagers(
            frame,
            creature_views,
            creature_registry,
            card_of,
            &hero_of,
            villager_animator,
            |source, figure| {
                let slot = state.villager_texture(source);
                let handle = figure.and_then(|(key, fig)| state.villager_gpu_mesh(key, fig));
                (slot, handle)
            },
            block,
        );
        let mut tags = net.as_ref().map(|c| c.name_tags(camera, state.size.width as f32, state.size.height as f32)).unwrap_or_default();
        tags.extend(villagers::name_tags(creature_views, card_of, looked_at, camera, state.size.width as f32, state.size.height as f32));
        ui_state.name_tags = tags;
        // Les échanges se ferment quand l'habitant s'éloigne (ou disparaît)
        if let Some(trade) = ui_state.trade.as_ref() {
            let near = villagers::feet_of(creature_views, trade.creature_id).is_some_and(|f| f.distance(camera.player_pos) < 8.0 * block);
            if !near {
                ui_state.trade = None;
            }
        }
    }

    /// Compétences : en solo les règles tournent ici, sur nos créatures
    fn tick_skills(&mut self, anim_dt: f32) {
        let Self {
            net,
            ui_state,
            solo_creatures,
            camera,
            skill_effects,
            skill_play,
            hitstop,
            screen_flash,
            shockwave,
            slowmo,
            impact_frame,
            aberration,
            audio,
            ultimate_cam,
            ..
        } = self;
        let solo_skills =
            (net.is_none() && !ui_state.is_settings_open).then_some((&mut *solo_creatures, camera.player_pos, &mut ui_state.player.stats));
        skill_effects.start(skill_play.tick(anim_dt, solo_skills));
        for sound in skill_play.take_sounds() {
            match sound {
                crate::skill_play::SkillSound::Swing(weight) => audio.skill_swing(weight, &ui_state.audio_settings),
                crate::skill_play::SkillSound::Charge => audio.skill_charge(&ui_state.audio_settings),
            }
        }
        // Le poids de nos coups : arrêt sur image, secousse de la vue
        if let Some((feel, at)) = skill_play.take_feel() {
            // Les gros coups déforment l'air : une onde part de leur centre
            let wave = ((feel.shake.unwrap_or(0.0) - 0.25) / 0.4).clamp(0.0, 1.0).max(feel.flash.unwrap_or(0.0) * 3.0).min(1.0);
            if wave > 0.0 {
                *shockwave = Some((at, 0.0, wave));
            }
            *hitstop = hitstop.max(feel.hitstop.unwrap_or(0.0).clamp(0.0, MAX_HITSTOP));
            // Le coup s'entend : un claquement, et un grondement pour les plus lourds
            audio.skill_impact(wave.max(feel.shake.unwrap_or(0.0)), &ui_state.audio_settings);
            // Un gros coup : ralenti, coup de zoom, couleurs séparées ; le plus gros, une image d'impact
            if wave >= 0.5 {
                *slowmo = slowmo.max(SLOWMO_SECS);
                camera.fov_punch(wave);
                *aberration = aberration.max(wave);
            }
            // Image d'impact : pleine pour une ultime, en plan large (le gros plan est coupé net,
            // façon anime) ; à demi pour les autres coups, sinon l'écran tourne au négatif
            if feel.flash.unwrap_or(0.0) >= 0.1 {
                let ultimate = ultimate_cam.is_some() || skill_play.ultimate_amount(std::time::Instant::now()) > 0.0;
                if ultimate {
                    *ultimate_cam = None;
                }
                let strength = if ultimate { 1.0 } else { IMPACT_FRAME_SOFT };
                *impact_frame = (impact_frame.0.max(IMPACT_FRAME_SECS), impact_frame.1.max(strength));
            }
            camera.impact_shake(feel.shake.unwrap_or(0.0));
            *screen_flash = screen_flash.max(feel.flash.unwrap_or(0.0).clamp(0.0, 1.0));
        }
        for id in skill_play.take_ended_projectiles() {
            skill_effects.end_projectile(id);
        }
        if skill_play.take_solo_death() {
            ui_state.player.bled_out();
        }
        if net.is_none() {
            announce_solo_crimes(solo_creatures, ui_state);
        }
    }

    /// Le héros vu de dehors à la troisième personne (s'il n'a pas pris de forme de bête), les
    /// héros des autres joueurs, et à la première personne les bras le temps d'un geste. Rend les
    /// points du héros où s'accrochent les effets.
    fn push_heroes(&mut self, frame: &mut creatures::CreatureFrame, anim_dt: f32, block: f32) -> hero_model::HeroAnchors {
        let Self {
            hero_gait,
            head_turn,
            first_person_sway,
            camera,
            ui_state,
            state,
            hero_figure,
            skill_play,
            net,
            remote_gaits,
            villager_animator,
            creature_models,
            creature_registry,
            ..
        } = self;
        // La silhouette de lumière d'un héros qui se change en bête (ou qui en revient)
        let silhouette = |frame: &mut creatures::CreatureFrame,
                          form: &str,
                          s: f32,
                          cfg: &herocraft_common::hero::Appearance,
                          figure: &hero_model::Figure,
                          pose: &hero_model::FigurePose,
                          feet: glam::Vec3,
                          yaw: f32| {
            let hero = morph_shape::hero_boxes(cfg, figure, pose);
            let beast = creature_models.bone_boxes(creature_registry, creature_registry.find(form));
            morph_shape::push(frame, &morph_shape::Morph::new(&hero, &beast, 1.0), s, feet, yaw, block);
        };
        // Le héros, vu de dehors à la troisième personne, avec le geste de sa compétence
        hero_gait.update(camera.player_pos, anim_dt, block);
        let mut hero_anchors = hero_model::HeroAnchors::standing(camera.player_pos, camera.player_yaw, block);
        if self.void_creator.is_some() {
            return hero_anchors;
        }
        let local_morph = skill_play.morph(None);
        // Hors de la troisième personne, le corps repartira dans l'axe du regard
        if camera.view_mode() != camera::CameraViewMode::ThirdPerson {
            *head_turn = hero_model::HeadTurn::default();
        }
        if let Some(legend) = ui_state
            .legend
            .as_ref()
            .filter(|_| camera.view_mode() == camera::CameraViewMode::ThirdPerson && (local_morph.hero || local_morph.shape.is_some()))
        {
            state.set_hero_sheet(&legend.appearance);
            // L'armure portée et l'objet tenu, le bras qui le tient levé vers l'avant ; le corps
            // plaque sous l'armure ses cheveux et sa barbe
            let held = ui_state.inventory.slot(ui_state.inventory.selected()).map(|s| s.item);
            let outfit = crate::equipment_models::Outfit::new(ui_state.inventory.worn(), held);
            let cover = outfit.cover();
            let figure = hero_figure.get_covered(&legend.appearance, cover);
            let mut pose = skill_play.hero_pose(hero_gait.swing(), figure.units_per_block(&legend.appearance));
            pose.glow = local_morph.glow;
            outfit.raise_holding_arm(&mut pose);
            skill_play.layer_swing(&mut pose, crate::equipment_models::HOLD_RAISE, figure.units_per_block(&legend.appearance));
            // La tête suit le regard ; le corps ne tourne que si elle va trop loin, en marchant ou
            // pendant un geste
            let body_yaw = head_turn.update(camera.player_yaw, hero_gait.walk(), skill_play.local_play().is_some(), anim_dt);
            hero_model::HeadTurn::turn_head(&mut pose, camera.player_yaw, body_yaw);
            if let Some((form, s)) = &local_morph.shape {
                silhouette(frame, form, *s, &legend.appearance, figure, &pose, camera.player_pos, body_yaw);
            } else {
                let key = cover.key(&legend.appearance);
                if let Some(handle) = state.villager_gpu_mesh(&key, figure) {
                    hero_model::push_figure_skinned(
                        frame,
                        &legend.appearance,
                        figure,
                        &handle,
                        camera.player_pos,
                        body_yaw,
                        &pose,
                        hero_model::HERO_TEXTURE,
                        block,
                    );
                } else {
                    hero_model::push_hero_posed(frame, &legend.appearance, figure, camera.player_pos, body_yaw, &pose, block);
                }
                let place = hero_model::world_placement(&legend.appearance, figure, camera.player_pos, body_yaw, &pose, block);
                crate::equipment_models::push_outfit(
                    frame,
                    &legend.appearance,
                    figure,
                    &pose,
                    &outfit,
                    crate::equipment_models::Shown::All,
                    &place,
                );
                // Transformations partielles du Druide : patte, fourrure, pattes de cerf, plumes
                for graft in skill_play.hero_grafts().into_iter().filter_map(|g| skill_models::graft(&g)) {
                    let slot = state.villager_texture(creature_render::SheetSource::Fixed(&graft.id, &graft.texture));
                    skill_models::push_graft(
                        frame,
                        &graft.model,
                        &legend.appearance,
                        figure,
                        camera.player_pos,
                        body_yaw,
                        &pose,
                        slot,
                        block,
                    );
                }
            }
            hero_anchors = hero_model::HeroAnchors::posed(&legend.appearance, figure, camera.player_pos, body_yaw, &pose, block);
        }
        // À la première personne : le corps sans la tête, avec son armure, en retrait de l'œil,
        // penché quand on s'accroupit ; ses bras se cachent quand ceux du geste ou de l'objet tenu
        // sont devant l'œil
        if let Some(legend) = ui_state.legend.as_ref().filter(|_| {
            camera.view_mode() == camera::CameraViewMode::FirstPerson && !camera.is_dead && local_morph.hero && local_morph.shape.is_none()
        }) {
            state.set_hero_sheet(&legend.appearance);
            // L'armure portée ; l'objet tenu et les bras levés passent par les bras devant l'œil
            let held = ui_state.inventory.slot(ui_state.inventory.selected()).map(|s| s.item);
            let outfit = crate::equipment_models::Outfit::new(ui_state.inventory.worn(), held);
            let cover = outfit.cover();
            let figure = hero_figure.get_covered(&legend.appearance, cover);
            let mut pose = hero_model::FigurePose { swing: hero_gait.swing(), ..hero_model::FigurePose::default() };
            first_person_body::crouch(figure, &mut pose, camera.crouch_blend());
            let handle = state.villager_gpu_mesh(&cover.key(&legend.appearance), figure);
            let arms = skill_play.local_play().is_none() && outfit.held.is_none();
            first_person_body::push_body(
                frame,
                &legend.appearance,
                figure,
                handle.as_ref(),
                camera.player_pos,
                camera.player_yaw,
                &pose,
                &outfit,
                arms,
                block,
            );
        }
        // Les héros des autres joueurs, avec le geste de leur compétence et leurs greffes
        if let Some(client) = net.as_ref() {
            let heroes = client.remote_heroes();
            remote_gaits.retain(|id, _| heroes.iter().any(|h| h.0 == *id));
            for (id, feet, yaw, appearance) in heroes {
                let morph = skill_play.morph(Some(id));
                if !morph.hero && morph.shape.is_none() {
                    continue;
                }
                let gait = remote_gaits.entry(id).or_default();
                gait.update(feet, anim_dt, block);
                let key = appearance.sheet_key();
                let figure = villager_animator.hero_figure(appearance);
                let mut pose = skill_play.pose_of(Some(id), gait.swing(), figure.units_per_block(appearance));
                pose.glow = morph.glow;
                if let Some((form, s)) = &morph.shape {
                    silhouette(frame, form, *s, appearance, figure, &pose, feet, yaw);
                    continue;
                }
                let slot = state.villager_texture(creature_render::SheetSource::Painted(appearance));
                if let Some(handle) = state.villager_gpu_mesh(&key, figure) {
                    hero_model::push_figure_skinned(frame, appearance, figure, &handle, feet, yaw, &pose, slot, block);
                } else {
                    hero_model::push_figure(frame, appearance, figure, feet, yaw, &pose, slot, block);
                }
                for graft in skill_play.grafts_of(Some(id)).into_iter().filter_map(|g| skill_models::graft(&g)) {
                    let slot = state.villager_texture(creature_render::SheetSource::Fixed(&graft.id, &graft.texture));
                    skill_models::push_graft(frame, &graft.model, appearance, figure, feet, yaw, &pose, slot, block);
                }
            }
        }
        // À la première personne, le temps d'un geste : les bras et l'arme devant l'œil
        if let Some(legend) = ui_state
            .legend
            .as_ref()
            .filter(|_| camera.view_mode() == camera::CameraViewMode::FirstPerson && skill_play.local_play().is_some())
        {
            state.set_hero_sheet(&legend.appearance);
            let figure =
                hero_figure.get_covered(&legend.appearance, crate::equipment_models::Outfit::new(ui_state.inventory.worn(), None).cover());
            let pose = skill_play.hero_pose(0.0, figure.units_per_block(&legend.appearance));
            let held = ui_state.inventory.slot(ui_state.inventory.selected()).map(|s| s.item);
            let sway = first_person_sway.sway(hero_gait.phase(), hero_gait.walk(), block);
            // L'objet tenu montre son modèle ; un objet qui n'en a pas (pas un bloc) fait une arme
            // simple couleur d'acier
            let outfit = crate::equipment_models::Outfit::new(ui_state.inventory.worn(), held);
            let weapon = held.filter(|item| item.block().is_none() && outfit.held.is_none()).map(|_| [0.72, 0.74, 0.78, 1.0]);
            let (_, _, _, look) = camera.look_vectors();
            let (right, left) = hero_model::push_first_person_arms(
                frame,
                &legend.appearance,
                figure,
                sway.shift_eye(camera.eye_position(), look),
                look,
                &pose,
                weapon,
                Some(&outfit),
                block,
            );
            hero_anchors.right_hand = right;
            hero_anchors.left_hand = left;
        } else if let Some(legend) = ui_state.legend.as_ref().filter(|_| camera.view_mode() == camera::CameraViewMode::FirstPerson) {
            // À la première personne, hors des gestes de compétence : l'objet tenu, bras levé, en bas
            // à droite, et son geste (coup, minage, parade) ; à mains nues, le bras ne paraît que le
            // temps d'un coup
            let held = ui_state.inventory.slot(ui_state.inventory.selected()).map(|s| s.item);
            let outfit = crate::equipment_models::Outfit::new(ui_state.inventory.worn(), held);
            let figure =
                hero_figure.get_covered(&legend.appearance, crate::equipment_models::Outfit::new(ui_state.inventory.worn(), None).cover());
            // Le balancement des pas et le recul du dernier coup
            let sway = first_person_sway.sway(hero_gait.phase(), hero_gait.walk(), block);
            let mut pose = hero_model::FigurePose::default();
            pose.raise_right_arm(crate::equipment_models::FIRST_PERSON_RAISE + sway.tilt);
            let swinging =
                skill_play.layer_swing(&mut pose, crate::equipment_models::FIRST_PERSON_RAISE, figure.units_per_block(&legend.appearance));
            if outfit.held.is_some() || swinging {
                state.set_hero_sheet(&legend.appearance);
                let (_, _, _, look) = camera.look_vectors();
                hero_model::push_first_person_arms(
                    frame,
                    &legend.appearance,
                    figure,
                    sway.shift_eye(camera.eye_position(), look),
                    look,
                    &pose,
                    None,
                    Some(&outfit),
                    block,
                );
            }
        }
        hero_anchors
    }

    /// Les effets des compétences, accrochés au héros, aux joueurs et aux créatures
    fn update_skill_effects(&mut self, anim_dt: f32, block: f32, hero_anchors: hero_model::HeroAnchors) {
        let Self { effect_quads, skill_effects, camera, net, creature_views, skill_play, state, .. } = self;
        effect_quads.clear();
        if !skill_effects.is_empty() {
            let up = camera.player_pos.normalize_or_zero();
            let (east, north) = herocraft_common::tangent_frame(up);
            let hero_forward = north * camera.player_yaw.cos() + east * camera.player_yaw.sin();
            let players = |id: herocraft_common::PlayerId| net.as_ref().and_then(|c| c.remote_player_feet(id)).map(|f| (f, 0.0));
            let views = &*creature_views;
            let creature_feet = |id: herocraft_common::CreatureId| views.iter().find(|v| v.id == id).map(|v| v.feet);
            let shots = &*skill_play;
            let projectile_at = |id: herocraft_common::ProjectileId| shots.projectile_at(id);
            let world = effects::AnchorWorld {
                hero: hero_anchors,
                hero_forward,
                players: &players,
                creatures: &creature_feet,
                projectiles: &projectile_at,
                eye: camera.eye_position(),
                block,
            };
            skill_effects.update(anim_dt, &world, effect_quads);
        }
        // Les sorts éclairent le relief et les créatures autour d'eux
        state.spell_lights = if skill_effects.is_empty() { [[0.0; 4]; 8] } else { skill_effects.light_uniform(camera.eye_position()) };
    }

    /// Pierres du Néant posées près du joueur, puis le tutoriel de la vision : ses étapes, sa
    /// consigne, le murmure et la lueur de l'éclat, la charge et l'assaut
    fn update_void_sites_and_tutorial(&mut self, anim_dt: f32, block: f32) {
        let Self {
            camera,
            void_sites,
            lod_manager,
            game_start,
            effect_quads,
            ui_state,
            tutorial,
            cinematics,
            state,
            generator,
            block_interaction,
            audio,
            solo_creatures,
            skill_effects,
            ..
        } = self;
        let geometry = herocraft_world::BlockGeometry::new(camera.base_radius as f64);
        void_sites.update(anim_dt, lod_manager.terrain_edits(), &geometry, camera.player_pos);
        void_sites.push_quads(game_start.elapsed().as_secs_f32(), camera.eye_position(), block, effect_quads);
        // Avant la traversée du portail du Néant, le tutoriel et le gel du temps restent en attente
        if self.void_creator.is_some() {
            if let Some(t) = tutorial.as_ref() {
                t.push_quads(camera.eye_position(), block, effect_quads);
            }
            return;
        }
        // Le tutoriel de la vision : ses étapes, sa consigne, le murmure et la lueur de l'éclat
        ui_state.vision_hint = None;
        match tutorial.as_mut() {
            Some(t) => {
                let outcome = t.update(
                    anim_dt,
                    camera.player_pos,
                    block,
                    cinematics.is_playing(),
                    state.time_frozen,
                    &ui_state.inventory,
                    generator,
                    lod_manager.terrain_edits(),
                );
                if outcome.freeze {
                    state.time_frozen = true;
                }
                let aiming_rock = block_interaction.target().is_some_and(|h| Some(h.block) == t.shard_rock().map(|(p, _)| p));
                if !cinematics.is_playing() {
                    ui_state.vision_hint = t.hint(&ui_state.controls, aiming_rock);
                }
                audio.set_whisper(t.whisper(), &ui_state.audio_settings);
                t.push_quads(camera.eye_position(), block, effect_quads);
                // La charge : au cri du capitaine (le temps reparti après l'éveil)
                let awakened = t.step() == vision_tutorial::Step::Awakened && !state.time_frozen;
                let soldiers = t.soldiers().to_vec();
                let mut charge_events = Vec::new();
                if let Some(charge) = t.charge.as_mut() {
                    if awakened {
                        charge.start(&soldiers, &mut charge_events);
                    }
                    charge.update(anim_dt, camera.player_pos, &mut charge_events);
                    charge.tick_hint(anim_dt);
                }
                apply_charge_events(
                    charge_events,
                    camera,
                    generator,
                    lod_manager,
                    state,
                    solo_creatures,
                    skill_effects,
                    audio,
                    &ui_state.audio_settings,
                    cinematics,
                );
                // Passé la herse : les rues, les trois places, le héraut, la Pierre
                let sealed = t.charge.as_ref().is_some_and(|c| c.phase() == vision_charge::Phase::Sealed);
                if let Some(assault) = t.assault.as_mut().filter(|_| sealed) {
                    let mut assault_events = Vec::new();
                    if assault.phase() == vision_assault::Phase::Waiting {
                        let allies: Vec<herocraft_common::CreatureId> =
                            solo_creatures.creatures().iter().filter(|c| c.is_alive() && soldiers.contains(&c.id)).map(|c| c.id).collect();
                        assault.start(&allies);
                    }
                    let ground = |dir: glam::Vec3| dir * camera.ground_radius_at(dir, generator);
                    assault.update(anim_dt, camera.player_pos, solo_creatures, &ground, &mut assault_events);
                    if ui_state.vision_hint.is_none() && !cinematics.is_playing() {
                        ui_state.vision_hint = assault.hint(solo_creatures);
                    }
                    // Le cristal appelle : le murmure revient, de plus en plus fort près de l'autel
                    if let Some(stone) = assault.calling() {
                        let near = 1.0 - (camera.player_pos.distance(stone) / block / 60.0).clamp(0.0, 1.0);
                        audio.set_whisper(0.25 + 0.75 * near, &ui_state.audio_settings);
                    }
                    apply_assault_events(
                        assault_events,
                        camera,
                        generator,
                        lod_manager,
                        state,
                        skill_effects,
                        audio,
                        &ui_state.audio_settings,
                        cinematics,
                    );
                }
            }
            None => audio.set_whisper(0.0, &ui_state.audio_settings),
        }
    }
}
