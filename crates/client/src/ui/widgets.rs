use super::*;
use crate::ui_skin::{strong_font, title_font};
use rpg_style::{
    BRASS, BRASS_BRIGHT, BRASS_DIM, OBSIDIAN_DEEP, OBSIDIAN_ROW, OBSIDIAN_ROW_HOVER, RpgButtonStyle, RpgIcon, paint_diamond,
    paint_rpg_icon, rpg_button, rpg_choice_row, rpg_keycap, rpg_slider, rpg_toggle,
};

/// Fond sombre texturé commun aux panneaux du HUD
pub(in crate::ui) fn hud_frame(margin: crate::ui_skin::Margin) -> crate::ui_skin::SkinFrame {
    crate::ui_skin::SkinFrame::area(margin)
}

/// Petit intitulé de section en capitales dorées avec losange
pub(in crate::ui) fn caption(ui: &mut egui::Ui, text: &str) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0_f32;
        let (dot_rect, _) = ui.allocate_exact_size(egui::vec2(8.0_f32, 12.0_f32), egui::Sense::hover());
        paint_diamond(ui.painter(), dot_rect.center(), 3.2_f32, BRASS_BRIGHT, egui::Stroke::NONE);
        ui.label(egui::RichText::new(text).font(strong_font(11.5_f32)).color(BRASS_BRIGHT));
    });
}

/// Filet de fer à pierre bleue, sous les titres du menu
pub(in crate::ui) fn ornament(ui: &mut egui::Ui, width: f32) {
    crate::ui_skin::ornament(ui, width);
}

/// Grande entrée du menu de pause en bois (conservée pour l'écran 20 · Menu pause)
pub(in crate::ui) fn menu_entry(ui: &mut egui::Ui, size: egui::Vec2, text: &str, hint: Option<&str>) -> egui::Response {
    let button = SkinButton::new(egui::RichText::new(text).size(16.0_f32)).kind(ButtonKind::Menu).min_size(size);
    let response = ui.add(button);
    match hint {
        Some(hint) => response.on_hover_text(hint),
        None => response,
    }
}

/// Résume une infobulle longue sur une ligne lisible dans les cartes d'options
fn short_hint(hint: &str) -> String {
    let cut = hint.split(';').next().unwrap_or(hint).trim();
    let max_chars = 74;
    if cut.chars().count() <= max_chars {
        return cut.to_string();
    }
    let prefix: String = cut.chars().take(max_chars - 1).collect();
    if let Some(pos) = prefix.rfind(' ') { format!("{}…", &prefix[..pos]) } else { format!("{prefix}…") }
}

/// Carte de réglage RPG (libellé + sous-titre + contrôle à droite, avec connecteur si sous-option)
pub(in crate::ui) fn option_row<R>(
    ui: &mut egui::Ui,
    label: &str,
    hint: &str,
    enabled: bool,
    add_control: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    let is_sub = label.starts_with("   ");
    let clean_label = label.trim_start();
    let indent = if is_sub { 20.0_f32 } else { 0.0_f32 };
    let avail = ui.available_width();
    let compact = avail < 500.0_f32;
    let card_w = (avail - indent).max(140.0_f32);

    let where_gutter = ui.painter().add(egui::Shape::Noop);
    let mut result = None;

    let frame_resp = ui.horizontal(|ui| {
        if indent > 0.0_f32 {
            ui.add_space(indent);
        }
        egui::Frame::new()
            .fill(if enabled { OBSIDIAN_ROW } else { OBSIDIAN_DEEP })
            .stroke(egui::Stroke::new(1.0_f32, BRASS_DIM.gamma_multiply(if enabled { 0.55_f32 } else { 0.30_f32 })))
            .corner_radius(egui::CornerRadius::same(4))
            .inner_margin(egui::Margin::symmetric(12, 7))
            .show(ui, |ui| {
                let inner_card_w = (card_w - 24.0_f32).max(116.0_f32);
                ui.set_width(inner_card_w);
                ui.set_max_width(inner_card_w);
                ui.add_enabled_ui(enabled, |ui| {
                    let title_col = if enabled { TEXT_SOFT } else { TEXT_DIM };
                    let hint_col = if enabled { TEXT_DIM } else { TEXT_DIM.gamma_multiply(0.6_f32) };
                    if compact {
                        ui.vertical(|ui| {
                            ui.set_max_width(inner_card_w);
                            ui.spacing_mut().item_spacing.y = 4.0_f32;
                            ui.add(egui::Label::new(egui::RichText::new(clean_label).font(strong_font(13.5_f32)).color(title_col)).wrap())
                                .on_hover_text(hint);
                            result = Some(add_control(ui));
                        });
                    } else {
                        ui.horizontal(|ui| {
                            let label_w = (inner_card_w * 0.46_f32).clamp(120.0_f32, 340.0_f32);
                            ui.allocate_ui_with_layout(egui::vec2(label_w, 0.0_f32), egui::Layout::top_down(egui::Align::LEFT), |ui| {
                                ui.set_max_width(label_w);
                                ui.spacing_mut().item_spacing.y = 1.0_f32;
                                ui.add(
                                    egui::Label::new(egui::RichText::new(clean_label).font(strong_font(14.0_f32)).color(title_col)).wrap(),
                                )
                                .on_hover_text(hint);
                                if !hint.is_empty() {
                                    ui.add(egui::Label::new(egui::RichText::new(short_hint(hint)).size(11.0_f32).color(hint_col)).wrap())
                                        .on_hover_text(hint);
                                }
                            });
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                result = Some(add_control(ui));
                            });
                        });
                    }
                });
            });
    });

    if is_sub {
        let card_rect = frame_resp.response.rect;
        let gx = card_rect.left() + 8.0_f32;
        let stroke = egui::Stroke::new(1.3_f32, BRASS_DIM.gamma_multiply(0.75_f32));
        let shapes = vec![
            egui::Shape::line_segment([egui::pos2(gx, card_rect.top() - 4.0), egui::pos2(gx, card_rect.center().y)], stroke),
            egui::Shape::line_segment(
                [egui::pos2(gx, card_rect.center().y), egui::pos2(card_rect.left() + indent - 2.0, card_rect.center().y)],
                stroke,
            ),
        ];
        ui.painter().set(where_gutter, egui::Shape::Vec(shapes));
    }
    if frame_resp.response.hovered() && !hint.is_empty() {
        frame_resp.response.on_hover_text(hint);
    }

    result.expect("option_row doit produire un contrôle")
}

/// Touche dessinée comme un capuchon de clavier forgé
pub(in crate::ui) fn keycap(ui: &mut egui::Ui, key: &str) {
    rpg_keycap(ui, key, false, 32.0_f32, false);
}

pub(in crate::ui) fn slider_row(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    hint: &str,
) -> egui::Response {
    slider_row_enabled(ui, true, label, value, range, hint)
}

pub(in crate::ui) fn slider_row_enabled(
    ui: &mut egui::Ui,
    enabled: bool,
    label: &str,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    hint: &str,
) -> egui::Response {
    option_row(ui, label, hint, enabled, |ui| {
        let slider_w = (ui.available_width() * 0.96_f32).clamp(110.0_f32, 260.0_f32);
        rpg_slider(ui, value, range, slider_w, |v| format!("{v:.2}")).on_hover_text(hint)
    })
}

/// Curseur de volume en pour cent. Vrai quand un réglage est terminé (curseur relâché ou clic)
pub(in crate::ui) fn volume_row(ui: &mut egui::Ui, enabled: bool, label: &str, value: &mut f32, hint: &str) -> bool {
    let response = option_row(ui, label, hint, enabled, |ui| {
        let slider_w = (ui.available_width() * 0.96_f32).clamp(110.0_f32, 260.0_f32);
        rpg_slider(ui, value, 0.0..=1.0, slider_w, |v| format!("{:.0} %", v * 100.0)).on_hover_text(hint)
    });
    response.drag_stopped() || (response.changed() && !response.dragged())
}

/// Choix exclusif présenté comme un sélecteur segmenté biseauté
pub(in crate::ui) fn choice_row<T: PartialEq + Copy>(ui: &mut egui::Ui, value: &mut T, choices: &[(T, &str)]) -> bool {
    rpg_choice_row(ui, value, choices)
}

/// Case à cocher sculptée en bronze et obsidienne (avec état Activé / Désactivé)
pub(in crate::ui) fn toggle_switch(ui: &mut egui::Ui, on: &mut bool) -> egui::Response {
    rpg_toggle(ui, on, true)
}

/// Bouton de remise à zéro sculpté ; renvoie vrai au clic
pub(in crate::ui) fn reset_button(ui: &mut egui::Ui, text: &str) -> bool {
    rpg_button(ui, egui::vec2(0.0_f32, 30.0_f32), text, Some(RpgIcon::Refresh), RpgButtonStyle::SecondaryBronze).clicked()
}

/// Bouton en forme de capuchon de clavier, doré quand il attend une touche
pub(in crate::ui) fn keycap_button(ui: &mut egui::Ui, text: &str, listening: bool) -> egui::Response {
    rpg_keycap(ui, text, listening, 84.0_f32, true)
}

/// Intitulé de section dans le codex des commandes
pub(in crate::ui) fn section_row(ui: &mut egui::Ui, title: &str) {
    ui.add_space(4.0_f32);
    caption(ui, title);
}

/// Ligne fixe de la page Commandes : description puis capuchons non modifiables
pub(in crate::ui) fn fixed_control_row(ui: &mut egui::Ui, keys: &[&str], description: &str) {
    let w = ui.available_width();
    egui::Frame::new()
        .fill(OBSIDIAN_ROW)
        .stroke(egui::Stroke::new(1.0_f32, BRASS_DIM.gamma_multiply(0.35_f32)))
        .corner_radius(egui::CornerRadius::same(3))
        .inner_margin(egui::Margin::symmetric(10, 5))
        .show(ui, |ui| {
            let inner = (w - 22.0_f32).max(100.0_f32);
            ui.set_width(inner);
            ui.set_max_width(inner);
            let reserved = (keys.len() as f32 * 56.0_f32 + 24.0_f32).min(inner * 0.48_f32);
            let text_w = (inner - reserved - 8.0_f32).max(70.0_f32);
            ui.horizontal(|ui| {
                ui.allocate_ui_with_layout(egui::vec2(text_w, 0.0_f32), egui::Layout::top_down(egui::Align::LEFT), |ui| {
                    ui.set_max_width(text_w);
                    ui.add(egui::Label::new(egui::RichText::new(description).size(12.5_f32).color(TEXT_SOFT)).wrap());
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0_f32;
                    for &key in keys.iter().rev() {
                        keycap(ui, key);
                    }
                });
            });
        });
}

/// Ligne modifiable de la page Commandes
pub(in crate::ui) fn bindable_control_row(ui: &mut egui::Ui, label: &str, key_text: &str, listening: bool) -> egui::Response {
    let w = ui.available_width();
    let mut clicked_resp = None;
    egui::Frame::new()
        .fill(if listening { OBSIDIAN_ROW_HOVER } else { OBSIDIAN_ROW })
        .stroke(egui::Stroke::new(1.0_f32, if listening { BRASS_BRIGHT } else { BRASS_DIM.gamma_multiply(0.45_f32) }))
        .corner_radius(egui::CornerRadius::same(3))
        .inner_margin(egui::Margin::symmetric(10, 5))
        .show(ui, |ui| {
            let inner = (w - 22.0_f32).max(100.0_f32);
            ui.set_width(inner);
            ui.set_max_width(inner);
            let text_w = (inner - 96.0_f32).max(70.0_f32);
            ui.horizontal(|ui| {
                ui.allocate_ui_with_layout(egui::vec2(text_w, 0.0_f32), egui::Layout::top_down(egui::Align::LEFT), |ui| {
                    ui.set_max_width(text_w);
                    ui.add(
                        egui::Label::new(egui::RichText::new(label).size(12.5_f32).color(if listening { GOLD_BRIGHT } else { TEXT_SOFT }))
                            .wrap(),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let resp = keycap_button(ui, key_text, listening).on_hover_text(if listening {
                        "Appuyez sur la nouvelle touche"
                    } else {
                        "Changer la touche"
                    });
                    clicked_resp = Some(resp);
                });
            });
        });
    clicked_resp.expect("bindable_control_row doit contenir un capuchon")
}

/// Bulle d'aide qui suit le pointeur
pub(in crate::ui) fn show_tooltip_at_pointer(ctx: &egui::Context, id: &str, add_contents: impl FnOnce(&mut egui::Ui)) {
    let id = egui::Id::unique(id);
    egui::Tooltip::always_open(ctx.clone(), egui::LayerId::new(egui::Order::Tooltip, id), id, egui::PopupAnchor::Pointer)
        .show(add_contents);
}

/// Entrée du menu principal en obsidienne et laiton avec icône dédiée
pub(in crate::ui) fn rpg_main_menu_row(
    ui: &mut egui::Ui,
    width: f32,
    label: &str,
    icon: RpgIcon,
    hint: &str,
    danger: bool,
) -> egui::Response {
    let height = 44.0_f32;
    let (rect, response) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    if ui.is_rect_visible(rect) {
        let hovered = response.hovered();
        let painter = ui.painter();
        let fill = if danger {
            if hovered { rpg_style::CRIMSON_BG_HOVER } else { rpg_style::CRIMSON_BG }
        } else if hovered {
            OBSIDIAN_ROW_HOVER
        } else {
            OBSIDIAN_ROW
        };
        let border = if danger {
            if hovered { rpg_style::CRIMSON_TEXT } else { rpg_style::CRIMSON_BORDER }
        } else if hovered {
            BRASS_BRIGHT
        } else {
            BRASS_DIM
        };
        let text_col = if danger {
            rpg_style::CRIMSON_TEXT
        } else if hovered {
            GOLD_BRIGHT
        } else {
            TEXT_SOFT
        };
        painter.rect_filled(rect, egui::CornerRadius::same(4), fill);
        painter.rect_stroke(rect, egui::CornerRadius::same(4), egui::Stroke::new(1.2_f32, border), egui::StrokeKind::Inside);

        let icon_box = egui::Rect::from_center_size(egui::pos2(rect.left() + 24.0_f32, rect.center().y), egui::vec2(24.0_f32, 24.0_f32));
        painter.rect_filled(icon_box, egui::CornerRadius::same(3), OBSIDIAN_DEEP);
        painter.rect_stroke(
            icon_box,
            egui::CornerRadius::same(3),
            egui::Stroke::new(1.0_f32, border.gamma_multiply(0.75)),
            egui::StrokeKind::Inside,
        );
        paint_rpg_icon(painter, icon, icon_box.shrink(5.0_f32), if danger { rpg_style::CRIMSON_TEXT } else { BRASS_BRIGHT });

        let galley = painter.layout_no_wrap(label.to_owned(), title_font(16.5_f32), text_col);
        let text_pos = egui::pos2(icon_box.right() + 12.0_f32, rect.center().y - galley.size().y * 0.5_f32);
        painter.galley_with_override_text_color(text_pos + egui::vec2(1.0, 1.0), galley.clone(), OBSIDIAN_DEEP);
        painter.galley(text_pos, galley, text_col);

        if !danger {
            painter.text(
                egui::pos2(rect.right() - 14.0_f32, rect.center().y),
                egui::Align2::RIGHT_CENTER,
                "›",
                strong_font(16.0_f32),
                if hovered { GOLD_BRIGHT } else { TEXT_DIM },
            );
        }
    }
    response.on_hover_text(hint)
}

/// Choix du mode de jeu et des triches d'une nouvelle partie : changer de mode remet les triches
/// à la valeur de ce mode (actives en créatif seulement)
pub(in crate::ui) fn rules_picker(ui: &mut egui::Ui, rules: &mut herocraft_common::GameRules) {
    use herocraft_common::{GameMode, GameRules};
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(6.0_f32, 4.0_f32);
        egui::Frame::new()
            .fill(OBSIDIAN_DEEP)
            .stroke(egui::Stroke::new(1.0_f32, BRASS_DIM.gamma_multiply(0.8_f32)))
            .corner_radius(egui::CornerRadius::same(4))
            .inner_margin(egui::Margin::same(3))
            .show(ui, |ui| {
                ui.spacing_mut().item_spacing.x = 3.0_f32;
                for mode in GameMode::ALL {
                    let selected = rules.mode == mode;
                    let galley = ui.painter().layout_no_wrap(mode.label().to_owned(), strong_font(12.5_f32), TEXT_SOFT);
                    let pip_pad = if selected { 11.0_f32 } else { 0.0_f32 };
                    let (rect, resp) =
                        ui.allocate_exact_size(egui::vec2(galley.size().x + 16.0_f32 + pip_pad, 24.0_f32), egui::Sense::click());
                    if ui.is_rect_visible(rect) {
                        let hovered = resp.hovered();
                        let fill = if selected {
                            egui::Color32::from_rgb(138, 98, 32)
                        } else if hovered {
                            OBSIDIAN_ROW_HOVER
                        } else {
                            OBSIDIAN_ROW
                        };
                        ui.painter().rect_filled(rect, egui::CornerRadius::same(3), fill);
                        if selected || hovered {
                            ui.painter().rect_stroke(
                                rect,
                                egui::CornerRadius::same(3),
                                egui::Stroke::new(1.0_f32, if selected { BRASS_BRIGHT } else { BRASS }),
                                egui::StrokeKind::Inside,
                            );
                        }
                        let tx = rect.center().x - (galley.size().x + pip_pad) * 0.5_f32;
                        if selected {
                            paint_diamond(
                                ui.painter(),
                                egui::pos2(tx + 4.0_f32, rect.center().y),
                                2.8_f32,
                                GOLD_BRIGHT,
                                egui::Stroke::NONE,
                            );
                        }
                        ui.painter().galley_with_override_text_color(
                            egui::pos2(tx + pip_pad, rect.center().y - galley.size().y * 0.5_f32),
                            galley,
                            if selected { GOLD_BRIGHT } else { TEXT_SOFT },
                        );
                    }
                    if resp.on_hover_text(mode.description()).clicked() && rules.mode != mode {
                        *rules = GameRules::new(mode);
                    }
                }
            });
        ui.add_space(4.0_f32);
        ui.horizontal(|ui| {
            rpg_toggle(ui, &mut rules.cheats, false).on_hover_text("Commandes /give, /tp, /summon, /fly… dans le chat");
            ui.label(egui::RichText::new("Triches").font(strong_font(12.5_f32)).color(TEXT_SOFT))
                .on_hover_text("Commandes /give, /tp, /summon, /fly… dans le chat");
        });
    });
    ui.label(egui::RichText::new(rules.mode.description()).size(11.5_f32).color(TEXT_DIM));
}
