//! Jalon 2 : Grand parvis de la Fontaine des Âmes, nappe d'eau octogonale contenue dans
//! la margelle, plongée dans l'eau et Chambre du Miroir révélant le reflet coloré réel.

use std::f32::consts::{PI, TAU};

use glam::{Quat, Vec3, vec3};
use herocraft_common::hero::{self, Appearance, Dice, NAME_MAX};

use crate::hero_creator::{CASE, CASE_ON, EDGE, ForgeTab, GOLD, GOLD_BRIGHT, INK, INK_DIM, INK_SOFT, PANEL, draw_forge_contents};
use crate::hero_model::{Bone, Figure, FigurePose};
use crate::void_creator::geometry::{Tile, VoidMesh, push_void_crystal};

pub(crate) const FOUNTAIN_CENTER: Vec3 = vec3(0.0, 0.0, 52.0);
pub(crate) const FOUNTAIN_PLAZA_RADIUS: f32 = 10.0;
pub(crate) const FOUNTAIN_INTERACT_RADIUS: f32 = 5.4;
pub(crate) const WATER_Y: f32 = 0.74;
pub(crate) const MIRROR_STAGE_POS: Vec3 = vec3(0.0, -14.0, 52.0);

pub(crate) struct FountainUiResult {
    pub appearance_changed: bool,
    pub stand_up: bool,
}

/// Pose du reflet solide dans la Chambre du Miroir.
pub(crate) fn reflection_pose(time: f32) -> FigurePose {
    let mut pose = FigurePose::default();
    let sway = (time * 1.4).sin() * 2.5;
    pose.bones[Bone::Torso.index()].rotation = Bone::Torso.rotation_from_degrees([sway * 0.4, 0.0, 0.0]);
    pose.bones[Bone::Head.index()].rotation = Bone::Head.rotation_from_degrees([-4.0 + sway, (time * 0.7).sin() * 6.0, 0.0]);
    pose.bones[Bone::RightArm.index()].rotation = Bone::RightArm.rotation_from_degrees([8.0, 0.0, 7.0]);
    pose.bones[Bone::LeftArm.index()].rotation = Bone::LeftArm.rotation_from_degrees([8.0, 0.0, 7.0]);
    pose
}

/// Pose du héros qui se penche lentement au-dessus de l'eau avant la plongée (`lean_t` 0..1).
pub(crate) fn leaning_pose(lean_t: f32, time: f32) -> FigurePose {
    let mut pose = FigurePose::default();
    let breath = (time * 2.2).sin() * 1.8 * lean_t;
    pose.bones[Bone::Torso.index()].rotation = Bone::Torso.rotation_from_degrees([50.0 * lean_t + breath, 0.0, 0.0]);
    pose.bones[Bone::Head.index()].rotation = Bone::Head.rotation_from_degrees([20.0 * lean_t - breath * 0.4, 0.0, 0.0]);
    pose.bones[Bone::RightArm.index()].rotation = Bone::RightArm.rotation_from_degrees([24.0 * lean_t, 0.0, 10.0]);
    pose.bones[Bone::LeftArm.index()].rotation = Bone::LeftArm.rotation_from_degrees([24.0 * lean_t, 0.0, 10.0]);
    pose.bones[Bone::RightLeg.index()].rotation = Bone::RightLeg.rotation_from_degrees([-12.0 * lean_t, 0.0, 3.0]);
    pose.bones[Bone::LeftLeg.index()].rotation = Bone::LeftLeg.rotation_from_degrees([-12.0 * lean_t, 0.0, 3.0]);
    pose
}

/// Construit le grand parvis en relief, la margelle octogonale élargie, les 4 cristaux du Néant,
/// le miroir d'eau réel et le vrai reflet en couleurs pour la passe miroir.
#[allow(clippy::too_many_arguments)]
pub(crate) fn push_fountain_geometry(
    opaque: &mut VoidMesh,
    ethereal: &mut VoidMesh,
    crystal_mesh: &mut VoidMesh,
    reflection_mesh: &mut VoidMesh,
    water_mirror_mesh: &mut VoidMesh,
    refl_hero_mesh: &mut VoidMesh,
    cfg: &Appearance,
    fig: &Figure,
    player_pos: Vec3,
    player_yaw: f32,
    player_pose: &FigurePose,
    show_mirror_stage: bool,
    render_planar_reflection: bool,
    lean_overhang: f32,
    time: f32,
) {
    let c = FOUNTAIN_CENTER;

    // 1. Grand parvis octogonal en gradins sculptés (avec veine lumineuse cyan sous la quille effilée)
    for (r_out, y_top, thick, tile, col, em) in [
        (10.3_f32, -0.28_f32, 0.36_f32, Tile::Obsidian, [0.80, 0.76, 1.0, 1.0], 0.10),
        (9.3_f32, -0.09_f32, 0.18_f32, Tile::Pedestal, [0.92, 0.88, 1.0, 1.0], 0.14),
        (7.8_f32, -0.02_f32, 0.06_f32, Tile::WheelFloor, [0.82, 0.86, 1.0, 1.0], 0.18),
        (4.4_f32, 0.01_f32, 0.04_f32, Tile::FountainStone, [0.92, 0.94, 1.0, 1.0], 0.22),
    ] {
        push_octagon_slab(opaque, c + vec3(0.0, y_top, 0.0), r_out, thick, col, tile, em);
    }
    // Anneau lumineux fin autour du bassin sur le parvis
    for i in 0..8 {
        let a0 = i as f32 * TAU / 8.0 + PI / 8.0;
        let a1 = (i + 1) as f32 * TAU / 8.0 + PI / 8.0;
        let p0i = c + vec3(a0.cos() * 3.12, 0.022, a0.sin() * 3.12);
        let p0o = c + vec3(a0.cos() * 3.30, 0.022, a0.sin() * 3.30);
        let p1o = c + vec3(a1.cos() * 3.30, 0.022, a1.sin() * 3.30);
        let p1i = c + vec3(a1.cos() * 3.12, 0.022, a1.sin() * 3.12);
        ethereal.push_untextured_quad([p0i, p0o, p1o, p1i], [0.55, 0.90, 1.0, 0.85], 1.35);
    }

    // Quille cristalline effilée sous le parvis
    push_octagon_slab(opaque, c + vec3(0.0, -0.66, 0.0), 6.2, 0.95, [0.68, 0.62, 0.94, 1.0], Tile::Obsidian, 0.10);
    push_octagon_slab(opaque, c + vec3(0.0, -1.62, 0.0), 3.9, 1.15, [0.58, 0.54, 0.88, 1.0], Tile::Pedestal, 0.12);
    push_octagon_slab(opaque, c + vec3(0.0, -2.78, 0.0), 1.8, 1.25, [0.54, 0.72, 0.98, 1.0], Tile::VoidStone, 0.28);

    // Murets / balustrades sur le pourtour (sauf aux axes d'entrée -Z et de sortie +Z)
    for i in 0..8 {
        let a = i as f32 * TAU / 8.0;
        if (a - 0.0).abs() < 0.35 || (a - PI).abs() < 0.35 || (a - TAU).abs() < 0.35 {
            continue;
        }
        let rot = Quat::from_rotation_y(-a);
        let wall_pos = c + vec3(a.sin() * 9.6, 0.22, a.cos() * 9.6);
        opaque.push_box(wall_pos, vec3(1.85, 0.24, 0.28), rot, [0.78, 0.74, 0.94, 1.0], Some(Tile::Pedestal), 0.14);
        let p_pos = c + vec3(a.sin() * 9.5, 0.55, a.cos() * 9.5);
        opaque.push_box(p_pos, vec3(0.32, 0.55, 0.32), rot, [0.84, 0.80, 0.98, 1.0], Some(Tile::FountainStone), 0.18);
    }

    // 2. Margelle octogonale du bassin (apothème interne = 2.64, externe = 3.04)
    for i in 0..8 {
        let a = i as f32 * TAU / 8.0 + PI / 8.0;
        let rot = Quat::from_rotation_y(-a);
        let wall_pos = c + vec3(a.cos() * 2.84, 0.44, a.sin() * 2.84);
        opaque.push_box(wall_pos, vec3(0.24, 0.44, 1.25), rot, [0.95, 0.92, 1.0, 1.0], Some(Tile::FountainStone), 0.16);
    }
    push_octagon_slab(opaque, c + vec3(0.0, 0.12, 0.0), 2.60, 0.12, [0.14, 0.18, 0.30, 1.0], Tile::Obsidian, 0.12);

    // 4 piliers runiques aux diagonales couronnés par de véritables Pierres du Néant
    for i in 0..4 {
        let a = i as f32 * std::f32::consts::FRAC_PI_2 + std::f32::consts::FRAC_PI_4;
        let p = c + vec3(a.cos() * 4.55, 0.0, a.sin() * 4.55);
        opaque.push_box(
            p + vec3(0.0, 0.15, 0.0),
            vec3(0.55, 0.15, 0.55),
            Quat::IDENTITY,
            [0.75, 0.72, 0.92, 1.0],
            Some(Tile::Pedestal),
            0.14,
        );
        opaque.push_box(
            p + vec3(0.0, 1.15, 0.0),
            vec3(0.32, 0.95, 0.32),
            Quat::IDENTITY,
            [0.90, 0.88, 1.0, 1.0],
            Some(Tile::Pedestal),
            0.18,
        );
        push_void_crystal(crystal_mesh, ethereal, p + vec3(0.0, 2.22, 0.0), 0.72, time + i as f32 * 0.7);
    }

    // 3. Nappe d'eau miroir octogonale strictement contenue dans la margelle
    let water_y = WATER_Y;
    let r_water = 2.60_f32;
    let w_col = [0.72, 0.94, 1.0, 0.94];
    for i in 0..8 {
        let a0 = i as f32 * TAU / 8.0;
        let a1 = (i + 1) as f32 * TAU / 8.0;
        let p0 = c + vec3(0.0, water_y, 0.0);
        let p1 = c + vec3(a0.cos() * r_water, water_y, a0.sin() * r_water);
        let p2 = c + vec3(a1.cos() * r_water, water_y, a1.sin() * r_water);
        water_mirror_mesh.push_tri(
            [p0, p1, p2],
            w_col,
            [[0.5, 0.5], [0.5 + a0.cos() * 0.5, 0.5 + a0.sin() * 0.5], [0.5 + a1.cos() * 0.5, 0.5 + a1.sin() * 0.5]],
            0.25,
        );
    }

    // 4. Vrai reflet : à l'extérieur, le vrai héros est rendu dans la passe miroir planaire ;
    // sous la surface (Chambre du Miroir), le vrai corps coloré solide apparaît.
    if show_mirror_stage {
        let ms = MIRROR_STAGE_POS;
        push_octagon_slab(opaque, ms - vec3(0.0, 0.05, 0.0), 3.45, 0.34, [0.42, 0.52, 0.78, 1.0], Tile::Pedestal, 0.14);
        push_octagon_slab(opaque, ms - vec3(0.0, 0.01, 0.0), 2.58, 0.10, [0.16, 0.32, 0.54, 1.0], Tile::Obsidian, 0.20);
        push_octagon_slab(opaque, ms + vec3(0.0, 0.005, 0.0), 1.45, 0.04, [0.22, 0.44, 0.70, 1.0], Tile::WheelFloor, 0.26);
        for (r_in, r_out, col, em) in
            [(1.42_f32, 1.52_f32, [0.92, 0.80, 0.52, 0.82], 1.15), (2.48_f32, 2.66_f32, [0.52, 0.90, 1.0, 0.86], 1.45)]
        {
            for i in 0..8 {
                let a0 = i as f32 * TAU / 8.0 + PI / 8.0;
                let a1 = (i + 1) as f32 * TAU / 8.0 + PI / 8.0;
                let p0i = ms + vec3(a0.cos() * r_in, 0.018, a0.sin() * r_in);
                let p0o = ms + vec3(a0.cos() * r_out, 0.018, a0.sin() * r_out);
                let p1o = ms + vec3(a1.cos() * r_out, 0.018, a1.sin() * r_out);
                let p1i = ms + vec3(a1.cos() * r_in, 0.018, a1.sin() * r_in);
                ethereal.push_untextured_quad([p0i, p0o, p1o, p1i], col, em);
            }
        }
        for i in 0..8 {
            let a = time * 0.35 + i as f32 * TAU / 8.0;
            let r = 2.9 + 0.35 * (time * 1.1 + i as f32).sin();
            let mp = ms + vec3(a.cos() * r, 0.35 + (i % 4) as f32 * 0.55, a.sin() * r);
            if mp.z > ms.z - 1.2 {
                ethereal.push_box(mp, vec3(0.04, 0.06, 0.04), Quat::from_rotation_y(time), [0.58, 0.94, 1.0, 0.85], None, 1.5);
            }
        }
        reflection_mesh.push_cartesian_figure(cfg, fig, ms + vec3(0.0, 0.02, 0.0), PI, &reflection_pose(time), 1.05, [1.0; 4], 0.22);
    } else if render_planar_reflection {
        // Vrai héros en couleurs réelles à sa position réelle, réfléchi par la caméra miroir sur l'eau
        let refl_pos = player_pos + vec3(player_yaw.sin(), 0.0, player_yaw.cos()) * lean_overhang;
        refl_hero_mesh.push_cartesian_figure(cfg, fig, refl_pos, player_yaw, player_pose, 1.02, [1.0; 4], 0.28);
    }
}

fn push_octagon_slab(mesh: &mut VoidMesh, top_center: Vec3, radius: f32, thickness: f32, color: [f32; 4], tile: Tile, emissive: f32) {
    let [u0, v0, u1, v1] = tile.uv_rect();
    let uc = (u0 + u1) * 0.5;
    let vc = (v0 + v1) * 0.5;
    let ur = (u1 - u0) * 0.5;
    let vr = (v1 - v0) * 0.5;

    for i in 0..8 {
        let a0 = i as f32 * TAU / 8.0 + PI / 8.0;
        let a1 = (i + 1) as f32 * TAU / 8.0 + PI / 8.0;
        let top0 = top_center;
        let top1 = top_center + vec3(a0.cos() * radius, 0.0, a0.sin() * radius);
        let top2 = top_center + vec3(a1.cos() * radius, 0.0, a1.sin() * radius);
        mesh.push_tri(
            [top0, top1, top2],
            color,
            [[uc, vc], [uc + a0.cos() * ur, vc + a0.sin() * vr], [uc + a1.cos() * ur, vc + a1.sin() * vr]],
            emissive,
        );
        let bot1 = top1 - vec3(0.0, thickness, 0.0);
        let bot2 = top2 - vec3(0.0, thickness, 0.0);
        mesh.push_tile_quad([bot1, bot2, top2, top1], color, tile, emissive * 0.75);
    }
}

/// Panneau latéral droit compact (Apparence + Nom + 🎲) sans cacher le reflet central.
pub(crate) fn draw_fountain_ui(
    ctx: &egui::Context,
    name: &mut String,
    dice: &mut Dice,
    cfg: &mut Appearance,
    tab: &mut ForgeTab,
) -> FountainUiResult {
    let mut res = FountainUiResult { appearance_changed: false, stand_up: false };
    let screen = ctx.content_rect();
    let margin = 18.0_f32;
    let width = 420.0_f32.min(screen.width() * 0.44);
    let rect = egui::Rect::from_min_max(
        egui::pos2(screen.right() - margin - width, screen.top() + 72.0),
        egui::pos2(screen.right() - margin, screen.bottom() - margin),
    );

    egui::Area::new(egui::Id::unique("void_fountain_panel")).fixed_pos(rect.min).order(egui::Order::Foreground).show(ctx, |ui| {
        ui.set_min_size(rect.size());
        ui.set_max_size(rect.size());
        let frame = egui::Frame::NONE
            .fill(PANEL)
            .stroke(egui::Stroke::new(1.5_f32, EDGE))
            .corner_radius(6.0_f32)
            .inner_margin(egui::Margin::same(16));
        frame.show(ui, |ui| {
            ui.set_width(rect.width() - 32.0);
            ui.label(egui::RichText::new("FONTAINE DES ÂMES").size(11.0).strong().color(GOLD));
            ui.label(egui::RichText::new("Façonnez votre reflet").size(22.0).strong().color(INK));
            ui.label(
                egui::RichText::new("Donnez une chair et un nom à l’âme que l’eau vous renvoie.").size(12.0).italics().color(INK_SOFT),
            );
            ui.add_space(6.0);

            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Nom").size(13.0).strong().color(GOLD));
                let edit = egui::TextEdit::singleline(name)
                    .char_limit(NAME_MAX)
                    .hint_text("Sans nom pour l’instant…")
                    .desired_width(ui.available_width() - 42.0);
                ui.add(edit);
                let dice_btn = egui::Button::new(egui::RichText::new("🎲").size(14.0).color(GOLD_BRIGHT))
                    .fill(CASE)
                    .stroke(egui::Stroke::new(1.0, EDGE))
                    .min_size(egui::vec2(30.0, 26.0));
                if ui.add(dice_btn).on_hover_text("Tirer un nom au hasard").clicked() {
                    *name = hero::random_name(&mut || dice.roll());
                }
            });
            ui.add_space(6.0);
            ui.separator();
            ui.add_space(4.0);

            let scroll_h = (ui.available_height() - 52.0).max(160.0);
            egui::ScrollArea::vertical().id_salt("fountain_forge_scroll").max_height(scroll_h).show(ui, |ui| {
                ui.set_width(ui.available_width() - 8.0);
                res.appearance_changed = draw_forge_contents(ui, cfg, tab, dice);
            });

            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Échap : annuler / fermer").size(11.5).color(INK_DIM));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let btn = egui::Button::new(egui::RichText::new("Se relever").size(14.5).strong().color(GOLD_BRIGHT))
                        .fill(CASE_ON)
                        .stroke(egui::Stroke::new(1.5, GOLD))
                        .min_size(egui::vec2(150.0, 34.0));
                    if ui.add(btn).clicked() {
                        res.stand_up = true;
                    }
                });
            });
        });
    });

    res
}
