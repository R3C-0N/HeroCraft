use super::*;

pub(in crate::ui) fn hud_frame(margin: crate::ui_skin::Margin) -> crate::ui_skin::SkinFrame {
    crate::ui_skin::SkinFrame::area(margin)
}

/// Petit intitulé de section en capitales
pub(in crate::ui) fn caption(ui: &mut egui::Ui, text: &str) {
    ui.label(egui::RichText::new(text).size(10.5_f32).strong().color(TEXT_DIM));
}

/// Filet de fer à pierre bleue, sous les titres du menu
pub(in crate::ui) fn ornament(ui: &mut egui::Ui, width: f32) {
    crate::ui_skin::ornament(ui, width);
}

/// Grande entrée du menu d'accueil, avec une ligne d'explication au survol
pub(in crate::ui) fn menu_entry(ui: &mut egui::Ui, size: egui::Vec2, text: &str, hint: Option<&str>) -> egui::Response {
    let button = SkinButton::new(egui::RichText::new(text).size(16.0_f32)).kind(ButtonKind::Menu).min_size(size);
    let response = ui.add(button);
    match hint {
        Some(hint) => response.on_hover_text(hint),
        None => response,
    }
}

/// Touche dessinée comme un capuchon de clavier
pub(in crate::ui) fn keycap(ui: &mut egui::Ui, key: &str) {
    crate::ui_skin::SkinFrame::new(crate::ui_skin::BOX, 0.5_f32, crate::ui_skin::Margin::symmetric(9.0_f32, 5.0_f32)).show(ui, |ui| {
        ui.label(egui::RichText::new(key).monospace().size(11.5_f32).color(crate::ui_skin::TEXT));
    });
}

/// Grille à deux colonnes (libellé, réglage) commune aux onglets d'options
pub(in crate::ui) fn settings_grid(ui: &mut egui::Ui, id: &str, add_rows: impl FnOnce(&mut egui::Ui)) {
    egui::Grid::new(id).num_columns(2).spacing([16.0_f32, 10.0_f32]).min_col_width(110.0_f32).show(ui, add_rows);
}

pub(in crate::ui) fn row_label(ui: &mut egui::Ui, text: &str, hint: &str) {
    ui.label(egui::RichText::new(text).color(TEXT_SOFT)).on_hover_text(hint);
}

pub(in crate::ui) fn slider_row(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    hint: &str,
) -> egui::Response {
    row_label(ui, label, hint);
    let response = ui.add(egui::Slider::new(value, range).fixed_decimals(2)).on_hover_text(hint);
    ui.end_row();
    response
}

pub(in crate::ui) fn slider_row_enabled(
    ui: &mut egui::Ui,
    enabled: bool,
    label: &str,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    hint: &str,
) {
    ui.add_enabled_ui(enabled, |ui| row_label(ui, label, hint));
    ui.add_enabled(enabled, egui::Slider::new(value, range).fixed_decimals(2)).on_hover_text(hint);
    ui.end_row();
}

/// Curseur de volume en pour cent. Vrai quand un réglage est terminé (curseur relâché ou clic) :
/// c'est le moment de l'enregistrer et de faire entendre le nouveau volume.
pub(in crate::ui) fn volume_row(ui: &mut egui::Ui, enabled: bool, label: &str, value: &mut f32, hint: &str) -> bool {
    ui.add_enabled_ui(enabled, |ui| row_label(ui, label, hint));
    let slider = egui::Slider::new(value, 0.0..=1.0)
        .custom_formatter(|v, _| format!("{:.0} %", v * 100.0))
        .custom_parser(|text| text.trim().trim_end_matches('%').trim().parse::<f64>().ok().map(|v| v / 100.0));
    let response = ui.add_enabled(enabled, slider).on_hover_text(hint);
    ui.end_row();
    response.drag_stopped() || (response.changed() && !response.dragged())
}

/// Choix exclusif présenté comme un sélecteur segmenté ; renvoie vrai si la valeur a changé
pub(in crate::ui) fn choice_row<T: PartialEq + Copy>(ui: &mut egui::Ui, value: &mut T, choices: &[(T, &str)]) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0_f32;
        for (choice, label) in choices {
            if ui.add(SkinButton::new(*label).kind(ButtonKind::Secondary).selected(*value == *choice).small()).clicked()
                && *value != *choice
            {
                *value = *choice;
                changed = true;
            }
        }
    });
    changed
}

/// Case à cocher de l'ancien thème (coche dorée sur bois sombre)
pub(in crate::ui) fn toggle_switch(ui: &mut egui::Ui, on: &mut bool) -> egui::Response {
    let size = egui::vec2(24.0_f32, 24.0_f32);
    let (rect, mut response) = ui.allocate_exact_size(size, egui::Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    if ui.is_rect_visible(rect) {
        crate::ui_skin::paint_checkbox(ui, rect, *on, response.hovered());
    }
    response
}

/// Bouton discret de remise à zéro en bas d'un onglet ; renvoie vrai au clic
pub(in crate::ui) fn reset_button(ui: &mut egui::Ui, text: &str) -> bool {
    ui.add_space(8.0_f32);
    ui.add(SkinButton::new(format!("↺  {}", text)).kind(ButtonKind::Secondary).small()).clicked()
}

/// Bouton en forme de capuchon de clavier, doré quand il attend une touche
pub(in crate::ui) fn keycap_button(ui: &mut egui::Ui, text: &str, listening: bool) -> egui::Response {
    ui.add(
        SkinButton::new(egui::RichText::new(text).monospace().size(11.5_f32))
            .kind(ButtonKind::Secondary)
            .selected(listening)
            .small()
            .min_size(egui::vec2(96.0_f32, 0.0_f32)),
    )
}

/// Intitulé de section sur toute une ligne de la grille des commandes
pub(in crate::ui) fn section_row(ui: &mut egui::Ui, title: &str) {
    ui.vertical(|ui| {
        ui.add_space(6.0_f32);
        caption(ui, title);
    });
    ui.end_row();
}

/// Ligne fixe de la page Commandes : touches non modifiables puis description
pub(in crate::ui) fn fixed_control_row(ui: &mut egui::Ui, keys: &[&str], description: &str) {
    ui.label(egui::RichText::new(description).color(TEXT_SOFT));
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 3.0_f32;
        for key in keys {
            keycap(ui, key);
        }
    });
    ui.end_row();
}

/// Bulle d'aide qui suit le pointeur
pub(in crate::ui) fn show_tooltip_at_pointer(ctx: &egui::Context, id: &str, add_contents: impl FnOnce(&mut egui::Ui)) {
    let id = egui::Id::unique(id);
    egui::Tooltip::always_open(ctx.clone(), egui::LayerId::new(egui::Order::Tooltip, id), id, egui::PopupAnchor::Pointer)
        .show(add_contents);
}

/// Choix du mode de jeu et des triches d'une nouvelle partie : changer de mode remet les triches
/// à la valeur de ce mode (actives en créatif seulement)
pub(in crate::ui) fn rules_picker(ui: &mut egui::Ui, rules: &mut herocraft_common::GameRules) {
    use herocraft_common::{GameMode, GameRules};
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new("Mode").color(TEXT_SOFT));
        for mode in GameMode::ALL {
            if ui.selectable_label(rules.mode == mode, mode.label()).on_hover_text(mode.description()).clicked() && rules.mode != mode {
                *rules = GameRules::new(mode);
            }
        }
        ui.add_space(12.0_f32);
        ui.checkbox(&mut rules.cheats, egui::RichText::new("Triches").color(TEXT_SOFT))
            .on_hover_text("Commandes /give, /tp, /summon, /fly… dans le chat");
    });
    ui.label(egui::RichText::new(rules.mode.description()).size(11.5_f32).color(TEXT_DIM));
}
