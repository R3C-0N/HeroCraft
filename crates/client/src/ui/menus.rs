use super::*;
use crate::ui_skin::{strong_font, title_font};
use rpg_style::{
    AMETHYST_BORDER, AMETHYST_GLOW, BADGE_BLUE_BG, BADGE_BLUE_BORDER, BADGE_BLUE_TEXT, BRASS, BRASS_BRIGHT, BRASS_DIM, CodexAccent,
    CodexFrame, OBSIDIAN_CARD, OBSIDIAN_DEEP, OBSIDIAN_ROW, OBSIDIAN_ROW_HOVER, RpgButtonStyle, RpgIcon, paint_arcane_filigree_divider,
    paint_diamond, paint_filigree_divider, paint_rpg_icon, paint_world_medallion, rpg_badge, rpg_button, rpg_floating_menu_button,
    rpg_floating_plaque_button, rpg_floating_primary_card, rpg_text_input,
};

fn options_tab_icon(tab: OptionsTab) -> RpgIcon {
    match tab {
        OptionsTab::Display => RpgIcon::Display,
        OptionsTab::Lighting => RpgIcon::Lighting,
        OptionsTab::Clouds => RpgIcon::Clouds,
        OptionsTab::Hdr => RpgIcon::Hdr,
        OptionsTab::Shadows => RpgIcon::Shadows,
        OptionsTab::Atmosphere => RpgIcon::Atmosphere,
        OptionsTab::Audio => RpgIcon::Audio,
    }
}

fn options_chapter_label(page: MenuPage, tab: OptionsTab) -> &'static str {
    if page == MenuPage::Controls {
        return "CONTRÔLES · VIII / VIII";
    }
    match tab {
        OptionsTab::Display => "GRAPHISMES · I / VIII",
        OptionsTab::Lighting => "GRAPHISMES · II / VIII",
        OptionsTab::Clouds => "GRAPHISMES · III / VIII",
        OptionsTab::Hdr => "GRAPHISMES · IV / VIII",
        OptionsTab::Shadows => "GRAPHISMES · V / VIII",
        OptionsTab::Atmosphere => "GRAPHISMES · VI / VIII",
        OptionsTab::Audio => "AUDIO · VII / VIII",
    }
}

fn draw_filigree_bar(ui: &mut egui::Ui, width: f32, accent: CodexAccent) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(width.max(16.0_f32), 10.0_f32), egui::Sense::hover());
    paint_filigree_divider(ui.painter(), rect, accent);
}

fn draw_logo_banner(ui: &mut egui::Ui, max_w: f32, max_h: f32, ignite: Option<f32>) {
    let skin = crate::ui_skin::skin(ui.ctx());
    let tex = skin.texture(crate::ui_skin::Tex::Logo);
    let [tw, th] = tex.size().map(|v| v as f32);
    let aspect = tw / th.max(1.0_f32);
    let mut w = (max_w * 0.46_f32).clamp(180.0_f32, 520.0_f32).min(max_w);
    let mut h = w / aspect;
    if h > max_h {
        h = max_h.max(24.0_f32);
        w = h * aspect;
    }
    let (rect, _) = ui.allocate_exact_size(egui::vec2(w, h), egui::Sense::hover());
    let full = egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0_f32, 1.0_f32));
    let Some(progress) = ignite.filter(|p| *p < 1.0_f32) else {
        ui.painter().image(tex.id(), rect.translate(egui::vec2(0.0_f32, 3.0_f32)), full, egui::Color32::from_black_alpha(110));
        ui.painter().image(tex.id(), rect, full, egui::Color32::WHITE);
        return;
    };
    paint_title_ignition(ui.painter(), tex.id(), rect, progress, ui.ctx().input(|i| i.time) as f32);
}

/// Le titre s'allume derrière une étincelle qui le parcourt de gauche à droite : à sa gauche, le
/// titre en couleurs ; à sa droite, une ombre à peine visible
fn paint_title_ignition(painter: &egui::Painter, tex: egui::TextureId, rect: egui::Rect, progress: f32, time: f32) {
    let p = progress.clamp(0.0_f32, 1.0_f32);
    // Le bord allumé avance vite au début, ralentit à la fin
    let lit = 1.0_f32 - (1.0_f32 - p).powi(2);
    let x = rect.left() + rect.width() * lit;
    let uv = |a: f32, b: f32| egui::Rect::from_min_max(egui::pos2(a, 0.0_f32), egui::pos2(b, 1.0_f32));
    let part = |a: f32, b: f32| {
        egui::Rect::from_min_max(
            egui::pos2(rect.left() + rect.width() * a, rect.top()),
            egui::pos2(rect.left() + rect.width() * b, rect.bottom()),
        )
    };
    painter.image(tex, part(0.0_f32, 1.0_f32), uv(0.0_f32, 1.0_f32), egui::Color32::from_white_alpha(18));
    if lit > 0.0_f32 {
        painter.image(
            tex,
            part(0.0_f32, lit).translate(egui::vec2(0.0_f32, 3.0_f32)),
            uv(0.0_f32, lit),
            egui::Color32::from_black_alpha(110),
        );
        painter.image(tex, part(0.0_f32, lit), uv(0.0_f32, lit), egui::Color32::WHITE);
    }
    // L'étincelle : un cœur blanc dans un halo orangé, qui sautille sur la ligne du titre
    let y = rect.center().y + (time * 23.0_f32).sin() * rect.height() * 0.12_f32 + (lit * 17.0_f32).sin() * rect.height() * 0.08_f32;
    let fade = (1.0_f32 - p).min(p * 6.0_f32).clamp(0.0_f32, 1.0_f32);
    let spark = egui::pos2(x, y);
    for (radius, alpha) in [(30.0_f32, 34.0_f32), (17.0_f32, 80.0_f32), (9.0_f32, 160.0_f32)] {
        let a = (alpha * fade) as u8;
        painter.circle_filled(spark, radius * rect.height() / 110.0_f32, egui::Color32::from_rgba_unmultiplied(255, 150, 50, a));
    }
    painter.circle_filled(
        spark,
        3.5_f32 * rect.height() / 110.0_f32,
        egui::Color32::from_rgba_unmultiplied(255, 250, 225, (255.0_f32 * fade) as u8),
    );
    // Escarbilles qui retombent derrière elle
    for i in 0..9 {
        let k = i as f32;
        let age = ((time * 1.7_f32 + k * 0.113_f32).fract()) * 0.6_f32;
        let origin_x = x - rect.width() * age * 0.18_f32 * (0.5_f32 + 0.5_f32 * (k * 1.7_f32).sin().abs());
        let fall = age * age * rect.height() * 1.4_f32 + (k * 2.3_f32).cos() * rect.height() * 0.1_f32;
        let a = ((1.0_f32 - age / 0.6_f32) * 220.0_f32 * fade) as u8;
        painter.circle_filled(egui::pos2(origin_x, y + fall), 1.6_f32, egui::Color32::from_rgba_unmultiplied(255, 190, 90, a));
    }
}

impl UiState {
    /// Menu principal (écrans 01–03, 04–11) et menu de pause en partie (écran 20)
    pub(in crate::ui) fn draw_pause_menu(&mut self, ctx: &egui::Context, action: &mut Option<UiAction>) {
        let page = self.menu_page;
        if self.in_main_menu && page == MenuPage::Main {
            self.draw_main_title_screen(ctx, action);
            return;
        }
        match page {
            MenuPage::Main => self.draw_ingame_pause_panel(ctx, action),
            MenuPage::Singleplayer => self.draw_singleplayer_codex(ctx, action),
            MenuPage::Multiplayer => self.draw_multiplayer_codex(ctx, action),
            MenuPage::Options | MenuPage::Controls => self.draw_options_sanctuary(ctx, page, action),
        }
    }

    /// 01 · Menu principal : logo pixel art, pile flottante translucide à droite, version en bas à
    /// gauche et « Revoir la Genèse » en bas à droite
    fn draw_main_title_screen(&mut self, ctx: &egui::Context, action: &mut Option<UiAction>) {
        let screen = ctx.content_rect();
        let avail_w = (screen.width() - 2.0_f32 * SCREEN_MARGIN).max(240.0_f32);
        let avail_h = (screen.height() - 2.0_f32 * SCREEN_MARGIN).max(200.0_f32);
        let wide = avail_w >= 860.0_f32 && avail_h >= 480.0_f32;
        let version = concat!("Alpha v", env!("CARGO_PKG_VERSION"));
        // Le titre s'allume une fois, peu après l'ouverture du menu
        let now = ctx.input(|i| i.time);
        let title_ignition = ((now - *self.title_lit_at.get_or_insert(now)) as f32 - 0.6_f32) / 1.8_f32;

        let area = egui::Area::new(egui::Id::unique(("pause_menu", MenuPage::Main))).order(egui::Order::Foreground);
        let area = if wide {
            area.fixed_pos(egui::pos2(screen.left() + SCREEN_MARGIN, screen.top() + SCREEN_MARGIN))
        } else {
            area.anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        };
        area.show(ctx, |ui| {
            if wide {
                let box_w = avail_w;
                let box_h = avail_h;
                let stack_w = (box_w * 0.29_f32).clamp(320.0_f32, 384.0_f32).min(box_w);
                let right_pad = (box_w * 0.065_f32).clamp(24.0_f32, 96.0_f32);
                let left_offset = (box_w - stack_w - right_pad).max(0.0_f32);
                let footer_h = 44.0_f32;

                ui.allocate_ui_with_layout(egui::vec2(box_w, box_h), egui::Layout::top_down(egui::Align::LEFT), |ui| {
                    ui.set_min_size(egui::vec2(box_w, box_h));
                    ui.set_max_size(egui::vec2(box_w, box_h));
                    let origin = ui.cursor().min;

                    ui.add_space((box_h * 0.08_f32).clamp(12.0_f32, 56.0_f32));
                    ui.vertical_centered(|ui| {
                        ui.set_width(box_w);
                        draw_logo_banner(ui, box_w, (box_h * 0.21_f32).min(156.0_f32), Some(title_ignition));
                    });
                    let logo_h = ui.cursor().top() - origin.y;
                    let rem_h = (box_h - logo_h - footer_h).max(200.0_f32);
                    ui.add_space((rem_h * 0.09_f32).clamp(8.0_f32, 38.0_f32));

                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0_f32;
                        ui.add_space(left_offset);
                        ui.vertical(|ui| {
                            ui.set_width(stack_w);
                            ui.set_max_width(stack_w);
                            self.draw_main_floating_buttons(ctx, ui, stack_w, false, action);
                        });
                    });

                    let used_h = ui.cursor().top() - origin.y;
                    ui.add_space((box_h - used_h - footer_h).max(6.0_f32));
                    ui.allocate_ui_with_layout(egui::vec2(box_w, footer_h), egui::Layout::left_to_right(egui::Align::BOTTOM), |ui| {
                        ui.set_min_size(egui::vec2(box_w, footer_h));
                        ui.set_max_size(egui::vec2(box_w, footer_h));
                        let footer_rect = ui.max_rect();
                        let ver_pos = egui::pos2(footer_rect.left() + 8.0_f32, footer_rect.bottom() - 4.0_f32);
                        let font = strong_font(12.5_f32);
                        ui.painter().text(
                            ver_pos + egui::vec2(1.0_f32, 1.5_f32),
                            egui::Align2::LEFT_BOTTOM,
                            version,
                            font.clone(),
                            egui::Color32::from_black_alpha(230),
                        );
                        ui.painter().text(
                            ver_pos,
                            egui::Align2::LEFT_BOTTOM,
                            version,
                            font,
                            egui::Color32::from_rgba_unmultiplied(224, 232, 242, 230),
                        );

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::BOTTOM), |ui| {
                            ui.add_space(6.0_f32);
                            if rpg_floating_plaque_button(ui, egui::vec2(176.0_f32, 36.0_f32), "Revoir la Genèse", RpgIcon::Scroll)
                                .on_hover_text("Relancer la cinématique d'ouverture")
                                .clicked()
                            {
                                *action = Some(UiAction::ReplayGenesis);
                            }
                        });
                    });
                });
            } else {
                let inner_w = avail_w.min(340.0_f32);
                let footer_h = 34.0_f32;
                ui.allocate_ui_with_layout(egui::vec2(inner_w, avail_h), egui::Layout::top_down(egui::Align::LEFT), |ui| {
                    ui.set_width(inner_w);
                    ui.set_max_width(inner_w);
                    let top = ui.cursor().top();
                    ui.vertical_centered(|ui| {
                        draw_logo_banner(ui, inner_w, (avail_h * 0.20_f32).max(32.0_f32), None);
                    });
                    let logo_h = ui.cursor().top() - top;
                    let body_h = (avail_h - logo_h - footer_h - 6.0_f32).max(60.0_f32);
                    egui::ScrollArea::vertical().id_salt("main_compact_scroll").max_height(body_h).auto_shrink([false, true]).show(
                        ui,
                        |ui| {
                            self.draw_main_floating_buttons(ctx, ui, inner_w, true, action);
                        },
                    );
                    ui.add_space(4.0_f32);
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(version).size(11.0_f32).color(egui::Color32::from_rgb(214, 224, 238)));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if rpg_floating_plaque_button(ui, egui::vec2(150.0_f32, 28.0_f32), "Revoir la Genèse", RpgIcon::Scroll)
                                .clicked()
                            {
                                *action = Some(UiAction::ReplayGenesis);
                            }
                        });
                    });
                });
            }
        });
    }

    fn draw_main_floating_buttons(
        &mut self,
        ctx: &egui::Context,
        ui: &mut egui::Ui,
        stack_w: f32,
        compact: bool,
        action: &mut Option<UiAction>,
    ) {
        let primary_h = if compact { 58.0_f32 } else { 72.0_f32 };
        let btn_h = if compact { 38.0_f32 } else { 46.0_f32 };
        let quit_h = if compact { 34.0_f32 } else { 42.0_f32 };
        ui.spacing_mut().item_spacing.y = if compact { 6.0_f32 } else { 8.0_f32 };

        let other_hovered_id = egui::Id::unique("main_menu_other_hovered");
        let prev_other_hovered = ctx.data(|d| d.get_temp::<bool>(other_hovered_id)).unwrap_or(false);
        let mut any_other_hovered = false;

        if let Some(latest) = self.singleplayer.worlds.first().cloned() {
            let prefix = match latest.hero_name.as_deref() {
                Some(hero) if !hero.trim().is_empty() => format!("{} — {} —", latest.name, hero),
                _ => format!("{} —", latest.name),
            };
            let level_label = latest.level.map_or_else(|| latest.rules.mode.label().to_string(), |l| format!("Niv. {l}"));
            let primary =
                rpg_floating_primary_card(ui, egui::vec2(stack_w, primary_h), "Reprendre l'aventure", &prefix, Some(&level_label));
            any_other_hovered |= primary.hovered();
            if primary.clicked() {
                self.singleplayer.selected_seed = latest.seed;
                self.singleplayer.selected_name = Some(latest.name);
                self.singleplayer.selected_rules = None;
                self.singleplayer.notice = None;
                *action = Some(UiAction::PlaySoloWorld);
            }
        } else {
            // Aucune partie : une nouvelle partie classique, en mode aventure
            let primary = rpg_floating_primary_card(
                ui,
                egui::vec2(stack_w, primary_h),
                "Commencer l'aventure",
                "Un nouveau monde —",
                Some("Aventure"),
            );
            any_other_hovered |= primary.hovered();
            if primary.clicked() {
                self.singleplayer.selected_seed = herocraft_world::random_seed();
                self.singleplayer.selected_name = None;
                self.singleplayer.selected_rules = Some(herocraft_common::GameRules::new(herocraft_common::GameMode::Adventure));
                self.singleplayer.notice = None;
                *action = Some(UiAction::PlaySoloWorld);
            }
        }
        let (sep_rect, _) = ui.allocate_exact_size(egui::vec2(stack_w, if compact { 12.0_f32 } else { 18.0_f32 }), egui::Sense::hover());
        paint_arcane_filigree_divider(ui.painter(), sep_rect);

        let solo = rpg_floating_menu_button(ui, egui::vec2(stack_w, btn_h), "Solo", RpgIcon::Sword, !prev_other_hovered, false);
        self.menu_solo_hovered = solo.hovered();
        if solo.clicked() {
            self.singleplayer.refresh();
            self.menu_page = MenuPage::Singleplayer;
        }

        let mp_resp = rpg_floating_menu_button(ui, egui::vec2(stack_w, btn_h), "Multijoueur", RpgIcon::TwinHelms, false, false);
        any_other_hovered |= mp_resp.hovered();
        if mp_resp.clicked() {
            self.singleplayer.refresh();
            self.menu_page = MenuPage::Multiplayer;
        }

        let opt_resp = rpg_floating_menu_button(ui, egui::vec2(stack_w, btn_h), "Options", RpgIcon::Gear, false, false);
        any_other_hovered |= opt_resp.hovered();
        if opt_resp.clicked() {
            self.menu_page = MenuPage::Options;
        }

        ui.add_space(if compact { 4.0_f32 } else { 10.0_f32 });
        let quit_resp = rpg_floating_menu_button(ui, egui::vec2(stack_w, quit_h), "Quitter le jeu", RpgIcon::Door, false, true);
        any_other_hovered |= quit_resp.hovered();
        if quit_resp.clicked() {
            *action = Some(UiAction::QuitGame);
        }

        ctx.data_mut(|d| d.insert_temp(other_hovered_id, any_other_hovered));
        if any_other_hovered != prev_other_hovered {
            ctx.request_repaint();
        }
    }

    /// 20 · Menu pause en partie (cadre bois historique conservé à l'identique)
    fn draw_ingame_pause_panel(&mut self, ctx: &egui::Context, action: &mut Option<UiAction>) {
        let screen = ctx.content_rect();
        let panel_scale = if screen.height() < 400.0_f32 || screen.width() < 400.0_f32 {
            1.0_f32 / 3.0_f32
        } else if screen.height() < 480.0_f32 || screen.width() < 560.0_f32 {
            2.0_f32 / 3.0_f32
        } else {
            1.0_f32
        };
        let margin = crate::ui_skin::panel_margin(panel_scale);
        let width = (304.0_f32 + margin.left + margin.right).min(screen.width() - 2.0_f32 * SCREEN_MARGIN).max(240.0_f32);
        let max_height = (screen.height() - 2.0_f32 * SCREEN_MARGIN).max(200.0_f32);
        let inner_width = width - margin.left - margin.right;
        let inner_max_height = max_height - margin.top - margin.bottom;
        let footer_id = egui::Id::unique(("pause_menu_footer", MenuPage::Main));
        let footer_height = ctx.data(|d| d.get_temp::<f32>(footer_id)).unwrap_or(48.0_f32);

        egui::Area::new(egui::Id::unique(("pause_menu", MenuPage::Main)))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                crate::ui_skin::SkinFrame::panel_scaled(panel_scale).show(ui, |ui| {
                    ui.set_width(inner_width);
                    ui.set_max_width(inner_width);

                    let top = ui.cursor().top();
                    ui.vertical_centered(|ui| {
                        crate::ui_skin::plaque_title(ui, "HEROCRAFT", 28.0_f32);
                        ui.add_space(-4.0_f32);
                        ui.label(egui::RichText::new("— PAUSE —").size(12.0_f32).color(TEXT_DIM));
                    });
                    ui.add_space(2.0_f32);
                    ornament(ui, inner_width);
                    let header_height = ui.cursor().top() - top;
                    let spacing = ui.spacing().item_spacing.y;
                    let body_height = (inner_max_height - header_height - footer_height - spacing).max(60.0_f32);

                    egui::ScrollArea::vertical().id_salt("pause_main_scroll").max_height(body_height).auto_shrink([false, true]).show(
                        ui,
                        |ui| {
                            let size = egui::vec2(ui.available_width(), 48.0_f32);
                            ui.spacing_mut().item_spacing.y = 4.0_f32;
                            if menu_entry(ui, size, "▶   Reprendre la partie", None).clicked() {
                                self.set_settings_open(false);
                                *action = Some(UiAction::ResumeGame);
                            }
                            if menu_entry(ui, size, "🌍   Multijoueur", Some("Ouvrir sa partie au réseau local, rejoindre une partie"))
                                .clicked()
                            {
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
                            ui.add_space(2.0_f32);
                            ui.separator();
                            ui.add_space(2.0_f32);
                            if ui
                                .add(
                                    SkinButton::new(egui::RichText::new("🚪   Quitter le jeu").size(16.0_f32))
                                        .kind(ButtonKind::MenuDanger)
                                        .min_size(size),
                                )
                                .clicked()
                            {
                                *action = Some(UiAction::QuitGame);
                            }
                        },
                    );

                    let footer_top = ui.cursor().top();
                    ui.add_space(2.0_f32);
                    ui.separator();
                    ui.horizontal(|ui| {
                        keycap(ui, "Échap");
                        ui.label(egui::RichText::new("reprendre").size(11.0_f32).color(TEXT_DIM));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                egui::RichText::new(format!("Monde #{}", self.current_seed)).monospace().size(11.0_f32).color(TEXT_DIM),
                            );
                        });
                    });
                    let measured = ui.min_rect().bottom() - footer_top;
                    ui.ctx().data_mut(|d| d.insert_temp(footer_id, measured));
                });
            });
    }

    /// En-tête unifié des codex RPG (‹ Échap · Accueil › Titre)
    fn draw_codex_header(&mut self, ui: &mut egui::Ui, title: &str, accent: CodexAccent, right_content: impl FnOnce(&mut egui::Ui)) {
        let root = if self.in_main_menu { "Accueil ›" } else { "Pause ›" };
        let show_breadcrumb = ui.available_width() >= 360.0_f32;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0_f32;
            if rpg_button(ui, egui::vec2(86.0_f32, 30.0_f32), "Échap", Some(RpgIcon::Back), RpgButtonStyle::BackChip)
                .on_hover_text("Revenir au menu (Échap)")
                .clicked()
            {
                self.menu_page = MenuPage::Main;
            }
            let (dot_r, _) = ui.allocate_exact_size(egui::vec2(8.0_f32, 16.0_f32), egui::Sense::hover());
            paint_diamond(ui.painter(), dot_r.center(), 3.2_f32, accent.gem(), egui::Stroke::NONE);
            if show_breadcrumb {
                ui.label(egui::RichText::new(root).size(13.5_f32).color(TEXT_DIM));
            }
            ui.label(egui::RichText::new(title).font(title_font(22.0_f32)).color(GOLD_BRIGHT));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), right_content);
        });
    }

    /// 02 & 02b · Solo : liste de visions en médaillons + inspecteur de monde / création
    fn draw_singleplayer_codex(&mut self, ctx: &egui::Context, action: &mut Option<UiAction>) {
        let screen = ctx.content_rect();
        let avail_w = (screen.width() - 2.0_f32 * SCREEN_MARGIN).max(240.0_f32);
        let avail_h = (screen.height() - 2.0_f32 * SCREEN_MARGIN).max(200.0_f32);
        let compact = avail_w < 660.0_f32 || avail_h < 440.0_f32;
        let margin = if compact {
            crate::ui_skin::Margin::symmetric(12.0_f32, 10.0_f32)
        } else {
            crate::ui_skin::Margin::symmetric(22.0_f32, 16.0_f32)
        };
        let target_w = avail_w.min(1120.0_f32);
        let inner_w = (target_w - margin.left - margin.right).max(180.0_f32);
        let inner_max_h = (if compact { avail_h } else { (avail_h * 0.88_f32).clamp(400.0_f32, 700.0_f32) }) - margin.top - margin.bottom;

        egui::Area::new(egui::Id::unique(("pause_menu", MenuPage::Singleplayer)))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                CodexFrame::new(CodexAccent::Amethyst, margin).show(ui, |ui| {
                    ui.set_width(inner_w);
                    ui.set_max_width(inner_w);

                    let top = ui.cursor().top();
                    let world_count = self.singleplayer.worlds.len();
                    let mut refresh = false;
                    self.draw_codex_header(ui, "Solo", CodexAccent::Amethyst, |ui| {
                        if inner_w >= 460.0_f32 {
                            let txt = if world_count == 1 { "1 partie".to_string() } else { format!("{world_count} parties") };
                            rpg_badge(ui, &txt, OBSIDIAN_DEEP, AMETHYST_BORDER.gamma_multiply(0.7_f32), AMETHYST_GLOW);
                        }
                        if rpg_button(
                            ui,
                            egui::vec2(0.0_f32, 28.0_f32),
                            "Actualiser",
                            Some(RpgIcon::Refresh),
                            RpgButtonStyle::SecondaryBronze,
                        )
                        .clicked()
                        {
                            refresh = true;
                        }
                    });
                    if refresh {
                        self.singleplayer.refresh();
                    }
                    draw_filigree_bar(ui, inner_w, CodexAccent::Amethyst);
                    if let Some(notice) = &self.singleplayer.notice {
                        ui.label(egui::RichText::new(notice).size(12.5_f32).color(DANGER));
                    }
                    let header_h = ui.cursor().top() - top;
                    let body_h = (inner_max_h - header_h - 6.0_f32).max(60.0_f32);

                    if compact {
                        egui::ScrollArea::vertical().id_salt("sp_compact_scroll").max_height(body_h).auto_shrink([false, true]).show(
                            ui,
                            |ui| {
                                self.draw_singleplayer_world_list(ui, inner_w);
                                ui.add_space(6.0_f32);
                                self.draw_singleplayer_inspector(ui, inner_w, action);
                            },
                        );
                    } else {
                        let gap = 14.0_f32;
                        let left_w = (inner_w * 0.44_f32).clamp(240.0_f32, 430.0_f32);
                        let right_w = (inner_w - left_w - gap).max(240.0_f32);
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.0_f32;
                            ui.allocate_ui_with_layout(egui::vec2(left_w, body_h), egui::Layout::top_down(egui::Align::LEFT), |ui| {
                                ui.set_max_width(left_w);
                                egui::ScrollArea::vertical()
                                    .id_salt("sp_left_scroll")
                                    .max_width(left_w)
                                    .max_height(body_h)
                                    .min_scrolled_height(body_h)
                                    .auto_shrink([false, true])
                                    .show(ui, |ui| {
                                        let col = (left_w - 16.0_f32).max(160.0_f32);
                                        ui.set_width(col);
                                        ui.set_max_width(col);
                                        self.draw_singleplayer_world_list(ui, col);
                                    });
                            });
                            ui.add_space(gap);
                            ui.allocate_ui_with_layout(egui::vec2(right_w, body_h), egui::Layout::top_down(egui::Align::LEFT), |ui| {
                                ui.set_max_width(right_w);
                                egui::ScrollArea::vertical()
                                    .id_salt("sp_right_scroll")
                                    .max_width(right_w)
                                    .max_height(body_h)
                                    .min_scrolled_height(body_h)
                                    .auto_shrink([false, true])
                                    .show(ui, |ui| {
                                        let col = (right_w - 16.0_f32).max(160.0_f32);
                                        ui.set_width(col);
                                        ui.set_max_width(col);
                                        self.draw_singleplayer_inspector(ui, col, action);
                                    });
                            });
                        });
                    }
                });
            });
    }

    fn draw_singleplayer_world_list(&mut self, ui: &mut egui::Ui, width: f32) {
        let sp = &mut self.singleplayer;
        if !sp.worlds.is_empty() && sp.focused_seed.is_none_or(|s| !sp.worlds.iter().any(|w| w.seed == s)) {
            sp.focused_seed = Some(sp.worlds[0].seed);
        }
        caption(ui, "VISIONS DU NÉANT");
        ui.add_space(4.0_f32);
        ui.spacing_mut().item_spacing.y = 6.0_f32;

        if sp.worlds.is_empty() {
            ui.label(egui::RichText::new("Aucune partie sauvegardée pour le moment.").size(12.0_f32).color(TEXT_DIM));
        }

        let mut pick_seed: Option<u64> = None;
        for world in &sp.worlds {
            let selected = !sp.creating_new && sp.focused_seed == Some(world.seed);
            let card_h = 58.0_f32;
            let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, card_h), egui::Sense::click());
            if ui.is_rect_visible(rect) {
                let hovered = resp.hovered();
                let fill = if selected {
                    rpg_style::AMETHYST_BG
                } else if hovered {
                    OBSIDIAN_ROW_HOVER
                } else {
                    OBSIDIAN_ROW
                };
                let border = if selected {
                    AMETHYST_GLOW
                } else if hovered {
                    AMETHYST_BORDER
                } else {
                    BRASS_DIM.gamma_multiply(0.6_f32)
                };
                ui.painter().rect_filled(rect, egui::CornerRadius::same(5), fill);
                ui.painter().rect_stroke(
                    rect,
                    egui::CornerRadius::same(5),
                    egui::Stroke::new(if selected { 1.5_f32 } else { 1.0_f32 }, border),
                    egui::StrokeKind::Inside,
                );

                let med_center = egui::pos2(rect.left() + 30.0_f32, rect.center().y);
                paint_world_medallion(ui.painter(), med_center, 18.0_f32, world.seed, selected, hovered, false);

                let tx = rect.left() + 58.0_f32;
                ui.painter().text(
                    egui::pos2(tx, rect.top() + 12.0_f32),
                    egui::Align2::LEFT_TOP,
                    &world.name,
                    strong_font(15.0_f32),
                    if selected { GOLD_BRIGHT } else { TEXT_SOFT },
                );
                let lvl = world
                    .level
                    .map_or_else(|| world.rules.mode.label().to_string(), |l| format!("{} · Niv. {l}", world.rules.mode.label()));
                ui.painter().text(
                    egui::pos2(tx, rect.bottom() - 12.0_f32),
                    egui::Align2::LEFT_BOTTOM,
                    lvl,
                    egui::FontId::proportional(11.5_f32),
                    TEXT_DIM,
                );
            }
            if resp.clicked() {
                pick_seed = Some(world.seed);
            }
        }
        if let Some(seed) = pick_seed {
            sp.focused_seed = Some(seed);
            sp.creating_new = false;
            sp.confirm_delete = None;
        }

        // Carte "+ Éveiller un monde"
        let new_selected = sp.creating_new || sp.worlds.is_empty();
        let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, 58.0_f32), egui::Sense::click());
        if ui.is_rect_visible(rect) {
            let hovered = resp.hovered();
            let fill = if new_selected {
                rpg_style::AMETHYST_BG
            } else if hovered {
                OBSIDIAN_ROW_HOVER
            } else {
                OBSIDIAN_CARD
            };
            let border = if new_selected {
                AMETHYST_GLOW
            } else if hovered {
                AMETHYST_BORDER
            } else {
                AMETHYST_BORDER.gamma_multiply(0.55_f32)
            };
            ui.painter().rect_filled(rect, egui::CornerRadius::same(5), fill);
            ui.painter().rect_stroke(rect, egui::CornerRadius::same(5), egui::Stroke::new(1.3_f32, border), egui::StrokeKind::Inside);
            paint_world_medallion(
                ui.painter(),
                egui::pos2(rect.left() + 30.0_f32, rect.center().y),
                18.0_f32,
                0,
                new_selected,
                hovered,
                true,
            );
            let tx = rect.left() + 58.0_f32;
            ui.painter().text(
                egui::pos2(tx, rect.top() + 12.0_f32),
                egui::Align2::LEFT_TOP,
                "+ Éveiller un monde",
                strong_font(15.0_f32),
                if new_selected { GOLD_BRIGHT } else { AMETHYST_GLOW },
            );
            ui.painter().text(
                egui::pos2(tx, rect.bottom() - 12.0_f32),
                egui::Align2::LEFT_BOTTOM,
                "Nouvelle vision",
                egui::FontId::proportional(11.5_f32),
                TEXT_DIM,
            );
        }
        if resp.clicked() {
            sp.creating_new = true;
            sp.confirm_delete = None;
        }
    }

    fn draw_singleplayer_inspector(&mut self, ui: &mut egui::Ui, width: f32, action: &mut Option<UiAction>) {
        let sp = &mut self.singleplayer;
        let show_create = sp.creating_new || sp.worlds.is_empty();
        let focused = if show_create {
            None
        } else {
            sp.focused_seed.and_then(|s| sp.worlds.iter().find(|w| w.seed == s)).or_else(|| sp.worlds.first()).cloned()
        };

        egui::Frame::new()
            .fill(rpg_style::AMETHYST_BG)
            .stroke(egui::Stroke::new(1.3_f32, AMETHYST_BORDER))
            .corner_radius(egui::CornerRadius::same(6))
            .inner_margin(egui::Margin::symmetric(18, 16))
            .show(ui, |ui| {
                let inner_w = (width - 38.0_f32).max(160.0_f32);
                ui.set_width(inner_w);
                ui.set_max_width(inner_w);
                ui.spacing_mut().item_spacing.y = 8.0_f32;

                if let Some(world) = focused {
                    ui.horizontal(|ui| {
                        caption(ui, "VISION DU MONDE");
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if world.rules.cheats {
                                rpg_badge(ui, "TRICHES", OBSIDIAN_DEEP, BRASS, BRASS_BRIGHT);
                            }
                            rpg_badge(ui, &world.rules.mode.label().to_uppercase(), OBSIDIAN_DEEP, AMETHYST_BORDER, AMETHYST_GLOW);
                        });
                    });

                    ui.label(egui::RichText::new(&world.name).font(title_font(22.0_f32)).color(GOLD_BRIGHT));

                    let mut hero_bits = Vec::new();
                    if let Some(h) = &world.hero_name {
                        hero_bits.push(h.clone());
                    }
                    if let Some(s) = &world.hero_summary {
                        hero_bits.push(s.clone());
                    }
                    if let Some(lvl) = world.level {
                        hero_bits.push(format!("Niv. {lvl}"));
                    }
                    if !hero_bits.is_empty() {
                        egui::Frame::new()
                            .fill(OBSIDIAN_DEEP)
                            .stroke(egui::Stroke::new(1.0_f32, AMETHYST_BORDER.gamma_multiply(0.5_f32)))
                            .corner_radius(egui::CornerRadius::same(4))
                            .inner_margin(egui::Margin::symmetric(10, 6))
                            .show(ui, |ui| {
                                ui.set_width((inner_w - 22.0_f32).max(100.0_f32));
                                ui.label(egui::RichText::new(hero_bits.join(" · ")).size(13.0_f32).color(TEXT_SOFT));
                            });
                    }

                    draw_filigree_bar(ui, inner_w, CodexAccent::Amethyst);

                    for (k, v) in [
                        ("Graine du monde", format!("#{}", world.seed)),
                        ("Mode", world.rules.mode.label().to_string()),
                        ("Triches", if world.rules.cheats { "Activées".to_string() } else { "Désactivées".to_string() }),
                    ] {
                        egui::Frame::new()
                            .fill(OBSIDIAN_ROW)
                            .stroke(egui::Stroke::new(1.0_f32, BRASS_DIM.gamma_multiply(0.35_f32)))
                            .corner_radius(egui::CornerRadius::same(3))
                            .inner_margin(egui::Margin::symmetric(10, 6))
                            .show(ui, |ui| {
                                ui.set_width((inner_w - 22.0_f32).max(100.0_f32));
                                ui.horizontal(|ui| {
                                    ui.label(egui::RichText::new(k).size(12.5_f32).color(TEXT_DIM));
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        ui.label(egui::RichText::new(v).font(strong_font(13.0_f32)).color(TEXT_SOFT));
                                    });
                                });
                            });
                    }

                    ui.add_space(4.0_f32);
                    if rpg_button(ui, egui::vec2(inner_w, 42.0_f32), "Jouer", Some(RpgIcon::Sword), RpgButtonStyle::PrimaryGold).clicked() {
                        sp.selected_seed = world.seed;
                        sp.selected_name = Some(world.name.clone());
                        sp.selected_rules = None;
                        sp.notice = None;
                        *action = Some(UiAction::PlaySoloWorld);
                    }

                    ui.add_space(2.0_f32);
                    let confirming = sp.confirm_delete == Some(world.seed);
                    ui.horizontal(|ui| {
                        if confirming {
                            if rpg_button(
                                ui,
                                egui::vec2((inner_w - 8.0_f32) * 0.5_f32, 32.0_f32),
                                "Confirmer",
                                Some(RpgIcon::Trash),
                                RpgButtonStyle::DangerCrimson,
                            )
                            .clicked()
                            {
                                sp.delete_seed = Some(world.seed);
                                sp.confirm_delete = None;
                                *action = Some(UiAction::DeleteSoloWorld);
                            }
                            if rpg_button(
                                ui,
                                egui::vec2((inner_w - 8.0_f32) * 0.5_f32, 32.0_f32),
                                "Annuler",
                                None,
                                RpgButtonStyle::SecondaryBronze,
                            )
                            .clicked()
                            {
                                sp.confirm_delete = None;
                            }
                        } else if rpg_button(
                            ui,
                            egui::vec2(inner_w, 32.0_f32),
                            "Effacer ce monde",
                            Some(RpgIcon::Trash),
                            RpgButtonStyle::DangerCrimson,
                        )
                        .clicked()
                        {
                            sp.confirm_delete = Some(world.seed);
                        }
                    });
                } else {
                    ui.horizontal(|ui| {
                        caption(ui, "NOUVELLE VISION");
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            rpg_badge(ui, "GENÈSE", OBSIDIAN_DEEP, AMETHYST_BORDER, AMETHYST_GLOW);
                        });
                    });
                    ui.label(egui::RichText::new("Éveiller un monde").font(title_font(22.0_f32)).color(GOLD_BRIGHT));
                    ui.label(
                        egui::RichText::new("Façonnez une terre vierge à partir de la pierre du néant.").size(12.0_f32).color(TEXT_DIM),
                    );
                    draw_filigree_bar(ui, inner_w, CodexAccent::Amethyst);

                    ui.label(egui::RichText::new("NOM DU MONDE").font(strong_font(11.0_f32)).color(BRASS_BRIGHT));
                    rpg_text_input(ui, &mut sp.new_name, "Nouveau monde", inner_w, 32);

                    ui.label(egui::RichText::new("GRAINE (OPTIONNELLE)").font(strong_font(11.0_f32)).color(BRASS_BRIGHT));
                    rpg_text_input(ui, &mut sp.new_seed, "Aléatoire", inner_w, 32);

                    ui.label(egui::RichText::new("MODE DE JEU").font(strong_font(11.0_f32)).color(BRASS_BRIGHT));
                    rules_picker(ui, &mut sp.new_rules);

                    ui.add_space(4.0_f32);
                    if rpg_button(ui, egui::vec2(inner_w, 42.0_f32), "Créer et jouer", Some(RpgIcon::Sparkle), RpgButtonStyle::PrimaryGold)
                        .clicked()
                    {
                        let seed = crate::saves::parse_seed_input(&sp.new_seed);
                        let name = (!sp.new_name.trim().is_empty()).then(|| sp.new_name.trim().to_string());
                        sp.selected_seed = seed;
                        sp.selected_name = name;
                        sp.selected_rules = Some(sp.new_rules);
                        sp.notice = None;
                        *action = Some(UiAction::PlaySoloWorld);
                    }
                }
            });
    }

    /// 03 · Multijoueur : campement du joueur, feux favoris et parties du réseau local
    fn draw_multiplayer_codex(&mut self, ctx: &egui::Context, action: &mut Option<UiAction>) {
        let screen = ctx.content_rect();
        let avail_w = (screen.width() - 2.0_f32 * SCREEN_MARGIN).max(240.0_f32);
        let avail_h = (screen.height() - 2.0_f32 * SCREEN_MARGIN).max(200.0_f32);
        let compact = avail_w < 680.0_f32 || avail_h < 440.0_f32;
        let margin = if compact {
            crate::ui_skin::Margin::symmetric(12.0_f32, 10.0_f32)
        } else {
            crate::ui_skin::Margin::symmetric(22.0_f32, 16.0_f32)
        };
        let target_w = avail_w.min(1140.0_f32);
        let inner_w = (target_w - margin.left - margin.right).max(180.0_f32);
        let inner_max_h = (if compact { avail_h } else { (avail_h * 0.88_f32).clamp(400.0_f32, 710.0_f32) }) - margin.top - margin.bottom;

        egui::Area::new(egui::Id::unique(("pause_menu", MenuPage::Multiplayer)))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                CodexFrame::new(CodexAccent::Brass, margin).show(ui, |ui| {
                    ui.set_width(inner_w);
                    ui.set_max_width(inner_w);

                    let top = ui.cursor().top();
                    let (status_txt, badge_col, badge_border) = match &self.multiplayer.status {
                        NetStatus::Solo => (if self.in_main_menu { "Hors ligne" } else { "Partie solo" }.to_string(), TEXT_SOFT, BRASS_DIM),
                        NetStatus::Connecting(addr) => (format!("Connexion à {addr}…"), GOLD_BRIGHT, BRASS),
                        NetStatus::Hosting { port } => (format!("Serveur actif · :{port}"), GOLD_BRIGHT, BRASS_BRIGHT),
                        NetStatus::Online(addr) => (format!("En ligne · {addr}"), GOLD_BRIGHT, BRASS_BRIGHT),
                    };
                    let connecting = matches!(self.multiplayer.status, NetStatus::Connecting(_));
                    self.draw_codex_header(ui, "Multijoueur", CodexAccent::Brass, |ui| {
                        if inner_w >= 460.0_f32 {
                            rpg_badge(ui, &status_txt, OBSIDIAN_DEEP, badge_border, badge_col);
                        }
                        if connecting {
                            ui.spinner();
                        }
                    });
                    draw_filigree_bar(ui, inner_w, CodexAccent::Brass);
                    if let Some(notice) = &self.multiplayer.notice {
                        ui.label(egui::RichText::new(notice).size(12.5_f32).color(DANGER));
                    }
                    let header_h = ui.cursor().top() - top;
                    let body_h = (inner_max_h - header_h - 6.0_f32).max(60.0_f32);

                    if compact {
                        egui::ScrollArea::vertical().id_salt("mp_compact_scroll").max_height(body_h).auto_shrink([false, true]).show(
                            ui,
                            |ui| {
                                self.draw_multiplayer_left_col(ui, inner_w, action);
                                ui.add_space(6.0_f32);
                                self.draw_multiplayer_right_col(ui, inner_w, action);
                            },
                        );
                    } else {
                        let gap = 14.0_f32;
                        let left_w = (inner_w * 0.43_f32).clamp(240.0_f32, 440.0_f32);
                        let right_w = (inner_w - left_w - gap).max(240.0_f32);
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.0_f32;
                            ui.allocate_ui_with_layout(egui::vec2(left_w, body_h), egui::Layout::top_down(egui::Align::LEFT), |ui| {
                                ui.set_max_width(left_w);
                                egui::ScrollArea::vertical()
                                    .id_salt("mp_left_scroll")
                                    .max_width(left_w)
                                    .max_height(body_h)
                                    .min_scrolled_height(body_h)
                                    .auto_shrink([false, true])
                                    .show(ui, |ui| {
                                        let col = (left_w - 16.0_f32).max(160.0_f32);
                                        ui.set_width(col);
                                        ui.set_max_width(col);
                                        self.draw_multiplayer_left_col(ui, col, action);
                                    });
                            });
                            ui.add_space(gap);
                            ui.allocate_ui_with_layout(egui::vec2(right_w, body_h), egui::Layout::top_down(egui::Align::LEFT), |ui| {
                                ui.set_max_width(right_w);
                                egui::ScrollArea::vertical()
                                    .id_salt("mp_right_scroll")
                                    .max_width(right_w)
                                    .max_height(body_h)
                                    .min_scrolled_height(body_h)
                                    .auto_shrink([false, true])
                                    .show(ui, |ui| {
                                        let col = (right_w - 16.0_f32).max(160.0_f32);
                                        ui.set_width(col);
                                        ui.set_max_width(col);
                                        self.draw_multiplayer_right_col(ui, col, action);
                                    });
                            });
                        });
                    }
                });
            });
    }

    fn draw_multiplayer_left_col(&mut self, ui: &mut egui::Ui, width: f32, action: &mut Option<UiAction>) {
        let in_main = self.in_main_menu;
        let saved_worlds = self.singleplayer.worlds.clone();
        let mp = &mut self.multiplayer;

        egui::Frame::new()
            .fill(OBSIDIAN_CARD)
            .stroke(egui::Stroke::new(1.2_f32, BRASS_DIM))
            .corner_radius(egui::CornerRadius::same(5))
            .inner_margin(egui::Margin::symmetric(14, 12))
            .show(ui, |ui| {
                let iw = (width - 30.0_f32).max(140.0_f32);
                ui.set_width(iw);
                ui.set_max_width(iw);
                ui.spacing_mut().item_spacing.y = 7.0_f32;

                caption(ui, "VOTRE CAMPEMENT");
                ui.label(egui::RichText::new("VOTRE NOM").font(strong_font(11.0_f32)).color(TEXT_DIM));
                rpg_text_input(ui, &mut mp.pseudo, "Aldric", iw, 24);
                let can_play = !mp.pseudo.trim().is_empty();

                match mp.status {
                    NetStatus::Solo => {
                        draw_filigree_bar(ui, iw, CodexAccent::Brass);
                        caption(ui, "REJOINDRE PAR ADRESSE");
                        rpg_text_input(ui, &mut mp.address, &format!("ip:{}", herocraft_common::DEFAULT_PORT), iw, 64);
                        if ui
                            .add_enabled_ui(can_play && !mp.address.trim().is_empty(), |ui| {
                                rpg_button(
                                    ui,
                                    egui::vec2(iw, 34.0_f32),
                                    "Se connecter",
                                    Some(RpgIcon::Flame),
                                    RpgButtonStyle::SecondaryBronze,
                                )
                            })
                            .inner
                            .clicked()
                        {
                            mp.join_target = crate::network::server_address(&mp.address);
                            *action = Some(UiAction::JoinServer);
                        }

                        draw_filigree_bar(ui, iw, CodexAccent::Brass);
                        if !in_main {
                            caption(ui, "PARTAGER VOTRE FEU");
                            if ui
                                .add_enabled_ui(can_play, |ui| {
                                    rpg_button(
                                        ui,
                                        egui::vec2(iw, 38.0_f32),
                                        "Ouvrir au réseau local",
                                        Some(RpgIcon::Campfire),
                                        RpgButtonStyle::PrimaryGold,
                                    )
                                    .on_hover_text("Lance un serveur sur ce monde pour les joueurs du réseau local")
                                })
                                .inner
                                .clicked()
                            {
                                *action = Some(UiAction::OpenToLan);
                            }
                        } else {
                            caption(ui, "HÉBERGER UN FEU");
                            if !saved_worlds.is_empty() {
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = egui::vec2(4.0_f32, 4.0_f32);
                                    for world in saved_worlds.iter().take(4) {
                                        let seed_text = world.seed.to_string();
                                        let selected = mp.host_seed.trim() == seed_text;
                                        if ui.selectable_label(selected, &world.name).clicked() {
                                            mp.host_name = world.name.clone();
                                            mp.host_seed = seed_text;
                                        }
                                    }
                                });
                            }
                            ui.horizontal(|ui| {
                                let half = ((iw - 8.0_f32) * 0.5_f32).max(60.0_f32);
                                rpg_text_input(ui, &mut mp.host_name, "Monde de Héros", half, 32);
                                rpg_text_input(ui, &mut mp.host_seed, "Graine", half, 24);
                            });
                            rpg_text_input(ui, &mut mp.host_port, &format!("Port ({})", herocraft_common::DEFAULT_PORT), iw, 6);
                            rules_picker(ui, &mut mp.host_rules);
                            if ui
                                .add_enabled_ui(can_play, |ui| {
                                    rpg_button(
                                        ui,
                                        egui::vec2(iw, 38.0_f32),
                                        "Créer et lancer le serveur",
                                        Some(RpgIcon::Campfire),
                                        RpgButtonStyle::PrimaryGold,
                                    )
                                })
                                .inner
                                .clicked()
                            {
                                *action = Some(UiAction::CreateServer);
                            }
                        }
                    }
                    NetStatus::Connecting(_) => {
                        ui.label(egui::RichText::new("Approche du feu de camp en cours…").size(12.5_f32).color(GOLD_BRIGHT));
                    }
                    NetStatus::Hosting { .. } | NetStatus::Online(_) => {
                        let label = if matches!(mp.status, NetStatus::Hosting { .. }) {
                            "Fermer la partie au réseau local"
                        } else {
                            "Se déconnecter"
                        };
                        if rpg_button(ui, egui::vec2(iw, 38.0_f32), label, Some(RpgIcon::Door), RpgButtonStyle::DangerCrimson)
                            .on_hover_text(if in_main { "Arrête le serveur" } else { "Revient à la partie solo" })
                            .clicked()
                        {
                            *action = Some(UiAction::LeaveServer);
                        }
                    }
                }
            });
    }

    fn draw_multiplayer_right_col(&mut self, ui: &mut egui::Ui, width: f32, action: &mut Option<UiAction>) {
        let mp = &mut self.multiplayer;
        let can_play = !mp.pseudo.trim().is_empty() && matches!(mp.status, NetStatus::Solo);

        egui::Frame::new()
            .fill(OBSIDIAN_CARD)
            .stroke(egui::Stroke::new(1.2_f32, BRASS_DIM))
            .corner_radius(egui::CornerRadius::same(5))
            .inner_margin(egui::Margin::symmetric(14, 12))
            .show(ui, |ui| {
                let iw = (width - 30.0_f32).max(160.0_f32);
                ui.set_width(iw);
                ui.set_max_width(iw);
                ui.spacing_mut().item_spacing.y = 7.0_f32;

                caption(ui, "FEUX FAVORIS");
                if mp.saved_servers.is_empty() {
                    ui.label(egui::RichText::new("Aucun feu favori enregistré.").size(12.0_f32).color(TEXT_DIM));
                } else {
                    let mut remove_idx: Option<usize> = None;
                    for (idx, server) in mp.saved_servers.iter().enumerate() {
                        egui::Frame::new()
                            .fill(OBSIDIAN_ROW)
                            .stroke(egui::Stroke::new(1.0_f32, BRASS_DIM.gamma_multiply(0.6_f32)))
                            .corner_radius(egui::CornerRadius::same(4))
                            .inner_margin(egui::Margin::symmetric(10, 7))
                            .show(ui, |ui| {
                                ui.set_width((iw - 22.0_f32).max(120.0_f32));
                                ui.horizontal(|ui| {
                                    ui.vertical(|ui| {
                                        ui.horizontal(|ui| {
                                            ui.label(egui::RichText::new(&server.name).font(strong_font(14.0_f32)).color(GOLD_BRIGHT));
                                            rpg_badge(ui, "FAVORI", OBSIDIAN_DEEP, BRASS_DIM, BRASS_BRIGHT);
                                        });
                                        ui.label(egui::RichText::new(&server.addr).monospace().size(11.0_f32).color(TEXT_DIM));
                                    });
                                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                        if rpg_button(
                                            ui,
                                            egui::vec2(30.0_f32, 28.0_f32),
                                            "",
                                            Some(RpgIcon::Trash),
                                            RpgButtonStyle::DangerCrimson,
                                        )
                                        .on_hover_text("Retirer des favoris")
                                        .clicked()
                                        {
                                            remove_idx = Some(idx);
                                        }
                                        if ui
                                            .add_enabled_ui(can_play, |ui| {
                                                rpg_button(
                                                    ui,
                                                    egui::vec2(0.0_f32, 28.0_f32),
                                                    "Rejoindre le feu",
                                                    Some(RpgIcon::Flame),
                                                    RpgButtonStyle::PrimaryGold,
                                                )
                                            })
                                            .inner
                                            .clicked()
                                        {
                                            mp.join_target = server.addr.clone();
                                            *action = Some(UiAction::JoinServer);
                                        }
                                    });
                                });
                            });
                    }
                    if let Some(idx) = remove_idx {
                        mp.saved_servers.remove(idx);
                        crate::saves::save_saved_servers(&mp.saved_servers);
                    }
                }

                ui.horizontal(|ui| {
                    let name_w = (iw * 0.34_f32).clamp(70.0_f32, 140.0_f32);
                    let addr_w = (iw - name_w - 110.0_f32).clamp(80.0_f32, 220.0_f32);
                    rpg_text_input(ui, &mut mp.new_server_name, "Nom du feu", name_w, 24);
                    rpg_text_input(ui, &mut mp.new_server_addr, &format!("ip:{}", herocraft_common::DEFAULT_PORT), addr_w, 64);
                    let can_add = !mp.new_server_addr.trim().is_empty();
                    if ui
                        .add_enabled_ui(can_add, |ui| {
                            rpg_button(ui, egui::vec2(0.0_f32, 28.0_f32), "Ajouter", Some(RpgIcon::Plus), RpgButtonStyle::SecondaryBronze)
                        })
                        .inner
                        .clicked()
                    {
                        let addr = crate::network::server_address(&mp.new_server_addr);
                        let name = if mp.new_server_name.trim().is_empty() { addr.clone() } else { mp.new_server_name.trim().to_string() };
                        mp.saved_servers.push(crate::saves::SavedServer { name, addr });
                        crate::saves::save_saved_servers(&mp.saved_servers);
                        mp.new_server_name.clear();
                        mp.new_server_addr.clear();
                    }
                });

                draw_filigree_bar(ui, iw, CodexAccent::Brass);
                caption(ui, "RÉSEAU LOCAL");
                if !mp.lan_search_ok {
                    ui.label(
                        egui::RichText::new("Recherche impossible : le port 7778 est déjà utilisé sur cette machine.")
                            .size(12.0_f32)
                            .color(TEXT_DIM),
                    );
                } else if mp.lan_servers.is_empty() {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(egui::RichText::new("Recherche d'autres feux…").size(12.5_f32).color(TEXT_DIM));
                    });
                }
                for server in &mp.lan_servers {
                    egui::Frame::new()
                        .fill(OBSIDIAN_ROW)
                        .stroke(egui::Stroke::new(1.0_f32, BADGE_BLUE_BORDER.gamma_multiply(0.55_f32)))
                        .corner_radius(egui::CornerRadius::same(4))
                        .inner_margin(egui::Margin::symmetric(10, 7))
                        .show(ui, |ui| {
                            ui.set_width((iw - 22.0_f32).max(120.0_f32));
                            ui.horizontal(|ui| {
                                ui.vertical(|ui| {
                                    ui.horizontal(|ui| {
                                        ui.label(egui::RichText::new(&server.name).font(strong_font(14.0_f32)).color(TEXT_SOFT));
                                        rpg_badge(ui, "RÉSEAU LOCAL", BADGE_BLUE_BG, BADGE_BLUE_BORDER, BADGE_BLUE_TEXT);
                                    });
                                    let players =
                                        if server.players == 1 { "1 joueur".to_string() } else { format!("{} joueurs", server.players) };
                                    ui.label(
                                        egui::RichText::new(format!("{} · {players}", server.addr))
                                            .monospace()
                                            .size(11.0_f32)
                                            .color(TEXT_DIM),
                                    );
                                });
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if ui
                                        .add_enabled_ui(can_play, |ui| {
                                            rpg_button(
                                                ui,
                                                egui::vec2(0.0_f32, 28.0_f32),
                                                "Rejoindre le feu",
                                                Some(RpgIcon::Campfire),
                                                RpgButtonStyle::PrimaryGold,
                                            )
                                        })
                                        .inner
                                        .clicked()
                                    {
                                        mp.join_target = server.addr.clone();
                                        *action = Some(UiAction::JoinServer);
                                    }
                                });
                            });
                        });
                }
            });
    }

    /// 04–11 · Sanctuaire unifié des Options et des Commandes
    fn draw_options_sanctuary(&mut self, ctx: &egui::Context, page: MenuPage, action: &mut Option<UiAction>) {
        let screen = ctx.content_rect();
        let avail_w = (screen.width() - 2.0_f32 * SCREEN_MARGIN).max(240.0_f32);
        let avail_h = (screen.height() - 2.0_f32 * SCREEN_MARGIN).max(200.0_f32);
        let compact = avail_w < 640.0_f32 || avail_h < 420.0_f32;
        let margin = if compact {
            crate::ui_skin::Margin::symmetric(10.0_f32, 8.0_f32)
        } else {
            crate::ui_skin::Margin::symmetric(22.0_f32, 16.0_f32)
        };
        let target_w = avail_w.min(1180.0_f32);
        let inner_w = (target_w - margin.left - margin.right).max(180.0_f32);
        let inner_max_h = (if compact { avail_h } else { (avail_h * 0.90_f32).clamp(400.0_f32, 740.0_f32) }) - margin.top - margin.bottom;

        let footer_id = egui::Id::unique(("pause_menu_footer", page));
        let footer_h = ctx.data(|d| d.get_temp::<f32>(footer_id)).unwrap_or(44.0_f32);

        egui::Area::new(egui::Id::unique(("pause_menu", page)))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .show(ctx, |ui| {
                CodexFrame::new(CodexAccent::Brass, margin).show(ui, |ui| {
                    ui.set_width(inner_w);
                    ui.set_max_width(inner_w);

                    let top = ui.cursor().top();
                    let tab = self.options_tab;
                    self.draw_codex_header(ui, "Options", CodexAccent::Brass, |ui| {
                        if inner_w >= 520.0_f32 {
                            rpg_badge(ui, options_chapter_label(page, tab), OBSIDIAN_DEEP, BRASS_DIM, BRASS_BRIGHT);
                        }
                    });
                    draw_filigree_bar(ui, inner_w, CodexAccent::Brass);
                    let header_h = ui.cursor().top() - top;
                    let spacing = ui.spacing().item_spacing.y;
                    let body_h = (inner_max_h - header_h - footer_h - spacing).max(56.0_f32);

                    let wide_rail = inner_w >= 660.0_f32 && body_h >= 220.0_f32;
                    if wide_rail {
                        let rail_w = (inner_w * 0.25_f32).clamp(176.0_f32, 216.0_f32);
                        let gap = 16.0_f32;
                        let content_w = (inner_w - rail_w - gap).max(200.0_f32);
                        let row = ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.0_f32;
                            ui.allocate_ui_with_layout(egui::vec2(rail_w, body_h), egui::Layout::top_down(egui::Align::LEFT), |ui| {
                                ui.set_max_width(rail_w);
                                self.draw_options_rail(ui, rail_w, body_h, page);
                            });
                            ui.add_space(gap);
                            ui.allocate_ui_with_layout(egui::vec2(content_w, body_h), egui::Layout::top_down(egui::Align::LEFT), |ui| {
                                ui.set_max_width(content_w);
                                if page == MenuPage::Controls {
                                    self.draw_controls_codex_content(ui, content_w, body_h);
                                } else {
                                    self.draw_options_tab_content(ui, content_w, body_h, action);
                                }
                            });
                        });
                        let div_x = row.response.rect.left() + rail_w + gap * 0.5_f32;
                        ui.painter().vline(div_x, row.response.rect.y_range(), egui::Stroke::new(1.2_f32, BRASS_DIM));
                    } else {
                        let tab_top = ui.cursor().top();
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = egui::vec2(4.0_f32, 4.0_f32);
                            for t in OptionsTab::ALL {
                                let selected = page == MenuPage::Options && self.options_tab == t;
                                if ui.selectable_label(selected, t.label()).clicked() {
                                    self.menu_page = MenuPage::Options;
                                    self.options_tab = t;
                                }
                            }
                            if ui.selectable_label(page == MenuPage::Controls, "Commandes").clicked() {
                                self.menu_page = MenuPage::Controls;
                            }
                        });
                        let rem_h = (body_h - (ui.cursor().top() - tab_top) - 4.0_f32).max(40.0_f32);
                        if page == MenuPage::Controls {
                            self.draw_controls_codex_content(ui, inner_w, rem_h);
                        } else {
                            self.draw_options_tab_content(ui, inner_w, rem_h, action);
                        }
                    }

                    let footer_top = ui.cursor().top();
                    self.draw_options_footer(ui, inner_w, page, action);
                    let measured = ui.min_rect().bottom() - footer_top;
                    ui.ctx().data_mut(|d| d.insert_temp(footer_id, measured));
                });
            });
    }

    fn draw_options_rail(&mut self, ui: &mut egui::Ui, rail_w: f32, body_h: f32, page: MenuPage) {
        let tip_h = if body_h >= 380.0_f32 { 44.0_f32 } else { 0.0_f32 };
        let list_h = (body_h - tip_h).max(60.0_f32);
        let tab_w = (rail_w - 16.0_f32).max(120.0_f32);
        egui::ScrollArea::vertical().id_salt("options_rail_scroll").max_width(rail_w).max_height(list_h).auto_shrink([false, true]).show(
            ui,
            |ui| {
                ui.set_width(tab_w);
                ui.set_max_width(tab_w);
                caption(ui, "CATÉGORIES");
                ui.add_space(4.0_f32);
                ui.spacing_mut().item_spacing.y = 4.0_f32;
                for tab in OptionsTab::ALL {
                    let selected = page == MenuPage::Options && self.options_tab == tab;
                    if self.draw_rail_tab_button(ui, tab_w, tab.label(), options_tab_icon(tab), selected, tab.subtitle()) {
                        self.menu_page = MenuPage::Options;
                        self.options_tab = tab;
                    }
                }
                draw_filigree_bar(ui, tab_w, CodexAccent::Brass);
                let ctrl_sel = page == MenuPage::Controls;
                if self.draw_rail_tab_button(
                    ui,
                    tab_w,
                    "Commandes",
                    RpgIcon::Controls,
                    ctrl_sel,
                    "Touches modifiables et sensibilité de la souris",
                ) {
                    self.menu_page = MenuPage::Controls;
                }
            },
        );
        if tip_h > 0.0_f32 {
            ui.add_space(6.0_f32);
            ui.label(egui::RichText::new("Survolez un paramètre pour afficher sa description détaillée.").size(11.0_f32).color(TEXT_DIM));
        }
    }

    fn draw_rail_tab_button(&self, ui: &mut egui::Ui, width: f32, label: &str, icon: RpgIcon, selected: bool, tip: &str) -> bool {
        let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, 36.0_f32), egui::Sense::click());
        if ui.is_rect_visible(rect) {
            let hovered = resp.hovered();
            let fill = if selected {
                egui::Color32::from_rgb(54, 38, 16)
            } else if hovered {
                OBSIDIAN_ROW_HOVER
            } else {
                OBSIDIAN_ROW
            };
            let border = if selected {
                BRASS_BRIGHT
            } else if hovered {
                BRASS
            } else {
                BRASS_DIM.gamma_multiply(0.45_f32)
            };
            ui.painter().rect_filled(rect, egui::CornerRadius::same(4), fill);
            ui.painter().rect_stroke(
                rect,
                egui::CornerRadius::same(4),
                egui::Stroke::new(if selected { 1.4_f32 } else { 1.0_f32 }, border),
                egui::StrokeKind::Inside,
            );

            let icon_box =
                egui::Rect::from_center_size(egui::pos2(rect.left() + 19.0_f32, rect.center().y), egui::vec2(22.0_f32, 22.0_f32));
            ui.painter().rect_filled(icon_box, egui::CornerRadius::same(3), OBSIDIAN_DEEP);
            ui.painter().rect_stroke(
                icon_box,
                egui::CornerRadius::same(3),
                egui::Stroke::new(1.0_f32, border.gamma_multiply(0.8)),
                egui::StrokeKind::Inside,
            );
            paint_rpg_icon(ui.painter(), icon, icon_box.shrink(4.0_f32), if selected { GOLD_BRIGHT } else { TEXT_SOFT });

            ui.painter().text(
                egui::pos2(icon_box.right() + 10.0_f32, rect.center().y),
                egui::Align2::LEFT_CENTER,
                label,
                title_font(15.0_f32),
                if selected {
                    GOLD_BRIGHT
                } else if hovered {
                    TEXT_SOFT
                } else {
                    TEXT_DIM
                },
            );
            paint_diamond(
                ui.painter(),
                egui::pos2(rect.right() - 12.0_f32, rect.center().y),
                if selected { 3.5_f32 } else { 2.4_f32 },
                if selected { GOLD_BRIGHT } else { BRASS_DIM },
                egui::Stroke::NONE,
            );
        }
        resp.on_hover_text(tip).clicked()
    }

    fn draw_options_tab_content(&mut self, ui: &mut egui::Ui, width: f32, height: f32, action: &mut Option<UiAction>) {
        let tab = self.options_tab;
        let top = ui.cursor().top();
        if height >= 200.0_f32 {
            let show_badge = width >= 500.0_f32;
            let text_w = (width - 42.0_f32 - if show_badge { 165.0_f32 } else { 0.0_f32 }).max(100.0_f32);
            ui.horizontal(|ui| {
                let (icon_rect, _) = ui.allocate_exact_size(egui::vec2(32.0_f32, 32.0_f32), egui::Sense::hover());
                ui.painter().rect_filled(icon_rect, egui::CornerRadius::same(4), OBSIDIAN_DEEP);
                ui.painter().rect_stroke(
                    icon_rect,
                    egui::CornerRadius::same(4),
                    egui::Stroke::new(1.2_f32, BRASS),
                    egui::StrokeKind::Inside,
                );
                paint_rpg_icon(ui.painter(), options_tab_icon(tab), icon_rect.shrink(6.0_f32), GOLD_BRIGHT);

                ui.vertical(|ui| {
                    ui.set_max_width(text_w);
                    ui.spacing_mut().item_spacing.y = 0.0_f32;
                    ui.label(egui::RichText::new(tab.label()).font(title_font(20.0_f32)).color(GOLD_BRIGHT));
                    ui.add(egui::Label::new(egui::RichText::new(tab.subtitle()).size(11.5_f32).color(TEXT_DIM)).wrap());
                });

                if show_badge {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| match tab {
                        OptionsTab::Display => {
                            let txt = format!("Profil : {}", self.graphics_quality().map_or("Personnalisé", |q| q.label()));
                            rpg_badge(ui, &txt, OBSIDIAN_DEEP, BRASS_DIM, TEXT_SOFT);
                        }
                        OptionsTab::Hdr => {
                            let txt = format!("Courbe : {}", self.post_settings.tonemapper.label());
                            rpg_badge(ui, &txt, OBSIDIAN_DEEP, BRASS_DIM, TEXT_SOFT);
                        }
                        OptionsTab::Audio => {
                            let txt = if self.audio_settings.muted {
                                "Muet".to_string()
                            } else {
                                format!("Volume : {:.0} %", self.audio_settings.master * 100.0)
                            };
                            rpg_badge(ui, &txt, OBSIDIAN_DEEP, BRASS_DIM, TEXT_SOFT);
                        }
                        _ => {}
                    });
                }
            });
            draw_filigree_bar(ui, width, CodexAccent::Brass);
        }

        let scroll_h = (height - (ui.cursor().top() - top)).max(24.0_f32);
        let mut area = egui::ScrollArea::vertical().id_salt(("options_content_scroll", tab)).max_width(width).max_height(scroll_h);
        if height >= 240.0_f32 {
            area = area.min_scrolled_height(scroll_h).auto_shrink([false, false]);
        } else {
            area = area.auto_shrink([false, true]);
        }
        area.show(ui, |ui| {
            let usable_w = (width - 16.0_f32).max(140.0_f32);
            ui.set_width(usable_w);
            ui.set_max_width(usable_w);
            ui.spacing_mut().item_spacing.y = 6.0_f32;
            match tab {
                OptionsTab::Display => self.draw_display_tab(ui, action),
                OptionsTab::Lighting => self.draw_lighting_tab(ui),
                OptionsTab::Clouds => self.draw_clouds_tab(ui),
                OptionsTab::Hdr => self.draw_hdr_tab(ui),
                OptionsTab::Shadows => self.draw_shadows_tab(ui),
                OptionsTab::Atmosphere => self.draw_atmosphere_tab(ui),
                OptionsTab::Audio => self.draw_audio_tab(ui, action),
            }
        });
    }

    pub(in crate::ui) fn draw_display_tab(&mut self, ui: &mut egui::Ui, action: &mut Option<UiAction>) {
        let quality = self.graphics_quality();
        let mut chosen = None;
        option_row(
            ui,
            "Qualité graphique",
            "Règle d'un coup les ombres, les rayons crépusculaires, le bloom et la distance de détail",
            true,
            |ui| {
                let mut selected = quality;
                if let Some(q) = selected {
                    let choices = GraphicsQuality::ALL.map(|g| (g, g.label()));
                    let mut cur = q;
                    if choice_row(ui, &mut cur, &choices) {
                        selected = Some(cur);
                    }
                } else {
                    egui::Frame::new()
                        .fill(OBSIDIAN_DEEP)
                        .stroke(egui::Stroke::new(1.0_f32, BRASS_DIM.gamma_multiply(0.75)))
                        .corner_radius(egui::CornerRadius::same(4))
                        .inner_margin(egui::Margin::same(2))
                        .show(ui, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = egui::vec2(3.0_f32, 3.0_f32);
                                for g in GraphicsQuality::ALL {
                                    if rpg_button(ui, egui::vec2(58.0_f32, 24.0_f32), g.label(), None, RpgButtonStyle::SecondaryBronze)
                                        .clicked()
                                    {
                                        selected = Some(g);
                                    }
                                }
                            });
                        });
                }
                if selected != quality {
                    chosen = selected;
                }
            },
        );
        if let Some(q) = chosen
            && self.apply_graphics_quality(q)
        {
            *action = Some(UiAction::SetLodDistance);
        }

        option_row(
            ui,
            "Anticrénelage (MSAA 4×)",
            "Lisse les bords du relief ; coûteux sur une puce graphique intégrée, où il est coupé par défaut",
            true,
            |ui| toggle_switch(ui, &mut self.video_settings.msaa),
        );
        option_row(ui, "Synchronisation verticale", "Aligne les images sur l'écran pour éviter les déchirures", true, |ui| {
            if toggle_switch(ui, &mut self.video_settings.vsync).changed() {
                *action = Some(UiAction::ToggleVsync);
            }
        });
        option_row(ui, "Plein écran", "Plein écran sans bordure sur le moniteur courant", true, |ui| {
            if toggle_switch(ui, &mut self.video_settings.fullscreen).changed() {
                *action = Some(UiAction::ToggleFullscreen);
            }
        });
        option_row(ui, "Distance de détail (LOD)", "Distance à laquelle le terrain garde sa pleine résolution", true, |ui| {
            let lod_choices =
                [(LodDistanceSetting::Courte, "Courte"), (LodDistanceSetting::Normale, "Normale"), (LodDistanceSetting::Elevee, "Élevée")];
            if choice_row(ui, &mut self.video_settings.lod_distance, &lod_choices) {
                *action = Some(UiAction::SetLodDistance);
            }
        });
        option_row(
            ui,
            "Précision du relief lointain",
            "Distance jusqu'à laquelle le terrain lointain garde l'allure des blocs proches (textures, arbres) : Normale : couleurs seules (léger), Ultra : ~380 blocs puis arbres simplifiés jusqu'à ~770, 1:1 : ~1 300 (test, très lourd)",
            true,
            |ui| {
                let precision_choices = LodPrecisionSetting::ALL.map(|p| (p, p.label()));
                if choice_row(ui, &mut self.video_settings.lod_precision, &precision_choices) {
                    *action = Some(UiAction::SetLodPrecision);
                }
            },
        );
        option_row(ui, "Limite d'images", "Plafond d'images par seconde (s'ajoute à la V-Sync)", true, |ui| {
            let fps_choices = [FpsLimitSetting::Fps60, FpsLimitSetting::Fps120, FpsLimitSetting::Unlimited].map(|f| (f, f.label()));
            if choice_row(ui, &mut self.video_settings.fps_limit, &fps_choices) {
                *action = Some(UiAction::SetFpsLimit);
            }
        });
        slider_row(
            ui,
            "Aplatissement de l'horizon",
            &mut self.video_settings.flattening,
            0.0..=1.0,
            "Vue au sol : la planète est dessinée moins courbe pour voir plus loin (0 = vraie courbure)",
        );
    }

    pub(in crate::ui) fn draw_lighting_tab(&mut self, ui: &mut egui::Ui) {
        let l = &mut self.lighting_settings;
        slider_row(ui, "Lumière du Soleil", &mut l.sun_intensity, 0.0..=3.0, "Multiplicateur de la lumière directe du Soleil");
        slider_row(ui, "Lumière de la Lune", &mut l.moon_intensity, 0.0..=3.0, "Clarté bleutée des nuits de pleine lune");
        slider_row(ui, "Ambiance de jour", &mut l.day_ambient, 0.0..=3.0, "Lumière diffuse du ciel en journée");
        slider_row(ui, "Ambiance de nuit", &mut l.night_ambient, 0.0..=4.0, "Obscurité nocturne et éclat des étoiles");
        slider_row(ui, "Vitesse céleste", &mut l.moon_speed, 0.0..=5.0, "Jour de 20 min, Lune de 21 min à 1.0 ; 0 fige le ciel");
    }

    pub(in crate::ui) fn draw_clouds_tab(&mut self, ui: &mut egui::Ui) {
        let c = &mut self.cloud_settings;
        let density_changed = slider_row(ui, "Densité", &mut c.density, 0.0..=2.0, "Couverture nuageuse ; 0 retire les nuages").changed();
        slider_row(ui, "Rondeur des arêtes", &mut c.roundness, 0.05..=0.55, "Arrondi des cubes de nuage (style marshmallow)");
        slider_row(ui, "Ombrage de sous-face", &mut c.shadow_intensity, 0.0..=2.0, "Teinte violacée sous les nuages");
        slider_row(ui, "Éclat au couchant", &mut c.sunset_glow, 0.0..=2.0, "Lueur chaude quand le Soleil est bas");
        slider_row(ui, "Grain mat", &mut c.micro_noise, 0.0..=1.0, "Micro-texture de surface");
        if density_changed {
            self.lighting_settings.cloud_density = self.cloud_settings.density;
        }
    }

    pub(in crate::ui) fn draw_hdr_tab(&mut self, ui: &mut egui::Ui) {
        let p = &mut self.post_settings;
        slider_row(ui, "Exposition (EV)", &mut p.exposure_ev, -3.0..=3.0, "Éclaircit ou assombrit toute l'image");

        option_row(ui, "Courbe de tons", "Conversion des lumières HDR vers l'écran", true, |ui| {
            egui::ComboBox::from_id_salt("tonemapper").width(190.0_f32).selected_text(p.tonemapper.label()).show_ui(ui, |ui| {
                for t in Tonemapper::ALL {
                    ui.selectable_value(&mut p.tonemapper, t, t.label());
                }
            });
        });

        option_row(ui, "Bloom", "Halo lumineux autour des sources très vives", true, |ui| toggle_switch(ui, &mut p.bloom_enabled));

        let enabled = p.bloom_enabled;
        slider_row_enabled(ui, enabled, "   Intensité", &mut p.bloom_intensity, 0.0..=1.0, "Part du halo ajoutée à l'image");
        slider_row_enabled(ui, enabled, "   Seuil", &mut p.bloom_threshold, 0.0..=8.0, "Luminance à partir de laquelle un pixel diffuse");
        slider_row_enabled(ui, enabled, "   Douceur", &mut p.bloom_knee, 0.0..=3.0, "Largeur de la transition autour du seuil");
    }

    pub(in crate::ui) fn draw_shadows_tab(&mut self, ui: &mut egui::Ui) {
        let s = &mut self.shadow_settings;
        option_row(ui, "Ombres du soleil", "Ombres portées du relief", true, |ui| toggle_switch(ui, &mut s.enabled));
        slider_row_enabled(ui, s.enabled, "   Force du relief", &mut s.strength, 0.0..=1.0, "Part de la lumière directe retirée à l'ombre");
        option_row(ui, "Ombres des nuages", "Les nuages assombrissent le sol", s.enabled, |ui| toggle_switch(ui, &mut s.cloud_shadows));
        let clouds_on = s.enabled && s.cloud_shadows;
        slider_row_enabled(
            ui,
            clouds_on,
            "   Force sous les nuages",
            &mut s.cloud_strength,
            0.0..=1.0,
            "Part de la lumière directe retirée sous un nuage",
        );
        option_row(
            ui,
            "Ombres fines",
            "Cartes d'ombre deux fois plus précises et bords plus doux ; coupé, les ombres coûtent bien moins cher (puces intégrées)",
            s.enabled,
            |ui| toggle_switch(ui, &mut s.fine),
        );
    }

    pub(in crate::ui) fn draw_atmosphere_tab(&mut self, ui: &mut egui::Ui) {
        let a = &mut self.atmosphere_settings;
        let fog = &mut self.lighting_settings.fog_intensity;
        slider_row(ui, "Densité de l'air", &mut a.air_density, 0.2..=3.0, "Diffusion de Rayleigh : bleu du ciel, rougeoiement du couchant");
        slider_row(ui, "Halo solaire", &mut a.sun_halo, 0.0..=0.95, "Resserre la brume lumineuse autour du Soleil");
        slider_row(ui, "Brume", fog, 0.0..=2.0, "Voile de distance sur le relief lointain");
        option_row(ui, "Rayons crépusculaires", "Puits de lumière découpés par le relief et les nuages", true, |ui| {
            toggle_switch(ui, &mut a.god_rays)
        });
        slider_row_enabled(
            ui,
            a.god_rays,
            "   Intensité",
            &mut a.god_rays_intensity,
            0.0..=4.0,
            "1 = physique ; au-delà, rayons accentués",
        );
        option_row(
            ui,
            "   Rayons fins",
            "Calcul à demi-résolution sur 28 pas ; coupé, au quart de la résolution sur 14 pas, environ 8 fois moins cher",
            a.god_rays,
            |ui| toggle_switch(ui, &mut a.god_rays_fine),
        );
    }

    pub(in crate::ui) fn draw_audio_tab(&mut self, ui: &mut egui::Ui, action: &mut Option<UiAction>) {
        let a = &mut self.audio_settings;
        let mut changed = option_row(ui, "Couper le son", "Silence complet, les volumes sont gardés", true, |ui| {
            toggle_switch(ui, &mut a.muted).changed()
        });
        let enabled = !a.muted;
        changed |= volume_row(ui, enabled, "Volume général", &mut a.master, "Volume de tous les sons du jeu");
        changed |= volume_row(ui, enabled, "   Bruitages", &mut a.effects, "Pas, sauts, blocs cassés et posés");
        changed |= volume_row(ui, enabled, "   Ambiance", &mut a.ambience, "Vent, oiseaux le jour, grillons la nuit");
        if changed {
            a.save();
            *action = Some(UiAction::PreviewSound);
        }
    }

    fn draw_options_footer(&mut self, ui: &mut egui::Ui, width: f32, page: MenuPage, action: &mut Option<UiAction>) {
        draw_filigree_bar(ui, width, CodexAccent::Brass);
        ui.horizontal(|ui| {
            if width >= 680.0_f32 {
                if page == MenuPage::Controls {
                    let msg = format!("Touches modifiables : {} · Fixes : 9", Action::ALL.len());
                    rpg_badge(ui, &msg, OBSIDIAN_DEEP, BRASS_DIM, TEXT_SOFT);
                } else if self.options_tab == OptionsTab::Display {
                    let msg = format!("Détail actuel : {}", self.video_settings.lod_distance.label());
                    rpg_badge(ui, &msg, OBSIDIAN_DEEP, BRASS_DIM, GOLD_BRIGHT);
                } else {
                    ui.label(egui::RichText::new("Échap · retour").size(11.5_f32).color(TEXT_DIM));
                }
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 8.0_f32;
                if page == MenuPage::Controls {
                    if !self.in_main_menu
                        && rpg_button(ui, egui::vec2(0.0_f32, 30.0_f32), "Reprendre", Some(RpgIcon::Sword), RpgButtonStyle::PrimaryGold)
                            .clicked()
                    {
                        self.set_settings_open(false);
                        *action = Some(UiAction::ResumeGame);
                    }
                    let reset_label = if width < 480.0_f32 { "Par défaut" } else { "Touches et souris par défaut" };
                    if reset_button(ui, reset_label) {
                        self.controls.reset_bindings();
                        self.controls.mouse_sensitivity = 1.0;
                        self.controls.invert_y = false;
                        self.rebinding = None;
                        self.rebind_notice = None;
                        self.controls.save();
                    }
                    return;
                }

                if width >= 640.0_f32
                    && rpg_button(
                        ui,
                        egui::vec2(0.0_f32, 30.0_f32),
                        "Tout le rendu par défaut",
                        Some(RpgIcon::Refresh),
                        RpgButtonStyle::SecondaryBronze,
                    )
                    .on_hover_text("Éclairage, nuages, HDR, ombres et atmosphère (l'affichage est conservé)")
                    .clicked()
                {
                    self.lighting_settings = LightingSettings::default();
                    self.cloud_settings = CloudSettings::default();
                    self.post_settings = PostSettings::default();
                    self.shadow_settings = ShadowSettings::for_gpu(self.integrated_gpu);
                    self.atmosphere_settings = AtmosphereSettings::for_gpu(self.integrated_gpu);
                }

                match self.options_tab {
                    OptionsTab::Display => {}
                    OptionsTab::Lighting => {
                        if reset_button(ui, "Réinitialiser l'éclairage") {
                            let fog = self.lighting_settings.fog_intensity;
                            let clouds = self.lighting_settings.cloud_density;
                            self.lighting_settings = LightingSettings::default();
                            self.lighting_settings.fog_intensity = fog;
                            self.lighting_settings.cloud_density = clouds;
                        }
                    }
                    OptionsTab::Clouds => {
                        if reset_button(ui, "Réinitialiser les nuages") {
                            self.cloud_settings = CloudSettings::default();
                            self.lighting_settings.cloud_density = self.cloud_settings.density;
                        }
                    }
                    OptionsTab::Hdr => {
                        if reset_button(ui, "Réinitialiser le rendu HDR") {
                            self.post_settings = PostSettings::default();
                        }
                    }
                    OptionsTab::Shadows => {
                        if reset_button(ui, "Réinitialiser les ombres") {
                            self.shadow_settings = ShadowSettings::for_gpu(self.integrated_gpu);
                        }
                    }
                    OptionsTab::Atmosphere => {
                        if reset_button(ui, "Réinitialiser l'atmosphère") {
                            self.atmosphere_settings = AtmosphereSettings::for_gpu(self.integrated_gpu);
                        }
                    }
                    OptionsTab::Audio => {
                        if reset_button(ui, "Réinitialiser le son") {
                            self.audio_settings = AudioSettings::default();
                            self.audio_settings.save();
                            *action = Some(UiAction::PreviewSound);
                        }
                    }
                }
            });
        });
    }

    /// 11 · Page Commandes : codex en 2 colonnes de touches biseautées et réglages souris
    pub(in crate::ui) fn draw_controls_codex_content(&mut self, ui: &mut egui::Ui, width: f32, height: f32) {
        let top = ui.cursor().top();
        if height >= 200.0_f32 {
            let show_badge = width >= 580.0_f32;
            let text_w = (width - 42.0_f32 - if show_badge { 185.0_f32 } else { 0.0_f32 }).max(100.0_f32);
            ui.horizontal(|ui| {
                let (icon_rect, _) = ui.allocate_exact_size(egui::vec2(32.0_f32, 32.0_f32), egui::Sense::hover());
                ui.painter().rect_filled(icon_rect, egui::CornerRadius::same(4), OBSIDIAN_DEEP);
                ui.painter().rect_stroke(
                    icon_rect,
                    egui::CornerRadius::same(4),
                    egui::Stroke::new(1.2_f32, BRASS),
                    egui::StrokeKind::Inside,
                );
                paint_rpg_icon(ui.painter(), RpgIcon::Controls, icon_rect.shrink(6.0_f32), GOLD_BRIGHT);

                ui.vertical(|ui| {
                    ui.set_max_width(text_w);
                    ui.spacing_mut().item_spacing.y = 0.0_f32;
                    ui.label(egui::RichText::new("Commandes").font(title_font(20.0_f32)).color(GOLD_BRIGHT));
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new("Cliquez sur une touche puis appuyez sur la nouvelle (Échap pour annuler).")
                                .size(11.5_f32)
                                .color(TEXT_DIM),
                        )
                        .wrap(),
                    );
                });
                if show_badge {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        rpg_badge(ui, "Schéma : Clavier & Souris", OBSIDIAN_DEEP, BRASS_DIM, TEXT_SOFT);
                    });
                }
            });
            draw_filigree_bar(ui, width, CodexAccent::Brass);
        }
        if let Some(notice) = &self.rebind_notice {
            ui.label(egui::RichText::new(notice).size(12.0_f32).color(GOLD));
        }

        let scroll_h = (height - (ui.cursor().top() - top)).max(24.0_f32);
        let mut area = egui::ScrollArea::vertical().id_salt("controls_scroll").max_width(width).max_height(scroll_h);
        if height >= 240.0_f32 {
            area = area.min_scrolled_height(scroll_h).auto_shrink([false, false]);
        } else {
            area = area.auto_shrink([false, true]);
        }
        area.show(ui, |ui| {
            let usable_w = (width - 16.0_f32).max(140.0_f32);
            ui.set_width(usable_w);
            ui.set_max_width(usable_w);
            let two_cols = usable_w >= 620.0_f32;
            let zoom_key = self.controls.action_key_label(Action::ZoomModifier);
            let mut save = false;

            let draw_action_group = |ui: &mut egui::Ui,
                                     title: &str,
                                     actions: &[Action],
                                     controls: &Controls,
                                     rebinding: &mut Option<Action>,
                                     rebind_notice: &mut Option<String>| {
                section_row(ui, title);
                for &act in actions {
                    let listening = *rebinding == Some(act);
                    let text = if listening { "…".to_string() } else { controls.action_key_label(act) };
                    if bindable_control_row(ui, act.label(), &text, listening).clicked() {
                        *rebinding = if listening { None } else { Some(act) };
                        *rebind_notice = None;
                    }
                }
            };

            if two_cols {
                let col_gap = 14.0_f32;
                let col_w = ((usable_w - col_gap) * 0.5_f32).max(200.0_f32);
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0_f32;
                    ui.allocate_ui_with_layout(egui::vec2(col_w, 0.0_f32), egui::Layout::top_down(egui::Align::LEFT), |ui| {
                        ui.set_width(col_w);
                        ui.set_max_width(col_w);
                        ui.spacing_mut().item_spacing.y = 4.0_f32;
                        for &(title, actions) in ACTION_GROUPS.iter().filter(|(t, _)| *t != "CAMÉRA") {
                            draw_action_group(ui, title, actions, &self.controls, &mut self.rebinding, &mut self.rebind_notice);
                        }
                    });
                    ui.add_space(col_gap);
                    ui.allocate_ui_with_layout(egui::vec2(col_w, 0.0_f32), egui::Layout::top_down(egui::Align::LEFT), |ui| {
                        ui.set_width(col_w);
                        ui.set_max_width(col_w);
                        ui.spacing_mut().item_spacing.y = 4.0_f32;
                        for &(title, actions) in ACTION_GROUPS.iter().filter(|(t, _)| *t == "CAMÉRA") {
                            draw_action_group(ui, title, actions, &self.controls, &mut self.rebinding, &mut self.rebind_notice);
                        }

                        section_row(ui, "BARRE D'OBJETS");
                        fixed_control_row(ui, &["1", "…", "9"], "Choisir une case");
                        fixed_control_row(ui, &["Molette"], "Case précédente / suivante");

                        section_row(ui, "SOURIS");
                        fixed_control_row(ui, &["Souris"], "Regarder autour (au sol)");
                        fixed_control_row(ui, &["Clic gauche"], "Casser le bloc visé (il tombe)");
                        fixed_control_row(ui, &["Clic droit"], "Poser le bloc de la case choisie");
                        fixed_control_row(ui, &[zoom_key.as_str(), "Molette"], "Zoom, du sol à l'orbite");
                        fixed_control_row(ui, &["Clic", "glisser"], "Tourner la planète (vue satellite)");

                        save |= self.draw_mouse_controls_rows(ui, col_w);

                        section_row(ui, "SYSTÈME");
                        fixed_control_row(ui, &["Échap"], "Menu de pause / revenir en arrière");
                        fixed_control_row(ui, &["F9"], "Écrire le rapport de profilage");
                    });
                });
            } else {
                ui.set_width(usable_w);
                ui.set_max_width(usable_w);
                ui.spacing_mut().item_spacing.y = 4.0_f32;
                for &(title, actions) in &ACTION_GROUPS {
                    draw_action_group(ui, title, actions, &self.controls, &mut self.rebinding, &mut self.rebind_notice);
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

                save |= self.draw_mouse_controls_rows(ui, usable_w);

                section_row(ui, "SYSTÈME");
                fixed_control_row(ui, &["Échap"], "Menu de pause / revenir en arrière");
                fixed_control_row(ui, &["F9"], "Écrire le rapport de profilage");
            }

            if save {
                self.controls.save();
            }
        });
    }

    fn draw_mouse_controls_rows(&mut self, ui: &mut egui::Ui, col_w: f32) -> bool {
        let inner = (col_w - 22.0_f32).max(100.0_f32);
        let slider_w = (inner * 0.48_f32).clamp(110.0_f32, 190.0_f32);
        let mut sens_changed = false;
        egui::Frame::new()
            .fill(OBSIDIAN_ROW)
            .stroke(egui::Stroke::new(1.0_f32, BRASS_DIM.gamma_multiply(0.4_f32)))
            .corner_radius(egui::CornerRadius::same(3))
            .inner_margin(egui::Margin::symmetric(10, 5))
            .show(ui, |ui| {
                ui.set_width(inner);
                ui.set_max_width(inner);
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Sensibilité").size(12.5_f32).color(TEXT_SOFT))
                        .on_hover_text("Vitesse de rotation de la vue à la souris");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let resp =
                            rpg_style::rpg_slider(ui, &mut self.controls.mouse_sensitivity, 0.1..=5.0, slider_w, |v| format!("{v:.2}"))
                                .on_hover_text("Vitesse de rotation de la vue à la souris");
                        sens_changed = resp.drag_stopped() || (resp.changed() && !resp.dragged());
                    });
                });
            });

        let mut inv_changed = false;
        egui::Frame::new()
            .fill(OBSIDIAN_ROW)
            .stroke(egui::Stroke::new(1.0_f32, BRASS_DIM.gamma_multiply(0.4_f32)))
            .corner_radius(egui::CornerRadius::same(3))
            .inner_margin(egui::Margin::symmetric(10, 5))
            .show(ui, |ui| {
                ui.set_width(inner);
                ui.set_max_width(inner);
                ui.horizontal(|ui| {
                    let label_w = (inner - 84.0_f32).max(70.0_f32);
                    ui.allocate_ui_with_layout(egui::vec2(label_w, 0.0_f32), egui::Layout::top_down(egui::Align::LEFT), |ui| {
                        ui.set_max_width(label_w);
                        ui.add(egui::Label::new(egui::RichText::new("Inverser l'axe vertical").size(12.5_f32).color(TEXT_SOFT)).wrap())
                            .on_hover_text("Pousser la souris vers l'avant baisse le regard");
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        inv_changed = toggle_switch(ui, &mut self.controls.invert_y).changed();
                    });
                });
            });
        sens_changed || inv_changed
    }
}
