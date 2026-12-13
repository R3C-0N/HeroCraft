//! Géométrie texel sur mesure du Créateur du Néant (espace cartésien plat : 1 unité = 1 bloc),
//! chemin lumineux sinueux continu, cristaux de Pierre du Néant à 8 étages, masse d'âme
//! informe, et conversion cartésienne des figures & greffes (`Figure`, `SkinnedModel`).

use std::f32::consts::{PI, TAU};

use bytemuck::{Pod, Zeroable};
use glam::{Quat, Vec3, vec3};
use herocraft_common::hero::{Appearance, SHEET_SIZE};
use herocraft_render::skinned_model::SkinnedModel;

use crate::hero_model::{Bone, Figure, FigurePose};

pub(crate) const ATLAS_SIZE: u32 = 256;
const TILE_PX: f32 = 16.0;
pub(crate) const HERO_TEXEL: f32 = 0.05625;

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub(crate) struct VoidVertex {
    pub position: [f32; 3],
    pub color: [f32; 4],
    /// uv.x < 0.0 : sommet sans texture (couleur directe)
    pub uv: [f32; 2],
    pub emissive: f32,
}

impl VoidVertex {
    pub fn layout() -> wgpu::VertexBufferLayout<'static> {
        const ATTRS: [wgpu::VertexAttribute; 4] = wgpu::vertex_attr_array![
            0 => Float32x3,
            1 => Float32x4,
            2 => Float32x2,
            3 => Float32,
        ];
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<Self>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &ATTRS,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tile {
    Obsidian = 0,
    RunePath = 1,
    VoidStone = 2,
    FountainStone = 3,
    FountainWater = 4,
    WheelFloor = 5,
    StatueStone = 6,
    Pedestal = 7,
    RiftFrame = 8,
    LightRibbon = 9,
}

impl Tile {
    pub fn uv_rect(self) -> [f32; 4] {
        let idx = self as u32;
        let col = (idx % 16) as f32;
        let row = (idx / 16) as f32;
        let pad = 0.25 / ATLAS_SIZE as f32;
        let u0 = col * TILE_PX / ATLAS_SIZE as f32 + pad;
        let v0 = row * TILE_PX / ATLAS_SIZE as f32 + pad;
        let u1 = (col + 1.0) * TILE_PX / ATLAS_SIZE as f32 - pad;
        let v1 = (row + 1.0) * TILE_PX / ATLAS_SIZE as f32 - pad;
        [u0, v0, u1, v1]
    }
}

#[derive(Default, Clone)]
pub(crate) struct VoidMesh {
    pub vertices: Vec<VoidVertex>,
    pub indices: Vec<u32>,
}

impl VoidMesh {
    pub fn clear(&mut self) {
        self.vertices.clear();
        self.indices.clear();
    }

    pub fn push_quad(&mut self, c: [Vec3; 4], color: [f32; 4], uv: [[f32; 2]; 4], emissive: f32) {
        let base = self.vertices.len() as u32;
        for i in 0..4 {
            self.vertices.push(VoidVertex { position: c[i].to_array(), color, uv: uv[i], emissive });
        }
        self.indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    pub fn push_tri(&mut self, c: [Vec3; 3], color: [f32; 4], uv: [[f32; 2]; 3], emissive: f32) {
        let base = self.vertices.len() as u32;
        for i in 0..3 {
            self.vertices.push(VoidVertex { position: c[i].to_array(), color, uv: uv[i], emissive });
        }
        self.indices.extend_from_slice(&[base, base + 1, base + 2]);
    }

    pub fn push_tile_quad(&mut self, c: [Vec3; 4], color: [f32; 4], tile: Tile, emissive: f32) {
        let [u0, v0, u1, v1] = tile.uv_rect();
        self.push_quad(c, color, [[u0, v1], [u1, v1], [u1, v0], [u0, v0]], emissive);
    }

    pub fn push_untextured_quad(&mut self, c: [Vec3; 4], color: [f32; 4], emissive: f32) {
        let uv = [[-1.0, -1.0]; 4];
        self.push_quad(c, color, uv, emissive);
    }

    pub fn push_box(&mut self, center: Vec3, half: Vec3, rot: Quat, color: [f32; 4], tile: Option<Tile>, emissive: f32) {
        let corners = [
            vec3(-half.x, -half.y, half.z),
            vec3(half.x, -half.y, half.z),
            vec3(half.x, half.y, half.z),
            vec3(-half.x, half.y, half.z),
            vec3(-half.x, -half.y, -half.z),
            vec3(half.x, -half.y, -half.z),
            vec3(half.x, half.y, -half.z),
            vec3(-half.x, half.y, -half.z),
        ]
        .map(|p| center + rot * p);

        let faces = [
            [corners[0], corners[1], corners[2], corners[3]],
            [corners[5], corners[4], corners[7], corners[6]],
            [corners[1], corners[5], corners[6], corners[2]],
            [corners[4], corners[0], corners[3], corners[7]],
            [corners[3], corners[2], corners[6], corners[7]],
            [corners[4], corners[5], corners[1], corners[0]],
        ];
        for f in faces {
            match tile {
                Some(t) => self.push_tile_quad(f, color, t, emissive),
                None => self.push_untextured_quad(f, color, emissive),
            }
        }
    }

    /// Boîte mappée `[0..1]` sur une texture dédiée (ex: `PierreDuNeant.png`).
    pub fn push_full_tex_box(&mut self, center: Vec3, half: Vec3, rot: Quat, color: [f32; 4], emissive: f32) {
        let corners = [
            vec3(-half.x, -half.y, half.z),
            vec3(half.x, -half.y, half.z),
            vec3(half.x, half.y, half.z),
            vec3(-half.x, half.y, half.z),
            vec3(-half.x, -half.y, -half.z),
            vec3(half.x, -half.y, -half.z),
            vec3(half.x, half.y, -half.z),
            vec3(-half.x, half.y, -half.z),
        ]
        .map(|p| center + rot * p);

        let faces = [
            [corners[0], corners[1], corners[2], corners[3]],
            [corners[5], corners[4], corners[7], corners[6]],
            [corners[1], corners[5], corners[6], corners[2]],
            [corners[4], corners[0], corners[3], corners[7]],
            [corners[3], corners[2], corners[6], corners[7]],
            [corners[4], corners[5], corners[1], corners[0]],
        ];
        let uvs = [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]];
        for f in faces {
            self.push_quad(f, color, uvs, emissive);
        }
    }

    /// Ajoute la figure du héros posée dans le repère cartésien plat (`+Y` haut, `+Z` devant).
    pub fn push_cartesian_figure(
        &mut self,
        cfg: &Appearance,
        figure: &Figure,
        feet: Vec3,
        yaw: f32,
        pose: &FigurePose,
        block: f32,
        color: [f32; 4],
        emissive: f32,
    ) {
        let up = Vec3::Y;
        let forward = vec3(yaw.sin(), 0.0, yaw.cos());
        let left = up.cross(forward);
        let unit = cfg.taille as f32 / figure.body_height * block;
        let lie = Quat::from_rotation_x(-pose.lying.clamp(0.0, 1.0) * std::f32::consts::FRAC_PI_2);
        let lift = vec3(0.0, 2.0 * pose.lying.clamp(0.0, 1.0), 0.0);
        let to_world = |p: Vec3| {
            let q = lie * p + lift;
            feet + (left * q.x + up * q.y + forward * q.z) * unit
        };
        let sheet = SHEET_SIZE as f32;
        let margin = 0.01_f32;

        for q in figure.posed_with(pose, cfg.width_scale()) {
            let [u, v, w, h] = q.uv;
            let (u0, v0, u1, v1) = ((u + margin) / sheet, (v + margin) / sheet, (u + w - margin) / sheet, (v + h - margin) / sheet);
            let uvs = [[u0, v1], [u1, v1], [u1, v0], [u0, v0]];
            let corners = q.corners.map(to_world);
            self.push_quad(corners, color, uvs, emissive);
        }
    }

    /// Ajoute une greffe glTF (`SkinnedModel`) attachée aux os de la `Figure` en repère cartésien plat.
    pub fn push_cartesian_graft(
        &mut self,
        model: &SkinnedModel,
        cfg: &Appearance,
        figure: &Figure,
        feet: Vec3,
        yaw: f32,
        pose: &FigurePose,
        block: f32,
        color: [f32; 4],
        emissive: f32,
    ) {
        let up = Vec3::Y;
        let forward = vec3(yaw.sin(), 0.0, yaw.cos());
        let left = up.cross(forward);
        let unit = cfg.taille as f32 / figure.body_height * block;
        let lie = Quat::from_rotation_x(-pose.lying.clamp(0.0, 1.0) * std::f32::consts::FRAC_PI_2);
        let lift = vec3(0.0, 2.0 * pose.lying.clamp(0.0, 1.0), 0.0);
        let frames = figure.bone_frames(pose);
        let to_world = |p: Vec3| feet + (left * p.x + up * p.y + forward * p.z) * unit;

        let base = self.vertices.len() as u32;
        for v in &model.vertices {
            let bone = model.joint_name(v.joints[0]).and_then(Bone::from_name).unwrap_or(Bone::Body);
            let f = frames[bone.index()];
            let p = lie * f.apply(v.position / HERO_TEXEL) + lift;
            self.vertices.push(VoidVertex { position: to_world(p).to_array(), color, uv: v.uv, emissive });
        }
        self.indices.extend(model.indices.iter().map(|i| base + i));
    }
}

/// Convertit n'importe quelle texture RGBA8 (planche ou arme/greffe) en pierre sculptée claire/ardoise contrastée.
pub(crate) fn sculpt_stone_rgba(src: &[u8]) -> Vec<u8> {
    let mut rgba = src.to_vec();
    for px in rgba.chunks_exact_mut(4) {
        if px[3] == 0 {
            continue;
        }
        let lum = (0.299 * px[0] as f32 + 0.587 * px[1] as f32 + 0.114 * px[2] as f32) / 255.0;
        let v = (0.44 + lum * 0.48).clamp(0.36, 0.94);
        px[0] = (v * 232.0) as u8;
        px[1] = (v * 228.0) as u8;
        px[2] = (v * 246.0) as u8;
    }
    rgba
}

/// Ligne centrale sinueuse du chemin (`x` en fonction de `z`) se raccordant exactement à `x = 0` sur les plateformes.
pub(crate) fn path_center_x(z: f32) -> f32 {
    if (2.0..=42.0).contains(&z) {
        let u = (z - 2.0) / 40.0;
        let env = (u * PI).sin().powi(2);
        return env * (5.4 * (u * TAU * 1.15).sin() + 1.8 * (u * TAU * 2.2).cos());
    }
    if (62.0..=123.0).contains(&z) {
        let u = (z - 62.0) / 61.0;
        let env = (u * PI).sin().powi(2);
        return env * (-6.2 * (u * TAU * 1.25).sin() + 2.1 * (u * TAU * 2.4).sin());
    }
    if (161.0..=205.0).contains(&z) {
        let u = (z - 161.0) / 44.0;
        let env = (u * PI).sin().powi(2);
        return env * (3.2 * (u * TAU * 1.1).sin());
    }
    0.0
}

/// Cristal de Pierre du Néant authentique réutilisant exactement les 8 gradins octogonaux de `voidStonePlaced.json` + poussières aspirées.
pub(crate) fn push_void_crystal(crystal_mesh: &mut VoidMesh, fx_mesh: &mut VoidMesh, base_pos: Vec3, scale: f32, time: f32) {
    // Coordonnées exactes en seizièmes issues de assets/blocks/voidStonePlaced.json
    const TIERS: [(f32, f32, f32); 8] = [
        (6.0, 10.0, 0.0),
        (5.0, 11.0, 2.0),
        (4.0, 12.0, 4.0),
        (3.0, 13.0, 6.0),
        (3.0, 13.0, 8.0),
        (4.0, 12.0, 10.0),
        (5.0, 11.0, 12.0),
        (6.0, 10.0, 14.0),
    ];
    let bob = vec3(0.0, 0.08 * (time * 1.5).sin() * scale, 0.0);
    let rot = Quat::from_rotation_y(time * 0.25);

    for (min_xz, max_xz, y0) in TIERS {
        let half_w = ((max_xz - min_xz) * 0.5 / 16.0) * scale;
        let half_h = (1.0 / 16.0) * scale;
        let cy = ((y0 + 1.0) / 16.0) * scale;
        crystal_mesh.push_full_tex_box(
            base_pos + bob + vec3(0.0, cy, 0.0),
            vec3(half_w, half_h, half_w),
            rot,
            [0.92, 0.78, 1.0, 1.0],
            0.55,
        );
    }

    // Cœur sombre de fenêtre sur le néant & poussières spiralantes (comme void_stones.rs)
    let center = base_pos + bob + vec3(0.0, 0.5 * scale, 0.0);
    fx_mesh.push_box(center, vec3(0.14 * scale, 0.22 * scale, 0.14 * scale), rot, [0.02, 0.01, 0.06, 0.95], None, 0.1);
    for i in 0..16 {
        let phase = (time * 0.45 + i as f32 * 0.19) % 1.0;
        let angle = phase * TAU + i as f32 * 1.1;
        let radius = (1.0 - phase).powf(1.4) * 1.15 * scale;
        let tilt = ((i % 5) as f32 - 2.0) * 0.22 * scale;
        let p = center + vec3(angle.cos() * radius, tilt * (1.0 - phase), angle.sin() * radius);
        let dark = i % 3 == 0;
        let s = (0.028 + 0.014 * (i % 3) as f32) * scale * (1.0 - phase * 0.5);
        let (col, em) = if dark { ([0.03, 0.01, 0.07, 0.85 * (1.0 - phase)], 0.0) } else { ([0.62, 0.28, 1.0, 0.9 * (1.0 - phase)], 1.5) };
        fx_mesh.push_box(p, vec3(s, s, s), Quat::IDENTITY, col, None, em);
    }
}

/// Âme sans identité avant la Fontaine : noyau organique face-avant uniquement + flammèches orbitales.
pub(crate) fn push_amorphous_soul(core_mesh: &mut VoidMesh, fx_mesh: &mut VoidMesh, feet: Vec3, time: f32) {
    let center = feet + vec3(0.0, 0.98 + 0.08 * (time * 2.1).sin(), 0.0);
    let core_rot = Quat::from_rotation_y(time * 0.9) * Quat::from_rotation_x((time * 0.7).sin() * 0.25);
    // Cœur éthéré central (rendu par pré-passe profondeur : jamais d'arêtes internes superposées)
    core_mesh.push_box(center, vec3(0.26, 0.42, 0.26), core_rot, [0.58, 0.90, 1.0, 0.90], None, 0.95);
    core_mesh.push_box(
        center + vec3(0.0, 0.40, 0.0),
        vec3(0.18, 0.18, 0.18),
        Quat::from_rotation_y(-time * 1.1),
        [0.74, 0.88, 1.0, 0.88],
        None,
        1.10,
    );
    core_mesh.push_box(
        center - vec3(0.0, 0.36, 0.0),
        vec3(0.16, 0.22, 0.16),
        Quat::from_rotation_y(time * 1.4),
        [0.64, 0.62, 1.0, 0.85],
        None,
        0.95,
    );
    // Couronne de lobes soudés qui ondulent doucement autour du noyau
    for i in 0..8 {
        let fi = i as f32;
        let ang = time * 1.05 + fi * TAU / 8.0;
        let r = 0.18 + 0.09 * (time * 1.9 + fi).sin();
        let y = (fi / 7.0 - 0.5) * 0.78 + 0.08 * (time * 2.5 + fi).cos();
        let sz = 0.095 + 0.03 * ((i % 3) as f32);
        let col = if i % 2 == 0 { [0.52, 0.88, 1.0, 0.86] } else { [0.70, 0.62, 1.0, 0.84] };
        core_mesh.push_box(
            center + vec3(ang.cos() * r, y, ang.sin() * r),
            vec3(sz, sz * 1.25, sz),
            Quat::from_rotation_y(-ang),
            col,
            None,
            1.10,
        );
    }
    // Fines poussières stellaires autour de l'âme
    for i in 0..10 {
        let fi = i as f32;
        let ang = time * 1.5 + fi * 1.7;
        let r = 0.42 + 0.16 * (time * 1.7 + fi).sin();
        let y = (fi / 9.0 - 0.5) * 1.25 + 0.12 * (time * 2.3 + fi).cos();
        let s = 0.035;
        fx_mesh.push_box(
            center + vec3(ang.cos() * r, y, ang.sin() * r),
            vec3(s, s * 1.4, s),
            Quat::from_rotation_y(ang),
            [0.65, 0.94, 1.0, 0.90],
            None,
            1.65,
        );
    }
}

/// Plateforme de départ sculptée (sans cristal dessus) et monolithes/flèches du Néant dans le gouffre.
pub(crate) fn push_start_and_abyss(opaque: &mut VoidMesh, crystal_mesh: &mut VoidMesh, ethereal: &mut VoidMesh, time: f32) {
    let c = vec3(0.0, 0.0, -0.5);
    opaque.push_box(c + vec3(0.0, -0.26, 0.0), vec3(3.1, 0.24, 3.1), Quat::IDENTITY, [0.85, 0.80, 0.98, 1.0], Some(Tile::Obsidian), 0.10);
    opaque.push_box(c + vec3(0.0, -0.05, 0.0), vec3(2.45, 0.06, 2.45), Quat::IDENTITY, [0.92, 0.88, 1.0, 1.0], Some(Tile::Pedestal), 0.14);
    opaque.push_box(c + vec3(0.0, -0.005, 0.0), vec3(1.85, 0.02, 1.85), Quat::IDENTITY, [0.78, 0.72, 1.0, 1.0], Some(Tile::RunePath), 0.30);

    // Balustrades et 4 bornes cristallines d'angle (sans encombrer la sortie nord +Z)
    for sx in [-2.85_f32, 2.85] {
        opaque.push_box(
            c + vec3(sx, 0.22, 0.0),
            vec3(0.24, 0.22, 2.8),
            Quat::IDENTITY,
            [0.84, 0.80, 0.96, 1.0],
            Some(Tile::Pedestal),
            0.14,
        );
        for sz in [-2.55_f32, 2.25] {
            let bp = c + vec3(sx, 0.0, sz);
            opaque.push_box(
                bp + vec3(0.0, 0.58, 0.0),
                vec3(0.28, 0.58, 0.28),
                Quat::IDENTITY,
                [0.88, 0.84, 1.0, 1.0],
                Some(Tile::Pedestal),
                0.18,
            );
            ethereal.push_box(
                bp + vec3(0.0, 1.28 + 0.04 * (time * 2.2 + sx + sz).sin(), 0.0),
                vec3(0.12, 0.18, 0.12),
                Quat::from_rotation_y(time * 0.9),
                [0.64, 0.82, 1.0, 0.90],
                None,
                1.55,
            );
        }
    }
    opaque.push_box(c + vec3(0.0, 0.22, -2.85), vec3(2.8, 0.22, 0.24), Quat::IDENTITY, [0.84, 0.80, 0.96, 1.0], Some(Tile::Pedestal), 0.14);
    opaque.push_box(
        c + vec3(0.0, -1.20, 0.0),
        vec3(1.7, 0.75, 1.7),
        Quat::from_rotation_y(PI / 8.0),
        [0.64, 0.58, 0.86, 1.0],
        Some(Tile::Obsidian),
        0.08,
    );
    opaque.push_box(
        c + vec3(0.0, -2.45, 0.0),
        vec3(0.85, 0.85, 0.85),
        Quat::from_rotation_y(PI / 4.0),
        [0.54, 0.48, 0.78, 1.0],
        Some(Tile::Obsidian),
        0.08,
    );

    // Flèches d'obsidienne sculptées multi-étages et cristaux lointains (lignes de vue dégagées)
    for i in 0..38 {
        let fi = i as f32;
        let z = -10.0 + fi * 6.2;
        let side = if i % 2 == 0 { -1.0 } else { 1.0 };
        let cx = path_center_x(z);
        let clear = if (38.0..=66.0).contains(&z) {
            15.5
        } else if (120.0..=164.0).contains(&z) {
            24.5
        } else if z > 195.0 {
            14.0
        } else {
            8.8
        };
        let dist = clear + ((i * 37) % 14) as f32 * 1.65;
        let x = cx + side * dist;
        let y = -4.2 + ((i * 53) % 11) as f32 * 1.05 + 0.38 * (time * 0.65 + fi * 0.7).sin();
        let rot = Quat::from_rotation_y(time * 0.12 * side + fi * 0.6) * Quat::from_rotation_z((fi * 0.35).sin() * 0.16);
        let sx = 0.34 + (i % 4) as f32 * 0.14;
        let sy = 1.05 + (i % 5) as f32 * 0.55;
        let center = vec3(x, y, z);

        if i % 6 == 2 {
            push_void_crystal(crystal_mesh, ethereal, center - vec3(0.0, 0.4, 0.0), 0.95, time + fi * 0.5);
        } else {
            // Corps principal biseauté + chapiteau runique + pointe inférieure (jamais un simple pavé noir)
            opaque.push_box(center, vec3(sx, sy, sx), rot, [0.76, 0.68, 0.98, 1.0], Some(Tile::Obsidian), 0.12);
            opaque.push_box(
                center + rot * vec3(0.0, sy + 0.16, 0.0),
                vec3(sx * 0.74, 0.16, sx * 0.74),
                rot,
                [0.88, 0.76, 1.0, 1.0],
                Some(Tile::RiftFrame),
                0.32,
            );
            opaque.push_box(
                center + rot * vec3(0.0, -sy - 0.38, 0.0),
                vec3(sx * 0.55, 0.38, sx * 0.55),
                rot,
                [0.64, 0.56, 0.88, 1.0],
                Some(Tile::Obsidian),
                0.10,
            );
        }
    }
}

/// Chemins continus de lumière en texels sinueux qui s'assemblent devant les pas sans marches qui montent.
pub(crate) fn push_light_ribbon_paths(
    opaque: &mut VoidMesh,
    ethereal: &mut VoidMesh,
    player_z: f32,
    body_molded: bool,
    rift_progress: f32,
    selected_color: Option<[f32; 3]>,
    time: f32,
) {
    push_curved_ribbon(opaque, ethereal, 2.0, 42.5, 1.30, player_z + 12.5, [0.58, 0.70, 1.0], time, true);

    if body_molded {
        push_curved_ribbon(opaque, ethereal, 61.5, 123.5, 1.48, player_z + 15.0, [0.52, 0.86, 1.0], time, true);
    }

    if rift_progress > 0.01 {
        let tint = selected_color.unwrap_or([1.0, 0.82, 0.48]);
        let surge_z = 160.8 + (208.6 - 160.8) * (rift_progress * 1.4).clamp(0.0, 1.0);
        let limit = surge_z.min(player_z.max(168.0) + 18.0).max(160.8 + 47.8 * rift_progress);
        push_curved_ribbon(opaque, ethereal, 160.8, 208.6, 1.68, limit, tint, time, false);
    }
}

fn push_curved_ribbon(
    opaque: &mut VoidMesh,
    ethereal: &mut VoidMesh,
    z_start: f32,
    z_end: f32,
    half_width: f32,
    reveal_max_z: f32,
    tint: [f32; 3],
    time: f32,
    progress_fade: bool,
) {
    let step = 0.75_f32;
    let mut z = z_start;
    let mut seg = 0_usize;
    while z < z_end {
        let z1 = (z + step).min(z_end);
        let alpha = if progress_fade {
            ((reveal_max_z - z) / 6.0).clamp(0.0, 1.0)
        } else if z <= reveal_max_z {
            1.0
        } else {
            0.0
        };
        if alpha <= 0.02 {
            z += step;
            seg += 1;
            continue;
        }

        let x0 = path_center_x(z);
        let x1 = path_center_x(z1);
        let tang0 = vec3(path_center_x(z + 0.1) - path_center_x(z - 0.1), 0.0, 0.2).normalize();
        let right0 = vec3(-tang0.z, 0.0, tang0.x);
        let tang1 = vec3(path_center_x(z1 + 0.1) - path_center_x(z1 - 0.1), 0.0, 0.2).normalize();
        let right1 = vec3(-tang1.z, 0.0, tang1.x);

        let w = half_width * (0.48 + 0.52 * alpha);
        let pulse = 0.88 + 0.18 * (z * 0.35 - time * 3.0).sin();

        // Sous-structure biseautée d'obsidienne
        if alpha > 0.30 {
            let bw = w * 0.96;
            let p0l = vec3(x0, -0.025, z) - right0 * bw;
            let p0r = vec3(x0, -0.025, z) + right0 * bw;
            let p1r = vec3(x1, -0.025, z1) + right1 * bw;
            let p1l = vec3(x1, -0.025, z1) - right1 * bw;
            opaque.push_tile_quad([p0l, p0r, p1r, p1l], [0.58, 0.52, 0.84, 1.0], Tile::Obsidian, 0.10);
        }

        // Ruban cristallin continu en texels au ras du sol
        let q0l = vec3(x0, 0.0, z) - right0 * w;
        let q0r = vec3(x0, 0.0, z) + right0 * w;
        let q1r = vec3(x1, 0.0, z1) + right1 * w;
        let q1l = vec3(x1, 0.0, z1) - right1 * w;
        ethereal.push_tile_quad(
            [q0l, q0r, q1r, q1l],
            [tint[0], tint[1], tint[2], 0.84 * alpha],
            Tile::LightRibbon,
            (0.78 + 0.38 * alpha) * pulse,
        );

        // Fines lisières lumineuses gauche/droite (rail texel HDR sans saturation du centre)
        for sign in [-1.0_f32, 1.0] {
            let e_in = w * 0.86;
            let e_out = w * 0.99;
            let e0i = vec3(x0, 0.012, z) + right0 * (sign * e_in);
            let e0o = vec3(x0, 0.012, z) + right0 * (sign * e_out);
            let e1o = vec3(x1, 0.012, z1) + right1 * (sign * e_out);
            let e1i = vec3(x1, 0.012, z1) + right1 * (sign * e_in);
            ethereal.push_untextured_quad(
                [e0i, e0o, e1o, e1i],
                [0.4 + 0.6 * tint[0], 0.4 + 0.6 * tint[1], 0.4 + 0.6 * tint[2], 0.90 * alpha],
                1.45 * pulse,
            );
        }

        // Fil central fluide sans à-coup
        let cw = w * 0.18;
        let c0l = vec3(x0, 0.014, z) - right0 * cw;
        let c0r = vec3(x0, 0.014, z) + right0 * cw;
        let c1r = vec3(x1, 0.014, z1) + right1 * cw;
        let c1l = vec3(x1, 0.014, z1) - right1 * cw;
        ethereal.push_untextured_quad(
            [c0l, c0r, c1r, c1l],
            [0.6 + 0.4 * tint[0], 0.6 + 0.4 * tint[1], 0.6 + 0.4 * tint[2], 0.62 * alpha],
            1.25 * pulse,
        );

        // Poussières ascendantes au bord du chemin qui s'assemble
        if alpha > 0.15 && alpha < 0.88 && seg.is_multiple_of(2) {
            let rise = (1.0 - alpha) * 0.85;
            let px = x0 + (seg as f32 * 1.3).sin() * w * 0.7;
            ethereal.push_box(
                vec3(px, 0.12 + rise, z),
                vec3(0.045, 0.045, 0.045),
                Quat::from_rotation_y(time * 2.0),
                [tint[0], tint[1], tint[2], alpha],
                None,
                1.75,
            );
        }

        z += step;
        seg += 1;
    }
}

/// Génère l'atlas 256×256 RGBA8 pixel-art du Néant (tuiles 16×16 calibrées pour sRGB).
pub(crate) fn build_void_atlas() -> Vec<u8> {
    let mut data = vec![0u8; (ATLAS_SIZE * ATLAS_SIZE * 4) as usize];

    let put_px = |buf: &mut [u8], tile: Tile, x: u32, y: u32, rgba: [u8; 4]| {
        let idx = tile as u32;
        let gx = (idx % 16) * 16 + x;
        let gy = (idx / 16) * 16 + y;
        let off = ((gy * ATLAS_SIZE + gx) * 4) as usize;
        buf[off..off + 4].copy_from_slice(&rgba);
    };

    let hash = |x: u32, y: u32, s: u32| -> u32 {
        let mut h = x.wrapping_mul(374_761_393).wrapping_add(y.wrapping_mul(668_265_263)).wrapping_add(s.wrapping_mul(1_274_126_177));
        h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
        h ^ (h >> 16)
    };

    for y in 0..16 {
        for x in 0..16 {
            let n = (hash(x, y, 1) & 15) as i32 - 8;
            let border = x == 0 || y == 0 || x == 15 || y == 15;
            let inner_rim = x == 1 || y == 1 || x == 14 || y == 14;

            // Obsidian (0) : basalte sombre nuancé jamais noir pur + fin biseau sculpté
            let ob = if border {
                [38, 32, 68, 255]
            } else if x == 1 || y == 1 {
                [84, 72, 132, 255]
            } else if (x == 5 && (4..=9).contains(&y)) || (y == 10 && (6..=11).contains(&x)) {
                [108, 82, 162, 255]
            } else {
                [(62 + n).clamp(48, 82) as u8, (54 + n / 2).clamp(40, 70) as u8, (98 + n).clamp(78, 124) as u8, 255]
            };
            put_px(&mut data, Tile::Obsidian, x, y, ob);

            // RunePath (1) : dalle de temple sculptée à bordure runique fine (AUCUNE croix '+' !)
            let rune_frame = (x == 2 || x == 13) && (2..=13).contains(&y) && (y % 2 == 0)
                || (y == 2 || y == 13) && (2..=13).contains(&x) && (x % 2 == 0);
            let rp = if border {
                [36, 30, 62, 255]
            } else if inner_rim {
                [88, 76, 134, 255]
            } else if rune_frame {
                [162, 132, 245, 255]
            } else {
                [(68 + n).clamp(52, 86) as u8, (58 + n).clamp(44, 76) as u8, (108 + n).clamp(86, 132) as u8, 255]
            };
            put_px(&mut data, Tile::RunePath, x, y, rp);

            // VoidStone (2) : roche d'améthyste fracturée sans motif damier
            let vein = (x == y + 2 && (3..=11).contains(&x)) || (x + y == 14 && (5..=12).contains(&x));
            let vs = if vein {
                [198, 132, 255, 255]
            } else if border {
                [46, 26, 78, 255]
            } else {
                [(82 + n).clamp(62, 108) as u8, (46 + n / 2).clamp(32, 68) as u8, (132 + n).clamp(102, 164) as u8, 255]
            };
            put_px(&mut data, Tile::VoidStone, x, y, vs);

            // FountainStone (3) : pierre nacrée-lavande de sanctuaire + filet doré discret
            let fs = if y == 1 || y == 14 {
                [214, 184, 112, 255]
            } else if border {
                [88, 82, 118, 255]
            } else {
                [(148 + n).clamp(124, 174) as u8, (144 + n).clamp(120, 170) as u8, (182 + n).clamp(156, 208) as u8, 255]
            };
            put_px(&mut data, Tile::FountainStone, x, y, fs);

            // FountainWater (4) : ondulations aqueuses douces turquoise-saphir (sans gros damier)
            let wv = ((x as i32 * 2 + y as i32 * 3) & 7) as i32;
            let fw = if wv <= 1 {
                [166, 238, 255, 215]
            } else if wv <= 4 {
                [92, 186, 236, 198]
            } else {
                [64, 152, 214, 190]
            };
            put_px(&mut data, Tile::FountainWater, x, y, fw);

            // WheelFloor (5) : marbre sombre biseauté des secteurs de l'Arène
            let wf = if border {
                [72, 66, 98, 255]
            } else if inner_rim {
                [112, 104, 148, 255]
            } else {
                [(94 + n).clamp(78, 114) as u8, (88 + n).clamp(72, 108) as u8, (128 + n).clamp(108, 152) as u8, 255]
            };
            put_px(&mut data, Tile::WheelFloor, x, y, wf);

            // StatueStone (6) : granit clair sculpté avec arêtes nettes
            let ss = if border {
                [136, 134, 148, 255]
            } else if x == 1 || y == 1 {
                [202, 198, 214, 255]
            } else {
                [(178 + n).clamp(152, 202) as u8, (174 + n).clamp(148, 198) as u8, (188 + n).clamp(162, 212) as u8, 255]
            };
            put_px(&mut data, Tile::StatueStone, x, y, ss);

            // Pedestal (7) : pierre de socle foncée avec moulures lilas
            let pd = if y == 2 || y == 13 {
                [146, 126, 198, 255]
            } else if border {
                [56, 50, 78, 255]
            } else {
                [(96 + n).clamp(76, 118) as u8, (88 + n).clamp(70, 110) as u8, (124 + n).clamp(100, 148) as u8, 255]
            };
            put_px(&mut data, Tile::Pedestal, x, y, pd);

            // RiftFrame (8) : pierre d'obsidienne ciselée avec fines incrustations latérales (aucun symbole Z répété)
            let inlay = (x == 3 && (3..=12).contains(&y) && y % 3 != 0) || (x == 12 && (3..=12).contains(&y) && y % 3 != 1);
            let rf = if inlay {
                [176, 128, 240, 255]
            } else if border {
                [44, 36, 74, 255]
            } else if inner_rim {
                [82, 68, 124, 255]
            } else {
                [(62 + n).clamp(48, 82) as u8, (52 + n / 2).clamp(40, 70) as u8, (100 + n).clamp(80, 126) as u8, 255]
            };
            put_px(&mut data, Tile::RiftFrame, x, y, rf);

            // LightRibbon (9) : ruban lumineux lisse sans barreaux horizontaux
            let dist_mid = (x as i32 - 7).abs().min((x as i32 - 8).abs());
            let lr = if x == 0 || x == 15 {
                [190, 220, 255, 225]
            } else if dist_mid <= 1 {
                [244, 248, 255, 250]
            } else if dist_mid <= 3 {
                [214, 232, 255, 228]
            } else {
                [(184 + n / 2).clamp(166, 206) as u8, (206 + n / 2).clamp(188, 226) as u8, 248, 210]
            };
            put_px(&mut data, Tile::LightRibbon, x, y, lr);
        }
    }

    data
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn procedural_atlas_has_expected_size_and_opaque_tiles() {
        let data = build_void_atlas();
        assert_eq!(data.len(), (ATLAS_SIZE * ATLAS_SIZE * 4) as usize);
        let [u, v, _, _] = Tile::LightRibbon.uv_rect();
        let px = ((u * ATLAS_SIZE as f32) as usize).clamp(0, ATLAS_SIZE as usize - 1);
        let py = ((v * ATLAS_SIZE as f32) as usize).clamp(0, ATLAS_SIZE as usize - 1);
        assert!(data[(py * ATLAS_SIZE as usize + px) * 4 + 3] > 200);
    }

    #[test]
    fn curved_path_joins_platforms_smoothly_at_x_zero() {
        assert!(path_center_x(2.0).abs() < 1e-4);
        assert!(path_center_x(42.0).abs() < 1e-4);
        assert!(path_center_x(62.0).abs() < 1e-4);
        assert!(path_center_x(123.0).abs() < 1e-4);
        assert!(path_center_x(161.0).abs() < 1e-4);
        assert!(path_center_x(205.0).abs() < 1e-4);
        assert!(path_center_x(15.0).abs() > 1.0);
    }

    #[test]
    fn cartesian_figure_emits_triangles() {
        let cfg = herocraft_common::hero::atlas().defaut("humain");
        let sheet = herocraft_common::hero::paint(&cfg);
        let fig = crate::hero_model::figure(&cfg, &sheet);
        let mut mesh = VoidMesh::default();
        mesh.push_cartesian_figure(&cfg, &fig, Vec3::ZERO, 0.0, &FigurePose::default(), 1.0, [1.0; 4], 0.0);
        assert!(!mesh.vertices.is_empty());
        assert_eq!(mesh.indices.len() % 3, 0);
    }
}
