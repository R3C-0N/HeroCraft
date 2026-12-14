use super::crafting_panel::*;
use super::*;

#[test]
fn test_ui_initialization() {
    let ui = UiState::new(2026);
    assert_eq!(ui.current_seed, 2026);
    assert_eq!(ui.current_fps, 60);
    assert!(!ui.is_settings_open);
    assert!(!ui.auto_rotate);
    assert!(!ui.show_tectonics);
    assert!(!ui.show_ocean_currents);
    assert_eq!(ui.active_filter(), herocraft_world::VisualizationFilter::Standard);
}

#[test]
fn test_graphics_quality_presets() {
    let mut ui = UiState::new(1);
    // Par défaut : tous les effets, c'est la qualité haute
    assert_eq!(ui.graphics_quality(), Some(GraphicsQuality::Haute));
    assert!(ui.apply_graphics_quality(GraphicsQuality::Ultra), "le relief lointain passe en précision ultra");
    assert_eq!(ui.video_settings.lod_precision, LodPrecisionSetting::Ultra);
    assert_eq!(ui.graphics_quality(), Some(GraphicsQuality::Ultra));
    assert!(ui.apply_graphics_quality(GraphicsQuality::Haute), "retour à la précision normale");
    assert_eq!(ui.video_settings.lod_precision, LodPrecisionSetting::Normale);
    assert!(ui.apply_graphics_quality(GraphicsQuality::Basse), "la distance de détail passe à courte");
    assert_eq!(ui.graphics_quality(), Some(GraphicsQuality::Basse));
    assert!(!ui.shadow_settings.enabled && !ui.atmosphere_settings.god_rays && !ui.post_settings.bloom_enabled);
    assert!(ui.apply_graphics_quality(GraphicsQuality::Moyenne));
    assert!(ui.shadow_settings.enabled && !ui.shadow_settings.cloud_shadows && !ui.atmosphere_settings.god_rays);
    // Un effet réglé à la main : réglages personnalisés
    ui.atmosphere_settings.god_rays = true;
    assert_eq!(ui.graphics_quality(), None);
    // Ombres allégées en qualité moyenne et basse
    assert!(!ui.shadow_settings.fine);
    ui.apply_graphics_quality(GraphicsQuality::Haute);
    assert!(ui.shadow_settings.fine && ui.atmosphere_settings.god_rays_fine);
}

#[test]
fn test_integrated_gpu_defaults() {
    let mut ui = UiState::new(1);
    ui.adapt_to_gpu(true);
    // Puce intégrée : tous les effets, mais allégés, et sans MSAA ; c'est encore la qualité haute
    assert!(!ui.video_settings.msaa && !ui.shadow_settings.fine && !ui.atmosphere_settings.god_rays_fine);
    assert_eq!(ui.graphics_quality(), Some(GraphicsQuality::Haute));
    // Ombres fines demandées à la main : réglages personnalisés
    ui.shadow_settings.fine = true;
    assert_eq!(ui.graphics_quality(), None);
    ui.apply_graphics_quality(GraphicsQuality::Basse);
    assert_eq!(ui.graphics_quality(), Some(GraphicsQuality::Basse));
    // Les réinitialisations gardent les réglages de la puce
    assert!(!ShadowSettings::for_gpu(true).fine && ShadowSettings::for_gpu(false).fine);
    assert!(!AtmosphereSettings::for_gpu(true).god_rays_fine);
}

#[test]
fn test_video_settings_labels_and_defaults() {
    let settings = VideoSettings::default();
    assert!(settings.vsync);
    assert!(!settings.fullscreen);
    assert_eq!(settings.lod_distance, LodDistanceSetting::Normale);
    assert_eq!(settings.fps_limit, FpsLimitSetting::Fps60);

    assert_eq!(LodDistanceSetting::Courte.label(), "Courte (Rapide)");
    assert_eq!(LodDistanceSetting::Normale.label(), "Normale (Équilibrée)");
    assert_eq!(LodDistanceSetting::Elevee.label(), "Élevée (Haute Fidélité)");

    assert_eq!(FpsLimitSetting::Fps60.label(), "60 FPS");
    assert_eq!(FpsLimitSetting::Fps120.label(), "120 FPS");
    assert_eq!(FpsLimitSetting::Unlimited.label(), "Illimité");
}

#[test]
fn test_ui_settings_toggle_and_filters() {
    let mut ui = UiState::new(42);

    assert!(!ui.is_settings_open);
    assert!(ui.toggle_settings());
    assert!(ui.is_settings_open);
    assert!(!ui.toggle_settings());
    assert!(!ui.is_settings_open);

    ui.show_tectonics = true;
    assert_eq!(ui.active_filter(), herocraft_world::VisualizationFilter::Tectonics);

    ui.show_tectonics = false;
    ui.show_ocean_currents = true;
    assert_eq!(ui.active_filter(), herocraft_world::VisualizationFilter::OceanCurrents);
}

#[test]
fn test_ui_update_runs_cleanly() {
    let mut ui = UiState::new(100);
    ui.set_screen_size(1280.0, 720.0);

    // Vue orbite
    let (output_orbit, action_orbit) = ui.test_frame(false);
    assert!(action_orbit.is_none());
    assert!(!output_orbit.shapes.is_empty());

    // Vue sol avec menu paramètres ouvert
    ui.set_settings_open(true);
    let (output_ground, action_ground) = ui.test_frame(true);
    assert!(action_ground.is_none());
    assert!(!output_ground.shapes.is_empty());
}

#[test]
fn test_escape_navigates_menu_levels() {
    let mut ui = UiState::new(7);

    // Échap ouvre le menu sur l'accueil
    assert!(ui.handle_escape());
    assert_eq!(ui.menu_page, MenuPage::Main);

    // Depuis un sous-menu, Échap revient à l'accueil sans fermer
    ui.menu_page = MenuPage::Options;
    assert!(ui.handle_escape());
    assert_eq!(ui.menu_page, MenuPage::Main);

    // Depuis l'accueil, Échap referme
    assert!(!ui.handle_escape());

    // Le menu se rouvre toujours sur l'accueil
    ui.open_menu_at(MenuPage::Controls);
    ui.set_settings_open(false);
    assert!(ui.handle_escape());
    assert_eq!(ui.menu_page, MenuPage::Main);
}

#[test]
fn test_rebinding_from_controls_page() {
    let mut ui = UiState::new(1);
    ui.open_menu_at(MenuPage::Controls);

    // Échap annule la saisie sans quitter la page
    ui.rebinding = Some(Action::Sprint);
    assert!(ui.handle_escape());
    assert_eq!(ui.rebinding, None);
    assert_eq!(ui.menu_page, MenuPage::Controls);

    // Touche déjà prise : échange et message
    ui.rebinding = Some(Action::Sprint);
    ui.finish_rebind(KeyCode::KeyW);
    assert_eq!(ui.rebinding, None);
    assert_eq!(ui.controls.key(Action::Sprint), KeyCode::KeyW);
    assert_eq!(ui.controls.key(Action::MoveForward), KeyCode::ControlLeft);
    assert!(ui.rebind_notice.is_some());

    // Touche réservée ignorée : la saisie continue
    ui.rebinding = Some(Action::Jump);
    ui.finish_rebind(KeyCode::F9);
    assert_eq!(ui.rebinding, Some(Action::Jump));

    // Fermer le menu abandonne la saisie
    ui.set_settings_open(false);
    assert_eq!(ui.rebinding, None);
}

#[test]
fn test_captured_pointer_is_hidden_from_egui() {
    let mut ui = UiState::new(1);
    ui.set_pointer_captured(true);
    ui.raw_input.events.clear();
    let window_event = WindowEvent::MouseWheel {
        device_id: winit::event::DeviceId::dummy(),
        delta: MouseScrollDelta::LineDelta(0.0, 1.0),
        phase: winit::event::TouchPhase::Moved,
    };
    ui.handle_event(&window_event);
    assert!(ui.raw_input.events.is_empty());

    ui.set_pointer_captured(false);
    ui.handle_event(&window_event);
    assert_eq!(ui.raw_input.events.len(), 1);
}

/// Chaque page et chaque onglet du menu tient dans l'écran, y compris sur de petites fenêtres
#[test]
fn test_pause_menu_fits_screen() {
    let pages = [(MenuPage::Main, None), (MenuPage::Controls, None), (MenuPage::Multiplayer, None)]
        .into_iter()
        .chain(OptionsTab::ALL.into_iter().map(|t| (MenuPage::Options, Some(t))));

    for (page, tab) in pages {
        for (w, h, scale) in [(1920.0, 1080.0, 1.0), (1280.0, 720.0, 1.0), (800.0, 450.0, 1.0), (1280.0, 720.0, 2.0), (480.0, 320.0, 1.0)] {
            let mut ui = UiState::new(1);
            ui.set_screen_size(w, h);
            ui.set_scale_factor(scale);
            ui.open_menu_at(page);
            if let Some(tab) = tab {
                ui.options_tab = tab;
            }
            // Plusieurs frames : egui mesure les zones à la première, et la taille doit rester stable
            for _ in 0..6 {
                ui.test_frame(true);
            }

            let rect = ui.ctx.memory(|m| m.area_rect(egui::Id::unique(("pause_menu", page)))).expect("menu de pause dessiné");
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w / scale, h / scale));
            assert!(screen.expand(0.5).contains_rect(rect), "{:?}/{:?} dépasse l'écran {}x{}@{} : {:?}", page, tab, w, h, scale, rect);
        }
    }
}

#[test]
fn test_main_menu_navigation_and_escape() {
    let mut ui = UiState::new(1);
    ui.in_main_menu = true;

    // Échap depuis l'accueil du menu principal ne le ferme jamais
    assert!(ui.handle_escape());
    assert!(ui.in_main_menu);
    assert_eq!(ui.menu_page, MenuPage::Main);

    // Depuis chaque sous-page (Singleplayer, Multiplayer, Options, Controls), Échap ramène à Main
    for page in [MenuPage::Singleplayer, MenuPage::Multiplayer, MenuPage::Options, MenuPage::Controls] {
        ui.menu_page = page;
        assert!(ui.handle_escape());
        assert!(ui.in_main_menu);
        assert_eq!(ui.menu_page, MenuPage::Main);
    }
}

#[test]
fn test_main_menu_pages_render_and_fit() {
    let pages = [MenuPage::Main, MenuPage::Singleplayer, MenuPage::Multiplayer, MenuPage::Options, MenuPage::Controls];
    for page in pages {
        let mut ui = UiState::new(2026);
        ui.in_main_menu = true;
        ui.menu_page = page;
        ui.set_screen_size(1280.0, 720.0);
        ui.singleplayer.worlds.push(crate::saves::SoloWorldInfo {
            name: "Terre d'Aube".into(),
            seed: 42,
            hero_name: Some("Ael".into()),
            hero_summary: Some("Humain · Guerrier".into()),
            level: Some(3),
            last_played: 100,
            rules: herocraft_common::GameRules::default(),
            dir: std::path::PathBuf::from("saves/monde_42"),
        });
        ui.multiplayer.saved_servers.push(crate::saves::SavedServer { name: "Serveur".into(), addr: "127.0.0.1:7777".into() });
        for _ in 0..4 {
            let (output, action) = ui.test_frame(false);
            assert!(action.is_none());
            assert!(!output.shapes.is_empty());
        }
        let rect = ui.ctx.memory(|m| m.area_rect(egui::Id::unique(("pause_menu", page)))).expect("menu principal dessiné");
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 720.0));
        assert!(screen.expand(0.5).contains_rect(rect), "{:?} dépasse l'écran : {:?}", page, rect);
    }
}

#[test]
fn test_singleplayer_codex_create_and_focus_states() {
    for (w, h) in [(1280.0_f32, 720.0_f32), (640.0_f32, 360.0_f32)] {
        for creating_new in [false, true] {
            let mut ui = UiState::new(2026);
            ui.in_main_menu = true;
            ui.menu_page = MenuPage::Singleplayer;
            ui.set_screen_size(w, h);
            ui.singleplayer.creating_new = creating_new;
            ui.singleplayer.focused_seed = Some(99);
            ui.singleplayer.worlds = vec![
                crate::saves::SoloWorldInfo {
                    name: "Terre d'Aube".into(),
                    seed: 42,
                    hero_name: Some("Ael".into()),
                    hero_summary: Some("Humain · Guerrier".into()),
                    level: Some(3),
                    last_played: 200,
                    rules: herocraft_common::GameRules::default(),
                    dir: std::path::PathBuf::from("saves/monde_42"),
                },
                crate::saves::SoloWorldInfo {
                    name: "Val d'Écume".into(),
                    seed: 99,
                    hero_name: Some("Lyra".into()),
                    hero_summary: Some("Elfe · Rôdeuse".into()),
                    level: Some(7),
                    last_played: 100,
                    rules: herocraft_common::GameRules::new(herocraft_common::GameMode::Creative),
                    dir: std::path::PathBuf::from("saves/monde_99"),
                },
            ];
            for _ in 0..4 {
                let (output, action) = ui.test_frame(false);
                assert!(action.is_none());
                assert!(!output.shapes.is_empty());
            }
            let rect = ui.ctx.memory(|m| m.area_rect(egui::Id::unique(("pause_menu", MenuPage::Singleplayer)))).expect("menu solo dessiné");
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h));
            assert!(screen.expand(0.5).contains_rect(rect), "Solo ({creating_new}) dépasse {w}x{h} : {:?}", rect);
        }
    }
}

#[test]
fn test_creative_inventory_fits_screen() {
    let mut ui = UiState::new(1);
    ui.set_screen_size(1280.0, 720.0);
    ui.rules = herocraft_common::GameRules::new(herocraft_common::GameMode::Creative);
    ui.inventory.add(herocraft_common::BlockId::STONE);
    ui.set_inventory_open(true);
    for _ in 0..4 {
        ui.test_frame(true);
    }
    let screen = ui.ctx.memory(|m| m.area_rect(egui::Id::unique("inventory_screen"))).expect("inventaire créatif dessiné");
    assert!(screen.top() >= 0.0 && screen.bottom() <= 720.0 && screen.left() >= 0.0 && screen.right() <= 1280.0, "{:?}", screen);
}

/// Échap referme d'abord l'inventaire, sans ouvrir le menu ; ouvrir le menu referme l'inventaire
#[test]
fn test_crafting_panel_lists_what_can_be_made_here() {
    use herocraft_common::{BlockId, blocks, crafting};
    let mut ui = UiState::new(1);
    let plank = ItemId::from(blocks().find("plank").unwrap());
    let workbench = blocks().find("workbench").unwrap();
    let at_bench = crafting().station_of(workbench);

    // À la main : seulement les recettes sans établi
    let hand = ui.crafting.visible(&ui.inventory, None);
    assert!(!hand.is_empty());
    assert!(hand.iter().all(|&(i, _)| crafting().recipes[i].station.is_none()));
    assert!(hand.iter().all(|&(_, times)| times == 0), "inventaire vide : rien de faisable");

    // Du bois : les planches passent en tête
    ui.inventory.add_many(BlockId::WOOD, 2);
    let first = ui.crafting.visible(&ui.inventory, None)[0];
    assert_eq!((crafting().recipes[first.0].result, first.1), (plank, 2));
    ui.crafting.only_craftable = true;
    assert_eq!(ui.crafting.visible(&ui.inventory, None).len(), 1);
    ui.crafting.only_craftable = false;

    // Devant l'établi : ses recettes s'ajoutent, refermer l'écran l'oublie
    let bench = ui.crafting.visible(&ui.inventory, at_bench);
    assert!(bench.len() > hand.len() + 100);
    let first_missing = bench.iter().find(|&&(_, times)| times == 0).unwrap();
    assert!(crafting().recipes[first_missing.0].station.is_some(), "les recettes de l'établi avant celles à la main");
    ui.open_station(at_bench.unwrap());
    assert!(ui.inventory_open && ui.station == at_bench);
    let _ = ui.test_frame(true);
    ui.handle_escape();
    assert_eq!(ui.station, None);

    ui.crafting.search = "pioche en bronze".into();
    let found = ui.crafting.visible(&ui.inventory, at_bench);
    assert_eq!(found.len(), 1);
    assert!(ui.crafting.visible(&ui.inventory, None).is_empty(), "pas à la main");
}

#[test]
fn test_crafting_tabs_and_tiers() {
    use herocraft_common::{blocks, crafting, items};
    let mut ui = UiState::new(1);
    let bench = crafting().station_of(blocks().find("workbench").unwrap());
    let furnace = crafting().station_of(blocks().find("furnace").unwrap());

    // À la main : pas d'onglet Armes ; devant l'établi, si
    let hand: Vec<_> = ui.crafting.tabs_here(&ui.inventory, None).into_iter().map(|t| t.0).collect();
    assert_eq!(hand[0], CraftTab::All);
    assert!(!hand.contains(&CraftTab::Weapons));
    let at_bench: Vec<_> = ui.crafting.tabs_here(&ui.inventory, bench).into_iter().map(|t| t.0).collect();
    assert!(at_bench.contains(&CraftTab::Weapons) && at_bench.contains(&CraftTab::Armor));

    // Armes à l'établi : une section par palier, dans l'ordre, du bois au fer
    ui.crafting.set_tab(bench, CraftTab::Weapons);
    let titles: Vec<_> = ui.crafting.sections(&ui.inventory, bench).into_iter().map(|s| s.title).collect();
    let pos = |t: &str| titles.iter().position(|x| x == t).unwrap_or_else(|| panic!("{t} absent de {titles:?}"));
    assert!(pos("Bois") < pos("Silex") && pos("Silex") < pos("Cuivre") && pos("Bronze") < pos("Fer"));
    assert!(!titles.iter().any(|t| t == "Étherium"), "pas à l'établi");

    // Faisable : compté sur l'onglet, sa section s'ouvre seule
    let ingot = items().find("bronzeIngot").unwrap();
    ui.inventory.add_many(ingot, 3);
    ui.inventory.add_many(items().find("stick").unwrap(), 2);
    ui.inventory.add(items().find("rope").unwrap());
    ui.crafting.set_tab(bench, CraftTab::Tools);
    let sections = ui.crafting.sections(&ui.inventory, bench);
    let bronze = sections.iter().find(|s| s.title == "Bronze").unwrap();
    assert!(bronze.craftable() > 0);
    assert!(ui.crafting.is_open(CraftTab::Tools, bronze));
    let steel = sections.iter().find(|s| s.title == "Acier").unwrap();
    assert!(!ui.crafting.is_open(CraftTab::Tools, steel), "palier hors d'atteinte replié");
    let tools = ui.crafting.tabs_here(&ui.inventory, bench).into_iter().find(|t| t.0 == CraftTab::Tools).unwrap();
    assert!(tools.1 > 0);

    // L'onglet est retenu par établi ; un onglet sans recette ici ne s'affiche pas
    assert_eq!(ui.crafting.tab(furnace), CraftTab::All);
    assert_eq!(ui.crafting.tab(bench), CraftTab::Tools);
    assert!(!ui.crafting.tabs_here(&ui.inventory, furnace).iter().any(|t| t.0 == CraftTab::Weapons));

    // Recherche sans accents, dans tous les onglets depuis Tout
    ui.crafting.set_tab(bench, CraftTab::All);
    ui.crafting.search = "ETABLI".into();
    let found = ui.crafting.visible(&ui.inventory, bench);
    assert!(found.iter().any(|&(i, _)| crafting().recipes[i].result.name() == "Établi"));
}

#[test]
fn test_escape_and_menu_close_inventory() {
    let mut ui = UiState::new(1);
    ui.inventory.add(herocraft_common::BlockId::STONE);
    ui.set_inventory_open(true);
    ui.inventory.click(0);
    assert!(ui.inventory.held().is_some());
    assert!(!ui.handle_escape(), "Échap ferme l'inventaire sans ouvrir le menu");
    assert!(!ui.inventory_open);
    assert_eq!(ui.inventory.held(), None, "la pile tenue retourne dans l'inventaire");
    assert_eq!(ui.inventory.count(herocraft_common::BlockId::STONE), 1);

    ui.set_inventory_open(true);
    ui.toggle_settings();
    assert!(ui.is_settings_open && !ui.inventory_open);
}

/// Barre d'objets et écran d'inventaire tiennent dans la fenêtre
#[test]
fn test_hotbar_and_inventory_fit_screen() {
    let mut ui = UiState::new(1);
    ui.set_screen_size(1280.0, 720.0);
    for _ in 0..3 {
        ui.inventory.add(herocraft_common::BlockId::DIRT);
    }
    for _ in 0..3 {
        ui.test_frame(true);
    }
    let hotbar = ui.ctx.memory(|m| m.area_rect(egui::Id::unique("hotbar"))).expect("barre d'objets dessinée");
    assert!(hotbar.bottom() <= 720.0 && hotbar.left() >= 0.0 && hotbar.right() <= 1280.0, "{:?}", hotbar);
    // Ni les jauges (à droite) ni la classe (à gauche) ne chevauchent la barre d'objets
    for id in ["vitals_hud", "class_hud"] {
        let other = ui.ctx.memory(|m| m.area_rect(egui::Id::unique(id))).expect("HUD du joueur dessiné");
        assert!(!other.intersects(hotbar), "{id} chevauche la barre d'objets : {:?} / {:?}", other, hotbar);
    }
    assert!(hotbar.top() > 360.0, "{:?}", hotbar);

    ui.set_inventory_open(true);
    for _ in 0..3 {
        ui.test_frame(true);
    }
    let screen = ui.ctx.memory(|m| m.area_rect(egui::Id::unique("inventory_screen"))).expect("inventaire dessiné");
    assert!(screen.top() >= 0.0 && screen.bottom() <= 720.0 && screen.left() >= 0.0 && screen.right() <= 1280.0, "{:?}", screen);
}

/// La roue des compétences tient dans une fenêtre de 1280×720, se ferme avec Échap et
/// n'est jamais ouverte en même temps que l'inventaire
#[test]
fn test_skills_screen_fits_and_closes() {
    let mut ui = UiState::new(1);
    ui.set_screen_size(1280.0, 720.0);
    ui.set_inventory_open(true);
    ui.set_skills_open(true);
    assert!(ui.skills_open && !ui.inventory_open && ui.screen_open());
    for _ in 0..3 {
        ui.test_frame(true);
    }
    let screen = ui.ctx.memory(|m| m.area_rect(egui::Id::unique("skills_screen"))).expect("roue dessinée");
    assert!(screen.top() >= 0.0 && screen.bottom() <= 720.0 && screen.left() >= 0.0 && screen.right() <= 1280.0, "{:?}", screen);
    assert_eq!(ui.skill_requests, SkillScreenRequests::default(), "rien n'est demandé sans clic");

    ui.set_inventory_open(true);
    assert!(!ui.skills_open);
    ui.set_skills_open(true);
    assert!(!ui.handle_escape(), "Échap referme la roue sans ouvrir le menu");
    assert!(!ui.skills_open && !ui.is_settings_open);
}

/// Les jauges du joueur s'affichent au sol, en bas de l'écran, et pas en vue satellite
#[test]
fn test_vitals_hud_shown_on_ground_only() {
    let mut ui = UiState::new(1);
    ui.set_screen_size(1280.0, 720.0);
    ui.player.stats.hp = 0.5 * ui.player.stats.max_hp;
    for _ in 0..3 {
        ui.test_frame(true);
    }
    let rect = ui.ctx.memory(|m| m.area_rect(egui::Id::unique("vitals_hud"))).expect("jauges dessinées");
    assert!(rect.bottom() <= 720.0 && rect.top() > 360.0, "{:?}", rect);
    assert!(rect.width() < 640.0, "{:?}", rect);
    assert!(rect.left() > 640.0, "jauges à droite : {:?}", rect);
    let class = ui.ctx.memory(|m| m.area_rect(egui::Id::unique("class_hud"))).expect("classe dessinée");
    assert!(class.right() < 640.0 && class.bottom() <= 720.0, "classe à gauche : {:?}", class);
    // Plus de panneau en haut à gauche
    assert!(ui.ctx.memory(|m| m.area_rect(egui::Id::unique("top_left_hud"))).is_none());

    let mut ui = UiState::new(1);
    for _ in 0..3 {
        ui.test_frame(false);
    }
    assert!(ui.ctx.memory(|m| m.area_rect(egui::Id::unique("vitals_hud"))).is_none());
}

/// Les pictogrammes du menu existent dans les polices embarquées d'egui
#[test]
fn test_menu_icons_have_glyphs() {
    let mut ui = UiState::new(1);
    ui.test_frame(true);
    let font = egui::FontId::proportional(14.0);
    let icons = ["▶", "⚙", "⌨", "🚪", "⬅", "↺", "🎨", "🎲", "🌍", "🚶", "⏸", "🔄", "✖", "›", "—"]
        .into_iter()
        .chain(OptionsTab::ALL.iter().map(|t| t.icon()));
    for icon in icons {
        assert!(ui.ctx.fonts_mut(|f| f.has_glyphs(&font, icon)), "glyphe manquant : {}", icon);
    }
}

#[test]
fn test_lighting_settings_defaults_and_mutation() {
    let mut settings = LightingSettings::default();
    assert_eq!(settings.moon_intensity, 0.25);
    assert_eq!(settings.sun_intensity, 1.0);
    assert_eq!(settings.night_ambient, 2.10);
    assert_eq!(settings.day_ambient, 1.0);
    assert_eq!(settings.moon_speed, 1.0);
    assert_eq!(settings.fog_intensity, 1.0);
    assert_eq!(settings.cloud_density, 1.0);

    settings.moon_intensity = 2.5;
    settings.moon_speed = 0.0; // Fige la lune
    settings.cloud_density = 1.8;
    assert_eq!(settings.moon_intensity, 2.5);
    assert_eq!(settings.moon_speed, 0.0);
    assert_eq!(settings.cloud_density, 1.8);

    // Réinitialisation
    settings = LightingSettings::default();
    assert_eq!(settings.moon_intensity, 0.25);
    assert_eq!(settings.night_ambient, 2.10);
    assert_eq!(settings.moon_speed, 1.0);
    assert_eq!(settings.cloud_density, 1.0);
}

#[test]
fn test_cloud_settings_defaults_and_mutation() {
    let mut clouds = CloudSettings::default();
    assert_eq!(clouds.density, 1.0);
    assert_eq!(clouds.roundness, 0.45);
    assert_eq!(clouds.shadow_intensity, 1.0);
    assert_eq!(clouds.sunset_glow, 1.0);
    assert_eq!(clouds.micro_noise, 0.0);

    clouds.density = 1.5;
    clouds.roundness = 0.28;
    clouds.shadow_intensity = 1.8;
    clouds.sunset_glow = 0.8;
    clouds.micro_noise = 0.4;
    assert_eq!(clouds.density, 1.5);
    assert_eq!(clouds.roundness, 0.28);
    assert_eq!(clouds.shadow_intensity, 1.8);
    assert_eq!(clouds.sunset_glow, 0.8);
    assert_eq!(clouds.micro_noise, 0.4);

    clouds = CloudSettings::default();
    assert_eq!(clouds.density, 1.0);
    assert_eq!(clouds.roundness, 0.45);
}

/// Captures de la carte (à trois échelles) et de la boussole, sur la planète de graine 42 :
/// `HEROCRAFT_CAPTURES=dossier cargo test --release -p herocraft_client snapshot_carte -- --ignored`
#[test]
#[ignore]
fn snapshot_carte() {
    let Ok(dir) = std::env::var("HEROCRAFT_CAPTURES") else { return };
    let dir = std::path::PathBuf::from(dir);
    let background = std::env::var("HEROCRAFT_CAPTURES_FOND").ok().map(std::path::PathBuf::from);
    let generator = herocraft_world::PlanetWorldGenerator::new(herocraft_world::PlanetDescriptor { seed: 42, ..Default::default() });
    // À 300 blocs au sud-ouest d'un établissement de la face 0, regard au nord-est
    let up = crate::world_map::dir_of(herocraft_common::PlanetFace::ALL[0], 600.5, 1600.5);
    let target = crate::world_map::dir_of(herocraft_common::PlanetFace::ALL[0], 900.5, 1200.5);
    let scenes: [(&str, Option<usize>); 4] = [("carte", Some(2)), ("carte_proche", Some(0)), ("carte_large", Some(5)), ("boussole", None)];
    for (name, zoom) in scenes {
        let mut ui = UiState::new(42);
        ui.set_screen_size(1280.0, 720.0);
        ui.world_map.navigation = Some(crate::world_map::Navigation { up, yaw: 0.6 });
        // Le premier passage prend la graine du monde (et oublie tout repère d'un autre monde)
        let ctx = ui.ctx.clone();
        ui.world_map.pump(&ctx, &generator, false);
        ui.world_map.waypoint = Some(target);
        if let Some(z) = zoom {
            ui.world_map.zoom = z;
            ui.set_map_open(true);
        }
        let mut snapshot = crate::ui_snapshot::Snapshot::new(1280, 720);
        snapshot.set_background(background.as_deref());
        // Attend le relief et quelques chemins
        let start = std::time::Instant::now();
        loop {
            ui.world_map.pump(&ctx, &generator, ui.map_open);
            let ready = if zoom.is_some() {
                ui.world_map.terrain_ready() && ui.world_map.road_count() > 0
            } else {
                ui.world_map.places().count() > 0
            };
            if (ready && start.elapsed().as_secs_f32() > 2.0) || start.elapsed().as_secs() > 60 {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        let mut last = None;
        for _ in 0..12 {
            ui.raw_input.events.push(egui::Event::PointerMoved(egui::pos2(700.0, 330.0)));
            ui.raw_input.time = Some(ui.raw_input.time.unwrap_or(0.0) + 0.5);
            ui.raw_input.predicted_dt = 0.5;
            let (mut output, _) = ui.update_ui(true);
            snapshot.apply_textures(&mut output.textures_delta);
            last = Some(output);
        }
        let output = last.unwrap();
        let primitives = ui.ctx.tessellate(output.shapes, output.pixels_per_point);
        snapshot.paint(&primitives, output.pixels_per_point);
        snapshot.save(&dir.join(format!("{name}.png")));
    }
}

/// Captures des menus en PNG, rendues sur le processeur :
/// `HEROCRAFT_CAPTURES=dossier [HEROCRAFT_CAPTURES_FOND=image.png] cargo test -p herocraft_client snapshot_menus -- --ignored`
#[test]
#[ignore]
fn snapshot_menus() {
    let Ok(dir) = std::env::var("HEROCRAFT_CAPTURES") else { return };
    let dir = std::path::PathBuf::from(dir);
    let background = std::env::var("HEROCRAFT_CAPTURES_FOND").ok().map(std::path::PathBuf::from);
    // Taille de la fenêtre, « 1280x720 » par défaut
    let (width, height) = std::env::var("HEROCRAFT_CAPTURES_TAILLE")
        .ok()
        .and_then(|t| t.split_once('x').and_then(|(w, h)| Some((w.parse().ok()?, h.parse().ok()?))))
        .unwrap_or((1280_usize, 720_usize));

    /// Une scène capturée : son nom, la mise en place de l'interface, le monde affiché ou non, la souris
    type Scene = (&'static str, fn(&mut UiState), bool, Option<egui::Pos2>);
    let scenes: [Scene; 9] = [
        ("menu", |ui| ui.open_menu_at(MenuPage::Main), true, None),
        ("menu_survol", |ui| ui.open_menu_at(MenuPage::Main), true, Some(egui::pos2(640.0, 372.0))),
        ("options", |ui| ui.open_menu_at(MenuPage::Options), true, None),
        (
            "options_ombres",
            |ui| {
                ui.open_menu_at(MenuPage::Options);
                ui.options_tab = OptionsTab::Shadows;
            },
            true,
            None,
        ),
        ("commandes", |ui| ui.open_menu_at(MenuPage::Controls), true, None),
        ("multijoueur", |ui| ui.open_menu_at(MenuPage::Multiplayer), true, None),
        ("inventaire", |ui| ui.set_inventory_open(true), true, None),
        (
            "echanges",
            |ui| {
                let registry = herocraft_common::professions();
                let forgeron = registry.get(registry.find("forgeron").unwrap()).unwrap();
                let mut look = herocraft_common::hero::atlas().defaut("nain");
                look.tenue = "tablier".into();
                let card = herocraft_common::VillagerCard {
                    name: "Thorgrim".into(),
                    profession: forgeron.name.clone(),
                    culture: "Nains".into(),
                    origin: "Habitant de la ville".into(),
                    appearance: look,
                    trades: forgeron.trades.iter().take(4).cloned().collect(),
                    greeting: forgeron.lines[0].clone(),
                };
                let (ingot, coal) =
                    (herocraft_common::villager::find_item("ironIngot").unwrap(), herocraft_common::villager::find_item("coal").unwrap());
                ui.inventory.add_many(ingot, 5);
                ui.inventory.add_many(coal, 3);
                ui.open_trade(herocraft_common::CreatureId(1), std::sync::Arc::new(card));
            },
            true,
            None,
        ),
        (
            "inventaire_equipe",
            |ui| {
                let appearance = herocraft_common::hero::Appearance { nom: "Aldric".to_string(), ..Default::default() };
                ui.legend = Some(Legend { appearance, class: herocraft_common::PlayerClass::Adventurer });
                for id in ["ironPlateHelmet", "ironPlateChestplate", "hideLeggings", "boneBoots", "flintSword", "hideHelmet"] {
                    ui.inventory.add(items().find(id).unwrap());
                }
                ui.inventory.add_many(herocraft_common::BlockId::STONE, 40);
                ui.inventory.add_many(herocraft_common::BlockId::WOOD, 4);
                ui.set_inventory_open(true);
                for i in 0..4 {
                    ui.inventory.quick_move(i);
                }
                // Le heaume de cuir en main : la case de la tête s'éclaire
                ui.inventory.click(5);
            },
            true,
            None,
        ),
    ];
    let mut all: Vec<Scene> = scenes.to_vec();
    all.push(("hud", |_| {}, true, None));
    // Ventre presque vide, du pain en main : jauge de satiété qui clignote et avertissement
    all.push((
        "hud_faim",
        |ui| {
            ui.player.stats.satiety = 0.15 * ui.player.stats.max_satiety;
            if let Some(bread) = items().find("pain") {
                ui.inventory.add_many(bread, 5);
            }
        },
        true,
        None,
    ));

    // Barre de compétences : une compétence prête, une en recharge, un refus affiché
    all.push((
        "hud_competences",
        |ui| {
            ui.player.stats.skills.insert("judgment".into(), 1);
            ui.player.stats.skills.insert("bastionOfLight".into(), 1);
            ui.skill_bar.slots = [Some("judgment".into()), Some("bastionOfLight".into()), None, Some("igneousOrb".into()), None];
            ui.skill_cooldowns[1] = (3.4, 8.0);
            ui.skill_notice = Some(("Jugement : pas assez de mana".into(), std::time::Instant::now()));
            // Une arbalète de Rôdeur qui recharge, des balles à fragmentation et un tir chargé
            ui.weapon_hud = WeaponHud {
                magazine: Some((0, 2, 0.5, 0.8)),
                special: Some(("Balles à Fragmentation".into(), 2)),
                charge: Some(("Tir de Baliste".into(), 0.7, true)),
            };
        },
        true,
        None,
    ));
    // Fiche d'une compétence apprise, avec les boutons qui la posent sur la barre
    all.push((
        "roue_fiche",
        |ui| {
            ui.player.stats.skills.insert("judgment".into(), 1);
            ui.skill_bar.slots[0] = Some("judgment".into());
            ui.skill_screen.selected = Some("judgment".into());
            let focus = ui.skill_wheel.branches.iter().position(|b| b.id == "warPriest").unwrap_or(0);
            let count = ui.skill_wheel.branches.len();
            ui.skill_screen.focus_on(focus, count);
            ui.set_skills_open(true);
        },
        true,
        None,
    ));

    all.push((
        "main_menu",
        |ui| {
            ui.in_main_menu = true;
            ui.menu_page = MenuPage::Main;
            ui.singleplayer.worlds.push(crate::saves::SoloWorldInfo {
                name: "Val d'Obsidienne".into(),
                seed: 4242,
                hero_name: Some("Aldric".into()),
                hero_summary: Some("Humain · Templier".into()),
                level: Some(12),
                last_played: 1_700_000_200,
                rules: herocraft_common::GameRules::default(),
                dir: std::path::PathBuf::from("saves/monde_4242"),
            });
        },
        false,
        None,
    ));
    all.push((
        "main_menu_solo",
        |ui| {
            ui.in_main_menu = true;
            ui.menu_page = MenuPage::Singleplayer;
            ui.singleplayer.creating_new = false;
            ui.singleplayer.worlds = vec![
                crate::saves::SoloWorldInfo {
                    name: "Val d'Obsidienne".into(),
                    seed: 4242,
                    hero_name: Some("Aldric".into()),
                    hero_summary: Some("Humain · Templier".into()),
                    level: Some(12),
                    last_played: 1_700_000_200,
                    rules: herocraft_common::GameRules::default(),
                    dir: std::path::PathBuf::from("saves/monde_4242"),
                },
                crate::saves::SoloWorldInfo {
                    name: "Cimes d'Écume".into(),
                    seed: 777,
                    hero_name: Some("Lyra".into()),
                    hero_summary: Some("Elfe · Rôdeuse".into()),
                    level: Some(5),
                    last_played: 1_700_000_100,
                    rules: herocraft_common::GameRules::new(herocraft_common::GameMode::Creative),
                    dir: std::path::PathBuf::from("saves/monde_777"),
                },
            ];
        },
        false,
        None,
    ));
    all.push((
        "main_menu_solo_nouveau",
        |ui| {
            ui.in_main_menu = true;
            ui.menu_page = MenuPage::Singleplayer;
            ui.singleplayer.creating_new = true;
            ui.singleplayer.new_name = "Terres Brisées".into();
            ui.singleplayer.new_seed = "90125".into();
            ui.singleplayer.worlds.push(crate::saves::SoloWorldInfo {
                name: "Val d'Obsidienne".into(),
                seed: 4242,
                hero_name: Some("Aldric".into()),
                hero_summary: Some("Humain · Templier".into()),
                level: Some(12),
                last_played: 1_700_000_200,
                rules: herocraft_common::GameRules::default(),
                dir: std::path::PathBuf::from("saves/monde_4242"),
            });
        },
        false,
        None,
    ));
    all.push((
        "main_menu_multi",
        |ui| {
            ui.in_main_menu = true;
            ui.menu_page = MenuPage::Multiplayer;
            ui.multiplayer.lan_servers.push(LanEntry { name: "Citadelle d'Elara".into(), addr: "192.168.1.42:7777".into(), players: 3 });
            ui.multiplayer
                .saved_servers
                .push(crate::saves::SavedServer { name: "Bastion des Cendres".into(), addr: "play.herocraft.example:7777".into() });
            ui.multiplayer.saved_servers.push(crate::saves::SavedServer { name: "Forge Locale".into(), addr: "127.0.0.1:7777".into() });
        },
        false,
        None,
    ));
    all.push((
        "options_hdr",
        |ui| {
            ui.open_menu_at(MenuPage::Options);
            ui.options_tab = OptionsTab::Hdr;
        },
        true,
        None,
    ));
    all.push((
        "options_son",
        |ui| {
            ui.open_menu_at(MenuPage::Options);
            ui.options_tab = OptionsTab::Audio;
        },
        true,
        None,
    ));
    all.push((
        "inventaire_creatif",
        |ui| {
            let appearance = herocraft_common::hero::Appearance { nom: "Aldric".to_string(), ..Default::default() };
            ui.legend = Some(Legend { appearance, class: herocraft_common::PlayerClass::Adventurer });
            ui.rules = herocraft_common::GameRules::new(herocraft_common::GameMode::Creative);
            ui.inventory.add_many(herocraft_common::BlockId::STONE, 64);
            ui.set_inventory_open(true);
        },
        true,
        None,
    ));

    for (name, setup, ground, pointer) in all {
        let mut ui = UiState::new(424242);
        ui.set_screen_size(width as f32, height as f32);
        setup(&mut ui);
        let mut snapshot = crate::ui_snapshot::Snapshot::new(width, height);
        snapshot.set_background(background.as_deref());
        let mut last = None;
        // Plusieurs images : mesure des pieds de page, fondus et survols
        for _ in 0..12 {
            if let Some(pos) = pointer {
                ui.raw_input.events.push(egui::Event::PointerMoved(pos));
            }
            ui.raw_input.time = Some(ui.raw_input.time.unwrap_or(0.0) + 0.5);
            ui.raw_input.predicted_dt = 0.5;
            let (mut output, _) = ui.update_ui(ground);
            snapshot.apply_textures(&mut output.textures_delta);
            last = Some(output);
        }
        let output = last.unwrap();
        let primitives = ui.ctx.tessellate(output.shapes, output.pixels_per_point);
        snapshot.paint(&primitives, output.pixels_per_point);
        snapshot.save(&dir.join(format!("{name}.png")));
    }
}
