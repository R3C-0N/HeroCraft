//! Jalon 4 : La Brèche du Néant (contours animés & lumineux, diorama 3D d'un vrai terrain
//! de planète simulé à travers le portail, plateforme en relief et nommage au seuil).

use std::f32::consts::{PI, TAU};

use glam::{Quat, Vec3, vec3};
use herocraft_common::hero::{self, Dice, NAME_MAX};

use crate::hero_creator::{CASE, CASE_ON, DANGER, EDGE, GOLD, GOLD_BRIGHT, INK, INK_DIM, INK_SOFT, PANEL};
use crate::void_creator::geometry::{Tile, VoidMesh};

pub(crate) const RIFT_CENTER: Vec3 = vec3(0.0, 0.0, 212.0);
pub(crate) const RIFT_TRIGGER_Z: f32 = 210.5;

pub(crate) enum RiftNameAction {
    Confirm,
    Cancel,
}

/// Construit le seuil en relief, les contours animés du portail et la membrane optique
/// ouvrant en direct sur le vrai monde planétaire.
pub(crate) fn push_rift_geometry(
    opaque: &mut VoidMesh,
    ethereal: &mut VoidMesh,
    crystal_mesh: &mut VoidMesh,
    portal_mesh: &mut VoidMesh,
    player_pos: Vec3,
    rift_progress: f32,
    time: f32,
) {
    if rift_progress <= 0.02 {
        return;
    }
    let open = rift_progress.clamp(0.0, 1.0);
    let c = RIFT_CENTER;

    // 1. Parvis du seuil de la Brèche à gradins sculptés, bordure runique lumineuse et quille effilée
    opaque.push_box(c + vec3(0.0, -0.28, -1.4), vec3(4.6, 0.26, 3.6), Quat::IDENTITY, [0.78, 0.72, 0.98, 1.0], Some(Tile::Obsidian), 0.12);
    opaque.push_box(c + vec3(0.0, -0.06, -1.4), vec3(3.8, 0.07, 2.8), Quat::IDENTITY, [0.92, 0.84, 1.0, 1.0], Some(Tile::Pedestal), 0.18);
    opaque.push_box(
        c + vec3(0.0, -0.01, -1.4),
        vec3(3.1, 0.02, 2.1),
        Quat::IDENTITY,
        [0.96, 0.82, 0.64, 1.0],
        Some(Tile::WheelFloor),
        0.22,
    );
    // Fines lisières lumineuses dorées autour du parvis du seuil (sans barre rose isolée)
    for (off, half) in [
        (vec3(-3.08, 0.015, -1.4), vec3(0.08, 0.015, 2.1)),
        (vec3(3.08, 0.015, -1.4), vec3(0.08, 0.015, 2.1)),
        (vec3(0.0, 0.015, 0.68), vec3(3.16, 0.015, 0.08)),
    ] {
        ethereal.push_box(c + off, half, Quat::IDENTITY, [1.0, 0.80, 0.44, 0.88 * open], None, 1.55 * open);
    }
    opaque.push_box(
        c + vec3(0.0, -1.35, -1.4),
        vec3(2.8, 0.85, 2.2),
        Quat::from_rotation_y(PI / 8.0),
        [0.58, 0.52, 0.84, 1.0],
        Some(Tile::Obsidian),
        0.08,
    );
    opaque.push_box(
        c + vec3(0.0, -2.75, -1.4),
        vec3(1.3, 0.85, 1.1),
        Quat::from_rotation_y(PI / 4.0),
        [0.46, 0.40, 0.74, 1.0],
        Some(Tile::Obsidian),
        0.08,
    );

    // Deux obélisques gardiens sculptés encadrant le parvis de la Brèche (remplacent les blocs noirs)
    for sx in [-4.05_f32, 4.05] {
        let gp = c + vec3(sx, 0.0, -1.2);
        opaque.push_box(
            gp + vec3(0.0, 0.35, 0.0),
            vec3(0.55, 0.35, 0.55),
            Quat::IDENTITY,
            [0.84, 0.80, 0.98, 1.0],
            Some(Tile::Pedestal),
            0.16,
        );
        opaque.push_box(
            gp + vec3(0.0, 1.65, 0.0),
            vec3(0.36, 1.05, 0.36),
            Quat::IDENTITY,
            [0.80, 0.72, 1.0, 1.0],
            Some(Tile::RiftFrame),
            0.24,
        );
        opaque.push_box(
            gp + vec3(0.0, 2.85, 0.0),
            vec3(0.46, 0.16, 0.46),
            Quat::IDENTITY,
            [0.92, 0.86, 1.0, 1.0],
            Some(Tile::Pedestal),
            0.22,
        );
        crate::void_creator::geometry::push_void_crystal(crystal_mesh, ethereal, gp + vec3(0.0, 3.05, 0.0), 0.65, time + sx);
    }

    // 2. Cadre d'obsidienne taillée et fissurée autour de la déchirure (Tile::RiftFrame sans damier)
    let perimeter: [(Vec3, Vec3, f32); 10] = [
        (vec3(-3.05, 1.15, 0.0), vec3(0.42, 1.15, 0.52), 0.12),
        (vec3(3.05, 1.15, 0.0), vec3(0.42, 1.15, 0.52), -0.12),
        (vec3(-2.75, 2.95, 0.06), vec3(0.40, 1.15, 0.48), 0.26),
        (vec3(2.75, 2.95, 0.06), vec3(0.40, 1.15, 0.48), -0.26),
        (vec3(-2.05, 4.45, 0.10), vec3(0.38, 1.05, 0.44), 0.46),
        (vec3(2.05, 4.45, 0.10), vec3(0.38, 1.05, 0.44), -0.46),
        (vec3(-1.05, 5.45, 0.12), vec3(0.75, 0.40, 0.42), 0.28),
        (vec3(1.05, 5.45, 0.12), vec3(0.75, 0.40, 0.42), -0.28),
        (vec3(0.0, 5.95, 0.14), vec3(0.62, 0.36, 0.42), 0.0),
        (vec3(0.0, 0.08, 0.05), vec3(2.85, 0.12, 0.38), 0.0),
    ];

    for (i, (off, half, tilt)) in perimeter.into_iter().enumerate() {
        let fi = i as f32;
        let sway = 0.07 * (time * 2.1 + fi * 1.1).sin();
        let spread = vec3(off.x * open, off.y * (0.2 + 0.8 * open), off.z);
        let wobble_rot = Quat::from_rotation_z(tilt + sway * 0.30) * Quat::from_rotation_y((time * 0.9 + fi).sin() * 0.06);
        let pulse = 0.32 + 0.18 * (time * 2.8 + fi * 0.8).sin();
        opaque.push_box(
            c + spread + vec3(0.0, sway, 0.0),
            half * (0.5 + 0.5 * open),
            wobble_rot,
            [0.88, 0.78, 1.0, 1.0],
            Some(Tile::RiftFrame),
            pulse * open,
        );
    }

    // 3. Double contour énergétique animé (anneau violet extérieur + arc doré intérieur ondulant)
    let arch_nodes = 18;
    let arch_pt = |t_norm: f32, time: f32, idx: f32, rx_base: f32, ry_base: f32| -> Vec3 {
        let ang = t_norm * PI;
        let rx = (rx_base + 0.14 * (time * 4.2 + idx * 0.9).sin()) * open;
        let ry = (ry_base + 0.12 * (time * 3.4 - idx * 0.7).cos()) * open;
        c + vec3(ang.cos() * rx, 0.22 + ang.sin() * ry, 0.04 + 0.07 * (time * 2.6 + idx).sin())
    };
    for k in 0..arch_nodes {
        let f0 = k as f32 / arch_nodes as f32;
        let f1 = (k + 1) as f32 / arch_nodes as f32;

        // Ruban améthyste externe
        let p0 = arch_pt(f0, time, k as f32, 2.74, 5.48);
        let p1 = arch_pt(f1, time, (k + 1) as f32, 2.74, 5.48);
        let in0 = (c + vec3(0.0, 2.4, 0.0) - p0).normalize_or_zero() * 0.26 * open;
        let in1 = (c + vec3(0.0, 2.4, 0.0) - p1).normalize_or_zero() * 0.26 * open;
        ethereal.push_untextured_quad([p0, p1, p1 + in1, p0 + in0], [0.76, 0.42, 1.0, 0.88 * open], 1.75 * open);

        // Ruban solaire doré interne
        let q0 = arch_pt(f0, time * 1.2, k as f32 + 3.0, 2.44, 5.14);
        let q1 = arch_pt(f1, time * 1.2, (k + 1) as f32 + 3.0, 2.44, 5.14);
        let qin0 = (c + vec3(0.0, 2.4, 0.0) - q0).normalize_or_zero() * 0.18 * open;
        let qin1 = (c + vec3(0.0, 2.4, 0.0) - q1).normalize_or_zero() * 0.18 * open;
        ethereal.push_untextured_quad([q0, q1, q1 + qin1, q0 + qin0], [1.0, 0.84, 0.44, 0.92 * open], 2.15 * open);

        if k % 2 == 0 {
            let orb_ang = (time * 1.3 + f0 * TAU) % PI;
            let op = arch_pt(orb_ang / PI, time * 1.5, k as f32, 2.58, 5.30);
            ethereal.push_box(
                op,
                vec3(0.09, 0.09, 0.09) * open,
                Quat::from_rotation_y(time * 3.0),
                [1.0, 0.90, 0.56, 0.95],
                None,
                2.3 * open,
            );
        }
    }

    // 4. Membrane optique du portail ouvrant sur le vrai monde planétaire
    if open > 0.05 {
        push_portal_membrane(portal_mesh, c, open, player_pos);
    }

    for i in 0..16 {
        let fi = i as f32;
        let phase = (time * 0.65 + fi * 0.17) % 1.0;
        let x = (fi * 1.9 + time * 0.4).sin() * 2.15 * open;
        let y = 0.2 + phase * 4.8 * open;
        let z = -0.30 + (fi * 2.3).cos() * 0.40;
        let s = 0.058 * (1.0 - (phase - 0.5).abs()) * open;
        ethereal.push_box(
            c + vec3(x, y, z),
            vec3(s, s * 1.7, s),
            Quat::from_rotation_y(time * 2.5 + fi),
            if i % 2 == 0 { [1.0, 0.84, 0.48, 0.9] } else { [0.88, 0.52, 1.0, 0.85] },
            None,
            2.0,
        );
    }
}

/// Membrane optique épousant exactement l'intérieur de l'arche fermée (`color.r = edge_t`, `color.a = open`, `emissive = prox`).
fn push_portal_membrane(portal: &mut VoidMesh, c: Vec3, open: f32, player_pos: Vec3) {
    let rx = 2.48 * open;
    let ry = 5.12 * open;
    let base_y = 0.08;
    let hub = c + vec3(0.0, base_y + ry * 0.42, 0.06);
    let prox = (1.0 - (player_pos.distance(c) - 1.5) / 6.5).clamp(0.0, 1.0);

    let arch_segs = 28_usize;
    let base_segs = 8_usize;
    let total_segs = arch_segs + base_segs;
    let perimeter_edge = |idx: usize| -> Vec3 {
        if idx <= arch_segs {
            let a = idx as f32 / arch_segs as f32 * PI;
            c + vec3(a.cos() * rx, base_y + a.sin() * ry, 0.06)
        } else {
            let u = (idx - arch_segs) as f32 / base_segs as f32;
            c + vec3((-1.0 + 2.0 * u) * rx, base_y, 0.06)
        }
    };
    let to_uv = |p: Vec3| -> [f32; 2] { [((p.x - c.x) / rx.max(0.01)) * 0.5 + 0.5, 1.0 - ((p.y - base_y) / ry.max(0.01)).clamp(0.0, 1.0)] };

    let rings = 6_usize;
    let hub_uv = to_uv(hub);

    for k in 0..total_segs {
        let e0 = perimeter_edge(k);
        let e1 = perimeter_edge((k + 1) % total_segs);

        let r1 = 1.0 / rings as f32;
        let p1a = hub.lerp(e0, r1);
        let p1b = hub.lerp(e1, r1);
        portal.push_tri([hub, p1a, p1b], [0.0, 0.0, 0.0, open], [hub_uv, to_uv(p1a), to_uv(p1b)], prox);
        let base_idx = portal.vertices.len() - 3;
        portal.vertices[base_idx + 1].color[0] = r1;
        portal.vertices[base_idx + 2].color[0] = r1;

        for ring in 1..rings {
            let r_in = ring as f32 / rings as f32;
            let r_out = (ring + 1) as f32 / rings as f32;
            let ia = hub.lerp(e0, r_in);
            let ib = hub.lerp(e1, r_in);
            let oa = hub.lerp(e0, r_out);
            let ob = hub.lerp(e1, r_out);
            let vi = portal.vertices.len();
            portal.push_quad([ia, oa, ob, ib], [r_in, 0.0, 0.0, open], [to_uv(ia), to_uv(oa), to_uv(ob), to_uv(ib)], prox);
            portal.vertices[vi + 1].color[0] = r_out;
            portal.vertices[vi + 2].color[0] = r_out;
        }
    }
}

pub(crate) fn draw_rift_name_prompt(
    ctx: &egui::Context,
    name: &mut String,
    dice: &mut Dice,
    refusal: Option<&str>,
) -> Option<RiftNameAction> {
    let mut action = None;
    let screen = ctx.content_rect();
    let w = 440.0_f32.min(screen.width() - 40.0);
    let pos = egui::pos2((screen.width() - w) * 0.5, screen.center().y - 110.0);

    egui::Area::new(egui::Id::unique("void_rift_name_prompt")).fixed_pos(pos).order(egui::Order::Foreground).show(ctx, |ui| {
        egui::Frame::NONE.fill(PANEL).stroke(egui::Stroke::new(1.5, GOLD)).corner_radius(6.0).inner_margin(egui::Margin::same(18)).show(
            ui,
            |ui| {
                ui.set_width(w - 36.0);
                ui.label(egui::RichText::new("SEUIL DE LA BRÈCHE").size(11.0).strong().color(GOLD));
                ui.label(egui::RichText::new("Quel nom portera cette âme ?").size(20.0).strong().color(INK));
                ui.label(egui::RichText::new("Un nom est requis avant de traverser vers la première vision.").size(12.0).color(INK_SOFT));
                ui.add_space(10.0);

                ui.horizontal(|ui| {
                    let edit = egui::TextEdit::singleline(name)
                        .char_limit(NAME_MAX)
                        .hint_text("Nom du héros…")
                        .desired_width(ui.available_width() - 42.0);
                    let resp = ui.add(edit);
                    if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                        action = Some(RiftNameAction::Confirm);
                    }
                    if ui
                        .add(
                            egui::Button::new(egui::RichText::new("🎲").size(14.0).color(GOLD_BRIGHT))
                                .fill(CASE)
                                .stroke(egui::Stroke::new(1.0, EDGE))
                                .min_size(egui::vec2(30.0, 26.0)),
                        )
                        .clicked()
                    {
                        *name = hero::random_name(&mut || dice.roll());
                    }
                });
                if let Some(msg) = refusal {
                    ui.add_space(6.0);
                    ui.label(egui::RichText::new(msg).size(12.0).color(DANGER));
                }
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if ui
                        .add(
                            egui::Button::new(egui::RichText::new("Reculer").color(INK_DIM))
                                .fill(CASE)
                                .stroke(egui::Stroke::new(1.0, EDGE)),
                        )
                        .clicked()
                    {
                        action = Some(RiftNameAction::Cancel);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let ok = ui.add_enabled(
                            !name.trim().is_empty(),
                            egui::Button::new(egui::RichText::new("Traverser la Brèche").strong().color(GOLD_BRIGHT))
                                .fill(CASE_ON)
                                .stroke(egui::Stroke::new(1.5, GOLD))
                                .min_size(egui::vec2(170.0, 32.0)),
                        );
                        if ok.clicked() {
                            action = Some(RiftNameAction::Confirm);
                        }
                    });
                });
            },
        );
    });

    action
}
