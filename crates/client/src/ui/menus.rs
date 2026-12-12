use super::*;

impl UiState {
    /// Menu de pause : panneau centré, borné à l'écran, dont le corps défile au besoin
    pub(in crate::ui) fn draw_pause_menu(&mut self, ctx: &egui::Context, action: &mut Option<UiAction>) {
        let screen = ctx.content_rect();
        let page = self.menu_page;
        // Largeur du contenu ; le panneau de planches y ajoute ses bords
        let content_width = match page {
            MenuPage::Main => 304.0_f32,
            MenuPage::Singleplayer | MenuPage::Multiplayer => 520.0_f32,
            MenuPage::Options => 644.0_f32,
            MenuPage::Controls => 504.0_f32,
        };
        // Sur une petite fenêtre, le cadre de planches rétrécit pour laisser la place au contenu
        let panel_scale = if screen.height() < 400.0_f32 || screen.width() < 400.0_f32 {
            1.0_f32 / 3.0_f32
        } else if screen.height() < 480.0_f32 || screen.width() < 560.0_f32 {
            2.0_f32 / 3.0_f32
        } else {
            1.0_f32
        };
        let margin = crate::ui_skin::panel_margin(panel_scale);
        let target_width = content_width + margin.left + margin.right;
        let width = target_width.min(screen.width() - 2.0_f32 * SCREEN_MARGIN).max(240.0_f32);
        let max_height = (screen.height() - 2.0_f32 * SCREEN_MARGIN).max(200.0_f32);
        let inner_width = width - margin.left - margin.right;
        let inner_max_height = max_height - margin.top - margin.bottom;
        // Hauteur du pied de page mesurée à la frame précédente, pour réserver sa place
        let footer_id = egui::Id::unique(("pause_menu_footer", page));
        let footer_height = ctx.data(|d| d.get_temp::<f32>(footer_id)).unwrap_or(48.0_f32);

        egui::Area::new(egui::Id::unique(("pause_menu", page)))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                crate::ui_skin::SkinFrame::panel_scaled(panel_scale).show(ui, |ui| {
                    ui.set_width(inner_width);
                    ui.set_max_width(inner_width);

                    let top = ui.cursor().top();
                    self.draw_menu_header(ui, inner_width);
                    let header_height = ui.cursor().top() - top;
                    let spacing = ui.spacing().item_spacing.y;
                    let body_height = (inner_max_height - header_height - footer_height - spacing).max(60.0_f32);

                    match page {
                        MenuPage::Main => self.draw_main_page(ui, body_height, action),
                        MenuPage::Singleplayer => self.draw_singleplayer_page(ui, body_height, action),
                        MenuPage::Options => self.draw_options_page(ui, inner_width, body_height, action),
                        MenuPage::Controls => self.draw_controls_page(ui, body_height),
                        MenuPage::Multiplayer => self.draw_multiplayer_page(ui, body_height, action),
                    }

                    let footer_top = ui.cursor().top();
                    self.draw_menu_footer(ui, page, action);
                    let measured = ui.min_rect().bottom() - footer_top;
                    ui.ctx().data_mut(|d| d.insert_temp(footer_id, measured));
                });
            });
    }

    /// En-tête : titre doré sur l'accueil, fil d'Ariane et retour dans les sous-menus
    pub(in crate::ui) fn draw_menu_header(&mut self, ui: &mut egui::Ui, inner_width: f32) {
        match self.menu_page {
            MenuPage::Main => {
                ui.vertical_centered(|ui| {
                    crate::ui_skin::plaque_title(ui, "HEROCRAFT", 28.0_f32);
                    ui.add_space(-4.0_f32);
                    let subtitle = if self.in_main_menu { "— MENU PRINCIPAL —" } else { "— PAUSE —" };
                    ui.label(egui::RichText::new(subtitle).size(12.0_f32).color(TEXT_DIM));
                });
                ui.add_space(2.0_f32);
                ornament(ui, inner_width);
            }
            page => {
                let title = match page {
                    MenuPage::Singleplayer => "🗺  Single player",
                    MenuPage::Options => {
                        if self.in_main_menu {
                            "⚙  Settings"
                        } else {
                            "⚙  Options"
                        }
                    }
                    MenuPage::Multiplayer => {
                        if self.in_main_menu {
                            "🌍  Multiplayer"
                        } else {
                            "🌍  Multijoueur"
                        }
                    }
                    _ => "⌨  Commandes",
                };
                let root = if self.in_main_menu { "Menu  ›" } else { "Pause  ›" };
                ui.horizontal(|ui| {
                    if ui
                        .add(SkinButton::new("⬅ Retour").kind(ButtonKind::Secondary).small())
                        .on_hover_text("Revenir au menu (Échap)")
                        .clicked()
                    {
                        self.menu_page = MenuPage::Main;
                    }
                    ui.add_space(4.0_f32);
                    ui.label(egui::RichText::new(root).size(13.0_f32).color(TEXT_DIM));
                    ui.label(egui::RichText::new(title).font(crate::ui_skin::title_font(19.0_f32)).color(GOLD_BRIGHT));
                });
                ornament(ui, inner_width);
            }
        }
    }

    /// Accueil du menu : menu principal au lancement ou menu de pause en partie
    pub(in crate::ui) fn draw_main_page(&mut self, ui: &mut egui::Ui, body_height: f32, action: &mut Option<UiAction>) {
        egui::ScrollArea::vertical().id_salt("pause_main_scroll").max_height(body_height).auto_shrink([false, true]).show(ui, |ui| {
            let size = egui::vec2(ui.available_width(), 48.0_f32);
            ui.spacing_mut().item_spacing.y = 4.0_f32;

            if self.in_main_menu {
                if menu_entry(ui, size, "▶   Single player", Some("Choisir une partie existante ou créer un monde")).clicked() {
                    self.singleplayer.refresh();
                    self.menu_page = MenuPage::Singleplayer;
                }
                if menu_entry(ui, size, "🌍   Multiplayer", Some("Choisir un serveur ou créer votre serveur")).clicked() {
                    self.singleplayer.refresh();
                    self.menu_page = MenuPage::Multiplayer;
                }
                if menu_entry(ui, size, "⚙   Settings", Some("Affichage, éclairage, son et commandes")).clicked() {
                    self.menu_page = MenuPage::Options;
                }
            } else {
                if menu_entry(ui, size, "▶   Reprendre la partie", None).clicked() {
                    self.set_settings_open(false);
                    *action = Some(UiAction::ResumeGame);
                }
                if menu_entry(ui, size, "🌍   Multijoueur", Some("Ouvrir sa partie au réseau local, rejoindre une partie")).clicked() {
                    self.menu_page = MenuPage::Multiplayer;
                }
                if menu_entry(ui, size, "⚙   Options", Some("Affichage, éclairage, nuages, rendu…")).clicked() {
                    self.menu_page = MenuPage::Options;
                }
                if menu_entry(ui, size, "⌨   Commandes", Some("Touches modifiables et sensibilité de la souris")).clicked() {
                    self.menu_page = MenuPage::Controls;
                }
                if menu_entry(ui, size, "🏠   Menu principal", Some("Enregistrer et revenir à l'accueil")).clicked() {
                    *action = Some(UiAction::ReturnToMainMenu);
                }
            }

            ui.add_space(2.0_f32);
            ui.separator();
            ui.add_space(2.0_f32);

            // Quitter enregistre le monde (si en partie) et ferme le jeu
            if ui
                .add(SkinButton::new(egui::RichText::new("🚪   Quitter le jeu").size(16.0_f32)).kind(ButtonKind::MenuDanger).min_size(size))
                .clicked()
            {
                *action = Some(UiAction::QuitGame);
            }
        });
    }

    /// Page Single player : création d'un nouveau monde et sélection/suppression des parties sauvegardées
    pub(in crate::ui) fn draw_singleplayer_page(&mut self, ui: &mut egui::Ui, body_height: f32, action: &mut Option<UiAction>) {
        egui::ScrollArea::vertical().id_salt("singleplayer_scroll").max_height(body_height).auto_shrink([false, true]).show(ui, |ui| {
            let sp = &mut self.singleplayer;
            if let Some(notice) = &sp.notice {
                ui.label(egui::RichText::new(notice).size(12.0_f32).color(DANGER));
                ui.add_space(4.0_f32);
            }

            caption(ui, "NOUVELLE PARTIE");
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Nom").color(TEXT_SOFT));
                ui.add(egui::TextEdit::singleline(&mut sp.new_name).hint_text("Nouveau monde").char_limit(32).desired_width(170.0_f32));
                ui.label(egui::RichText::new("Graine").color(TEXT_SOFT));
                ui.add(egui::TextEdit::singleline(&mut sp.new_seed).hint_text("Aléatoire").char_limit(32).desired_width(130.0_f32));
            });
            rules_picker(ui, &mut sp.new_rules);
            ui.add_space(4.0_f32);
            let create_btn = SkinButton::new(egui::RichText::new("▶   Créer et jouer").size(15.5_f32))
                .kind(ButtonKind::Menu)
                .min_size(egui::vec2(ui.available_width(), 42.0_f32));
            if ui.add(create_btn).clicked() {
                let seed = crate::saves::parse_seed_input(&sp.new_seed);
                let name = (!sp.new_name.trim().is_empty()).then(|| sp.new_name.trim().to_string());
                sp.selected_seed = seed;
                sp.selected_name = name;
                sp.selected_rules = Some(sp.new_rules);
                sp.notice = None;
                *action = Some(UiAction::PlaySoloWorld);
            }

            ui.add_space(8.0_f32);
            ui.horizontal(|ui| {
                caption(ui, "PARTIES EXISTANTES");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.add(SkinButton::new("↻ Actualiser").kind(ButtonKind::Secondary).small()).clicked() {
                        sp.refresh();
                    }
                });
            });

            if sp.worlds.is_empty() {
                ui.label(egui::RichText::new("Aucune partie sauvegardée pour le moment.").size(12.0_f32).color(TEXT_DIM));
                return;
            }

            let mut play: Option<(u64, String)> = None;
            let mut delete: Option<u64> = None;
            let mut arm_delete: Option<u64> = None;
            for world in &sp.worlds {
                let confirming = sp.confirm_delete == Some(world.seed);
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(egui::RichText::new(&world.name).strong().size(14.5_f32).color(TEXT_SOFT));
                        let cheats = if world.rules.cheats { " · triches" } else { "" };
                        let mut details = vec![format!("{}{cheats}", world.rules.mode.label()), format!("Graine #{}", world.seed)];
                        if let Some(hero) = &world.hero_name {
                            details.push(hero.clone());
                        }
                        if let Some(summary) = &world.hero_summary {
                            details.push(summary.clone());
                        }
                        if let Some(lvl) = world.level {
                            details.push(format!("Niv. {lvl}"));
                        }
                        ui.label(egui::RichText::new(details.join("  ·  ")).size(11.5_f32).color(TEXT_DIM));
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if confirming {
                            if ui.add(SkinButton::new("Annuler").kind(ButtonKind::Secondary).small()).clicked() {
                                arm_delete = Some(0);
                            }
                            if ui.add(SkinButton::new("Confirmer").kind(ButtonKind::MenuDanger).small()).clicked() {
                                delete = Some(world.seed);
                            }
                        } else {
                            if ui
                                .add(SkinButton::new("🗑").kind(ButtonKind::Secondary).small())
                                .on_hover_text("Supprimer cette partie")
                                .clicked()
                            {
                                arm_delete = Some(world.seed);
                            }
                            if ui.add(SkinButton::new("▶ Jouer").small()).clicked() {
                                play = Some((world.seed, world.name.clone()));
                            }
                        }
                    });
                });
                ui.separator();
            }

            if let Some(arm) = arm_delete {
                sp.confirm_delete = (arm != 0).then_some(arm);
            }
            if let Some((seed, name)) = play {
                sp.selected_seed = seed;
                sp.selected_name = Some(name);
                sp.selected_rules = None;
                sp.notice = None;
                *action = Some(UiAction::PlaySoloWorld);
            } else if let Some(seed) = delete {
                sp.delete_seed = Some(seed);
                sp.confirm_delete = None;
                *action = Some(UiAction::DeleteSoloWorld);
            }
        });
    }

    /// Page Multijoueur : nom du joueur, serveurs enregistrés, parties du réseau local, adresse
    /// saisie, et création/ouverture de serveur
    pub(in crate::ui) fn draw_multiplayer_page(&mut self, ui: &mut egui::Ui, body_height: f32, action: &mut Option<UiAction>) {
        egui::ScrollArea::vertical().id_salt("multiplayer_scroll").max_height(body_height).auto_shrink([false, true]).show(ui, |ui| {
            let in_main = self.in_main_menu;
            let saved_worlds = &self.singleplayer.worlds;
            let mp = &mut self.multiplayer;
            let size = egui::vec2(ui.available_width(), 44.0_f32);

            // État de la partie
            let (status, color) = match &mp.status {
                NetStatus::Solo => {
                    (if in_main { "Hors ligne — prêt à rejoindre ou héberger".to_string() } else { "Partie solo".to_string() }, TEXT_SOFT)
                }
                NetStatus::Connecting(addr) => (format!("Connexion à {addr}…"), GOLD_BRIGHT),
                NetStatus::Hosting { port } => (format!("Serveur actif sur le port {port}"), GOLD_BRIGHT),
                NetStatus::Online(addr) => (format!("En ligne sur {addr}"), GOLD_BRIGHT),
            };
            ui.horizontal(|ui| {
                if matches!(mp.status, NetStatus::Connecting(_)) {
                    ui.spinner();
                }
                ui.label(egui::RichText::new(status).size(14.5_f32).strong().color(color));
            });
            if let NetStatus::Hosting { .. } = mp.status {
                ui.label(
                    egui::RichText::new("Les joueurs du réseau local le voient dans leur page Multijoueur.").size(11.5_f32).color(TEXT_DIM),
                );
            }
            if let Some(notice) = &mp.notice {
                ui.label(egui::RichText::new(notice).size(12.0_f32).color(DANGER));
            }
            ui.add_space(4.0_f32);

            match mp.status {
                NetStatus::Solo => {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new("Votre nom").color(TEXT_SOFT));
                        ui.add(egui::TextEdit::singleline(&mut mp.pseudo).char_limit(24).desired_width(180.0_f32));
                    });
                    ui.add_space(4.0_f32);
                    let can_play = !mp.pseudo.trim().is_empty();
                    if !in_main {
                        let open = ui
                            .add_enabled(
                                can_play,
                                SkinButton::new(egui::RichText::new("🌍   Ouvrir au réseau local").size(15.5_f32))
                                    .kind(ButtonKind::Menu)
                                    .min_size(size),
                            )
                            .on_hover_text("Lance un serveur sur ce monde : les joueurs du réseau local peuvent vous rejoindre");
                        if open.clicked() {
                            *action = Some(UiAction::OpenToLan);
                        }
                    }

                    ui.add_space(6.0_f32);
                    caption(ui, "SERVEURS ENREGISTRÉS");
                    if mp.saved_servers.is_empty() {
                        ui.label(egui::RichText::new("Aucun serveur favori enregistré.").size(11.5_f32).color(TEXT_DIM));
                    } else {
                        let mut remove_idx: Option<usize> = None;
                        for (idx, server) in mp.saved_servers.iter().enumerate() {
                            ui.horizontal(|ui| {
                                ui.vertical(|ui| {
                                    ui.label(egui::RichText::new(&server.name).strong().color(TEXT_SOFT));
                                    ui.label(egui::RichText::new(&server.addr).monospace().size(11.0_f32).color(TEXT_DIM));
                                });
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if ui
                                        .add(SkinButton::new("✖").kind(ButtonKind::Secondary).small())
                                        .on_hover_text("Retirer des favoris")
                                        .clicked()
                                    {
                                        remove_idx = Some(idx);
                                    }
                                    if ui.add_enabled(can_play, SkinButton::new("▶ Rejoindre").small()).clicked() {
                                        mp.join_target = server.addr.clone();
                                        *action = Some(UiAction::JoinServer);
                                    }
                                });
                            });
                            ui.separator();
                        }
                        if let Some(idx) = remove_idx {
                            mp.saved_servers.remove(idx);
                            crate::saves::save_saved_servers(&mp.saved_servers);
                        }
                    }
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut mp.new_server_name).hint_text("Nom").char_limit(24).desired_width(120.0_f32),
                        );
                        ui.add(
                            egui::TextEdit::singleline(&mut mp.new_server_addr)
                                .hint_text(format!("ip:{}", herocraft_common::DEFAULT_PORT))
                                .char_limit(64)
                                .desired_width(175.0_f32),
                        );
                        let can_add = !mp.new_server_addr.trim().is_empty();
                        if ui.add_enabled(can_add, SkinButton::new("＋ Ajouter").kind(ButtonKind::Secondary).small()).clicked() {
                            let addr = crate::network::server_address(&mp.new_server_addr);
                            let name =
                                if mp.new_server_name.trim().is_empty() { addr.clone() } else { mp.new_server_name.trim().to_string() };
                            mp.saved_servers.push(crate::saves::SavedServer { name, addr });
                            crate::saves::save_saved_servers(&mp.saved_servers);
                            mp.new_server_name.clear();
                            mp.new_server_addr.clear();
                        }
                    });

                    ui.add_space(6.0_f32);
                    caption(ui, "PARTIES SUR LE RÉSEAU LOCAL");
                    if !mp.lan_search_ok {
                        ui.label(
                            egui::RichText::new("Recherche impossible : le port 7778 est déjà utilisé sur cette machine.")
                                .size(12.0_f32)
                                .color(TEXT_DIM),
                        );
                    } else if mp.lan_servers.is_empty() {
                        ui.horizontal(|ui| {
                            ui.spinner();
                            ui.label(egui::RichText::new("Recherche de parties…").size(12.0_f32).color(TEXT_DIM));
                        });
                    }
                    for server in &mp.lan_servers {
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.label(egui::RichText::new(&server.name).strong().color(TEXT_SOFT));
                                let players =
                                    if server.players == 1 { "1 joueur".to_string() } else { format!("{} joueurs", server.players) };
                                ui.label(
                                    egui::RichText::new(format!("{}  ·  {players}", server.addr))
                                        .monospace()
                                        .size(11.0_f32)
                                        .color(TEXT_DIM),
                                );
                            });
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.add_enabled(can_play, SkinButton::new("▶ Rejoindre").small()).clicked() {
                                    mp.join_target = server.addr.clone();
                                    *action = Some(UiAction::JoinServer);
                                }
                            });
                        });
                        ui.separator();
                    }

                    ui.add_space(6.0_f32);
                    caption(ui, "REJOINDRE PAR ADRESSE");
                    ui.horizontal(|ui| {
                        let field = ui.add(
                            egui::TextEdit::singleline(&mut mp.address)
                                .hint_text(format!("ip:{}", herocraft_common::DEFAULT_PORT))
                                .desired_width(220.0_f32),
                        );
                        let submit = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                        let can_join = can_play && !mp.address.trim().is_empty();
                        if (ui.add_enabled(can_join, SkinButton::new("▶ Se connecter").small()).clicked() || submit) && can_join {
                            mp.join_target = mp.address.trim().to_string();
                            *action = Some(UiAction::JoinServer);
                        }
                    });

                    if in_main {
                        ui.add_space(8.0_f32);
                        caption(ui, "CRÉER SON SERVEUR");
                        if !saved_worlds.is_empty() {
                            ui.horizontal(|ui| {
                                ui.label(egui::RichText::new("Monde existant").color(TEXT_SOFT));
                                egui::ComboBox::from_id_salt("host_existing_world").selected_text("Choisir une partie…").show_ui(
                                    ui,
                                    |ui| {
                                        for world in saved_worlds {
                                            let label = format!("{} (#{})", world.name, world.seed);
                                            if ui.selectable_label(false, label).clicked() {
                                                mp.host_name = world.name.clone();
                                                mp.host_seed = world.seed.to_string();
                                            }
                                        }
                                    },
                                );
                            });
                        }
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new("Nom").color(TEXT_SOFT));
                            ui.add(
                                egui::TextEdit::singleline(&mut mp.host_name)
                                    .hint_text("Monde de Héros")
                                    .char_limit(32)
                                    .desired_width(145.0_f32),
                            );
                            ui.label(egui::RichText::new("Graine").color(TEXT_SOFT));
                            ui.add(
                                egui::TextEdit::singleline(&mut mp.host_seed)
                                    .hint_text("Aléatoire")
                                    .char_limit(24)
                                    .desired_width(100.0_f32),
                            );
                            ui.label(egui::RichText::new("Port").color(TEXT_SOFT));
                            ui.add(
                                egui::TextEdit::singleline(&mut mp.host_port)
                                    .hint_text(herocraft_common::DEFAULT_PORT.to_string())
                                    .char_limit(6)
                                    .desired_width(58.0_f32),
                            );
                        });
                        rules_picker(ui, &mut mp.host_rules);
                        ui.label(egui::RichText::new("Un monde existant garde son mode et ses triches.").size(11.0_f32).color(TEXT_DIM));
                        ui.add_space(4.0_f32);
                        let host_btn = SkinButton::new(egui::RichText::new("🌍   Créer et lancer le serveur").size(15.0_f32))
                            .kind(ButtonKind::Menu)
                            .min_size(size);
                        if ui
                            .add_enabled(can_play, host_btn)
                            .on_hover_text("Démarre un serveur sur cette machine, l'annonce sur le LAN et vous y connecte")
                            .clicked()
                        {
                            *action = Some(UiAction::CreateServer);
                        }
                    }
                }
                NetStatus::Connecting(_) => {}
                NetStatus::Hosting { .. } | NetStatus::Online(_) => {
                    let label = if matches!(mp.status, NetStatus::Hosting { .. }) {
                        "✖   Fermer la partie au réseau local"
                    } else {
                        "🚪   Se déconnecter"
                    };
                    let leave = ui
                        .add(SkinButton::new(egui::RichText::new(label).size(16.0_f32)).kind(ButtonKind::MenuDanger).min_size(size))
                        .on_hover_text(if in_main { "Arrête le serveur" } else { "Revient à la partie solo" });
                    if leave.clicked() {
                        *action = Some(UiAction::LeaveServer);
                    }
                }
            }
        });
    }

    /// Sous-menu Options : onglets latéraux (ou en bandeau sur écran étroit) et réglages défilants
    pub(in crate::ui) fn draw_options_page(
        &mut self,
        ui: &mut egui::Ui,
        inner_width: f32,
        body_height: f32,
        action: &mut Option<UiAction>,
    ) {
        let wide = inner_width >= OPTIONS_SIDEBAR_MIN_WIDTH;

        if wide {
            let row = ui.horizontal_top(|ui| {
                ui.allocate_ui_with_layout(
                    egui::vec2(OPTIONS_SIDEBAR_WIDTH, body_height),
                    egui::Layout::top_down_justified(egui::Align::LEFT),
                    |ui| {
                        egui::ScrollArea::vertical()
                            .id_salt("options_tabs_scroll")
                            .max_height(body_height)
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 2.0_f32;
                                for tab in OptionsTab::ALL {
                                    let text = egui::RichText::new(format!("{}  {}", tab.icon(), tab.label())).size(15.0_f32);
                                    let response = ui.add(
                                        SkinButton::new(text)
                                            .kind(ButtonKind::ListItem)
                                            .selected(self.options_tab == tab)
                                            .min_size(egui::vec2(ui.available_width(), 34.0_f32)),
                                    );
                                    if response.on_hover_text(tab.subtitle()).clicked() {
                                        self.options_tab = tab;
                                    }
                                }
                                ui.add_space(4.0_f32);
                                ui.separator();
                                ui.add_space(4.0_f32);
                                if ui
                                    .add(
                                        SkinButton::new(egui::RichText::new("⌨  Commandes").size(15.0_f32))
                                            .kind(ButtonKind::ListItem)
                                            .min_size(egui::vec2(ui.available_width(), 34.0_f32)),
                                    )
                                    .on_hover_text("Touches modifiables et sensibilité de la souris")
                                    .clicked()
                                {
                                    self.menu_page = MenuPage::Controls;
                                }
                            });
                    },
                );
                // Espace pour le filet vertical, tracé après coup à la hauteur exacte de la rangée
                // (un Separator vertical prendrait toute la hauteur disponible et ferait grandir le menu)
                ui.add_space(12.0_f32);
                let content_width = ui.available_width();
                ui.vertical(|ui| {
                    ui.set_width(content_width);
                    self.draw_options_content(ui, content_width, body_height, action);
                });
            });
            let x = row.response.rect.left() + OPTIONS_SIDEBAR_WIDTH + 2.0_f32 + ui.spacing().item_spacing.x;
            ui.painter().vline(x, row.response.rect.y_range(), egui::Stroke::new(1.0_f32, GOLD.gamma_multiply(0.35_f32)));
        } else {
            let top = ui.cursor().top();
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(4.0_f32, 4.0_f32);
                for tab in OptionsTab::ALL {
                    let selected = self.options_tab == tab;
                    let text = if selected { format!("{} {}", tab.icon(), tab.label()) } else { tab.icon().to_string() };
                    if ui
                        .add(SkinButton::new(text).kind(ButtonKind::Secondary).selected(selected).small())
                        .on_hover_text(tab.label())
                        .clicked()
                    {
                        self.options_tab = tab;
                    }
                }
                if ui.add(SkinButton::new("⌨").kind(ButtonKind::Secondary).small()).on_hover_text("Commandes").clicked() {
                    self.menu_page = MenuPage::Controls;
                }
            });
            ui.separator();
            let remaining = (body_height - (ui.cursor().top() - top)).max(60.0_f32);
            self.draw_options_content(ui, inner_width, remaining, action);
        }
    }

    /// Réglages de l'onglet courant, dans une zone défilante
    pub(in crate::ui) fn draw_options_content(&mut self, ui: &mut egui::Ui, width: f32, height: f32, action: &mut Option<UiAction>) {
        let tab = self.options_tab;
        let top = ui.cursor().top();
        ui.label(
            egui::RichText::new(format!("{}  {}", tab.icon(), tab.label())).font(crate::ui_skin::title_font(18.0_f32)).color(GOLD_BRIGHT),
        );
        ui.add_space(-6.0_f32);
        ui.label(egui::RichText::new(tab.subtitle()).size(11.0_f32).color(TEXT_DIM));
        ui.add_space(2.0_f32);

        let scroll_height = (height - (ui.cursor().top() - top)).max(24.0_f32);
        egui::ScrollArea::vertical()
            .id_salt(("options_content_scroll", tab))
            .max_height(scroll_height)
            .min_scrolled_height(scroll_height)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                // Curseurs aussi larges que possible sans déborder (libellés ~45 %, valeur ~60 pt)
                ui.spacing_mut().slider_width = (width * 0.55_f32 - 70.0_f32).clamp(80.0_f32, 240.0_f32);
                ui.add_space(4.0_f32);
                match tab {
                    OptionsTab::Display => self.draw_display_tab(ui, action),
                    OptionsTab::Lighting => self.draw_lighting_tab(ui),
                    OptionsTab::Clouds => self.draw_clouds_tab(ui),
                    OptionsTab::Hdr => self.draw_hdr_tab(ui),
                    OptionsTab::Shadows => self.draw_shadows_tab(ui),
                    OptionsTab::Atmosphere => self.draw_atmosphere_tab(ui),
                    OptionsTab::Audio => self.draw_audio_tab(ui, action),
                }
                ui.add_space(6.0_f32);
            });
    }

    pub(in crate::ui) fn draw_display_tab(&mut self, ui: &mut egui::Ui, action: &mut Option<UiAction>) {
        let quality = self.graphics_quality();
        let mut chosen = None;
        settings_grid(ui, "display_grid", |ui| {
            row_label(ui, "Qualité graphique", "Règle d'un coup les ombres, les rayons crépusculaires, le bloom et la distance de détail");
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0_f32;
                for q in GraphicsQuality::ALL {
                    if ui.add(SkinButton::new(q.label()).kind(ButtonKind::Secondary).selected(quality == Some(q)).small()).clicked()
                        && quality != Some(q)
                    {
                        chosen = Some(q);
                    }
                }
                if quality.is_none() {
                    ui.label(egui::RichText::new("Personnalisée").size(11.0_f32).color(TEXT_DIM));
                }
            });
            ui.end_row();

            row_label(
                ui,
                "Anticrénelage (MSAA 4×)",
                "Lisse les bords du relief ; coûteux sur une puce graphique intégrée, où il est coupé par défaut",
            );
            toggle_switch(ui, &mut self.video_settings.msaa);
            ui.end_row();

            row_label(ui, "Synchronisation verticale", "Aligne les images sur l'écran pour éviter les déchirures");
            if toggle_switch(ui, &mut self.video_settings.vsync).changed() {
                *action = Some(UiAction::ToggleVsync);
            }
            ui.end_row();

            row_label(ui, "Plein écran", "Plein écran sans bordure sur le moniteur courant");
            if toggle_switch(ui, &mut self.video_settings.fullscreen).changed() {
                *action = Some(UiAction::ToggleFullscreen);
            }
            ui.end_row();

            row_label(ui, "Distance de détail (LOD)", "Distance à laquelle le terrain garde sa pleine résolution");
            let lod_choices =
                [(LodDistanceSetting::Courte, "Courte"), (LodDistanceSetting::Normale, "Normale"), (LodDistanceSetting::Elevee, "Élevée")];
            if choice_row(ui, &mut self.video_settings.lod_distance, &lod_choices) {
                *action = Some(UiAction::SetLodDistance);
            }
            ui.end_row();

            row_label(
                ui,
                "Précision du relief lointain",
                "Distance jusqu'à laquelle le terrain lointain garde l'allure des blocs proches (textures, arbres) : Normale : couleurs seules (léger), Ultra : ~380 blocs puis arbres simplifiés jusqu'à ~770, 1:1 : ~1 300 (test, très lourd)",
            );
            let precision_choices = LodPrecisionSetting::ALL.map(|p| (p, p.label()));
            if choice_row(ui, &mut self.video_settings.lod_precision, &precision_choices) {
                *action = Some(UiAction::SetLodPrecision);
            }
            ui.end_row();

            row_label(ui, "Limite d'images", "Plafond d'images par seconde (s'ajoute à la V-Sync)");
            let fps_choices = [FpsLimitSetting::Fps60, FpsLimitSetting::Fps120, FpsLimitSetting::Unlimited].map(|f| (f, f.label()));
            if choice_row(ui, &mut self.video_settings.fps_limit, &fps_choices) {
                *action = Some(UiAction::SetFpsLimit);
            }
            ui.end_row();

            slider_row(
                ui,
                "Aplatissement de l'horizon",
                &mut self.video_settings.flattening,
                0.0..=1.0,
                "Vue au sol : la planète est dessinée moins courbe pour voir plus loin (0 = vraie courbure)",
            );
        });
        if let Some(q) = chosen
            && self.apply_graphics_quality(q)
        {
            *action = Some(UiAction::SetLodDistance);
        }
        ui.add_space(4.0_f32);
        ui.label(
            egui::RichText::new(format!("Détail actuel : {}", self.video_settings.lod_distance.label())).size(11.0_f32).color(TEXT_DIM),
        );
    }

    pub(in crate::ui) fn draw_lighting_tab(&mut self, ui: &mut egui::Ui) {
        let l = &mut self.lighting_settings;
        settings_grid(ui, "lighting_grid", |ui| {
            slider_row(ui, "Lumière du Soleil", &mut l.sun_intensity, 0.0..=3.0, "Multiplicateur de la lumière directe du Soleil");
            slider_row(ui, "Lumière de la Lune", &mut l.moon_intensity, 0.0..=3.0, "Clarté bleutée des nuits de pleine lune");
            slider_row(ui, "Ambiance de jour", &mut l.day_ambient, 0.0..=3.0, "Lumière diffuse du ciel en journée");
            slider_row(ui, "Ambiance de nuit", &mut l.night_ambient, 0.0..=4.0, "Obscurité nocturne et éclat des étoiles");
            slider_row(ui, "Vitesse céleste", &mut l.moon_speed, 0.0..=5.0, "Jour de 20 min, Lune de 21 min à 1.0 ; 0 fige le ciel");
        });
        if reset_button(ui, "Réinitialiser l'éclairage") {
            let fog = self.lighting_settings.fog_intensity;
            let clouds = self.lighting_settings.cloud_density;
            self.lighting_settings = LightingSettings::default();
            // La brume (onglet Atmosphère) et la densité des nuages ont leur propre onglet
            self.lighting_settings.fog_intensity = fog;
            self.lighting_settings.cloud_density = clouds;
        }
    }

    pub(in crate::ui) fn draw_clouds_tab(&mut self, ui: &mut egui::Ui) {
        let c = &mut self.cloud_settings;
        let mut density_changed = false;
        settings_grid(ui, "clouds_grid", |ui| {
            density_changed = slider_row(ui, "Densité", &mut c.density, 0.0..=2.0, "Couverture nuageuse ; 0 retire les nuages").changed();
            slider_row(ui, "Rondeur des arêtes", &mut c.roundness, 0.05..=0.55, "Arrondi des cubes de nuage (style marshmallow)");
            slider_row(ui, "Ombrage de sous-face", &mut c.shadow_intensity, 0.0..=2.0, "Teinte violacée sous les nuages");
            slider_row(ui, "Éclat au couchant", &mut c.sunset_glow, 0.0..=2.0, "Lueur chaude quand le Soleil est bas");
            slider_row(ui, "Grain mat", &mut c.micro_noise, 0.0..=1.0, "Micro-texture de surface");
        });
        if density_changed {
            self.lighting_settings.cloud_density = self.cloud_settings.density;
        }
        if reset_button(ui, "Réinitialiser les nuages") {
            self.cloud_settings = CloudSettings::default();
            self.lighting_settings.cloud_density = self.cloud_settings.density;
        }
    }

    pub(in crate::ui) fn draw_hdr_tab(&mut self, ui: &mut egui::Ui) {
        let p = &mut self.post_settings;
        settings_grid(ui, "hdr_grid", |ui| {
            slider_row(ui, "Exposition (EV)", &mut p.exposure_ev, -3.0..=3.0, "Éclaircit ou assombrit toute l'image");

            row_label(ui, "Courbe de tons", "Conversion des lumières HDR vers l'écran");
            egui::ComboBox::from_id_salt("tonemapper").selected_text(p.tonemapper.label()).show_ui(ui, |ui| {
                for t in Tonemapper::ALL {
                    ui.selectable_value(&mut p.tonemapper, t, t.label());
                }
            });
            ui.end_row();

            row_label(ui, "Bloom", "Halo lumineux autour des sources très vives");
            toggle_switch(ui, &mut p.bloom_enabled);
            ui.end_row();

            let enabled = p.bloom_enabled;
            slider_row_enabled(ui, enabled, "   Intensité", &mut p.bloom_intensity, 0.0..=1.0, "Part du halo ajoutée à l'image");
            slider_row_enabled(
                ui,
                enabled,
                "   Seuil",
                &mut p.bloom_threshold,
                0.0..=8.0,
                "Luminance à partir de laquelle un pixel diffuse",
            );
            slider_row_enabled(ui, enabled, "   Douceur", &mut p.bloom_knee, 0.0..=3.0, "Largeur de la transition autour du seuil");
        });
        if reset_button(ui, "Réinitialiser le rendu HDR") {
            self.post_settings = PostSettings::default();
        }
    }

    pub(in crate::ui) fn draw_shadows_tab(&mut self, ui: &mut egui::Ui) {
        let s = &mut self.shadow_settings;
        settings_grid(ui, "shadows_grid", |ui| {
            row_label(ui, "Ombres du soleil", "Ombres portées du relief");
            toggle_switch(ui, &mut s.enabled);
            ui.end_row();

            slider_row_enabled(
                ui,
                s.enabled,
                "   Force du relief",
                &mut s.strength,
                0.0..=1.0,
                "Part de la lumière directe retirée à l'ombre",
            );

            row_label(ui, "Ombres des nuages", "Les nuages assombrissent le sol");
            ui.add_enabled_ui(s.enabled, |ui| toggle_switch(ui, &mut s.cloud_shadows));
            ui.end_row();

            let clouds_on = s.enabled && s.cloud_shadows;
            slider_row_enabled(
                ui,
                clouds_on,
                "   Force sous les nuages",
                &mut s.cloud_strength,
                0.0..=1.0,
                "Part de la lumière directe retirée sous un nuage",
            );

            row_label(
                ui,
                "Ombres fines",
                "Cartes d'ombre deux fois plus précises et bords plus doux ; coupé, les ombres coûtent bien moins cher (puces intégrées)",
            );
            ui.add_enabled_ui(s.enabled, |ui| toggle_switch(ui, &mut s.fine));
            ui.end_row();
        });
        if reset_button(ui, "Réinitialiser les ombres") {
            self.shadow_settings = ShadowSettings::for_gpu(self.integrated_gpu);
        }
    }

    pub(in crate::ui) fn draw_atmosphere_tab(&mut self, ui: &mut egui::Ui) {
        let a = &mut self.atmosphere_settings;
        let fog = &mut self.lighting_settings.fog_intensity;
        settings_grid(ui, "atmosphere_grid", |ui| {
            slider_row(
                ui,
                "Densité de l'air",
                &mut a.air_density,
                0.2..=3.0,
                "Diffusion de Rayleigh : bleu du ciel, rougeoiement du couchant",
            );
            slider_row(ui, "Halo solaire", &mut a.sun_halo, 0.0..=0.95, "Resserre la brume lumineuse autour du Soleil");
            slider_row(ui, "Brume", fog, 0.0..=2.0, "Voile de distance sur le relief lointain");

            row_label(ui, "Rayons crépusculaires", "Puits de lumière découpés par le relief et les nuages");
            toggle_switch(ui, &mut a.god_rays);
            ui.end_row();

            slider_row_enabled(
                ui,
                a.god_rays,
                "   Intensité",
                &mut a.god_rays_intensity,
                0.0..=4.0,
                "1 = physique ; au-delà, rayons accentués",
            );

            row_label(
                ui,
                "   Rayons fins",
                "Calcul à demi-résolution sur 28 pas ; coupé, au quart de la résolution sur 14 pas, environ 8 fois moins cher",
            );
            ui.add_enabled_ui(a.god_rays, |ui| toggle_switch(ui, &mut a.god_rays_fine));
            ui.end_row();
        });
        if reset_button(ui, "Réinitialiser l'atmosphère") {
            self.atmosphere_settings = AtmosphereSettings::for_gpu(self.integrated_gpu);
            self.lighting_settings.fog_intensity = LightingSettings::default().fog_intensity;
        }
    }

    pub(in crate::ui) fn draw_audio_tab(&mut self, ui: &mut egui::Ui, action: &mut Option<UiAction>) {
        let a = &mut self.audio_settings;
        let mut changed = false;
        settings_grid(ui, "audio_grid", |ui| {
            row_label(ui, "Couper le son", "Silence complet, les volumes sont gardés");
            changed |= toggle_switch(ui, &mut a.muted).changed();
            ui.end_row();

            let enabled = !a.muted;
            changed |= volume_row(ui, enabled, "Volume général", &mut a.master, "Volume de tous les sons du jeu");
            changed |= volume_row(ui, enabled, "   Bruitages", &mut a.effects, "Pas, sauts, blocs cassés et posés");
            changed |= volume_row(ui, enabled, "   Ambiance", &mut a.ambience, "Vent, oiseaux le jour, grillons la nuit");
        });
        if reset_button(ui, "Réinitialiser le son") {
            self.audio_settings.reset();
            changed = true;
        }
        if changed {
            self.audio_settings.save();
            *action = Some(UiAction::PreviewSound);
        }
    }

    /// Pied de page : rappel de la touche Échap et action globale de la page
    pub(in crate::ui) fn draw_menu_footer(&mut self, ui: &mut egui::Ui, page: MenuPage, action: &mut Option<UiAction>) {
        ui.add_space(2.0_f32);
        ui.separator();
        ui.horizontal(|ui| {
            if !(self.in_main_menu && page == MenuPage::Main) {
                let hint = if page == MenuPage::Main { "reprendre" } else { "retour" };
                keycap(ui, "Échap");
                ui.label(egui::RichText::new(hint).size(11.0_f32).color(TEXT_DIM));
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| match page {
                MenuPage::Main => {
                    if self.in_main_menu {
                        if ui
                            .add(SkinButton::new("🎬 Revoir la Genèse").kind(ButtonKind::Secondary).small())
                            .on_hover_text("Relancer la cinématique d'ouverture")
                            .clicked()
                        {
                            *action = Some(UiAction::ReplayGenesis);
                        }
                    } else {
                        ui.label(egui::RichText::new(format!("Monde #{}", self.current_seed)).monospace().size(11.0_f32).color(TEXT_DIM));
                    }
                }
                MenuPage::Singleplayer => {
                    let count = self.singleplayer.worlds.len();
                    let text = if count == 1 { "1 partie".to_string() } else { format!("{count} parties") };
                    ui.label(egui::RichText::new(text).size(11.0_f32).color(TEXT_DIM));
                }
                MenuPage::Options => {
                    if ui
                        .add(SkinButton::new("↺ Tout le rendu par défaut").kind(ButtonKind::Secondary).small())
                        .on_hover_text("Éclairage, nuages, HDR, ombres et atmosphère (l'affichage est conservé)")
                        .clicked()
                    {
                        self.lighting_settings = LightingSettings::default();
                        self.cloud_settings = CloudSettings::default();
                        self.post_settings = PostSettings::default();
                        self.shadow_settings = ShadowSettings::for_gpu(self.integrated_gpu);
                        self.atmosphere_settings = AtmosphereSettings::for_gpu(self.integrated_gpu);
                    }
                }
                MenuPage::Multiplayer => {
                    if !self.in_main_menu {
                        ui.label(egui::RichText::new(format!("Monde #{}", self.current_seed)).monospace().size(11.0_f32).color(TEXT_DIM));
                    }
                }
                MenuPage::Controls => {
                    if !self.in_main_menu && ui.add(SkinButton::new("▶ Reprendre").small()).clicked() {
                        self.set_settings_open(false);
                        *action = Some(UiAction::ResumeGame);
                    }
                }
            });
        });
    }
}

impl UiState {
    /// Page Commandes : touches modifiables par clic, réglages de la souris et raccourcis fixes
    pub(in crate::ui) fn draw_controls_page(&mut self, ui: &mut egui::Ui, body_height: f32) {
        egui::ScrollArea::vertical().id_salt("controls_scroll").max_height(body_height).auto_shrink([false, true]).show(ui, |ui| {
            ui.label(
                egui::RichText::new("Cliquez sur une touche puis appuyez sur la nouvelle (Échap pour annuler).")
                    .size(11.5_f32)
                    .color(TEXT_DIM),
            );
            if let Some(notice) = &self.rebind_notice {
                ui.label(egui::RichText::new(notice).size(11.5_f32).color(GOLD));
            }

            // Une seule grille pour toutes les sections : la colonne des touches reste alignée
            let zoom_key = self.controls.action_key_label(Action::ZoomModifier);
            let mut save = false;
            egui::Grid::new("controls_grid").num_columns(2).spacing([24.0_f32, 6.0_f32]).min_col_width(130.0_f32).show(ui, |ui| {
                for (title, actions) in ACTION_GROUPS {
                    section_row(ui, title);
                    for &action in actions {
                        ui.label(egui::RichText::new(action.label()).color(TEXT_SOFT));
                        let listening = self.rebinding == Some(action);
                        let text = if listening { "…".to_string() } else { self.controls.action_key_label(action) };
                        let response = keycap_button(ui, &text, listening).on_hover_text(if listening {
                            "Appuyez sur la nouvelle touche"
                        } else {
                            "Changer la touche"
                        });
                        if response.clicked() {
                            self.rebinding = if listening { None } else { Some(action) };
                            self.rebind_notice = None;
                        }
                        ui.end_row();
                    }
                }

                section_row(ui, "BARRE D'OBJETS");
                fixed_control_row(ui, &["1", "…", "9"], "Choisir une case");
                fixed_control_row(ui, &["Molette"], "Case précédente / suivante");

                section_row(ui, "SOURIS");
                fixed_control_row(ui, &["Souris"], "Regarder autour (au sol)");
                fixed_control_row(ui, &["Clic gauche"], "Casser le bloc visé (il tombe, à ramasser)");
                fixed_control_row(ui, &["Clic droit"], "Poser le bloc de la case choisie");
                fixed_control_row(ui, &[zoom_key.as_str(), "Molette"], "Zoom, du sol à l'orbite");
                fixed_control_row(ui, &["Clic", "glisser"], "Tourner la planète (vue satellite)");

                row_label(ui, "Sensibilité", "Vitesse de rotation de la vue à la souris");
                let sensitivity = ui.add(egui::Slider::new(&mut self.controls.mouse_sensitivity, 0.1..=5.0).fixed_decimals(2));
                ui.end_row();

                row_label(ui, "Inverser l'axe vertical", "Pousser la souris vers l'avant baisse le regard");
                let invert = toggle_switch(ui, &mut self.controls.invert_y);
                ui.end_row();

                // Le curseur n'enregistre qu'au relâchement, pas à chaque image du glisser
                save = sensitivity.drag_stopped() || (sensitivity.changed() && !sensitivity.dragged()) || invert.changed();

                section_row(ui, "SYSTÈME");
                fixed_control_row(ui, &["Échap"], "Menu de pause / revenir en arrière");
                fixed_control_row(ui, &["F9"], "Écrire le rapport de profilage");
            });
            if save {
                self.controls.save();
            }

            if reset_button(ui, "Touches et souris par défaut") {
                self.controls.reset_bindings();
                self.controls.mouse_sensitivity = 1.0;
                self.controls.invert_y = false;
                self.rebinding = None;
                self.rebind_notice = None;
                self.controls.save();
            }
        });
    }
}
