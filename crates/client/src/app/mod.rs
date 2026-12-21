//! L'application du client : tout l'état du jeu d'une partie, et la réponse aux événements de la
//! fenêtre.
//!
//! - `mod.rs` : l'état (`App`), sa mise en place au lancement et l'aiguillage des événements ;
//! - `window_input` : souris, molette, clavier et fermeture de la fenêtre ;
//! - `frame` : l'image, étape par étape (horloge, caméra, météo, visée, réseau, interface, rendu) ;
//! - `scene` : les créatures, les héros, les effets des compétences et le tutoriel de la vision ;
//! - `actions` : les actions des boutons de l'interface et des raccourcis (`UiAction`) ;
//! - `bench` : le banc d'essai des compétences (`skill_bench`) branché sur la partie ;
//! - `diagnose` : l'enregistreur, le lecteur, les rafales et les détecteurs (`diagnostic`).
//!
//! Les fonctions d'aide de `main.rs` (sauvegardes, changements de planète ou d'époque, combats,
//! commandes du chat) restent à la racine de la crate, partagées par ces modules.

mod actions;
mod bench;
mod diagnose;
mod frame;
mod scene;
mod window_input;

use super::*;
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
use winit::event_loop::EventLoop;
use winit::keyboard::Key;

/// Tout l'état du jeu tenu par la boucle d'événements
pub(crate) struct App {
    window: Arc<Window>,
    /// Graine de la planète affichée (en ligne, celle du serveur)
    current_seed: u64,
    generator: herocraft_world::PlanetWorldGenerator,
    camera: OrbitCamera,
    lod_manager: PlanetLodManager,
    ui_state: UiState,
    /// Son : bruitages du joueur et des blocs, ambiance (muet sans carte son)
    audio: audio::Audio,
    /// Le ciel au-dessus du joueur (grotte ou plein air) n'est relu que de temps en temps
    sky_check_in: f32,
    sky_covered: bool,

    // Partie en ligne : connexion en cours, connexion établie, partie ouverte au réseau local par
    // ce jeu, recherche des parties du réseau local (page Multijoueur ouverte)
    pending_join: Option<PendingJoin>,
    net: Option<NetClient>,
    /// Vision de temple en cours : les blocs modifiés du présent, mis de côté, et en solo l'endroit
    /// où le joueur revient
    vision: Option<PresentWorld>,
    hosted: Option<HostedServer>,
    lan_browser: Option<LanBrowser>,
    lan_retry_at: Instant,
    /// Planète de la partie solo, retrouvée en quittant une partie en ligne
    solo_seed: u64,

    /// Espèces des créatures, décrites dans assets/creatures/
    creature_registry: Arc<herocraft_common::CreatureRegistry>,
    /// Créatures de la partie solo, simulées ici (en ligne, c'est le serveur qui les fait vivre).
    /// La population de chaque zone est tirée une fois pour toutes et gardée dans la sauvegarde du
    /// monde.
    solo_creatures: herocraft_world::CreatureWorld,
    /// Plantes semées de la partie solo, qui poussent ici (en ligne, sur le serveur)
    solo_fields: herocraft_world::Fields,
    /// Feux de la partie solo (en ligne, le serveur s'en charge)
    solo_fires: herocraft_world::Fires,
    /// Flammes des feux : variantes simulées et copies à dessiner
    fire_visual: crate::fire_render::FireVisual,
    /// Essais en jeu (`/debug`)
    debug: crate::debug_run::DebugRun,
    /// Enregistreur des entrées, lecteur, rafales et détecteurs (F10, F8, `/replay`, `/detect`)
    diag: crate::diagnostic::Diagnostics,
    /// Graine demandée par `/planet <graine>` pour la prochaine planète
    next_planet_seed: Option<u64>,
    /// Planète où vivent `solo_creatures` et `solo_fields`
    creatures_seed: u64,
    creature_animator: creatures::CreatureAnimator,
    villager_animator: villagers::VillagerAnimator,
    hero_gait: hero_model::HeroGait,
    /// À la troisième personne, la tête tourne avant le corps
    head_turn: hero_model::HeadTurn,
    /// Balancement et recul de l'objet tenu à la première personne
    first_person_sway: first_person_sway::FirstPersonSway,
    /// Démarche des héros des autres joueurs
    remote_gaits: std::collections::HashMap<herocraft_common::PlayerId, hero_model::HeroGait>,
    /// Pieds des héros changés en bête (formes du Druide) à l'image d'avant, pour leur allure
    form_feet: std::collections::HashMap<herocraft_common::CreatureId, glam::Vec3>,
    hero_figure: hero_model::FigureCache,
    /// Compétences : lancements, recharges, gestes du héros et frappes à montrer
    skill_play: skill_play::SkillPlay,
    skill_effects: effects::Effects,
    /// Cinématiques (assets/cinematics/) : déclenchées par les événements du jeu, ou par /cinematic
    cinematics: cinematic::Cinematics,
    launch_announced: bool,
    effect_quads: Vec<effects::EffectQuad>,
    creature_models: creatures::CreatureModels,
    /// Créatures dessinées à la dernière image, que le réticule peut viser
    creature_views: Vec<creatures::CreatureView>,
    /// Humanoïde visé quand le clic gauche a été enfoncé : seul lui se frappe tant que le clic est tenu
    strike_lock: Option<herocraft_common::CreatureId>,
    /// En solo, combien de fois on a parlé à chaque habitant (il enchaîne ses répliques)
    solo_talks: herocraft_world::VillagerTalks,

    /// Moteur WGPU
    state: State,
    /// Chronométrage des étapes de chaque image (à-coups, banc d'essai)
    probe: benchmark::FrameProbe,
    last_hitch_log: Option<Instant>,
    /// Banc d'essai (`--benchmark`) : le jeu joue seul une suite de phases et mesure chacune
    bench: Option<benchmark::Benchmark>,
    /// Banc d'essai des compétences (`--banc-competences`) : une compétence rejouée en boucle
    skill_bench: Option<skill_bench::SkillBench>,
    /// Arrêt sur image en cours après un coup porté, en secondes restantes
    hitstop: f32,
    /// Onde qui déforme l'air après un gros coup : son centre, son âge (secondes) et sa force
    shockwave: Option<(glam::Vec3, f32, f32)>,
    /// Mini-cinématique de l'ultime en cours : son âge, en secondes
    ultimate_cam: Option<f32>,
    /// Ralenti après un gros coup : secondes qui restent
    slowmo: f32,
    /// Image d'impact façon anime : secondes qui restent
    /// Image d'impact : secondes restantes, et sa force (pleine pour une ultime)
    impact_frame: (f32, f32),
    /// Couleurs séparées et flou radial d'un gros coup (0 à 1)
    aberration: f32,
    /// Début de la dernière ultime déjà mise en scène
    ultimate_seen: Option<std::time::Instant>,
    /// Éclat de l'écran après un gros coup, de 1 à 0
    screen_flash: f32,
    /// Pieds du héros à l'image précédente, pour sa vitesse (lignes de vitesse)
    last_player_pos: glam::Vec3,
    /// Horloge des effets d'écran, en secondes
    fx_clock: f32,
    /// Météo et saisons
    client_weather: weather::ClientWeather,
    column_tops: weather::ColumnTops,
    fireflies: crate::fireflies::Fireflies,
    /// Éblouissement par les lumières alentour : (temps avant la prochaine lecture, dernière valeur)
    glare_in: (f32, f32),

    // Gestion des entrées : souris capturée en jeu, glisser en vue satellite
    cursor_captured: bool,
    window_focused: bool,
    modifiers: ModifiersState,
    zoom_modifier_held: bool,
    /// Molette du pavé tactile (en pixels) cumulée jusqu'à un cran de la barre d'objets
    hotbar_scroll: f32,
    jump_tap: input::DoubleTap,
    /// Actions du clavier rejouées comme les boutons du HUD, au moment du rendu
    pending_actions: Vec<UiAction>,
    is_dragging: bool,
    /// Destruction (clic gauche) et pose (clic droit) du bloc visé par le réticule
    block_interaction: BlockInteraction,
    /// Blocs cassés tombés au sol, ramassés en passant à proximité
    dropped_items: dropped_items::DroppedItems,
    /// Pierres du Néant obtenues, touchées ou absorbées dans l'image (voir `void_stones::dispatch`)
    stone_events: herocraft_common::StoneEvents,
    /// La dernière Pierre entière obtenue, qu'absorbe la fin de sa vision (`vision_ended`)
    vision_stone: Option<herocraft_common::ItemId>,
    /// Le tutoriel de la vision (« L'éclat ») : le soldat, la roche à l'éclat et ses consignes
    tutorial: Option<vision_tutorial::VisionTutorial>,
    /// Fichier de commandes de test, lu à chaque image (`HEROCRAFT_COMMANDES`)
    command_file: Option<std::path::PathBuf>,
    /// Pierres du Néant posées près du joueur : leur fenêtre sur le néant et leurs poussières
    void_sites: void_stones::VoidStoneSites,
    /// Créateur de personnage jouable dans le Néant
    void_creator: Option<void_creator::VoidCreator>,
    /// Diorama 3D préconstruit des menus (campement au pôle Nord)
    menu_scene: menu_scene::MenuScene,
    classic_creator: bool,
    game_start: Instant,
    last_autosave: Instant,
    last_mouse_pos: (f64, f64),
    last_frame_time: Instant,
    fps_timer: Instant,
    fps_frame_count: u32,
}

impl App {
    /// Prépare la partie dans la fenêtre ouverte : planète, caméra, interface, son, créatures,
    /// moteur de rendu
    pub(crate) fn new(window: Arc<Window>) -> Self {
        // Initialisation du générateur procédural planétaire : menu principal par défaut, ou entrée
        // directe si une option de lancement (`--seed`, `--connect`, `--benchmark`,
        // `HEROCRAFT_COMMANDES`) est passée.
        let launch = network::launch_options();
        let classic_creator = launch.classic_creator;
        let bench_requested = benchmark::requested();
        let skill_bench_requested = skill_bench::requested();
        let command_file = std::env::var_os("HEROCRAFT_COMMANDES").map(std::path::PathBuf::from);
        // Séquence ou parcours à rejouer dès le lancement (`--replay`, `--parcours`)
        let diag_launch = crate::diagnostic::replay::LaunchRequest::from_args(&std::env::args().collect::<Vec<_>>());
        let direct_start = diag_launch.is_some()
            || bench_requested
            || skill_bench_requested.is_some()
            || launch.server.is_some()
            || launch.seed.is_some()
            || command_file.is_some();
        let saved_worlds = (!direct_start).then(saves::list_solo_worlds).unwrap_or_default();
        let current_seed = launch
            .seed
            .or_else(|| diag_launch.as_ref().and_then(|l| l.seed()))
            .or((bench_requested || skill_bench_requested.is_some()).then_some(benchmark::DEFAULT_SEED))
            .or_else(|| saved_worlds.first().map(|w| w.seed))
            .unwrap_or(benchmark::DEFAULT_SEED);
        info!("Planète de graine #{current_seed} (relancer avec --seed {current_seed} pour la retrouver).");
        let planet_desc = herocraft_world::PlanetDescriptor { seed: current_seed, ..Default::default() };

        info!("Initialisation de la planète et du gestionnaire QuadTree...");
        let generator = herocraft_world::PlanetWorldGenerator::new(planet_desc);

        // Sur le menu principal, aucune sauvegarde n'est ouverte ni créée sur disque avant le choix du joueur
        let terrain_edits = if direct_start { solo_terrain(current_seed) } else { Arc::new(herocraft_world::TerrainEdits::new(None)) };

        // Rayon de base de la planète déterminé par le descripteur (REFERENCE_BASE_RADIUS * scale)
        let base_radius = generator.base_radius() as f32;

        // Initialisation de la caméra multi-échelle unifiée (Sol FPS <-> TPS <-> Satellite)
        let mut camera = OrbitCamera::new(base_radius * 6.6, base_radius, &generator);
        camera.auto_rotate = !direct_start;
        let size = window.inner_size();
        camera.aspect = size.width as f32 / size.height.max(1) as f32;

        // Initialisation du gestionnaire de LOD QuadTree avec transitions douces hybrides
        let mut lod_manager = PlanetLodManager::new(base_radius, current_seed);
        camera.set_terrain(terrain_edits.clone());
        lod_manager.set_terrain_edits(terrain_edits);
        if direct_start {
            lod_manager.update(camera.lod_eye(), &generator, 0.0, None);
            let visible_meshes = lod_manager.visible_meshes();
            info!(
                "QuadTree initialisé : {} sommets, {} polygones ({} feuilles actives).",
                visible_meshes.iter().map(|(_, m)| m.vertices.len()).sum::<usize>(),
                visible_meshes.iter().map(|(_, m)| m.indices.len()).sum::<usize>() / 3,
                lod_manager.current_leaves.len()
            );
        }

        // Initialisation de l'interface graphique (HUD avec boutons interactifs et menu paramètres)
        let mut ui_state = UiState::new(current_seed);
        ui_state.in_main_menu = !direct_start;
        ui_state.singleplayer.worlds = saved_worlds;
        ui_state.multiplayer.saved_servers = saves::load_saved_servers();
        ui_state.set_scale_factor(window.scale_factor() as f32);
        ui_state.set_screen_size(size.width as f32, size.height as f32);
        ui_state.controls = input::Controls::load_or_default(herocraft_common::paths::data_path(input::CONTROLS_FILE));
        ui_state.skill_bar = skill_bar::SkillBar::load_or_default(herocraft_common::paths::data_path(skill_bar::SKILL_BAR_FILE));
        if direct_start {
            ui_state.inventory = inventory::Inventory::load_or_default(inventory_file(current_seed, false));
            ui_state.player = player_stats::PlayerStats::load_or_default(Some(progress_file(current_seed)));
            ui_state.set_legend(load_legend(&legend_file(current_seed, false)));
        }
        camera.hero_height = hero_height(&ui_state);
        ui_state.audio_settings = audio::AudioSettings::load_or_default(herocraft_common::paths::data_path(audio::AUDIO_FILE));
        let audio = audio::Audio::new();

        ui_state.multiplayer.pseudo = launch.pseudo.clone();
        let pending_join = launch.server.map(|addr| {
            info!("Connexion au serveur {} en tant que « {} »...", addr, launch.pseudo);
            ui_state.multiplayer.status = NetStatus::Connecting(addr.clone());
            PendingJoin::start(addr, launch.pseudo.clone())
        });
        let creature_registry = Arc::new(herocraft_common::CreatureRegistry::load_default());
        let mut solo_creatures = if direct_start {
            solo_creature_world(base_radius as f64, current_seed, &creature_registry)
        } else {
            herocraft_world::CreatureWorld::new(base_radius as f64, current_seed, creature_registry.clone())
        };
        let solo_fields = if direct_start { solo_fields_of(current_seed) } else { herocraft_world::Fields::new() };
        // Chat : Tab complète les blocs et objets (`/give`) et les créatures (`/summon`)
        ui_state.chat.items = commands_items();
        ui_state.chat.creatures = creature_registry.iter().map(|s| s.id.clone()).collect();
        ui_state.chat.info(format!("Press [{}] to chat, /help for the commands", ui_state.controls.action_key_label(Action::OpenChat)));
        let cinematics = cinematic::Cinematics::load();
        ui_state.chat.cinematics = cinematics.player.catalog.ids();
        let (creature_models, creature_textures) = creatures::CreatureModels::load(&creature_registry);

        // Initialisation du moteur WGPU
        let mut state = pollster::block_on(State::new(window.clone(), &ui_state));
        crate::shaders::confirm_pipeline_cache();
        // Puce intégrée : ombres et rayons allégés, MSAA coupé (réglables dans les options)
        ui_state.adapt_to_gpu(state.integrated_gpu());
        state.set_creature_textures(&creature_textures);
        state.set_creature_models(&creature_models);
        let mut menu_scene = menu_scene::MenuScene::default();
        if direct_start {
            state.sync_lod_meshes(&lod_manager);
        } else {
            menu_scene.ensure_uploaded(&mut state, base_radius);
            state.set_menu_diorama_mode(true);
        }

        let bench = bench_requested.then(|| benchmark::Benchmark::new(&camera, current_seed));
        let skill_bench = skill_bench_requested.map(|start| {
            let mut bench = skill_bench::SkillBench::new(start.as_deref());
            if skill_bench::tour_requested() {
                bench.set_tour(true);
            }
            bench
        });
        // Lancement direct (--seed, bancs d'essai, scénarios) : les règles du monde s'il en a, sinon
        // l'aventure avec les triches, outils des essais ; les bancs les gardent toujours
        if direct_start {
            let dev = herocraft_common::GameRules { mode: herocraft_common::GameMode::Adventure, cheats: true };
            let mut rules = saves::solo_world_rules(current_seed).unwrap_or(dev);
            if bench_requested || skill_bench.is_some() {
                rules.cheats = true;
            }
            ui_state.set_rules(rules);
        }
        if skill_bench.is_some() {
            // Banc d'essai des compétences : un héros jetable, qui ne touche pas à la sauvegarde
            ui_state.player = player_stats::PlayerStats::load_or_default(None);
            let legend = ui_state.legend.clone().unwrap_or_else(|| herocraft_common::hero::Legend {
                appearance: herocraft_common::hero::Appearance::default(),
                class: herocraft_common::PlayerClass::WarPriest,
            });
            ui_state.set_legend(Some(legend));
            ui_state.inventory = inventory::Inventory::bench_kit(None);
            // Au sol, près du héros : le relief se détaille autour de lui
            camera.set_view(3.0, None, None);
        }
        // Météo et saisons : l'horloge du ciel du monde solo reprend là où elle en était
        let mut client_weather = weather::ClientWeather::new(current_seed);
        if direct_start {
            let clock = herocraft_world::SkyClock::load(solo_save_dir(current_seed));
            state.simulated_time = clock.time as f32;
            client_weather.model.forced = clock.forced;
        }
        if bench.is_some() {
            // Banc d'essai : beau temps, pour des mesures comparables
            client_weather.model.forced = Some(herocraft_world::WeatherKind::Clear);
            state.set_vsync(false);
            // Population tirée de la graine, sans sauvegarde : la même à chaque banc d'essai
            solo_creatures = herocraft_world::CreatureWorld::new(base_radius as f64, current_seed, creature_registry.clone());
        }
        if skill_bench.is_some() {
            client_weather.model.forced = Some(herocraft_world::WeatherKind::Clear);
        }

        keyboard_hook::install(&window);

        Self {
            window,
            current_seed,
            generator,
            camera,
            lod_manager,
            ui_state,
            audio,
            sky_check_in: 0.0,
            sky_covered: false,
            pending_join,
            net: None,
            vision: None,
            hosted: None,
            lan_browser: None,
            lan_retry_at: Instant::now(),
            solo_seed: current_seed,
            creature_registry,
            solo_creatures,
            solo_fields,
            solo_fires: if direct_start { solo_fires_of(current_seed) } else { herocraft_world::Fires::new() },
            fire_visual: crate::fire_render::FireVisual::new(),
            debug: crate::debug_run::DebugRun::default(),
            diag: crate::diagnostic::Diagnostics { launch: diag_launch, ..Default::default() },
            next_planet_seed: None,
            creatures_seed: current_seed,
            creature_animator: creatures::CreatureAnimator::default(),
            villager_animator: villagers::VillagerAnimator::default(),
            hero_gait: hero_model::HeroGait::default(),
            head_turn: hero_model::HeadTurn::default(),
            first_person_sway: first_person_sway::FirstPersonSway::default(),
            remote_gaits: std::collections::HashMap::new(),
            form_feet: std::collections::HashMap::new(),
            hero_figure: hero_model::FigureCache::default(),
            skill_play: skill_play::SkillPlay::default(),
            skill_effects: effects::Effects::default(),
            cinematics,
            launch_announced: false,
            effect_quads: Vec::new(),
            creature_models,
            creature_views: Vec::new(),
            strike_lock: None,
            solo_talks: herocraft_world::VillagerTalks::new(),
            state,
            probe: benchmark::FrameProbe::default(),
            last_hitch_log: None,
            bench,
            skill_bench,
            hitstop: 0.0,
            shockwave: None,
            ultimate_cam: None,
            slowmo: 0.0,
            impact_frame: (0.0, 0.0),
            aberration: 0.0,
            ultimate_seen: None,
            screen_flash: 0.0,
            last_player_pos: glam::Vec3::ZERO,
            fx_clock: 0.0,
            client_weather,
            column_tops: weather::ColumnTops::default(),
            fireflies: crate::fireflies::Fireflies::default(),
            glare_in: (0.0, 0.0),
            cursor_captured: false,
            window_focused: true,
            modifiers: ModifiersState::empty(),
            zoom_modifier_held: false,
            hotbar_scroll: 0.0,
            jump_tap: input::DoubleTap::default(),
            pending_actions: Vec::new(),
            is_dragging: false,
            block_interaction: BlockInteraction::new(),
            dropped_items: dropped_items::DroppedItems::new(),
            stone_events: herocraft_common::StoneEvents::new(),
            vision_stone: None,
            tutorial: None,
            command_file,
            void_sites: void_stones::VoidStoneSites::new(),
            void_creator: None,
            menu_scene,
            classic_creator,
            game_start: Instant::now(),
            last_autosave: Instant::now(),
            last_mouse_pos: (0.0, 0.0),
            last_frame_time: Instant::now(),
            fps_timer: Instant::now(),
            fps_frame_count: 0,
        }
    }

    /// Un événement de la fenêtre du jeu
    fn window_event(&mut self, event_loop: &EventLoopTarget, event: &WindowEvent) {
        // Hors image : le temps passé à traiter les événements de la fenêtre apparaît au rapport
        let _event_guard = (!matches!(event, WindowEvent::RedrawRequested)).then(|| {
            herocraft_common::prof_scope!("boucle::evenement_fenetre" => guard);
            guard
        });
        // Entrées enregistrées (F10), ou avalées pendant une lecture
        if self.diag_window_event(event) {
            return;
        }
        // Transmettre les événements de fenêtre à egui
        self.ui_state.handle_event(event);

        match event {
            WindowEvent::CloseRequested => self.close(event_loop),
            WindowEvent::Resized(physical_size) => self.resize(*physical_size, self.window.scale_factor()),
            WindowEvent::ScaleFactorChanged { scale_factor, .. } => self.resize(self.window.inner_size(), *scale_factor),
            WindowEvent::Focused(focused) => self.focus_changed(*focused),
            WindowEvent::ModifiersChanged(new_modifiers) => self.modifiers = new_modifiers.state(),
            WindowEvent::MouseInput { state, button, .. } => self.mouse_input(*state, *button),
            WindowEvent::CursorMoved { position, .. } => self.cursor_moved(*position),
            WindowEvent::MouseWheel { delta, .. } => self.mouse_wheel(*delta),
            WindowEvent::KeyboardInput {
                event: KeyEvent { state, physical_key: PhysicalKey::Code(key_code), logical_key, repeat, .. },
                ..
            } => self.keyboard_input(*state, *key_code, logical_key, *repeat),
            WindowEvent::RedrawRequested => self.redraw(event_loop),
            _ => {}
        }
    }

    /// Enregistre ce qui doit l'être avant de fermer le jeu : la partie solo (en ligne, la
    /// population est celle du serveur : celle du solo est déjà enregistrée), les blocs, et quitte
    /// le serveur
    fn save_before_exit(&mut self) {
        // Le banc d'essai des compétences n'enregistre rien (mannequins, blocs posés par les sorts)
        if self.skill_bench.is_some() {
            return;
        }
        if self.net.is_none() && self.hosted.is_none() {
            save_solo_creatures(&self.solo_creatures, &self.solo_fields, &self.solo_fires);
            save_sky_clock(self.current_seed, &self.state, &self.client_weather);
        }
        if let Some(client) = self.net.as_mut() {
            client.disconnect();
        }
        // Le serveur ouvert ici prévient ses joueurs et enregistre le monde
        self.hosted = None;
        save_terrain_edits(&self.lod_manager);
    }

    /// Met à jour la sauvegarde du monde solo : blocs, créatures et plantes, horloge du ciel
    fn save_solo_world(&mut self) {
        save_terrain_edits(&self.lod_manager);
        save_solo_creatures(&self.solo_creatures, &self.solo_fields, &self.solo_fires);
        save_sky_clock(self.current_seed, &self.state, &self.client_weather);
    }
}

/// La boucle d'événements telle que la voient les gestionnaires (pour quitter le jeu)
pub(crate) type EventLoopTarget = ActiveEventLoop;

/// L'application vue par winit : la partie (`App`) n'existe qu'une fois la fenêtre ouverte, à la
/// première reprise de l'application
struct Launcher {
    /// Écran demandé pour la fenêtre (`HEROCRAFT_MONITOR`)
    wanted_monitor: Option<String>,
    app: Option<App>,
}

impl ApplicationHandler for Launcher {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.app.is_none() {
            let window = create_window(event_loop, self.wanted_monitor.as_deref());
            self.app = Some(App::new(Arc::new(window)));
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, window_id: WindowId, event: WindowEvent) {
        if let Some(app) = self.app.as_mut().filter(|app| app.window.id() == window_id) {
            app.window_event(event_loop, &event);
        }
    }

    fn device_event(&mut self, _event_loop: &ActiveEventLoop, _device_id: DeviceId, event: DeviceEvent) {
        // Mouvement brut de la souris : oriente le regard quand le curseur est capturé
        if let (Some(app), DeviceEvent::MouseMotion { delta }) = (self.app.as_mut(), event)
            && !app.diag_motion(delta)
        {
            app.mouse_motion(delta);
        }
    }

    fn about_to_wait(&mut self, _event_loop: &ActiveEventLoop) {
        if let Some(app) = self.app.as_ref() {
            app.window.request_redraw();
        }
    }
}

/// Fait tourner la boucle d'événements de winit jusqu'à la fermeture du jeu : la fenêtre s'ouvre
/// (sur l'écran `wanted_monitor` s'il est demandé) et la partie se prépare au démarrage
pub(crate) fn run(event_loop: EventLoop<()>, wanted_monitor: Option<String>) -> anyhow::Result<()> {
    // Le jeu dessine en continu
    event_loop.set_control_flow(ControlFlow::Poll);
    let mut launcher = Launcher { wanted_monitor, app: None };
    anyhow::Context::context(event_loop.run_app(&mut launcher), "Erreur dans la boucle d'événements")
}
