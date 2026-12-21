//! Briques graphiques dark-fantasy RPG partagées par les menus (01–11) et l'inventaire (17) :
//! cadres sculptés en obsidienne et laiton, ornements filigranes, icônes géométriques nettes,
//! boutons biseautés, curseurs dorés, bascules forgées, capuchons de touches et matières.

use herocraft_common::EquipSlot;

use crate::theme::{GOLD_BRIGHT, TEXT_DIM, TEXT_SOFT};
use crate::ui_skin::{self, Skin, strong_font, title_font};

// === Palette unifiée (obsidienne, laiton vieilli, améthyste du néant, cuir, parchemin) ===

pub const OBSIDIAN_BG: egui::Color32 = egui::Color32::from_rgba_premultiplied(15, 11, 8, 240);
pub const OBSIDIAN_DEEP: egui::Color32 = egui::Color32::from_rgb(10, 7, 5);
pub const OBSIDIAN_ROW: egui::Color32 = egui::Color32::from_rgba_premultiplied(24, 18, 13, 210);
pub const OBSIDIAN_ROW_HOVER: egui::Color32 = egui::Color32::from_rgba_premultiplied(38, 28, 18, 232);
pub const OBSIDIAN_CARD: egui::Color32 = egui::Color32::from_rgba_premultiplied(20, 15, 11, 224);

pub const AMETHYST_BG: egui::Color32 = egui::Color32::from_rgba_premultiplied(19, 13, 30, 238);
pub const AMETHYST_BORDER: egui::Color32 = egui::Color32::from_rgb(122, 88, 188);
pub const AMETHYST_GLOW: egui::Color32 = egui::Color32::from_rgb(184, 146, 255);

pub const BRASS: egui::Color32 = egui::Color32::from_rgb(206, 158, 68);
pub const BRASS_DIM: egui::Color32 = egui::Color32::from_rgb(112, 82, 34);
pub const BRASS_BRIGHT: egui::Color32 = egui::Color32::from_rgb(245, 206, 112);
pub const EMBER: egui::Color32 = egui::Color32::from_rgb(255, 154, 62);

pub const CRIMSON_BG: egui::Color32 = egui::Color32::from_rgb(44, 18, 16);
pub const CRIMSON_BG_HOVER: egui::Color32 = egui::Color32::from_rgb(66, 24, 20);
pub const CRIMSON_BORDER: egui::Color32 = egui::Color32::from_rgb(154, 68, 56);
pub const CRIMSON_TEXT: egui::Color32 = egui::Color32::from_rgb(244, 168, 152);

pub const LEATHER_DARK: egui::Color32 = egui::Color32::from_rgb(54, 30, 15);
pub const LEATHER_STITCH: egui::Color32 = egui::Color32::from_rgb(214, 178, 122);
pub const LEATHER_POCKET: egui::Color32 = egui::Color32::from_rgb(40, 22, 11);

pub const PARCHMENT_INK: egui::Color32 = egui::Color32::from_rgb(44, 27, 14);
pub const PARCHMENT_INK_DIM: egui::Color32 = egui::Color32::from_rgb(106, 77, 46);
pub const PARCHMENT_CARD: egui::Color32 = egui::Color32::from_rgb(233, 219, 188);
pub const PARCHMENT_SELECTED: egui::Color32 = egui::Color32::from_rgb(246, 228, 172);
pub const PARCHMENT_BORDER: egui::Color32 = egui::Color32::from_rgb(142, 108, 64);

pub const BADGE_BLUE_BG: egui::Color32 = egui::Color32::from_rgb(28, 42, 66);
pub const BADGE_BLUE_BORDER: egui::Color32 = egui::Color32::from_rgb(88, 128, 188);
pub const BADGE_BLUE_TEXT: egui::Color32 = egui::Color32::from_rgb(184, 214, 255);

// Palette flottante nocturne (écran 01 · Menu principal) — linéaires exacts via from_rgba_unmultiplied
#[inline]
pub fn slate_float_bg() -> egui::Color32 {
    egui::Color32::from_rgba_unmultiplied(18, 28, 42, 182)
}
#[inline]
pub fn slate_float_quit_bg() -> egui::Color32 {
    egui::Color32::from_rgba_unmultiplied(18, 22, 32, 174)
}
#[inline]
pub fn slate_float_border() -> egui::Color32 {
    egui::Color32::from_rgba_unmultiplied(162, 190, 218, 128)
}
#[inline]
pub fn slate_float_inner() -> egui::Color32 {
    egui::Color32::from_rgba_unmultiplied(154, 184, 214, 46)
}
#[inline]
pub fn slate_float_top_hl() -> egui::Color32 {
    egui::Color32::from_rgba_unmultiplied(220, 236, 255, 52)
}
#[inline]
pub fn arcane_cyan_bg() -> egui::Color32 {
    egui::Color32::from_rgba_unmultiplied(24, 58, 86, 204)
}
#[inline]
pub fn arcane_cyan_border() -> egui::Color32 {
    egui::Color32::from_rgba_unmultiplied(132, 236, 255, 240)
}
#[inline]
pub fn arcane_cyan_glow() -> egui::Color32 {
    egui::Color32::from_rgba_unmultiplied(72, 210, 250, 62)
}
pub const ARCANE_CYAN_CORE: egui::Color32 = egui::Color32::from_rgb(206, 251, 255);
#[inline]
pub fn gold_card_bg() -> egui::Color32 {
    egui::Color32::from_rgba_unmultiplied(54, 38, 22, 206)
}
#[inline]
pub fn gold_card_bg_hover() -> egui::Color32 {
    egui::Color32::from_rgba_unmultiplied(78, 54, 28, 226)
}
pub const GOLD_CARD_MEANDER: egui::Color32 = egui::Color32::from_rgb(255, 235, 168);
#[inline]
pub fn quit_hover_bg() -> egui::Color32 {
    egui::Color32::from_rgba_unmultiplied(50, 26, 26, 212)
}
#[inline]
pub fn quit_hover_border() -> egui::Color32 {
    egui::Color32::from_rgba_unmultiplied(232, 142, 122, 210)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CodexAccent {
    Brass,
    Amethyst,
}

impl CodexAccent {
    pub fn border(self) -> egui::Color32 {
        match self {
            Self::Brass => BRASS,
            Self::Amethyst => AMETHYST_BORDER,
        }
    }

    pub fn border_dim(self) -> egui::Color32 {
        match self {
            Self::Brass => BRASS_DIM,
            Self::Amethyst => egui::Color32::from_rgb(76, 54, 124),
        }
    }

    pub fn gem(self) -> egui::Color32 {
        match self {
            Self::Brass => BRASS_BRIGHT,
            Self::Amethyst => AMETHYST_GLOW,
        }
    }

    pub fn tint(self) -> egui::Color32 {
        match self {
            Self::Brass => egui::Color32::from_rgba_unmultiplied(235, 226, 214, 240),
            Self::Amethyst => egui::Color32::from_rgba_unmultiplied(206, 186, 242, 236),
        }
    }
}

/// Forme de losange centrée en `center`
pub fn diamond_shape(center: egui::Pos2, radius: f32, fill: egui::Color32, stroke: egui::Stroke) -> egui::Shape {
    let pts = vec![
        egui::pos2(center.x, center.y - radius),
        egui::pos2(center.x + radius, center.y),
        egui::pos2(center.x, center.y + radius),
        egui::pos2(center.x - radius, center.y),
    ];
    egui::Shape::convex_polygon(pts, fill, stroke)
}

/// Losange centré en `center` de demi-diagonale `radius`
pub fn paint_diamond(painter: &egui::Painter, center: egui::Pos2, radius: f32, fill: egui::Color32, stroke: egui::Stroke) {
    painter.add(diamond_shape(center, radius, fill, stroke));
}

/// Séparateur horizontal filigrane orné d'une gemme losange centrale
pub fn paint_filigree_divider(painter: &egui::Painter, rect: egui::Rect, accent: CodexAccent) {
    let y = rect.center().y;
    let cx = rect.center().x;
    let gem_r = 4.0_f32;
    let line_stroke = egui::Stroke::new(1.0_f32, accent.border_dim());
    let left_end = (cx - gem_r - 6.0_f32).max(rect.left());
    let right_start = (cx + gem_r + 6.0_f32).min(rect.right());
    if left_end > rect.left() {
        painter.line_segment([egui::pos2(rect.left(), y), egui::pos2(left_end, y)], line_stroke);
    }
    if rect.right() > right_start {
        painter.line_segment([egui::pos2(right_start, y), egui::pos2(rect.right(), y)], line_stroke);
    }
    paint_diamond(painter, egui::pos2(cx, y), gem_r, accent.gem(), egui::Stroke::new(1.0_f32, OBSIDIAN_DEEP));
}

/// Construit toutes les formes d'un cadre RPG en obsidienne grainée en une seule passe
pub fn codex_frame_shape(skin: &Skin, rect: egui::Rect, accent: CodexAccent) -> egui::Shape {
    if !rect.is_positive() {
        return egui::Shape::Noop;
    }
    let mut shapes = Vec::new();
    let outer_round = egui::CornerRadius::same(6);
    shapes.push(egui::Shape::rect_filled(rect.translate(egui::vec2(0.0, 4.0)), outer_round, egui::Color32::from_black_alpha(120)));
    shapes.push(egui::Shape::rect_filled(rect, outer_round, OBSIDIAN_DEEP));
    shapes.push(ui_skin::tiled_shape(skin.obsidian_grain(), rect.shrink(2.0_f32), 1.0_f32, accent.tint()));

    let v_h = (rect.height() * 0.16_f32).min(48.0_f32);
    shapes.push(egui::Shape::rect_filled(
        egui::Rect::from_min_size(rect.min + egui::vec2(2.0, 2.0), egui::vec2((rect.width() - 4.0).max(0.0), v_h)),
        egui::CornerRadius::ZERO,
        egui::Color32::from_white_alpha(7),
    ));
    shapes.push(egui::Shape::rect_filled(
        egui::Rect::from_min_size(egui::pos2(rect.left() + 2.0, rect.bottom() - 2.0 - v_h), egui::vec2((rect.width() - 4.0).max(0.0), v_h)),
        egui::CornerRadius::ZERO,
        egui::Color32::from_black_alpha(50),
    ));

    shapes.push(egui::Shape::rect_stroke(rect, outer_round, egui::Stroke::new(2.0_f32, OBSIDIAN_DEEP), egui::StrokeKind::Outside));
    shapes.push(egui::Shape::rect_stroke(rect, outer_round, egui::Stroke::new(1.5_f32, accent.border()), egui::StrokeKind::Inside));
    shapes.push(egui::Shape::rect_stroke(
        rect.shrink(5.0_f32),
        egui::CornerRadius::same(3),
        egui::Stroke::new(1.0_f32, accent.border_dim()),
        egui::StrokeKind::Inside,
    ));

    let arm = 14.0_f32.min(rect.width() * 0.12_f32).min(rect.height() * 0.12_f32);
    let corner_stroke = egui::Stroke::new(2.0_f32, accent.gem());
    let corners = [
        (rect.left_top() + egui::vec2(3.0, 3.0), 1.0_f32, 1.0_f32),
        (rect.right_top() + egui::vec2(-3.0, 3.0), -1.0_f32, 1.0_f32),
        (rect.left_bottom() + egui::vec2(3.0, -3.0), 1.0_f32, -1.0_f32),
        (rect.right_bottom() + egui::vec2(-3.0, -3.0), -1.0_f32, -1.0_f32),
    ];
    for (p, sx, sy) in corners {
        shapes.push(egui::Shape::line_segment([p, egui::pos2(p.x + sx * arm, p.y)], corner_stroke));
        shapes.push(egui::Shape::line_segment([p, egui::pos2(p.x, p.y + sy * arm)], corner_stroke));
        shapes.push(diamond_shape(
            egui::pos2(p.x + sx * 5.0_f32, p.y + sy * 5.0_f32),
            2.4_f32,
            accent.gem(),
            egui::Stroke::new(0.8_f32, OBSIDIAN_DEEP),
        ));
    }

    if rect.width() >= 180.0 {
        for y in [rect.top() + 1.0_f32, rect.bottom() - 1.0_f32] {
            shapes.push(diamond_shape(egui::pos2(rect.center().x, y), 4.5_f32, accent.gem(), egui::Stroke::new(1.0_f32, OBSIDIAN_DEEP)));
            shapes.push(diamond_shape(egui::pos2(rect.center().x - 12.0, y), 2.3_f32, accent.border(), egui::Stroke::NONE));
            shapes.push(diamond_shape(egui::pos2(rect.center().x + 12.0, y), 2.3_f32, accent.border(), egui::Stroke::NONE));
        }
    }
    egui::Shape::Vec(shapes)
}

pub fn paint_codex_frame(painter: &egui::Painter, skin: &Skin, rect: egui::Rect, accent: CodexAccent) {
    painter.add(codex_frame_shape(skin, rect, accent));
}

/// Conteneur RPG à la manière de `SkinFrame`, dessiné en obsidienne grainée et laiton/améthyste
pub struct CodexFrame {
    pub accent: CodexAccent,
    pub margin: ui_skin::Margin,
}

impl CodexFrame {
    pub fn new(accent: CodexAccent, margin: ui_skin::Margin) -> Self {
        Self { accent, margin }
    }

    pub fn show<R>(self, ui: &mut egui::Ui, add_contents: impl FnOnce(&mut egui::Ui) -> R) -> egui::InnerResponse<R> {
        let skin = ui_skin::skin(ui.ctx());
        let where_to_paint = ui.painter().add(egui::Shape::Noop);
        let outer_available = ui.available_rect_before_wrap();
        let inner_rect = egui::Rect::from_min_max(
            outer_available.min + egui::vec2(self.margin.left, self.margin.top),
            (outer_available.max - egui::vec2(self.margin.right, self.margin.bottom))
                .max(outer_available.min + egui::vec2(self.margin.left, self.margin.top)),
        );
        let mut content_ui = ui.new_child(egui::UiBuilder::new().max_rect(inner_rect).layout(*ui.layout()));
        let inner = add_contents(&mut content_ui);
        let content_rect = content_ui.min_rect();
        let outer_rect = egui::Rect::from_min_max(
            content_rect.min - egui::vec2(self.margin.left, self.margin.top),
            content_rect.max + egui::vec2(self.margin.right, self.margin.bottom),
        );
        ui.painter().set(where_to_paint, codex_frame_shape(&skin, outer_rect, self.accent));
        let response = ui.allocate_rect(outer_rect, egui::Sense::hover());
        egui::InnerResponse::new(inner, response)
    }
}

/// Pictogrammes vectoriels géométriques nets (remplace les glyphes Unicode disparates)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RpgIcon {
    Flame,
    Sword,
    TwinHelms,
    Campfire,
    Gear,
    Door,
    Scroll,
    Back,
    Display,
    Lighting,
    Clouds,
    Hdr,
    Shadows,
    Atmosphere,
    Audio,
    Controls,
    Shield,
    Weight,
    Star,
    Refresh,
    Plus,
    Trash,
    Sparkle,
    Signal(u8),
    Search,
}

pub fn paint_rpg_icon(painter: &egui::Painter, icon: RpgIcon, rect: egui::Rect, color: egui::Color32) {
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.44_f32;
    let stroke = egui::Stroke::new((r * 0.24_f32).clamp(1.2_f32, 2.1_f32), color);

    match icon {
        RpgIcon::Flame => {
            let outer = vec![
                egui::pos2(c.x, c.y - r),
                egui::pos2(c.x + r * 0.68, c.y - r * 0.05),
                egui::pos2(c.x + r * 0.48, c.y + r * 0.78),
                egui::pos2(c.x, c.y + r * 0.96),
                egui::pos2(c.x - r * 0.48, c.y + r * 0.78),
                egui::pos2(c.x - r * 0.68, c.y - r * 0.05),
            ];
            painter.add(egui::Shape::convex_polygon(outer, color, egui::Stroke::NONE));
            let inner = vec![
                egui::pos2(c.x, c.y - r * 0.15),
                egui::pos2(c.x + r * 0.28, c.y + r * 0.45),
                egui::pos2(c.x, c.y + r * 0.8),
                egui::pos2(c.x - r * 0.28, c.y + r * 0.45),
            ];
            painter.add(egui::Shape::convex_polygon(inner, OBSIDIAN_DEEP, egui::Stroke::NONE));
        }
        RpgIcon::Sword => {
            // Lame diagonale bas-gauche -> haut-droit + garde et pommeau
            painter.line_segment(
                [egui::pos2(c.x - r * 0.35, c.y + r * 0.35), egui::pos2(c.x + r * 0.85, c.y - r * 0.85)],
                egui::Stroke::new(stroke.width * 1.25, color),
            );
            painter.line_segment([egui::pos2(c.x - r * 0.65, c.y + r * 0.05), egui::pos2(c.x - r * 0.05, c.y + r * 0.65)], stroke);
            painter.line_segment([egui::pos2(c.x - r * 0.45, c.y + r * 0.45), egui::pos2(c.x - r * 0.8, c.y + r * 0.8)], stroke);
        }
        RpgIcon::TwinHelms => {
            // Heaume arrière en acier atténué + heaume avant net avec visière et cimier doré
            let back_col = color.gamma_multiply(0.68);
            let visor_col = OBSIDIAN_DEEP;
            let back = vec![
                egui::pos2(c.x + r * 0.05, c.y - r * 0.72),
                egui::pos2(c.x + r * 0.45, c.y - r * 0.86),
                egui::pos2(c.x + r * 0.85, c.y - r * 0.56),
                egui::pos2(c.x + r * 0.85, c.y + r * 0.45),
                egui::pos2(c.x + r * 0.45, c.y + r * 0.72),
                egui::pos2(c.x + r * 0.05, c.y + r * 0.48),
            ];
            painter.add(egui::Shape::convex_polygon(back, back_col, egui::Stroke::new(1.0, visor_col)));
            painter.line_segment(
                [egui::pos2(c.x + r * 0.2, c.y - r * 0.14), egui::pos2(c.x + r * 0.72, c.y - r * 0.14)],
                egui::Stroke::new(1.4, visor_col),
            );
            painter.line_segment(
                [egui::pos2(c.x + r * 0.46, c.y - r * 0.34), egui::pos2(c.x + r * 0.46, c.y + r * 0.42)],
                egui::Stroke::new(1.3, visor_col),
            );

            let front = vec![
                egui::pos2(c.x - r * 0.88, c.y - r * 0.36),
                egui::pos2(c.x - r * 0.38, c.y - r * 0.74),
                egui::pos2(c.x + r * 0.12, c.y - r * 0.36),
                egui::pos2(c.x + r * 0.12, c.y + r * 0.62),
                egui::pos2(c.x - r * 0.38, c.y + r * 0.88),
                egui::pos2(c.x - r * 0.88, c.y + r * 0.62),
            ];
            painter.add(egui::Shape::convex_polygon(front, color, egui::Stroke::new(1.0, visor_col)));
            // Cimier doré + visière en T
            painter.line_segment(
                [egui::pos2(c.x - r * 0.38, c.y - r * 0.74), egui::pos2(c.x - r * 0.38, c.y - r * 0.42)],
                egui::Stroke::new(2.0, GOLD_BRIGHT),
            );
            painter.line_segment(
                [egui::pos2(c.x - r * 0.72, c.y - r * 0.04), egui::pos2(c.x - r * 0.04, c.y - r * 0.04)],
                egui::Stroke::new(1.6, visor_col),
            );
            painter.line_segment(
                [egui::pos2(c.x - r * 0.38, c.y - r * 0.26), egui::pos2(c.x - r * 0.38, c.y + r * 0.56)],
                egui::Stroke::new(1.5, visor_col),
            );
        }
        RpgIcon::Campfire => {
            let flame = vec![
                egui::pos2(c.x, c.y - r * 0.9),
                egui::pos2(c.x + r * 0.45, c.y + r * 0.05),
                egui::pos2(c.x, c.y + r * 0.35),
                egui::pos2(c.x - r * 0.45, c.y + r * 0.05),
            ];
            painter.add(egui::Shape::convex_polygon(flame, color, egui::Stroke::NONE));
            painter.line_segment([egui::pos2(c.x - r * 0.78, c.y + r * 0.45), egui::pos2(c.x + r * 0.78, c.y + r * 0.82)], stroke);
            painter.line_segment([egui::pos2(c.x - r * 0.78, c.y + r * 0.82), egui::pos2(c.x + r * 0.78, c.y + r * 0.45)], stroke);
        }
        RpgIcon::Gear => {
            painter.circle_stroke(c, r * 0.52, stroke);
            painter.circle_filled(c, r * 0.20, color);
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::FRAC_PI_4;
                let p0 = c + egui::vec2(a.cos(), a.sin()) * (r * 0.62);
                let p1 = c + egui::vec2(a.cos(), a.sin()) * (r * 0.92);
                painter.line_segment([p0, p1], stroke);
            }
        }
        RpgIcon::Door => {
            let frame = egui::Rect::from_center_size(c, egui::vec2(r * 1.25, r * 1.75));
            painter.rect_stroke(frame, egui::CornerRadius { nw: 4, ne: 4, sw: 0, se: 0 }, stroke, egui::StrokeKind::Middle);
            painter.circle_filled(egui::pos2(frame.right() - r * 0.35, c.y + r * 0.08), (r * 0.16).max(1.4), color);
        }
        RpgIcon::Scroll => {
            let body = egui::Rect::from_center_size(c, egui::vec2(r * 1.4, r * 1.45));
            painter.rect_stroke(body, egui::CornerRadius::same(2), stroke, egui::StrokeKind::Middle);
            painter.line_segment([egui::pos2(c.x - r * 0.35, c.y - r * 0.25), egui::pos2(c.x + r * 0.35, c.y - r * 0.25)], stroke);
            painter.line_segment([egui::pos2(c.x - r * 0.35, c.y + r * 0.15), egui::pos2(c.x + r * 0.25, c.y + r * 0.15)], stroke);
        }
        RpgIcon::Back => {
            let pts =
                [egui::pos2(c.x + r * 0.35, c.y - r * 0.65), egui::pos2(c.x - r * 0.42, c.y), egui::pos2(c.x + r * 0.35, c.y + r * 0.65)];
            painter.add(egui::Shape::line(pts.to_vec(), stroke));
        }
        RpgIcon::Display => {
            let mon = egui::Rect::from_center_size(egui::pos2(c.x, c.y - r * 0.15), egui::vec2(r * 1.75, r * 1.15));
            painter.rect_stroke(mon, egui::CornerRadius::same(1), stroke, egui::StrokeKind::Middle);
            painter.line_segment([egui::pos2(c.x, mon.bottom()), egui::pos2(c.x, c.y + r * 0.8)], stroke);
            painter.line_segment([egui::pos2(c.x - r * 0.48, c.y + r * 0.8), egui::pos2(c.x + r * 0.48, c.y + r * 0.8)], stroke);
        }
        RpgIcon::Lighting => {
            painter.circle_stroke(c, r * 0.46, stroke);
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::FRAC_PI_4;
                let p0 = c + egui::vec2(a.cos(), a.sin()) * (r * 0.68);
                let p1 = c + egui::vec2(a.cos(), a.sin()) * (r * 0.96);
                painter.line_segment([p0, p1], stroke);
            }
        }
        RpgIcon::Clouds => {
            let base = egui::Rect::from_center_size(egui::pos2(c.x, c.y + r * 0.22), egui::vec2(r * 1.65, r * 0.65));
            painter.rect_stroke(base, egui::CornerRadius::same(4), stroke, egui::StrokeKind::Middle);
            painter.circle_stroke(egui::pos2(c.x - r * 0.2, c.y - r * 0.18), r * 0.38, stroke);
            painter.circle_stroke(egui::pos2(c.x + r * 0.28, c.y - r * 0.08), r * 0.30, stroke);
        }
        RpgIcon::Hdr | RpgIcon::Sparkle => {
            let pts = vec![
                egui::pos2(c.x, c.y - r),
                egui::pos2(c.x + r * 0.26, c.y - r * 0.26),
                egui::pos2(c.x + r, c.y),
                egui::pos2(c.x + r * 0.26, c.y + r * 0.26),
                egui::pos2(c.x, c.y + r),
                egui::pos2(c.x - r * 0.26, c.y + r * 0.26),
                egui::pos2(c.x - r, c.y),
                egui::pos2(c.x - r * 0.26, c.y - r * 0.26),
            ];
            painter.add(egui::Shape::closed_line(pts, stroke));
            painter.circle_filled(c, r * 0.18, color);
        }
        RpgIcon::Shadows => {
            painter.circle_stroke(c, r * 0.78, stroke);
            let half = vec![
                egui::pos2(c.x, c.y - r * 0.78),
                egui::pos2(c.x + r * 0.74, c.y - r * 0.26),
                egui::pos2(c.x + r * 0.74, c.y + r * 0.26),
                egui::pos2(c.x, c.y + r * 0.78),
            ];
            painter.add(egui::Shape::convex_polygon(half, color, egui::Stroke::NONE));
        }
        RpgIcon::Atmosphere => {
            let y0 = c.y + r * 0.32;
            painter.line_segment([egui::pos2(c.x - r * 0.9, y0), egui::pos2(c.x + r * 0.9, y0)], stroke);
            painter.line_segment([egui::pos2(c.x - r * 0.65, y0 + r * 0.36), egui::pos2(c.x + r * 0.65, y0 + r * 0.36)], stroke);
            painter.circle_stroke(egui::pos2(c.x, y0 - r * 0.22), r * 0.42, stroke);
        }
        RpgIcon::Audio => {
            let cone = vec![
                egui::pos2(c.x - r * 0.75, c.y - r * 0.28),
                egui::pos2(c.x - r * 0.35, c.y - r * 0.28),
                egui::pos2(c.x + r * 0.12, c.y - r * 0.72),
                egui::pos2(c.x + r * 0.12, c.y + r * 0.72),
                egui::pos2(c.x - r * 0.35, c.y + r * 0.28),
                egui::pos2(c.x - r * 0.75, c.y + r * 0.28),
            ];
            painter.add(egui::Shape::convex_polygon(cone, color, egui::Stroke::NONE));
            painter.line_segment([egui::pos2(c.x + r * 0.42, c.y - r * 0.34), egui::pos2(c.x + r * 0.56, c.y)], stroke);
            painter.line_segment([egui::pos2(c.x + r * 0.56, c.y), egui::pos2(c.x + r * 0.42, c.y + r * 0.34)], stroke);
            painter.line_segment([egui::pos2(c.x + r * 0.74, c.y - r * 0.58), egui::pos2(c.x + r * 0.92, c.y)], stroke);
            painter.line_segment([egui::pos2(c.x + r * 0.92, c.y), egui::pos2(c.x + r * 0.74, c.y + r * 0.58)], stroke);
        }
        RpgIcon::Controls => {
            let box_r = egui::Rect::from_center_size(c, egui::vec2(r * 1.85, r * 1.25));
            painter.rect_stroke(box_r, egui::CornerRadius::same(2), stroke, egui::StrokeKind::Middle);
            for dx in [-0.45_f32, 0.0, 0.45] {
                painter.circle_filled(egui::pos2(c.x + r * dx, c.y - r * 0.18), (r * 0.12).max(1.2), color);
            }
            painter.line_segment([egui::pos2(c.x - r * 0.45, c.y + r * 0.26), egui::pos2(c.x + r * 0.45, c.y + r * 0.26)], stroke);
        }
        RpgIcon::Shield => {
            let pts = vec![
                egui::pos2(c.x - r * 0.7, c.y - r * 0.75),
                egui::pos2(c.x + r * 0.7, c.y - r * 0.75),
                egui::pos2(c.x + r * 0.7, c.y + r * 0.05),
                egui::pos2(c.x, c.y + r * 0.9),
                egui::pos2(c.x - r * 0.7, c.y + r * 0.05),
            ];
            painter.add(egui::Shape::closed_line(pts, stroke));
            painter.line_segment([egui::pos2(c.x, c.y - r * 0.7), egui::pos2(c.x, c.y + r * 0.8)], stroke);
        }
        RpgIcon::Weight => {
            painter.circle_stroke(egui::pos2(c.x, c.y - r * 0.52), r * 0.26, stroke);
            let body = vec![
                egui::pos2(c.x - r * 0.48, c.y - r * 0.22),
                egui::pos2(c.x + r * 0.48, c.y - r * 0.22),
                egui::pos2(c.x + r * 0.74, c.y + r * 0.78),
                egui::pos2(c.x - r * 0.74, c.y + r * 0.78),
            ];
            painter.add(egui::Shape::convex_polygon(body, color, egui::Stroke::NONE));
        }
        RpgIcon::Star => {
            paint_diamond(painter, c, r * 0.82, color, egui::Stroke::NONE);
            painter.line_segment([egui::pos2(c.x - r * 0.65, c.y - r * 0.65), egui::pos2(c.x + r * 0.65, c.y + r * 0.65)], stroke);
            painter.line_segment([egui::pos2(c.x - r * 0.65, c.y + r * 0.65), egui::pos2(c.x + r * 0.65, c.y - r * 0.65)], stroke);
        }
        RpgIcon::Refresh => {
            painter.circle_stroke(c, r * 0.65, stroke);
            painter.line_segment([egui::pos2(c.x + r * 0.25, c.y - r * 0.72), egui::pos2(c.x + r * 0.68, c.y - r * 0.45)], stroke);
        }
        RpgIcon::Plus => {
            painter.line_segment([egui::pos2(c.x - r * 0.75, c.y), egui::pos2(c.x + r * 0.75, c.y)], stroke);
            painter.line_segment([egui::pos2(c.x, c.y - r * 0.75), egui::pos2(c.x, c.y + r * 0.75)], stroke);
        }
        RpgIcon::Trash => {
            painter.line_segment([egui::pos2(c.x - r * 0.75, c.y - r * 0.5), egui::pos2(c.x + r * 0.75, c.y - r * 0.5)], stroke);
            let box_r = egui::Rect::from_center_size(egui::pos2(c.x, c.y + r * 0.2), egui::vec2(r * 1.1, r * 1.15));
            painter.rect_stroke(box_r, egui::CornerRadius::ZERO, stroke, egui::StrokeKind::Middle);
        }
        RpgIcon::Signal(bars) => {
            for b in 0..4_u8 {
                let h = r * (0.45 + 0.38 * b as f32);
                let x = c.x - r * 0.75 + b as f32 * r * 0.48;
                let bar = egui::Rect::from_min_size(egui::pos2(x, c.y + r * 0.85 - h), egui::vec2(r * 0.30, h));
                let col = if b < bars { color } else { color.gamma_multiply(0.28) };
                painter.rect_filled(bar, egui::CornerRadius::same(1), col);
            }
        }
        RpgIcon::Search => {
            painter.circle_stroke(egui::pos2(c.x - r * 0.16, c.y - r * 0.16), r * 0.52, stroke);
            painter.line_segment([egui::pos2(c.x + r * 0.22, c.y + r * 0.22), egui::pos2(c.x + r * 0.78, c.y + r * 0.78)], stroke);
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RpgButtonStyle {
    PrimaryGold,
    SecondaryBronze,
    DangerCrimson,
    BackChip,
}

/// Bouton RPG biseauté (or bruni, bronze gravé, pourpre danger ou puce retour)
pub fn rpg_button(ui: &mut egui::Ui, size: egui::Vec2, label: &str, icon: Option<RpgIcon>, style: RpgButtonStyle) -> egui::Response {
    let enabled = ui.is_enabled();
    let font = match style {
        RpgButtonStyle::PrimaryGold => title_font(16.0_f32),
        RpgButtonStyle::SecondaryBronze | RpgButtonStyle::DangerCrimson => strong_font(14.0_f32),
        RpgButtonStyle::BackChip => strong_font(13.5_f32),
    };
    let galley = ui.painter().layout_no_wrap(label.to_owned(), font, TEXT_SOFT);
    let icon_pad = if icon.is_some() { 22.0_f32 } else { 0.0_f32 };
    let h_pad = if style == RpgButtonStyle::PrimaryGold { 42.0_f32 } else { 28.0_f32 };
    let desired = egui::vec2((galley.size().x + h_pad + icon_pad).max(size.x), size.y.max(28.0_f32));
    let (rect, response) = ui.allocate_exact_size(desired, egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, enabled, label));

    if ui.is_rect_visible(rect) {
        let hovered = enabled && response.hovered();
        let down = enabled && response.is_pointer_button_down_on();
        let painter = ui.painter();

        let (fill, border, text_col) = match style {
            RpgButtonStyle::PrimaryGold => {
                if !enabled {
                    (egui::Color32::from_rgb(46, 36, 20), BRASS_DIM, TEXT_DIM)
                } else if down {
                    (egui::Color32::from_rgb(138, 96, 30), GOLD_BRIGHT, GOLD_BRIGHT)
                } else if hovered {
                    (egui::Color32::from_rgb(164, 118, 40), GOLD_BRIGHT, egui::Color32::WHITE)
                } else {
                    (egui::Color32::from_rgb(122, 86, 28), BRASS_BRIGHT, GOLD_BRIGHT)
                }
            }
            RpgButtonStyle::SecondaryBronze => {
                if !enabled {
                    (OBSIDIAN_DEEP, BRASS_DIM.gamma_multiply(0.5), TEXT_DIM)
                } else if down {
                    (egui::Color32::from_rgb(46, 34, 20), BRASS_BRIGHT, GOLD_BRIGHT)
                } else if hovered {
                    (OBSIDIAN_ROW_HOVER, BRASS, GOLD_BRIGHT)
                } else {
                    (OBSIDIAN_ROW, BRASS_DIM, TEXT_SOFT)
                }
            }
            RpgButtonStyle::DangerCrimson => {
                if !enabled {
                    (OBSIDIAN_DEEP, CRIMSON_BORDER.gamma_multiply(0.5), TEXT_DIM)
                } else if hovered || down {
                    (CRIMSON_BG_HOVER, egui::Color32::from_rgb(220, 108, 92), CRIMSON_TEXT)
                } else {
                    (CRIMSON_BG, CRIMSON_BORDER, CRIMSON_TEXT)
                }
            }
            RpgButtonStyle::BackChip => {
                if hovered || down {
                    (OBSIDIAN_ROW_HOVER, BRASS, GOLD_BRIGHT)
                } else {
                    (OBSIDIAN_CARD, BRASS_DIM, TEXT_SOFT)
                }
            }
        };

        let round = egui::CornerRadius::same(4);
        painter.rect_filled(rect, round, fill);
        if style == RpgButtonStyle::PrimaryGold && enabled {
            let top_hl = egui::Rect::from_min_size(rect.min + egui::vec2(2.0, 1.5), egui::vec2((rect.width() - 4.0).max(0.0), 3.0));
            painter.rect_filled(top_hl, egui::CornerRadius::same(2), egui::Color32::from_white_alpha(38));
        }
        painter.rect_stroke(rect, round, egui::Stroke::new(1.3_f32, border), egui::StrokeKind::Inside);
        painter.rect_stroke(
            rect.shrink(2.5_f32),
            egui::CornerRadius::same(2),
            egui::Stroke::new(0.8_f32, egui::Color32::from_black_alpha(120)),
            egui::StrokeKind::Inside,
        );

        let y_shift = if down { 1.0_f32 } else { 0.0_f32 };
        let content_w = icon_pad + galley.size().x;
        let start_x = rect.center().x - content_w * 0.5_f32;
        if let Some(ic) = icon {
            let icon_rect = egui::Rect::from_center_size(egui::pos2(start_x + 8.0_f32, rect.center().y + y_shift), egui::vec2(14.0, 14.0));
            paint_rpg_icon(painter, ic, icon_rect, text_col);
        }
        let text_pos = egui::pos2(start_x + icon_pad, rect.center().y - galley.size().y * 0.5_f32 + y_shift);
        painter.galley_with_override_text_color(text_pos + egui::vec2(1.0, 1.0), galley.clone(), OBSIDIAN_DEEP);
        painter.galley_with_override_text_color(text_pos, galley, text_col);

        if style == RpgButtonStyle::PrimaryGold {
            paint_diamond(painter, egui::pos2(rect.left() + 8.0, rect.center().y), 2.5, BRASS_BRIGHT, egui::Stroke::NONE);
            paint_diamond(painter, egui::pos2(rect.right() - 8.0, rect.center().y), 2.5, BRASS_BRIGHT, egui::Stroke::NONE);
        }
    }
    response
}

/// Carte-bouton dorée pour l'action principale (« Reprendre l'aventure »)
pub fn rpg_primary_card_button(ui: &mut egui::Ui, size: egui::Vec2, title: &str, subtitle: &str, icon: RpgIcon) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, title));
    if ui.is_rect_visible(rect) {
        let hovered = response.hovered();
        let down = response.is_pointer_button_down_on();
        let painter = ui.painter();
        let fill = if down {
            egui::Color32::from_rgb(104, 72, 24)
        } else if hovered {
            egui::Color32::from_rgb(120, 82, 28)
        } else {
            egui::Color32::from_rgb(82, 54, 18)
        };
        let border = if hovered || down { GOLD_BRIGHT } else { BRASS_BRIGHT };
        painter.rect_filled(rect, egui::CornerRadius::same(5), fill);
        painter.rect_stroke(rect, egui::CornerRadius::same(5), egui::Stroke::new(1.5_f32, border), egui::StrokeKind::Inside);
        painter.rect_stroke(
            rect.shrink(3.0),
            egui::CornerRadius::same(3),
            egui::Stroke::new(0.8, egui::Color32::from_black_alpha(110)),
            egui::StrokeKind::Inside,
        );

        // Losange sur la bordure gauche
        paint_diamond(painter, egui::pos2(rect.left(), rect.center().y), 5.0_f32, GOLD_BRIGHT, egui::Stroke::new(1.0, OBSIDIAN_DEEP));

        // Médaillon icône
        let med_rect = egui::Rect::from_center_size(egui::pos2(rect.left() + 26.0, rect.center().y), egui::vec2(26.0, 26.0));
        painter.rect_filled(med_rect, egui::CornerRadius::same(4), egui::Color32::from_rgb(190, 134, 42));
        painter.rect_stroke(med_rect, egui::CornerRadius::same(4), egui::Stroke::new(1.0, GOLD_BRIGHT), egui::StrokeKind::Inside);
        paint_rpg_icon(painter, icon, med_rect.shrink(5.0), OBSIDIAN_DEEP);

        let tx = med_rect.right() + 12.0;
        let title_galley = painter.layout_no_wrap(title.to_owned(), title_font(17.5_f32), GOLD_BRIGHT);
        let sub_galley = painter.layout_no_wrap(subtitle.to_owned(), strong_font(11.5_f32), TEXT_SOFT);
        let total_h = title_galley.size().y + sub_galley.size().y + 2.0;
        let top_y = rect.center().y - total_h * 0.5_f32;
        painter.galley_with_override_text_color(egui::pos2(tx + 1.0, top_y + 1.0), title_galley.clone(), OBSIDIAN_DEEP);
        painter.galley_with_override_text_color(
            egui::pos2(tx, top_y),
            title_galley,
            if hovered { egui::Color32::WHITE } else { GOLD_BRIGHT },
        );

        let sub_rect = egui::Rect::from_min_size(
            egui::pos2(tx, top_y + total_h - sub_galley.size().y - 2.0),
            egui::vec2(sub_galley.size().x + 12.0, sub_galley.size().y + 4.0),
        );
        painter.rect_filled(sub_rect, egui::CornerRadius::same(3), OBSIDIAN_DEEP);
        painter.galley(sub_rect.min + egui::vec2(6.0, 2.0), sub_galley, TEXT_SOFT);
    }
    response
}

/// Dessine une flamme multicouche sans socle pour la carte principale flottante
fn paint_standalone_flame(painter: &egui::Painter, center: egui::Pos2, scale: f32) {
    let glow = egui::Color32::from_rgba_unmultiplied(255, 152, 42, 46);
    painter.circle_filled(egui::pos2(center.x, center.y + 2.0 * scale), 12.5 * scale, glow);
    let outer = vec![
        egui::pos2(center.x + 1.0 * scale, center.y - 14.0 * scale),
        egui::pos2(center.x + 8.5 * scale, center.y - 1.0 * scale),
        egui::pos2(center.x + 7.2 * scale, center.y + 9.0 * scale),
        egui::pos2(center.x, center.y + 12.5 * scale),
        egui::pos2(center.x - 7.5 * scale, center.y + 8.8 * scale),
        egui::pos2(center.x - 8.2 * scale, center.y - 1.5 * scale),
    ];
    painter.add(egui::Shape::convex_polygon(outer, egui::Color32::from_rgb(245, 128, 34), egui::Stroke::new(1.0, OBSIDIAN_DEEP)));
    let mid = vec![
        egui::pos2(center.x, center.y - 6.5 * scale),
        egui::pos2(center.x + 4.8 * scale, center.y + 2.8 * scale),
        egui::pos2(center.x, center.y + 10.5 * scale),
        egui::pos2(center.x - 4.8 * scale, center.y + 2.8 * scale),
    ];
    painter.add(egui::Shape::convex_polygon(mid, egui::Color32::from_rgb(255, 206, 74), egui::Stroke::NONE));
    let core = vec![
        egui::pos2(center.x, center.y + 0.5 * scale),
        egui::pos2(center.x + 2.3 * scale, center.y + 5.8 * scale),
        egui::pos2(center.x, center.y + 9.6 * scale),
        egui::pos2(center.x - 2.3 * scale, center.y + 5.8 * scale),
    ];
    painter.add(egui::Shape::convex_polygon(core, egui::Color32::from_rgb(255, 248, 210), egui::Stroke::NONE));
    painter.circle_filled(egui::pos2(center.x - 5.0 * scale, center.y - 9.0 * scale), 1.3 * scale, GOLD_CARD_MEANDER);
    painter.circle_filled(egui::pos2(center.x + 6.5 * scale, center.y - 7.5 * scale), 1.0 * scale, egui::Color32::from_rgb(255, 196, 94));
}

/// Carte principale flottante dorée (« Reprendre l'aventure ») avec angles en méandres,
/// flamme libre sans socle carré et étoile dorée dans le sous-titre
pub fn rpg_floating_primary_card(
    ui: &mut egui::Ui,
    size: egui::Vec2,
    title: &str,
    subtitle_prefix: &str,
    level_label: Option<&str>,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, title));
    if ui.is_rect_visible(rect) {
        let hovered = response.hovered();
        let down = response.is_pointer_button_down_on();
        let painter = ui.painter();
        let shift = if down { 1.0_f32 } else { 0.0_f32 };
        let r = rect.translate(egui::vec2(0.0, shift));

        painter.rect_filled(r.translate(egui::vec2(0.0, 4.0)), egui::CornerRadius::same(4), egui::Color32::from_black_alpha(135));
        if hovered {
            painter.rect_stroke(
                r.expand(2.0),
                egui::CornerRadius::same(4),
                egui::Stroke::new(3.0, egui::Color32::from_rgba_unmultiplied(245, 197, 66, 52)),
                egui::StrokeKind::Outside,
            );
        }
        let fill = if hovered || down { gold_card_bg_hover() } else { gold_card_bg() };
        let outer_border = if hovered || down { GOLD_BRIGHT } else { BRASS_BRIGHT };
        painter.rect_filled(r, egui::CornerRadius::same(3), fill);
        painter.rect_stroke(r, egui::CornerRadius::same(3), egui::Stroke::new(1.8_f32, outer_border), egui::StrokeKind::Inside);
        painter.rect_stroke(
            r.shrink(4.5_f32),
            egui::CornerRadius::same(2),
            egui::Stroke::new(1.0_f32, BRASS.gamma_multiply(0.58)),
            egui::StrokeKind::Inside,
        );

        // Ornements d'angle en méandre / grecque
        let corner_stroke = egui::Stroke::new(1.5_f32, GOLD_CARD_MEANDER);
        for (corner, sx, sy) in [
            (r.left_top() + egui::vec2(1.5, 1.5), 1.0_f32, 1.0_f32),
            (r.right_top() + egui::vec2(-1.5, 1.5), -1.0_f32, 1.0_f32),
            (r.left_bottom() + egui::vec2(1.5, -1.5), 1.0_f32, -1.0_f32),
            (r.right_bottom() + egui::vec2(-1.5, -1.5), -1.0_f32, -1.0_f32),
        ] {
            let pts = vec![
                egui::pos2(corner.x, corner.y + sy * 11.0),
                egui::pos2(corner.x + sx * 9.5, corner.y + sy * 11.0),
                egui::pos2(corner.x + sx * 9.5, corner.y),
                egui::pos2(corner.x, corner.y),
                egui::pos2(corner.x, corner.y + sy * 7.5),
                egui::pos2(corner.x + sx * 5.0, corner.y + sy * 7.5),
                egui::pos2(corner.x + sx * 5.0, corner.y + sy * 4.0),
            ];
            painter.add(egui::Shape::line(pts, corner_stroke));
        }

        let title_col = if hovered { egui::Color32::WHITE } else { egui::Color32::from_rgb(249, 220, 132) };
        let sub_col = egui::Color32::from_rgb(228, 214, 181);
        let title_galley = painter.layout_no_wrap(title.to_owned(), strong_font(20.5_f32), title_col);
        let level_galley = level_label.map(|l| painter.layout_no_wrap(l.to_owned(), strong_font(12.5_f32), sub_col));
        let star_space = if level_galley.is_some() { 16.0_f32 } else { 0.0_f32 };
        // Le sous-titre est raccourci (« … ») s'il dépasse de la carte
        let room = (r.width() - 28.0 - 24.0 - 14.0 - star_space - level_galley.as_ref().map_or(0.0, |g| g.size().x)).max(20.0);
        let mut prefix_galley = painter.layout_no_wrap(subtitle_prefix.to_owned(), strong_font(12.5_f32), sub_col);
        let mut chars: Vec<char> = subtitle_prefix.chars().collect();
        while prefix_galley.size().x > room && chars.len() > 1 {
            chars.pop();
            let short: String = chars.iter().collect::<String>().trim_end().to_owned() + "…";
            prefix_galley = painter.layout_no_wrap(short, strong_font(12.5_f32), sub_col);
        }

        let sub_w = prefix_galley.size().x + star_space + level_galley.as_ref().map_or(0.0, |g| g.size().x);
        let text_w = title_galley.size().x.max(sub_w);
        let flame_w = 24.0_f32;
        let gap = 14.0_f32;
        let total_w = (flame_w + gap + text_w).min((r.width() - 28.0).max(40.0));
        let start_x = r.center().x - total_w * 0.5_f32;

        paint_standalone_flame(painter, egui::pos2(start_x + 11.0, r.center().y), 1.0);

        let tx = start_x + flame_w + gap;
        let text_h = title_galley.size().y + 3.0 + prefix_galley.size().y;
        let top_y = r.center().y - text_h * 0.5_f32;
        painter.galley_with_override_text_color(egui::pos2(tx + 1.0, top_y + 1.2), title_galley.clone(), OBSIDIAN_DEEP);
        painter.galley(egui::pos2(tx, top_y), title_galley, title_col);

        let sub_y = top_y + text_h - prefix_galley.size().y;
        let prefix_w = prefix_galley.size().x;
        painter.galley_with_override_text_color(egui::pos2(tx + 1.0, sub_y + 1.0), prefix_galley.clone(), OBSIDIAN_DEEP);
        painter.galley(egui::pos2(tx, sub_y), prefix_galley, sub_col);

        if let Some(lvl_galley) = level_galley {
            let star_c = egui::pos2(tx + prefix_w + 8.0, sub_y + lvl_galley.size().y * 0.52);
            let sr = 4.6_f32;
            let si = 1.45_f32;
            let star_col = egui::Color32::from_rgb(249, 220, 132);
            painter.add(egui::Shape::convex_polygon(
                vec![
                    egui::pos2(star_c.x, star_c.y - sr),
                    egui::pos2(star_c.x + si, star_c.y),
                    egui::pos2(star_c.x, star_c.y + sr),
                    egui::pos2(star_c.x - si, star_c.y),
                ],
                star_col,
                egui::Stroke::NONE,
            ));
            painter.add(egui::Shape::convex_polygon(
                vec![
                    egui::pos2(star_c.x - sr, star_c.y),
                    egui::pos2(star_c.x, star_c.y - si),
                    egui::pos2(star_c.x + sr, star_c.y),
                    egui::pos2(star_c.x, star_c.y + si),
                ],
                star_col,
                egui::Stroke::NONE,
            ));
            let lx = tx + prefix_w + 16.0;
            painter.galley_with_override_text_color(egui::pos2(lx + 1.0, sub_y + 1.0), lvl_galley.clone(), OBSIDIAN_DEEP);
            painter.galley(egui::pos2(lx, sub_y), lvl_galley, sub_col);
        }
    }
    response
}

/// Séparateur horizontal filigrane cyan arcanique avec gemme losange centrale
pub fn paint_arcane_filigree_divider(painter: &egui::Painter, rect: egui::Rect) {
    let c = rect.center();
    let half_span = (rect.width() * 0.44_f32).min(155.0_f32);
    let soft = egui::Color32::from_rgba_unmultiplied(104, 214, 245, 95);
    let mid = egui::Color32::from_rgba_unmultiplied(125, 226, 252, 185);

    // Lignes dégradées droite / gauche
    for sign in [-1.0_f32, 1.0_f32] {
        painter.line_segment(
            [egui::pos2(c.x + sign * 20.0, c.y), egui::pos2(c.x + sign * (half_span * 0.55), c.y)],
            egui::Stroke::new(1.2, mid),
        );
        painter.line_segment(
            [egui::pos2(c.x + sign * (half_span * 0.55), c.y), egui::pos2(c.x + sign * half_span, c.y)],
            egui::Stroke::new(1.0, soft),
        );
        // Petites volutes filigranes symétriques
        let upper =
            [egui::pos2(c.x + sign * 18.0, c.y), egui::pos2(c.x + sign * 27.0, c.y - 3.8), egui::pos2(c.x + sign * 38.0, c.y - 1.2)];
        let lower =
            [egui::pos2(c.x + sign * 18.0, c.y), egui::pos2(c.x + sign * 27.0, c.y + 3.8), egui::pos2(c.x + sign * 38.0, c.y + 1.2)];
        painter.add(egui::Shape::line(upper.to_vec(), egui::Stroke::new(1.1, mid)));
        painter.add(egui::Shape::line(lower.to_vec(), egui::Stroke::new(1.1, mid)));
        paint_diamond(painter, egui::pos2(c.x + sign * 13.0, c.y), 2.3, arcane_cyan_border(), egui::Stroke::NONE);
    }

    // Losange arcanique central lumineux
    paint_diamond(painter, c, 7.6, arcane_cyan_glow(), egui::Stroke::NONE);
    paint_diamond(painter, c, 5.2, arcane_cyan_bg(), egui::Stroke::new(1.3, arcane_cyan_border()));
    paint_diamond(painter, c, 2.4, ARCANE_CYAN_CORE, egui::Stroke::NONE);
}

/// Bouton flottant nocturne sans boîte englobante ni chevron (écran 01 · Menu principal)
pub fn rpg_floating_menu_button(
    ui: &mut egui::Ui,
    size: egui::Vec2,
    label: &str,
    icon: RpgIcon,
    focused: bool,
    danger: bool,
) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    if ui.is_rect_visible(rect) {
        let hovered = response.hovered();
        let down = response.is_pointer_button_down_on();
        let active = !danger && (hovered || focused);
        let painter = ui.painter();
        let r = rect.translate(egui::vec2(0.0, if down { 1.0 } else { 0.0 }));
        let round = egui::CornerRadius::same(3);

        painter.rect_filled(r.translate(egui::vec2(0.0, 2.5)), round, egui::Color32::from_black_alpha(115));
        if active {
            painter.rect_stroke(r.expand(2.0), round, egui::Stroke::new(3.0, arcane_cyan_glow()), egui::StrokeKind::Outside);
        } else if danger && hovered {
            painter.rect_stroke(
                r.expand(1.5),
                round,
                egui::Stroke::new(2.5, egui::Color32::from_rgba_unmultiplied(228, 124, 104, 62)),
                egui::StrokeKind::Outside,
            );
        }

        let fill = if danger && (hovered || down) {
            quit_hover_bg()
        } else if active {
            arcane_cyan_bg()
        } else if danger {
            slate_float_quit_bg()
        } else {
            slate_float_bg()
        };
        let border = if danger && (hovered || down) {
            quit_hover_border()
        } else if active {
            arcane_cyan_border()
        } else if danger {
            egui::Color32::from_rgba_unmultiplied(162, 178, 198, 108)
        } else {
            slate_float_border()
        };
        let inner_border = if danger && (hovered || down) {
            egui::Color32::from_rgba_unmultiplied(232, 142, 122, 70)
        } else if active {
            egui::Color32::from_rgba_unmultiplied(140, 236, 255, 90)
        } else {
            slate_float_inner()
        };
        let text_col = if danger && (hovered || down) {
            egui::Color32::from_rgb(255, 230, 224)
        } else if active {
            egui::Color32::from_rgb(248, 253, 255)
        } else if danger {
            egui::Color32::from_rgb(219, 227, 238)
        } else {
            egui::Color32::from_rgb(232, 238, 246)
        };
        let icon_col = if danger && (hovered || down) {
            egui::Color32::from_rgb(242, 226, 212)
        } else if active {
            egui::Color32::from_rgb(236, 248, 255)
        } else {
            egui::Color32::from_rgb(212, 226, 240)
        };

        painter.rect_filled(r, round, fill);
        // Liseré extérieur sombre + bordure métallique + liseré intérieur
        painter.rect_stroke(
            r,
            round,
            egui::Stroke::new(1.5_f32, egui::Color32::from_rgba_unmultiplied(5, 8, 14, 215)),
            egui::StrokeKind::Outside,
        );
        painter.rect_stroke(r, round, egui::Stroke::new(1.2_f32, border), egui::StrokeKind::Inside);
        painter.rect_stroke(
            r.shrink(3.5_f32),
            egui::CornerRadius::same(2),
            egui::Stroke::new(0.9_f32, inner_border),
            egui::StrokeKind::Inside,
        );
        painter.line_segment(
            [egui::pos2(r.left() + 3.0, r.top() + 1.5), egui::pos2(r.right() - 3.0, r.top() + 1.5)],
            egui::Stroke::new(1.0, if active { ARCANE_CYAN_CORE.gamma_multiply(0.35) } else { slate_float_top_hl() }),
        );

        let icon_rect = egui::Rect::from_center_size(egui::pos2(r.left() + 26.0, r.center().y), egui::vec2(19.0, 19.0));
        paint_rpg_icon(painter, icon, icon_rect, icon_col);

        let font = if danger { strong_font(16.0_f32) } else { strong_font(17.5_f32) };
        let galley = painter.layout_no_wrap(label.to_owned(), font, text_col);
        let text_pos = egui::pos2(r.left() + 48.0, r.center().y - galley.size().y * 0.5_f32);
        painter.galley_with_override_text_color(text_pos + egui::vec2(1.0, 1.3), galley.clone(), egui::Color32::from_rgb(6, 10, 18));
        painter.galley(text_pos, galley, text_col);
    }
    response
}

/// Plaque compacte nocturne assortie aux boutons flottants (ex. « Revoir la Genèse »)
pub fn rpg_floating_plaque_button(ui: &mut egui::Ui, size: egui::Vec2, label: &str, icon: RpgIcon) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    if ui.is_rect_visible(rect) {
        let hovered = response.hovered();
        let down = response.is_pointer_button_down_on();
        let painter = ui.painter();
        let r = rect.translate(egui::vec2(0.0, if down { 1.0 } else { 0.0 }));
        let round = egui::CornerRadius::same(3);

        painter.rect_filled(r.translate(egui::vec2(0.0, 2.5)), round, egui::Color32::from_black_alpha(125));
        if hovered {
            painter.rect_stroke(r.expand(1.5), round, egui::Stroke::new(2.4, arcane_cyan_glow()), egui::StrokeKind::Outside);
        }
        let fill = if hovered || down { arcane_cyan_bg() } else { slate_float_bg() };
        let border = if hovered || down { arcane_cyan_border() } else { slate_float_border() };
        let inner = if hovered || down { egui::Color32::from_rgba_unmultiplied(140, 236, 255, 76) } else { slate_float_inner() };
        let text_col = if hovered || down { egui::Color32::from_rgb(248, 253, 255) } else { egui::Color32::from_rgb(234, 241, 248) };

        painter.rect_filled(r, round, fill);
        painter.rect_stroke(
            r,
            round,
            egui::Stroke::new(1.5_f32, egui::Color32::from_rgba_unmultiplied(5, 8, 14, 220)),
            egui::StrokeKind::Outside,
        );
        painter.rect_stroke(r, round, egui::Stroke::new(1.1_f32, border), egui::StrokeKind::Inside);
        painter.rect_stroke(r.shrink(3.0_f32), egui::CornerRadius::same(2), egui::Stroke::new(0.9_f32, inner), egui::StrokeKind::Inside);

        let galley = painter.layout_no_wrap(label.to_owned(), strong_font(13.5_f32), text_col);
        let icon_w = 14.0_f32;
        let gap = 8.0_f32;
        let start_x = r.center().x - (icon_w + gap + galley.size().x) * 0.5_f32;
        let icon_rect = egui::Rect::from_center_size(egui::pos2(start_x + 7.0, r.center().y), egui::vec2(14.0, 14.0));
        paint_rpg_icon(painter, icon, icon_rect, egui::Color32::from_rgb(240, 220, 174));
        let text_pos = egui::pos2(start_x + icon_w + gap, r.center().y - galley.size().y * 0.5_f32);
        painter.galley_with_override_text_color(text_pos + egui::vec2(1.0, 1.0), galley.clone(), egui::Color32::from_rgb(6, 10, 18));
        painter.galley(text_pos, galley, text_col);
    }
    response
}

/// Case à cocher sculptée en bronze & obsidienne avec coche dorée nette et état optionnel
pub fn rpg_toggle(ui: &mut egui::Ui, on: &mut bool, show_status_label: bool) -> egui::Response {
    let enabled = ui.is_enabled();
    let box_sz = 22.0_f32;
    let total_w = if show_status_label { box_sz + 74.0_f32 } else { box_sz };
    let (rect, mut response) = ui.allocate_exact_size(egui::vec2(total_w, box_sz), egui::Sense::click());
    if enabled && response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    if ui.is_rect_visible(rect) {
        let hovered = enabled && response.hovered();
        let painter = ui.painter();
        let box_rect = egui::Rect::from_min_size(rect.min, egui::vec2(box_sz, box_sz));
        let bg = if *on { egui::Color32::from_rgb(56, 39, 16) } else { OBSIDIAN_DEEP };
        let border = if !enabled {
            BRASS_DIM.gamma_multiply(0.45)
        } else if hovered {
            GOLD_BRIGHT
        } else if *on {
            BRASS_BRIGHT
        } else {
            BRASS_DIM
        };
        painter.rect_filled(box_rect, egui::CornerRadius::same(3), bg);
        painter.rect_stroke(box_rect, egui::CornerRadius::same(3), egui::Stroke::new(1.4_f32, border), egui::StrokeKind::Inside);
        if *on {
            let check_col = if enabled { GOLD_BRIGHT } else { TEXT_DIM };
            let c = box_rect.center();
            let pts = vec![egui::pos2(c.x - 5.5, c.y + 0.5), egui::pos2(c.x - 1.5, c.y + 4.5), egui::pos2(c.x + 6.0, c.y - 4.5)];
            painter.add(egui::Shape::line(pts, egui::Stroke::new(2.3_f32, check_col)));
        }
        if show_status_label {
            let lbl = if *on { "Activé" } else { "Désactivé" };
            let col = if !enabled {
                TEXT_DIM.gamma_multiply(0.6)
            } else if *on {
                GOLD_BRIGHT
            } else {
                TEXT_DIM
            };
            painter.text(
                egui::pos2(box_rect.right() + 8.0_f32, rect.center().y),
                egui::Align2::LEFT_CENTER,
                lbl,
                strong_font(12.5_f32),
                col,
            );
        }
    }
    response
}

/// Curseur forgé avec rail gradué, remplissage or bruni, curseur losange et cartouche riveté
pub fn rpg_slider(
    ui: &mut egui::Ui,
    value: &mut f32,
    range: std::ops::RangeInclusive<f32>,
    width: f32,
    format_val: impl Fn(f32) -> String,
) -> egui::Response {
    let enabled = ui.is_enabled();
    let plaque_w = 58.0_f32;
    let gap = 10.0_f32;
    let track_w = (width - plaque_w - gap).max(70.0_f32);
    let total_w = track_w + gap + plaque_w;
    let (rect, mut response) = ui.allocate_exact_size(egui::vec2(total_w, 24.0_f32), egui::Sense::click_and_drag());

    let track_rect =
        egui::Rect::from_min_size(egui::pos2(rect.left() + 6.0, rect.center().y - 3.0), egui::vec2((track_w - 12.0).max(20.0), 6.0));
    let min = *range.start();
    let max = *range.end();
    let span = (max - min).max(f32::EPSILON);

    if enabled
        && (response.dragged() || response.clicked())
        && let Some(pos) = response.interact_pointer_pos()
    {
        let t = ((pos.x - track_rect.left()) / track_rect.width()).clamp(0.0_f32, 1.0_f32);
        let next = (min + t * span).clamp(min, max);
        if (*value - next).abs() > 1e-5 {
            *value = next;
            response.mark_changed();
        }
    }

    if ui.is_rect_visible(rect) {
        let hovered = enabled && (response.hovered() || response.dragged());
        let painter = ui.painter();
        let t = ((*value - min) / span).clamp(0.0_f32, 1.0_f32);

        // Rail creusé en fer sombre + graduations
        painter.rect_filled(track_rect, egui::CornerRadius::same(3), OBSIDIAN_DEEP);
        painter.rect_stroke(
            track_rect,
            egui::CornerRadius::same(3),
            egui::Stroke::new(1.0_f32, BRASS_DIM.gamma_multiply(0.7)),
            egui::StrokeKind::Inside,
        );
        for tick in 1..4 {
            let tx = track_rect.left() + track_rect.width() * (tick as f32 * 0.25);
            painter.line_segment(
                [egui::pos2(tx, track_rect.top() - 2.0), egui::pos2(tx, track_rect.bottom() + 2.0)],
                egui::Stroke::new(1.0, BRASS_DIM.gamma_multiply(0.35)),
            );
        }

        // Remplissage or
        let fill_w = track_rect.width() * t;
        if fill_w > 1.0 {
            let fill_rect = egui::Rect::from_min_size(track_rect.min, egui::vec2(fill_w, track_rect.height()));
            let fill_col = if enabled { BRASS } else { BRASS_DIM };
            painter.rect_filled(fill_rect, egui::CornerRadius::same(3), fill_col);
        }

        // Médaillon losange
        let kx = track_rect.left() + fill_w;
        let ky = track_rect.center().y;
        let thumb_col = if !enabled {
            TEXT_DIM
        } else if hovered {
            GOLD_BRIGHT
        } else {
            BRASS_BRIGHT
        };
        paint_diamond(painter, egui::pos2(kx, ky), 7.5_f32, OBSIDIAN_DEEP, egui::Stroke::new(1.5_f32, thumb_col));
        paint_diamond(painter, egui::pos2(kx, ky), 3.6_f32, thumb_col, egui::Stroke::NONE);

        // Cartouche numérique riveté
        let plaque_rect = egui::Rect::from_min_size(egui::pos2(rect.left() + track_w + gap, rect.top() + 1.0), egui::vec2(plaque_w, 22.0));
        painter.rect_filled(plaque_rect, egui::CornerRadius::same(3), OBSIDIAN_DEEP);
        painter.rect_stroke(
            plaque_rect,
            egui::CornerRadius::same(3),
            egui::Stroke::new(1.0_f32, if enabled { BRASS_DIM } else { BRASS_DIM.gamma_multiply(0.4) }),
            egui::StrokeKind::Inside,
        );
        painter.text(
            plaque_rect.center(),
            egui::Align2::CENTER_CENTER,
            format_val(*value),
            egui::FontId::monospace(11.5_f32),
            if enabled { TEXT_SOFT } else { TEXT_DIM },
        );
    }
    response
}

/// Sélecteur segmenté encastré dans un plateau sombre
pub fn rpg_choice_row<T: PartialEq + Copy>(ui: &mut egui::Ui, value: &mut T, choices: &[(T, &str)]) -> bool {
    let mut changed = false;
    let enabled = ui.is_enabled();
    let font = strong_font(12.5_f32);
    let mut total_w = 0.0_f32;
    let mut widths = Vec::with_capacity(choices.len());
    for &(choice, label) in choices {
        let selected = *value == choice;
        let galley = ui.painter().layout_no_wrap(label.to_owned(), font.clone(), TEXT_SOFT);
        let pip_pad = if selected { 12.0_f32 } else { 0.0_f32 };
        let w = galley.size().x + 18.0_f32 + pip_pad;
        total_w += w;
        widths.push(w);
    }
    if choices.len() > 1 {
        total_w += (choices.len() - 1) as f32 * 3.0_f32;
    }
    let inner_w = total_w.min((ui.available_width() - 6.0_f32).max(80.0_f32));

    egui::Frame::new()
        .fill(OBSIDIAN_DEEP)
        .stroke(egui::Stroke::new(1.0_f32, BRASS_DIM.gamma_multiply(0.75)))
        .corner_radius(egui::CornerRadius::same(4))
        .inner_margin(egui::Margin::same(2))
        .show(ui, |ui| {
            ui.allocate_ui_with_layout(
                egui::vec2(inner_w, 0.0_f32),
                egui::Layout::left_to_right(egui::Align::Center).with_main_wrap(true),
                |ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(3.0_f32, 3.0_f32);
                    for (&(choice, label), &w) in choices.iter().zip(widths.iter()) {
                        let selected = *value == choice;
                        let galley = ui.painter().layout_no_wrap(label.to_owned(), font.clone(), TEXT_SOFT);
                        let pip_pad = if selected { 12.0_f32 } else { 0.0_f32 };
                        let size = egui::vec2(w, 24.0_f32);
                        let (rect, resp) = ui.allocate_exact_size(size, egui::Sense::click());
                        if ui.is_rect_visible(rect) {
                            let hovered = enabled && resp.hovered();
                            let fill = if selected {
                                egui::Color32::from_rgb(138, 98, 32)
                            } else if hovered {
                                OBSIDIAN_ROW_HOVER
                            } else {
                                OBSIDIAN_ROW
                            };
                            let stroke = if selected {
                                BRASS_BRIGHT
                            } else if hovered {
                                BRASS
                            } else {
                                egui::Color32::TRANSPARENT
                            };
                            ui.painter().rect_filled(rect, egui::CornerRadius::same(3), fill);
                            if stroke != egui::Color32::TRANSPARENT {
                                ui.painter().rect_stroke(
                                    rect,
                                    egui::CornerRadius::same(3),
                                    egui::Stroke::new(1.0_f32, stroke),
                                    egui::StrokeKind::Inside,
                                );
                            }
                            let tx = rect.center().x - (galley.size().x + pip_pad) * 0.5_f32;
                            if selected {
                                paint_diamond(
                                    ui.painter(),
                                    egui::pos2(tx + 4.0_f32, rect.center().y),
                                    3.0_f32,
                                    GOLD_BRIGHT,
                                    egui::Stroke::NONE,
                                );
                            }
                            let text_col = if selected {
                                GOLD_BRIGHT
                            } else if hovered {
                                TEXT_SOFT
                            } else {
                                TEXT_DIM
                            };
                            ui.painter().galley_with_override_text_color(
                                egui::pos2(tx + pip_pad, rect.center().y - galley.size().y * 0.5_f32),
                                galley,
                                text_col,
                            );
                        }
                        if enabled && resp.clicked() && !selected {
                            *value = choice;
                            changed = true;
                        }
                    }
                },
            );
        });
    changed
}

/// Capuchon de touche biseauté en obsidienne et laiton
pub fn rpg_keycap(ui: &mut egui::Ui, label: &str, active: bool, min_width: f32, clickable: bool) -> egui::Response {
    let galley = ui.painter().layout_no_wrap(label.to_owned(), egui::FontId::monospace(11.5_f32), TEXT_SOFT);
    let size = egui::vec2((galley.size().x + 16.0_f32).max(min_width), 24.0_f32);
    let sense = if clickable { egui::Sense::click() } else { egui::Sense::hover() };
    let (rect, response) = ui.allocate_exact_size(size, sense);
    if ui.is_rect_visible(rect) {
        let hovered = clickable && response.hovered();
        let painter = ui.painter();
        let fill = if active {
            egui::Color32::from_rgb(138, 98, 32)
        } else if hovered {
            OBSIDIAN_ROW_HOVER
        } else {
            egui::Color32::from_rgb(24, 18, 13)
        };
        let border = if active {
            GOLD_BRIGHT
        } else if hovered {
            BRASS
        } else {
            BRASS_DIM
        };
        painter.rect_filled(rect, egui::CornerRadius::same(3), fill);
        // Rebord bas biseauté
        let lip =
            egui::Rect::from_min_size(egui::pos2(rect.left() + 1.0, rect.bottom() - 3.0), egui::vec2((rect.width() - 2.0).max(0.0), 2.5));
        painter.rect_filled(lip, egui::CornerRadius::ZERO, egui::Color32::from_black_alpha(110));
        painter.rect_stroke(rect, egui::CornerRadius::same(3), egui::Stroke::new(1.2_f32, border), egui::StrokeKind::Inside);
        let text_col = if active { GOLD_BRIGHT } else { TEXT_SOFT };
        painter.galley_with_override_text_color(rect.center() - galley.size() * 0.5_f32 - egui::vec2(0.0, 0.5), galley, text_col);
    }
    response
}

/// Écusson / étiquette compacte (SURVIE, CRÉATIF, FAVORI, RÉSEAU LOCAL…)
pub fn rpg_badge(ui: &mut egui::Ui, text: &str, fill: egui::Color32, border: egui::Color32, text_color: egui::Color32) {
    let galley = ui.painter().layout_no_wrap(text.to_owned(), strong_font(10.5_f32), text_color);
    let size = egui::vec2(galley.size().x + 12.0_f32, 18.0_f32);
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    if ui.is_rect_visible(rect) {
        ui.painter().rect_filled(rect, egui::CornerRadius::same(3), fill);
        ui.painter().rect_stroke(rect, egui::CornerRadius::same(3), egui::Stroke::new(1.0_f32, border), egui::StrokeKind::Inside);
        ui.painter().galley(rect.center() - galley.size() * 0.5_f32, galley, text_color);
    }
}

/// Champ de saisie creusé dans l'obsidienne avec liseré doré au focus
pub fn rpg_text_input(ui: &mut egui::Ui, text: &mut String, hint: &str, width: f32, char_limit: usize) -> egui::Response {
    let frame_resp = egui::Frame::new()
        .fill(OBSIDIAN_DEEP)
        .stroke(egui::Stroke::new(1.2_f32, BRASS_DIM))
        .corner_radius(egui::CornerRadius::same(4))
        .inner_margin(egui::Margin::symmetric(8, 5))
        .show(ui, |ui| {
            ui.add(
                egui::TextEdit::singleline(text)
                    .frame(egui::Frame::NONE)
                    .hint_text(egui::RichText::new(hint).color(TEXT_DIM))
                    .char_limit(char_limit)
                    .desired_width((width - 18.0_f32).max(40.0_f32)),
            )
        });
    if frame_resp.inner.has_focus() {
        ui.painter().rect_stroke(
            frame_resp.response.rect,
            egui::CornerRadius::same(4),
            egui::Stroke::new(1.4_f32, GOLD_BRIGHT),
            egui::StrokeKind::Inside,
        );
    }
    frame_resp.inner
}

/// Médaillon circulaire d'astre/monde (ou étoile violette « Éveiller un monde »)
pub fn paint_world_medallion(
    painter: &egui::Painter,
    center: egui::Pos2,
    radius: f32,
    seed: u64,
    selected: bool,
    hovered: bool,
    is_new: bool,
) {
    let ring = if is_new {
        if selected || hovered { AMETHYST_GLOW } else { AMETHYST_BORDER }
    } else if selected {
        GOLD_BRIGHT
    } else if hovered {
        BRASS_BRIGHT
    } else {
        BRASS_DIM
    };
    painter.circle_filled(center, radius + 3.0_f32, OBSIDIAN_DEEP);
    painter.circle_stroke(center, radius + 2.0_f32, egui::Stroke::new(1.6_f32, ring));

    if is_new {
        painter.circle_filled(center, radius - 1.0_f32, egui::Color32::from_rgb(32, 20, 56));
        paint_rpg_icon(
            painter,
            RpgIcon::Plus,
            egui::Rect::from_center_size(center, egui::vec2(radius * 1.15, radius * 1.15)),
            if selected || hovered { GOLD_BRIGHT } else { AMETHYST_GLOW },
        );
        return;
    }

    // Aperçu miniature déterministe dérivé de la graine (ciel, horizon, relief, feuillage)
    let h = seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (seed >> 17);
    let palette = (h % 4) as u8;
    let (sky, ridge, ground) = match palette {
        0 => (egui::Color32::from_rgb(24, 46, 78), egui::Color32::from_rgb(44, 96, 62), egui::Color32::from_rgb(76, 134, 68)),
        1 => (egui::Color32::from_rgb(20, 30, 52), egui::Color32::from_rgb(66, 86, 110), egui::Color32::from_rgb(92, 118, 136)),
        2 => (egui::Color32::from_rgb(56, 30, 22), egui::Color32::from_rgb(138, 86, 42), egui::Color32::from_rgb(184, 122, 58)),
        _ => (egui::Color32::from_rgb(30, 22, 56), egui::Color32::from_rgb(86, 62, 126), egui::Color32::from_rgb(112, 140, 86)),
    };
    let inner_r = (radius - 1.5_f32).max(4.0_f32);
    painter.circle_filled(center, inner_r, sky);
    let ground_pts = vec![
        egui::pos2(center.x - inner_r * 0.92, center.y + inner_r * 0.15),
        egui::pos2(center.x + inner_r * 0.92, center.y + inner_r * 0.15),
        egui::pos2(center.x + inner_r * 0.65, center.y + inner_r * 0.72),
        egui::pos2(center.x, center.y + inner_r * 0.92),
        egui::pos2(center.x - inner_r * 0.65, center.y + inner_r * 0.72),
    ];
    painter.add(egui::Shape::convex_polygon(ground_pts, ground, egui::Stroke::NONE));
    let hill_pts = vec![
        egui::pos2(center.x - inner_r * 0.78, center.y + inner_r * 0.18),
        egui::pos2(center.x - inner_r * 0.2, center.y - inner_r * 0.34),
        egui::pos2(center.x + inner_r * 0.35, center.y + inner_r * 0.02),
        egui::pos2(center.x + inner_r * 0.78, center.y + inner_r * 0.18),
    ];
    painter.add(egui::Shape::convex_polygon(hill_pts, ridge, egui::Stroke::NONE));
    painter.circle_filled(egui::pos2(center.x + inner_r * 0.36, center.y - inner_r * 0.42), inner_r * 0.16, GOLD_BRIGHT);
}

/// Silhouette géométrique discrète dans une case d'équipement vide
pub fn paint_equipment_silhouette(painter: &egui::Painter, rect: egui::Rect, kind: EquipSlot, color: egui::Color32) {
    let c = rect.center();
    let r = rect.width().min(rect.height()) * 0.28_f32;
    let stroke = egui::Stroke::new(1.5_f32, color);
    match kind {
        EquipSlot::Head => {
            let helm = vec![
                egui::pos2(c.x - r * 0.75, c.y + r * 0.65),
                egui::pos2(c.x - r * 0.75, c.y - r * 0.2),
                egui::pos2(c.x, c.y - r * 0.85),
                egui::pos2(c.x + r * 0.75, c.y - r * 0.2),
                egui::pos2(c.x + r * 0.75, c.y + r * 0.65),
            ];
            painter.add(egui::Shape::closed_line(helm, stroke));
            painter.line_segment([egui::pos2(c.x - r * 0.35, c.y + r * 0.1), egui::pos2(c.x + r * 0.35, c.y + r * 0.1)], stroke);
        }
        EquipSlot::Chest => {
            let chest = vec![
                egui::pos2(c.x - r * 0.9, c.y - r * 0.5),
                egui::pos2(c.x - r * 0.4, c.y - r * 0.8),
                egui::pos2(c.x + r * 0.4, c.y - r * 0.8),
                egui::pos2(c.x + r * 0.9, c.y - r * 0.5),
                egui::pos2(c.x + r * 0.62, c.y + r * 0.8),
                egui::pos2(c.x - r * 0.62, c.y + r * 0.8),
            ];
            painter.add(egui::Shape::closed_line(chest, stroke));
        }
        EquipSlot::Legs => {
            let left_leg = egui::Rect::from_min_max(egui::pos2(c.x - r * 0.65, c.y - r * 0.75), egui::pos2(c.x - r * 0.08, c.y + r * 0.8));
            let right_leg = egui::Rect::from_min_max(egui::pos2(c.x + r * 0.08, c.y - r * 0.75), egui::pos2(c.x + r * 0.65, c.y + r * 0.8));
            painter.rect_stroke(left_leg, egui::CornerRadius::ZERO, stroke, egui::StrokeKind::Middle);
            painter.rect_stroke(right_leg, egui::CornerRadius::ZERO, stroke, egui::StrokeKind::Middle);
        }
        EquipSlot::Feet => {
            let boot = vec![
                egui::pos2(c.x - r * 0.55, c.y - r * 0.75),
                egui::pos2(c.x + r * 0.1, c.y - r * 0.75),
                egui::pos2(c.x + r * 0.1, c.y + r * 0.25),
                egui::pos2(c.x + r * 0.75, c.y + r * 0.25),
                egui::pos2(c.x + r * 0.75, c.y + r * 0.75),
                egui::pos2(c.x - r * 0.55, c.y + r * 0.75),
            ];
            painter.add(egui::Shape::closed_line(boot, stroke));
        }
        EquipSlot::Cape => {
            let cape = vec![
                egui::pos2(c.x - r * 0.45, c.y - r * 0.8),
                egui::pos2(c.x + r * 0.45, c.y - r * 0.8),
                egui::pos2(c.x + r * 0.82, c.y + r * 0.8),
                egui::pos2(c.x - r * 0.82, c.y + r * 0.8),
            ];
            painter.add(egui::Shape::closed_line(cape, stroke));
        }
        EquipSlot::Amulet => {
            painter.line_segment([egui::pos2(c.x - r * 0.65, c.y - r * 0.7), egui::pos2(c.x, c.y - r * 0.1)], stroke);
            painter.line_segment([egui::pos2(c.x + r * 0.65, c.y - r * 0.7), egui::pos2(c.x, c.y - r * 0.1)], stroke);
            paint_diamond(painter, egui::pos2(c.x, c.y + r * 0.35), r * 0.42, color.gamma_multiply(0.35), stroke);
        }
        EquipSlot::Ring => {
            painter.circle_stroke(egui::pos2(c.x, c.y + r * 0.12), r * 0.58, stroke);
            paint_diamond(painter, egui::pos2(c.x, c.y - r * 0.52), r * 0.25, color, egui::Stroke::NONE);
        }
    }
}

/// Tirets de couture sellier le long d'un rectangle (fil de lin ciré)
fn push_dashed_rect_stitch(shapes: &mut Vec<egui::Shape>, rect: egui::Rect, dash: f32, gap: f32, stroke: egui::Stroke) {
    let step = dash + gap;
    let mut x = rect.left();
    while x < rect.right() {
        let x1 = (x + dash).min(rect.right());
        shapes.push(egui::Shape::line_segment([egui::pos2(x, rect.top()), egui::pos2(x1, rect.top())], stroke));
        shapes.push(egui::Shape::line_segment([egui::pos2(x, rect.bottom()), egui::pos2(x1, rect.bottom())], stroke));
        x += step;
    }
    let mut y = rect.top();
    while y < rect.bottom() {
        let y1 = (y + dash).min(rect.bottom());
        shapes.push(egui::Shape::line_segment([egui::pos2(rect.left(), y), egui::pos2(rect.left(), y1)], stroke));
        shapes.push(egui::Shape::line_segment([egui::pos2(rect.right(), y), egui::pos2(rect.right(), y1)], stroke));
        y += step;
    }
}

/// Besace de cuir huilé et grainé avec rabat cousu, fermoir en laiton brossé et renforts d'angles
pub fn leather_satchel_shape(skin: &Skin, rect: egui::Rect) -> egui::Shape {
    if !rect.is_positive() {
        return egui::Shape::Noop;
    }
    let mut shapes = Vec::new();
    let round = egui::CornerRadius::same(12);

    // Rabat supérieur arrondi qui dépasse légèrement au-dessus de la besace
    let flap_w = (rect.width() * 0.72_f32).min(rect.width() - 32.0_f32);
    let flap_rect =
        egui::Rect::from_min_size(egui::pos2(rect.center().x - flap_w * 0.5_f32, rect.top() - 22.0_f32), egui::vec2(flap_w, 30.0_f32));
    let flap_round = egui::CornerRadius { nw: 14, ne: 14, sw: 2, se: 2 };
    shapes.push(egui::Shape::rect_filled(flap_rect, flap_round, egui::Color32::from_rgb(76, 44, 22)));
    shapes.push(ui_skin::tiled_shape(skin.leather_grain(), flap_rect.shrink(3.0_f32), 1.0_f32, egui::Color32::from_rgb(225, 200, 180)));
    shapes.push(egui::Shape::rect_stroke(flap_rect, flap_round, egui::Stroke::new(2.0_f32, OBSIDIAN_DEEP), egui::StrokeKind::Inside));
    push_dashed_rect_stitch(
        &mut shapes,
        flap_rect.shrink(5.0_f32),
        5.0_f32,
        3.5_f32,
        egui::Stroke::new(1.1_f32, LEATHER_STITCH.gamma_multiply(0.65_f32)),
    );

    // Ombre portée et corps principal en cuir grainé
    shapes.push(egui::Shape::rect_filled(rect.translate(egui::vec2(0.0, 5.0)), round, egui::Color32::from_black_alpha(125)));
    shapes.push(egui::Shape::rect_filled(rect, round, LEATHER_DARK));
    shapes.push(ui_skin::tiled_shape(skin.leather_grain(), rect.shrink(3.0_f32), 1.0_f32, egui::Color32::WHITE));

    // Patine assombrie sur les bords du cuir
    shapes.push(egui::Shape::rect_stroke(
        rect.shrink(3.0_f32),
        round,
        egui::Stroke::new(6.0_f32, egui::Color32::from_black_alpha(55)),
        egui::StrokeKind::Inside,
    ));
    shapes.push(egui::Shape::rect_stroke(rect, round, egui::Stroke::new(2.4_f32, OBSIDIAN_DEEP), egui::StrokeKind::Inside));
    shapes.push(egui::Shape::rect_stroke(
        rect.shrink(2.5_f32),
        egui::CornerRadius::same(10),
        egui::Stroke::new(1.0_f32, egui::Color32::from_rgba_unmultiplied(255, 210, 160, 42)),
        egui::StrokeKind::Inside,
    ));

    // Double couture sellier au fil de lin ciré
    push_dashed_rect_stitch(
        &mut shapes,
        rect.shrink(7.0_f32),
        6.0_f32,
        4.0_f32,
        egui::Stroke::new(1.2_f32, LEATHER_STITCH.gamma_multiply(0.75_f32)),
    );

    // Renforts d'angles en cuir sombre + rivets en laiton vieilli
    let pad = 16.0_f32;
    let corners = [
        (rect.left_top() + egui::vec2(3.0, 3.0), 1.0_f32, 1.0_f32),
        (rect.right_top() + egui::vec2(-3.0, 3.0), -1.0_f32, 1.0_f32),
        (rect.left_bottom() + egui::vec2(3.0, -3.0), 1.0_f32, -1.0_f32),
        (rect.right_bottom() + egui::vec2(-3.0, -3.0), -1.0_f32, -1.0_f32),
    ];
    for (p, sx, sy) in corners {
        let tri = vec![p, egui::pos2(p.x + sx * pad, p.y), egui::pos2(p.x, p.y + sy * pad)];
        shapes.push(egui::Shape::convex_polygon(tri, LEATHER_POCKET, egui::Stroke::new(1.0_f32, OBSIDIAN_DEEP)));
        let rivet = egui::pos2(p.x + sx * 5.2_f32, p.y + sy * 5.2_f32);
        shapes.push(egui::Shape::circle_filled(rivet, 2.3_f32, BRASS_BRIGHT));
        shapes.push(egui::Shape::circle_stroke(rivet, 2.3_f32, egui::Stroke::new(0.8_f32, OBSIDIAN_DEEP)));
    }

    // Lanière centrale + boucle en laiton brossé
    let strap_w = 24.0_f32;
    let strap_rect =
        egui::Rect::from_min_size(egui::pos2(rect.center().x - strap_w * 0.5_f32, rect.top() - 10.0_f32), egui::vec2(strap_w, 40.0_f32));
    shapes.push(egui::Shape::rect_filled(
        strap_rect.translate(egui::vec2(0.0, 2.5)),
        egui::CornerRadius::same(4),
        egui::Color32::from_black_alpha(95),
    ));
    shapes.push(egui::Shape::rect_filled(strap_rect, egui::CornerRadius::same(4), egui::Color32::from_rgb(72, 40, 20)));
    shapes.push(egui::Shape::rect_stroke(
        strap_rect,
        egui::CornerRadius::same(4),
        egui::Stroke::new(1.2_f32, OBSIDIAN_DEEP),
        egui::StrokeKind::Inside,
    ));

    let buckle = egui::Rect::from_center_size(egui::pos2(rect.center().x, rect.top() + 8.0_f32), egui::vec2(28.0_f32, 22.0_f32));
    shapes.push(egui::Shape::rect_filled(buckle, egui::CornerRadius::same(4), BRASS));
    shapes.push(egui::Shape::rect_stroke(
        buckle,
        egui::CornerRadius::same(4),
        egui::Stroke::new(1.4_f32, OBSIDIAN_DEEP),
        egui::StrokeKind::Inside,
    ));
    shapes.push(egui::Shape::rect_filled(buckle.shrink(4.5_f32), egui::CornerRadius::same(2), LEATHER_POCKET));
    shapes.push(egui::Shape::rect_stroke(
        buckle.shrink(4.5_f32),
        egui::CornerRadius::same(2),
        egui::Stroke::new(1.0_f32, BRASS_BRIGHT),
        egui::StrokeKind::Outside,
    ));
    shapes.push(egui::Shape::line_segment(
        [egui::pos2(buckle.center().x, buckle.top() + 3.0_f32), egui::pos2(buckle.center().x, buckle.center().y + 3.0_f32)],
        egui::Stroke::new(2.0_f32, BRASS_BRIGHT),
    ));

    egui::Shape::Vec(shapes)
}

/// Conteneur de besace en cuir cousu et boucle laiton
pub struct LeatherSatchelFrame {
    pub margin: ui_skin::Margin,
}

impl LeatherSatchelFrame {
    pub fn new(margin: ui_skin::Margin) -> Self {
        Self { margin }
    }

    pub fn show<R>(self, ui: &mut egui::Ui, add_contents: impl FnOnce(&mut egui::Ui) -> R) -> egui::InnerResponse<R> {
        let skin = ui_skin::skin(ui.ctx());
        let where_to_paint = ui.painter().add(egui::Shape::Noop);
        let outer_available = ui.available_rect_before_wrap();
        let inner_rect = egui::Rect::from_min_max(
            outer_available.min + egui::vec2(self.margin.left, self.margin.top),
            (outer_available.max - egui::vec2(self.margin.right, self.margin.bottom))
                .max(outer_available.min + egui::vec2(self.margin.left, self.margin.top)),
        );
        let mut content_ui = ui.new_child(egui::UiBuilder::new().max_rect(inner_rect).layout(*ui.layout()));
        let inner = add_contents(&mut content_ui);
        let content_rect = content_ui.min_rect();
        let outer_rect = egui::Rect::from_min_max(
            content_rect.min - egui::vec2(self.margin.left, self.margin.top),
            content_rect.max + egui::vec2(self.margin.right, self.margin.bottom),
        );
        ui.painter().set(where_to_paint, leather_satchel_shape(&skin, outer_rect));
        let response = ui.allocate_rect(outer_rect, egui::Sense::hover());
        egui::InnerResponse::new(inner, response)
    }
}

/// Grand livre de fabrication en parchemin tissé vieilli, bordure d'encre et ombre de reliure
pub fn parchment_ledger_shape(skin: &Skin, rect: egui::Rect) -> egui::Shape {
    if !rect.is_positive() {
        return egui::Shape::Noop;
    }
    let mut shapes = Vec::new();
    let round = egui::CornerRadius::same(6);
    shapes.push(egui::Shape::rect_filled(rect.translate(egui::vec2(0.0, 5.0)), round, egui::Color32::from_black_alpha(120)));
    shapes.push(egui::Shape::rect_filled(rect, round, PARCHMENT_INK));
    shapes.push(ui_skin::tiled_shape(skin.parchment_weave(), rect.shrink(2.5_f32), 1.0_f32, egui::Color32::WHITE));

    // Ombre de reliure à gauche + patine sépia des bords
    let spine_rect = egui::Rect::from_min_size(rect.min + egui::vec2(3.0, 3.0), egui::vec2(10.0_f32, (rect.height() - 6.0).max(0.0)));
    shapes.push(egui::Shape::rect_filled(spine_rect, egui::CornerRadius::ZERO, egui::Color32::from_rgba_unmultiplied(64, 42, 18, 42)));
    shapes.push(egui::Shape::rect_stroke(
        rect.shrink(3.0_f32),
        egui::CornerRadius::same(4),
        egui::Stroke::new(6.0_f32, egui::Color32::from_rgba_unmultiplied(110, 78, 38, 34)),
        egui::StrokeKind::Inside,
    ));

    // Double filet d'encre et coins ornés
    shapes.push(egui::Shape::rect_stroke(rect, round, egui::Stroke::new(2.0_f32, PARCHMENT_INK), egui::StrokeKind::Inside));
    shapes.push(egui::Shape::rect_stroke(
        rect.shrink(7.0_f32),
        egui::CornerRadius::same(3),
        egui::Stroke::new(1.0_f32, PARCHMENT_BORDER),
        egui::StrokeKind::Inside,
    ));
    for corner in [
        rect.left_top() + egui::vec2(7.0, 7.0),
        rect.right_top() + egui::vec2(-7.0, 7.0),
        rect.left_bottom() + egui::vec2(7.0, -7.0),
        rect.right_bottom() + egui::vec2(-7.0, -7.0),
    ] {
        shapes.push(diamond_shape(corner, 2.8_f32, PARCHMENT_BORDER, egui::Stroke::new(0.8_f32, PARCHMENT_INK)));
    }
    egui::Shape::Vec(shapes)
}

/// Conteneur de grimoire en parchemin / toile tissée pour la fabrication
pub struct ParchmentLedgerFrame {
    pub margin: ui_skin::Margin,
}

impl ParchmentLedgerFrame {
    pub fn new(margin: ui_skin::Margin) -> Self {
        Self { margin }
    }

    pub fn show<R>(self, ui: &mut egui::Ui, add_contents: impl FnOnce(&mut egui::Ui) -> R) -> egui::InnerResponse<R> {
        let skin = ui_skin::skin(ui.ctx());
        let where_to_paint = ui.painter().add(egui::Shape::Noop);
        let outer_available = ui.available_rect_before_wrap();
        let inner_rect = egui::Rect::from_min_max(
            outer_available.min + egui::vec2(self.margin.left, self.margin.top),
            (outer_available.max - egui::vec2(self.margin.right, self.margin.bottom))
                .max(outer_available.min + egui::vec2(self.margin.left, self.margin.top)),
        );
        let mut content_ui = ui.new_child(egui::UiBuilder::new().max_rect(inner_rect).layout(*ui.layout()));
        let inner = add_contents(&mut content_ui);
        let content_rect = content_ui.min_rect();
        let outer_rect = egui::Rect::from_min_max(
            content_rect.min - egui::vec2(self.margin.left, self.margin.top),
            content_rect.max + egui::vec2(self.margin.right, self.margin.bottom),
        );
        ui.painter().set(where_to_paint, parchment_ledger_shape(&skin, outer_rect));
        let response = ui.allocate_rect(outer_rect, egui::Sense::hover());
        egui::InnerResponse::new(inner, response)
    }
}

/// Case d'équipement en fer forgé et laiton biseauté
pub fn paint_forged_equip_slot(painter: &egui::Painter, rect: egui::Rect, hovered: bool, accepts_held: bool) {
    let round = egui::CornerRadius::same(4);
    painter.rect_filled(rect, round, OBSIDIAN_DEEP);
    // Reflet haut et ombre intérieure
    let top_rim = egui::Rect::from_min_size(rect.min + egui::vec2(2.0, 1.5), egui::vec2((rect.width() - 4.0).max(0.0), 3.0));
    painter.rect_filled(top_rim, egui::CornerRadius::ZERO, egui::Color32::from_white_alpha(18));

    let border = if accepts_held {
        GOLD_BRIGHT
    } else if hovered {
        BRASS_BRIGHT
    } else {
        egui::Color32::from_rgb(108, 96, 82)
    };
    painter.rect_stroke(rect, round, egui::Stroke::new(2.0_f32, OBSIDIAN_DEEP), egui::StrokeKind::Outside);
    painter.rect_stroke(rect, round, egui::Stroke::new(1.5_f32, border), egui::StrokeKind::Inside);
    painter.rect_stroke(
        rect.shrink(3.5_f32),
        egui::CornerRadius::same(2),
        egui::Stroke::new(1.0_f32, BRASS_DIM.gamma_multiply(0.55)),
        egui::StrokeKind::Inside,
    );

    for p in [
        rect.left_top() + egui::vec2(4.0, 4.0),
        rect.right_top() + egui::vec2(-4.0, 4.0),
        rect.left_bottom() + egui::vec2(4.0, -4.0),
        rect.right_bottom() + egui::vec2(-4.0, -4.0),
    ] {
        painter.circle_filled(p, 1.5_f32, border);
    }
    if hovered {
        painter.rect_filled(rect.shrink(4.0_f32), egui::CornerRadius::same(2), egui::Color32::from_white_alpha(18));
    }
}

/// Poche de cuir pressée et cousue (sac ou étui de ceinture avec étiquette laiton `1..9`)
pub fn paint_leather_pocket(painter: &egui::Painter, rect: egui::Rect, selected: bool, hovered: bool, holster_key: Option<usize>) {
    let round = if holster_key.is_some() { egui::CornerRadius { nw: 5, ne: 5, sw: 9, se: 9 } } else { egui::CornerRadius::same(5) };
    let fill = if holster_key.is_some() { egui::Color32::from_rgb(50, 28, 14) } else { LEATHER_POCKET };
    painter.rect_filled(rect, round, fill);

    // Ombre du pli supérieur de la poche
    let lip = egui::Rect::from_min_size(rect.min + egui::vec2(2.0, 2.0), egui::vec2((rect.width() - 4.0).max(0.0), 4.5));
    painter.rect_filled(lip, egui::CornerRadius::ZERO, egui::Color32::from_black_alpha(75));

    // Couture intérieure de la poche
    let inner_r = rect.shrink(3.5_f32);
    let mut stitches = Vec::new();
    push_dashed_rect_stitch(
        &mut stitches,
        inner_r,
        3.5_f32,
        2.5_f32,
        egui::Stroke::new(1.0_f32, if selected { GOLD_BRIGHT } else { LEATHER_STITCH.gamma_multiply(0.38_f32) }),
    );
    painter.add(egui::Shape::Vec(stitches));

    let border_col = if selected {
        GOLD_BRIGHT
    } else if hovered {
        BRASS
    } else {
        egui::Color32::from_rgb(28, 14, 7)
    };
    painter.rect_stroke(rect, round, egui::Stroke::new(if selected { 1.8_f32 } else { 1.2_f32 }, border_col), egui::StrokeKind::Inside);

    if hovered {
        painter.rect_filled(rect.shrink(3.5_f32), egui::CornerRadius::same(3), egui::Color32::from_white_alpha(18));
    }

    if let Some(key_num) = holster_key {
        let tag = egui::Rect::from_min_size(rect.min + egui::vec2(3.0, 3.0), egui::vec2(13.0, 13.0));
        painter.rect_filled(tag, egui::CornerRadius::same(2), if selected { BRASS } else { egui::Color32::from_rgb(36, 21, 12) });
        painter.rect_stroke(
            tag,
            egui::CornerRadius::same(2),
            egui::Stroke::new(0.8_f32, if selected { GOLD_BRIGHT } else { BRASS_DIM }),
            egui::StrokeKind::Inside,
        );
        painter.text(
            tag.center(),
            egui::Align2::CENTER_CENTER,
            key_num.to_string(),
            strong_font(9.5_f32),
            if selected { OBSIDIAN_DEEP } else { TEXT_DIM },
        );
    }
}
