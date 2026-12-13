//! Jalon 3 : L'Arène de la Roue (dégagée au nord/sud, sol sombre avec ondes de lumière au
//! survol/sélection, 15 statues orientées vers l'avant en pierre complète + vraie tourelle).

use std::collections::HashMap;
use std::f32::consts::{PI, TAU};
use std::path::Path;

use glam::{Quat, Vec3, vec3};
use herocraft_common::PlayerClass;
use herocraft_common::hero::{self, Appearance, Family, atlas};
use herocraft_render::skinned_model::{SkinnedModel, Texture};

use crate::hero_creator::{EDGE, GOLD, GOLD_BRIGHT, INK, INK_DIM, INK_SOFT, PANEL};
use crate::hero_model::{Bone, Figure, FigurePose, figure};
use crate::skill_models::graft;
use crate::void_creator::geometry::{Tile, VoidMesh, VoidVertex, push_void_crystal, sculpt_stone_rgba};

pub(crate) const ARENA_CENTER: Vec3 = vec3(0.0, 0.0, 142.0);
pub(crate) const ARENA_RADIUS: f32 = 19.0;
pub(crate) const PEDESTAL_RADIUS: f32 = 16.0;
pub(crate) const STATUE_SCALE: f32 = 1.35;

pub(crate) struct StatueSpec {
    pub class: PlayerClass,
    pub color: [u8; 3],
    pub species: &'static str,
    pub grafts: &'static [&'static str],
    pub pose: fn() -> FigurePose,
}

fn make_pose(entries: &[(Bone, [f32; 3])]) -> FigurePose {
    let mut p = FigurePose::default();
    for &(bone, deg) in entries {
        p.bones[bone.index()].rotation = bone.rotation_from_degrees(deg);
    }
    p
}

// 15 postures sculptées (+X = bras/jambes vers l'AVANT/HAUT selon `Bone::rotation_from_degrees`)

fn pose_war_priest() -> FigurePose {
    make_pose(&[
        (Bone::Torso, [6.0, 12.0, 0.0]),
        (Bone::Head, [-6.0, -10.0, 0.0]),
        (Bone::RightArm, [118.0, 0.0, 12.0]),
        (Bone::RightForearm, [24.0, 0.0, 0.0]),
        (Bone::LeftArm, [36.0, -12.0, 14.0]),
        (Bone::LeftForearm, [32.0, 0.0, 0.0]),
        (Bone::LeftLeg, [12.0, 0.0, 4.0]),
        (Bone::RightLeg, [-10.0, 0.0, 4.0]),
    ])
}

fn pose_chaplain() -> FigurePose {
    make_pose(&[
        (Bone::Torso, [6.0, -14.0, 0.0]),
        (Bone::Head, [-6.0, 12.0, 0.0]),
        (Bone::RightArm, [76.0, 12.0, 14.0]),
        (Bone::RightForearm, [24.0, 0.0, 0.0]),
        (Bone::LeftArm, [44.0, -20.0, 16.0]),
        (Bone::LeftForearm, [38.0, 0.0, 0.0]),
        (Bone::RightLeg, [10.0, 0.0, 4.0]),
        (Bone::LeftLeg, [-10.0, 0.0, 4.0]),
    ])
}

fn pose_necromancer() -> FigurePose {
    make_pose(&[
        (Bone::Torso, [12.0, 10.0, 0.0]),
        (Bone::Head, [-8.0, -10.0, 0.0]),
        (Bone::RightArm, [40.0, 4.0, 14.0]),
        (Bone::RightForearm, [34.0, 0.0, 0.0]),
        (Bone::LeftArm, [66.0, -10.0, 20.0]),
        (Bone::LeftForearm, [26.0, 0.0, 0.0]),
        (Bone::RightLeg, [-10.0, 0.0, 5.0]),
        (Bone::LeftLeg, [12.0, 0.0, 5.0]),
    ])
}

fn pose_druid() -> FigurePose {
    make_pose(&[
        (Bone::Torso, [24.0, 0.0, 0.0]),
        (Bone::Head, [-22.0, 0.0, 0.0]),
        (Bone::RightArm, [72.0, 10.0, 18.0]),
        (Bone::RightForearm, [32.0, 0.0, 0.0]),
        (Bone::LeftArm, [72.0, -10.0, 18.0]),
        (Bone::LeftForearm, [32.0, 0.0, 0.0]),
        (Bone::RightLeg, [26.0, 0.0, 8.0]),
        (Bone::RightShin, [36.0, 0.0, 0.0]),
        (Bone::LeftLeg, [18.0, 0.0, 8.0]),
        (Bone::LeftShin, [26.0, 0.0, 0.0]),
    ])
}

fn pose_sorcerer() -> FigurePose {
    // Deux bras tendus vers l'avant, paumes face à face entre les DEUX gantelets runiques
    make_pose(&[
        (Bone::Torso, [10.0, 0.0, 0.0]),
        (Bone::Head, [-8.0, 0.0, 0.0]),
        (Bone::RightArm, [82.0, 18.0, 12.0]),
        (Bone::RightForearm, [20.0, 24.0, 0.0]),
        (Bone::RightHand, [0.0, 58.0, 0.0]),
        (Bone::LeftArm, [82.0, -18.0, 12.0]),
        (Bone::LeftForearm, [20.0, -24.0, 0.0]),
        (Bone::LeftHand, [0.0, -58.0, 0.0]),
        (Bone::RightLeg, [14.0, 0.0, 8.0]),
        (Bone::RightShin, [18.0, 0.0, 0.0]),
        (Bone::LeftLeg, [-14.0, 0.0, 8.0]),
    ])
}

fn pose_rogue() -> FigurePose {
    make_pose(&[
        (Bone::Torso, [16.0, -20.0, 0.0]),
        (Bone::Head, [-12.0, 20.0, 0.0]),
        (Bone::RightArm, [84.0, 8.0, 6.0]),
        (Bone::LeftArm, [-20.0, 0.0, 18.0]),
        (Bone::LeftForearm, [44.0, 0.0, 0.0]),
        (Bone::RightLeg, [24.0, 0.0, 6.0]),
        (Bone::RightShin, [30.0, 0.0, 0.0]),
        (Bone::LeftLeg, [-18.0, 0.0, 6.0]),
    ])
}

fn pose_ranger() -> FigurePose {
    make_pose(&[
        (Bone::Torso, [8.0, -18.0, 0.0]),
        (Bone::Head, [-6.0, 18.0, 0.0]),
        (Bone::RightArm, [88.0, 12.0, 8.0]),
        (Bone::RightForearm, [14.0, 0.0, 0.0]),
        (Bone::LeftArm, [76.0, 18.0, 16.0]),
        (Bone::LeftForearm, [26.0, 0.0, 0.0]),
        (Bone::RightLeg, [16.0, 0.0, 8.0]),
        (Bone::LeftLeg, [-16.0, 0.0, 8.0]),
    ])
}

fn pose_archer() -> FigurePose {
    // Arc tenu droit verticalement en main gauche (+88° X), main droite tirant la corde
    make_pose(&[
        (Bone::Torso, [2.0, -34.0, 0.0]),
        (Bone::Head, [-2.0, 34.0, 0.0]),
        (Bone::LeftArm, [88.0, 34.0, 6.0]),
        (Bone::RightArm, [82.0, 16.0, 22.0]),
        (Bone::RightForearm, [88.0, 0.0, 0.0]),
        (Bone::RightLeg, [-14.0, 0.0, 8.0]),
        (Bone::LeftLeg, [16.0, 0.0, 8.0]),
    ])
}

fn pose_engineer() -> FigurePose {
    make_pose(&[
        (Bone::Torso, [8.0, 18.0, 0.0]),
        (Bone::Head, [-6.0, -16.0, 0.0]),
        (Bone::RightArm, [66.0, 14.0, 14.0]),
        (Bone::RightForearm, [38.0, 0.0, 0.0]),
        (Bone::LeftArm, [44.0, -24.0, 14.0]),
        (Bone::LeftForearm, [46.0, 0.0, 0.0]),
        (Bone::RightLeg, [10.0, 0.0, 6.0]),
        (Bone::LeftLeg, [-10.0, 0.0, 6.0]),
    ])
}

fn pose_monster_hunter() -> FigurePose {
    make_pose(&[
        (Bone::Torso, [8.0, 14.0, 0.0]),
        (Bone::Head, [-6.0, -14.0, 0.0]),
        (Bone::RightArm, [44.0, 0.0, 18.0]),
        (Bone::RightForearm, [24.0, 0.0, 0.0]),
        (Bone::LeftArm, [76.0, 14.0, 12.0]),
        (Bone::LeftForearm, [16.0, 0.0, 0.0]),
        (Bone::RightLeg, [14.0, 0.0, 6.0]),
        (Bone::LeftLeg, [-16.0, 0.0, 6.0]),
    ])
}

fn pose_wind_blade() -> FigurePose {
    make_pose(&[
        (Bone::Torso, [14.0, 24.0, 0.0]),
        (Bone::Head, [-8.0, -22.0, 0.0]),
        (Bone::RightArm, [76.0, 18.0, 26.0]),
        (Bone::RightForearm, [18.0, 0.0, 0.0]),
        (Bone::LeftArm, [-30.0, -18.0, 38.0]),
        (Bone::LeftForearm, [20.0, 0.0, 0.0]),
        (Bone::RightLeg, [22.0, 0.0, 8.0]),
        (Bone::RightShin, [24.0, 0.0, 0.0]),
        (Bone::LeftLeg, [-22.0, 0.0, 10.0]),
    ])
}

fn pose_soldier() -> FigurePose {
    make_pose(&[
        (Bone::Torso, [6.0, -16.0, 0.0]),
        (Bone::Head, [-4.0, 14.0, 0.0]),
        (Bone::LeftArm, [68.0, -22.0, 12.0]),
        (Bone::LeftForearm, [32.0, 0.0, 0.0]),
        (Bone::RightArm, [48.0, 8.0, 16.0]),
        (Bone::RightForearm, [32.0, 0.0, 0.0]),
        (Bone::LeftLeg, [14.0, 0.0, 6.0]),
        (Bone::RightLeg, [-16.0, 0.0, 6.0]),
    ])
}

fn pose_champion() -> FigurePose {
    make_pose(&[
        (Bone::Torso, [-4.0, -14.0, 0.0]),
        (Bone::Head, [0.0, 12.0, 0.0]),
        (Bone::RightArm, [106.0, 0.0, 14.0]),
        (Bone::RightForearm, [22.0, 0.0, 0.0]),
        (Bone::LeftArm, [64.0, -20.0, 12.0]),
        (Bone::LeftForearm, [30.0, 0.0, 0.0]),
        (Bone::LeftLeg, [10.0, 0.0, 6.0]),
        (Bone::RightLeg, [-10.0, 0.0, 6.0]),
    ])
}

fn pose_berserker() -> FigurePose {
    make_pose(&[
        (Bone::Torso, [-8.0, 14.0, 0.0]),
        (Bone::Head, [-18.0, -10.0, 0.0]),
        (Bone::RightArm, [112.0, -16.0, 26.0]),
        (Bone::RightForearm, [24.0, 0.0, 0.0]),
        (Bone::LeftArm, [80.0, -18.0, 28.0]),
        (Bone::LeftForearm, [38.0, 0.0, 0.0]),
        (Bone::RightLeg, [18.0, 0.0, 10.0]),
        (Bone::LeftLeg, [-18.0, 0.0, 10.0]),
        (Bone::RightShin, [20.0, 0.0, 0.0]),
    ])
}

fn pose_paladin() -> FigurePose {
    make_pose(&[
        (Bone::Head, [-4.0, 0.0, 0.0]),
        (Bone::RightArm, [114.0, 0.0, 10.0]),
        (Bone::RightForearm, [18.0, 0.0, 0.0]),
        (Bone::LeftArm, [66.0, -24.0, 10.0]),
        (Bone::LeftForearm, [36.0, 0.0, 0.0]),
        (Bone::RightLeg, [8.0, 0.0, 4.0]),
        (Bone::LeftLeg, [-10.0, 0.0, 4.0]),
    ])
}

/// Ordre exact de la roue (`assets/skills/classes.json`), avec leurs couleurs RGB exactes.
pub(crate) const STATUE_RING: [StatueSpec; 15] = [
    StatueSpec {
        class: PlayerClass::WarPriest,
        color: [224, 101, 183],
        species: "humain",
        grafts: &["warhammer", "scepterL"],
        pose: pose_war_priest,
    },
    StatueSpec { class: PlayerClass::Chaplain, color: [186, 70, 194], species: "humain", grafts: &["scepter"], pose: pose_chaplain },
    StatueSpec {
        class: PlayerClass::Necromancer,
        color: [156, 79, 224],
        species: "revenant",
        grafts: &["lichStaff", "soulLantern"],
        pose: pose_necromancer,
    },
    StatueSpec {
        class: PlayerClass::Druid,
        color: [87, 70, 194],
        species: "humain",
        grafts: &["wolfPaw", "elkLegs", "bearHide", "druidTotemBelt"],
        pose: pose_druid,
    },
    StatueSpec { class: PlayerClass::Sorcerer, color: [87, 124, 224], species: "humain", grafts: &["runicGauntlets"], pose: pose_sorcerer },
    StatueSpec { class: PlayerClass::Rogue, color: [87, 158, 194], species: "humain", grafts: &["handCrossbowR"], pose: pose_rogue },
    StatueSpec {
        class: PlayerClass::Ranger,
        color: [93, 224, 216],
        species: "humain",
        grafts: &["handCrossbowR", "handCrossbowL"],
        pose: pose_ranger,
    },
    StatueSpec { class: PlayerClass::Archer, color: [68, 194, 135], species: "elfe", grafts: &["longbow"], pose: pose_archer },
    StatueSpec { class: PlayerClass::Engineer, color: [84, 224, 103], species: "nain", grafts: &["tinkerKit"], pose: pose_engineer },
    StatueSpec {
        class: PlayerClass::MonsterHunter,
        color: [117, 194, 90],
        species: "humain",
        grafts: &["longsword", "handCrossbowL"],
        pose: pose_monster_hunter,
    },
    StatueSpec {
        class: PlayerClass::WindBlade,
        color: [183, 224, 101],
        species: "sylphe",
        grafts: &["galeFeathers", "saber"],
        pose: pose_wind_blade,
    },
    StatueSpec {
        class: PlayerClass::Soldier,
        color: [194, 186, 73],
        species: "humain",
        grafts: &["runeblade", "heavyShield"],
        pose: pose_soldier,
    },
    StatueSpec {
        class: PlayerClass::Champion,
        color: [224, 156, 79],
        species: "humain",
        grafts: &["longsword", "heavyShield"],
        pose: pose_champion,
    },
    StatueSpec {
        class: PlayerClass::Berserker,
        color: [194, 91, 75],
        species: "demiOrque",
        grafts: &["battleAxe", "bearHide"],
        pose: pose_berserker,
    },
    StatueSpec {
        class: PlayerClass::Paladin,
        color: [224, 95, 130],
        species: "humain",
        grafts: &["warhammer", "heavyShield"],
        pose: pose_paladin,
    },
];

pub(crate) fn class_linear_color(c: PlayerClass) -> [f32; 3] {
    let rgb = STATUE_RING.iter().find(|s| s.class == c).map(|s| s.color).unwrap_or([212, 175, 55]);
    rgb.map(|v| (v as f32 / 255.0).powf(2.2))
}

const GAP_HALF: f32 = 17.0 * PI / 180.0;

/// Bornes angulaires `(a_min, a_max)` et centre du secteur `index` en dégageant largement
/// l'entrée sud (`PI`) et la sortie nord (`0`).
/// - Indices `0..8` : arc Ouest (de `-17°` à `-163°`)
/// - Indices `8..15` : arc Est (de `+17°` à `+163°`)
pub(crate) fn wedge_span(index: usize) -> (f32, f32, f32) {
    if index < 8 {
        let span = (PI - 2.0 * GAP_HALF) / 8.0;
        let a_high = -GAP_HALF - index as f32 * span;
        let a_low = a_high - span;
        (a_low, a_high, (a_low + a_high) * 0.5)
    } else {
        let k = (index - 8) as f32;
        let span = (PI - 2.0 * GAP_HALF) / 7.0;
        let a_low = GAP_HALF + k * span;
        let a_high = a_low + span;
        (a_low, a_high, (a_low + a_high) * 0.5)
    }
}

pub(crate) fn wedge_angle(index: usize) -> f32 {
    wedge_span(index).2
}

pub(crate) fn pedestal_pos(index: usize) -> Vec3 {
    let a = wedge_angle(index);
    ARENA_CENTER + vec3(a.sin() * PEDESTAL_RADIUS, 0.0, a.cos() * PEDESTAL_RADIUS)
}

/// Quel secteur se trouve sous les pieds du joueur ? `None` sur les avenues d'entrée/sortie.
pub(crate) fn wedge_at(pos: Vec3) -> Option<usize> {
    let dx = pos.x - ARENA_CENTER.x;
    let dz = pos.z - ARENA_CENTER.z;
    let r = (dx * dx + dz * dz).sqrt();
    if !(3.2..=ARENA_RADIUS + 0.5).contains(&r) {
        return None;
    }
    let ang = dx.atan2(dz); // [-PI, PI], 0 = +Z, ±PI = -Z
    (0..15).find(|&i| {
        let (lo, hi, _) = wedge_span(i);
        ang >= lo && ang <= hi
    })
}

pub(crate) fn interactable_statue(pos: Vec3) -> Option<usize> {
    let mut best: Option<(usize, f32)> = None;
    for i in 0..15 {
        let d = pos.distance(pedestal_pos(i));
        if d <= 4.6 && best.is_none_or(|(_, bd)| d < bd) {
            best = Some((i, d));
        }
    }
    best.map(|(i, _)| i).or_else(|| {
        let dx = pos.x - ARENA_CENTER.x;
        let dz = pos.z - ARENA_CENTER.z;
        let r = (dx * dx + dz * dz).sqrt();
        (r >= 8.0).then(|| wedge_at(pos)).flatten()
    })
}

pub(crate) struct CachedBatch {
    pub tex_key: String,
    pub mesh: VoidMesh,
}

/// Cache géométrique des 15 statues en pierre complète (corps, armes, greffes et tourelle balistique).
pub(crate) struct StatuesCache {
    pub stone_textures: Vec<(String, u32, u32, Vec<u8>)>,
    pub static_batches: Vec<CachedBatch>,
}

impl StatuesCache {
    pub fn build() -> Self {
        let a = atlas();
        let mut cfgs: HashMap<&'static str, (Appearance, Figure)> = HashMap::new();
        let mut stone_textures = Vec::new();
        let mut uploaded_grafts = HashMap::<String, ()>::new();

        for spec in &STATUE_RING {
            if cfgs.contains_key(spec.species) {
                continue;
            }
            let mut cfg = a.defaut(spec.species);
            cfg.retouch(true);
            let sheet = hero::paint(&cfg);
            let stone_rgba = sculpt_stone_rgba(&sheet.rgba);
            let stone_sheet = herocraft_common::hero::Sheet { rgba: stone_rgba.clone() };
            let fig = figure(&cfg, &stone_sheet);
            stone_textures.push((
                format!("stone_sheet:{}", spec.species),
                herocraft_common::hero::SHEET_SIZE as u32,
                herocraft_common::hero::SHEET_SIZE as u32,
                stone_rgba,
            ));
            cfgs.insert(spec.species, (cfg, fig));
        }

        let mut bodies: HashMap<&'static str, VoidMesh> = HashMap::new();
        let mut grafts_map: HashMap<&'static str, VoidMesh> = HashMap::new();

        for (i, spec) in STATUE_RING.iter().enumerate() {
            let (cfg, fig) = &cfgs[spec.species];
            let p = pedestal_pos(i);
            let feet = p + vec3(0.0, 0.90, 0.0);
            let to_center = ARENA_CENTER - p;
            let yaw = to_center.x.atan2(to_center.z);
            let pose = (spec.pose)();

            bodies.entry(spec.species).or_default().push_cartesian_figure(
                cfg,
                fig,
                feet,
                yaw,
                &pose,
                STATUE_SCALE,
                [0.98, 0.97, 1.0, 1.0],
                0.07,
            );

            for &gid in spec.grafts {
                if let Some(g) = graft(gid) {
                    if !uploaded_grafts.contains_key(gid) {
                        uploaded_grafts.insert(gid.to_string(), ());
                        stone_textures.push((
                            format!("statue_graft:{gid}"),
                            g.texture.width,
                            g.texture.height,
                            sculpt_stone_rgba(&g.texture.rgba),
                        ));
                    }
                    grafts_map.entry(gid).or_default().push_cartesian_graft(
                        &g.model,
                        cfg,
                        fig,
                        feet,
                        yaw,
                        &pose,
                        STATUE_SCALE,
                        [0.98, 0.97, 1.0, 1.0],
                        0.07,
                    );
                }
            }
        }

        let mut static_batches = Vec::new();
        for (sp, mesh) in bodies {
            static_batches.push(CachedBatch { tex_key: format!("stone_sheet:{sp}"), mesh });
        }
        for (gid, mesh) in grafts_map {
            static_batches.push(CachedBatch { tex_key: format!("statue_graft:{gid}"), mesh });
        }

        // Vraie tourelle balistique (ballisticTurret.gltf/.png) en pierre sur le socle de l'Ingénieur
        if let Some(eng_idx) = STATUE_RING.iter().position(|s| s.class == PlayerClass::Engineer) {
            let dir = herocraft_common::paths::asset_dir("assets/skills/models")
                .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/skills/models"));
            if let (Ok(turret_model), Ok(turret_tex)) =
                (SkinnedModel::load(&dir.join("ballisticTurret.gltf")), Texture::load(&dir.join("ballisticTurret.png")))
            {
                stone_textures.push((
                    "statue_graft:ballisticTurret".to_string(),
                    turret_tex.width,
                    turret_tex.height,
                    sculpt_stone_rgba(&turret_tex.rgba),
                ));
                let ped = pedestal_pos(eng_idx);
                let to_c = ARENA_CENTER - ped;
                let yaw = to_c.x.atan2(to_c.z);
                let rot = Quat::from_rotation_y(yaw);
                let turret_origin = ped + rot * vec3(0.95, 0.90, 0.35);
                let mut tmesh = VoidMesh::default();
                let base = tmesh.vertices.len() as u32;
                for v in &turret_model.vertices {
                    let p = turret_origin + rot * (v.position * 0.85);
                    tmesh.vertices.push(VoidVertex { position: p.to_array(), color: [0.92, 0.91, 0.98, 1.0], uv: v.uv, emissive: 0.04 });
                }
                tmesh.indices.extend(turret_model.indices.iter().map(|idx| base + *idx));
                static_batches.push(CachedBatch { tex_key: "statue_graft:ballisticTurret".to_string(), mesh: tmesh });
            }
        }

        Self { stone_textures, static_batches }
    }
}

/// Signature visuelle complète de chaque classe (vent de contour au survol, explosion et flammes/fumées à la sélection).
#[derive(Clone, Copy)]
struct ClassFxStyle {
    wind_primary: [f32; 3],
    wind_secondary: [f32; 3],
    wind_sprite: &'static str,
    wind_turbulence: f32,
    wing_wake: bool,
    burst_color: [f32; 3],
    burst_sprite: &'static str,
    flame_color: [f32; 3],
    smoke_color: [f32; 3],
    flame_sprite: &'static str,
    smoke_sprite: &'static str,
    raging: bool,
}

const fn fx_style_for_idx(idx: usize) -> ClassFxStyle {
    match idx {
        // 0: Prêtre de guerre — encens incandescent & flammes solaires dorées-magenta
        0 => ClassFxStyle {
            wind_primary: [0.95, 0.35, 0.72],
            wind_secondary: [1.0, 0.80, 0.36],
            wind_sprite: "fx:spark",
            wind_turbulence: 0.7,
            wing_wake: false,
            burst_color: [1.0, 0.82, 0.38],
            burst_sprite: "fx:shard",
            flame_color: [1.0, 0.68, 0.45],
            smoke_color: [0.46, 0.16, 0.34],
            flame_sprite: "fx:flame",
            smoke_sprite: "fx:smoke",
            raging: false,
        },
        // 1: Chapelain — poussière d'encens blanc-rose & volutes apaisées
        1 => ClassFxStyle {
            wind_primary: [0.96, 0.78, 0.94],
            wind_secondary: [1.0, 0.94, 0.88],
            wind_sprite: "fx:wisp",
            wind_turbulence: 0.45,
            wing_wake: false,
            burst_color: [1.0, 0.88, 0.96],
            burst_sprite: "fx:wisp",
            flame_color: [1.0, 0.86, 0.94],
            smoke_color: [0.76, 0.58, 0.78],
            flame_sprite: "fx:wisp",
            smoke_sprite: "fx:smoke",
            raging: false,
        },
        // 2: Nécromancien — vent glacial cendreux & fumée noire dense + flammèches violettes
        2 => ClassFxStyle {
            wind_primary: [0.58, 0.24, 0.92],
            wind_secondary: [0.16, 0.12, 0.22],
            wind_sprite: "fx:wisp",
            wind_turbulence: 1.0,
            wing_wake: false,
            burst_color: [0.64, 0.25, 1.0],
            burst_sprite: "fx:wisp",
            flame_color: [0.68, 0.26, 1.0],
            smoke_color: [0.06, 0.05, 0.09],
            flame_sprite: "fx:wisp",
            smoke_sprite: "fx:smoke",
            raging: true,
        },
        // 3: Druide — rafale sylvestre de feuilles & brume émeraude
        3 => ClassFxStyle {
            wind_primary: [0.28, 0.82, 0.48],
            wind_secondary: [0.52, 0.42, 0.95],
            wind_sprite: "fx:leaf",
            wind_turbulence: 0.9,
            wing_wake: false,
            burst_color: [0.36, 0.92, 0.48],
            burst_sprite: "fx:leaf",
            flame_color: [0.38, 0.94, 0.52],
            smoke_color: [0.14, 0.36, 0.22],
            flame_sprite: "fx:leaf",
            smoke_sprite: "fx:smoke",
            raging: false,
        },
        // 4: Sorcier — souffle statique d'arcs cyan & flammes plasmatiques
        4 => ClassFxStyle {
            wind_primary: [0.30, 0.72, 1.0],
            wind_secondary: [0.65, 0.94, 1.0],
            wind_sprite: "fx:shard",
            wind_turbulence: 1.25,
            wing_wake: false,
            burst_color: [0.38, 0.85, 1.0],
            burst_sprite: "fx:spark",
            flame_color: [0.36, 0.82, 1.0],
            smoke_color: [0.14, 0.24, 0.48],
            flame_sprite: "fx:flame",
            smoke_sprite: "fx:spark",
            raging: true,
        },
        // 5: Voleur — fumée sèche ardoise tranchée d'éclats d'acier
        5 => ClassFxStyle {
            wind_primary: [0.44, 0.58, 0.72],
            wind_secondary: [0.78, 0.86, 0.94],
            wind_sprite: "fx:shard",
            wind_turbulence: 0.85,
            wing_wake: false,
            burst_color: [0.58, 0.72, 0.85],
            burst_sprite: "fx:shard",
            flame_color: [0.55, 0.72, 0.88],
            smoke_color: [0.09, 0.11, 0.16],
            flame_sprite: "fx:shard",
            smoke_sprite: "fx:smoke",
            raging: false,
        },
        // 6: Rôdeur — poudre turquoise & traînées d'étincelles vives
        6 => ClassFxStyle {
            wind_primary: [0.32, 0.90, 0.88],
            wind_secondary: [1.0, 0.78, 0.42],
            wind_sprite: "fx:spark",
            wind_turbulence: 0.8,
            wing_wake: false,
            burst_color: [0.38, 0.96, 0.90],
            burst_sprite: "fx:spark",
            flame_color: [0.42, 0.96, 0.92],
            smoke_color: [0.22, 0.34, 0.38],
            flame_sprite: "fx:spark",
            smoke_sprite: "fx:smoke",
            raging: false,
        },
        // 7: Archer — brise émeraude vive & filets d'air rapides
        7 => ClassFxStyle {
            wind_primary: [0.30, 0.86, 0.56],
            wind_secondary: [0.68, 1.0, 0.76],
            wind_sprite: "fx:leaf",
            wind_turbulence: 0.55,
            wing_wake: false,
            burst_color: [0.35, 0.92, 0.58],
            burst_sprite: "fx:feather",
            flame_color: [0.34, 0.90, 0.58],
            smoke_color: [0.16, 0.42, 0.28],
            flame_sprite: "fx:feather",
            smoke_sprite: "fx:smoke",
            raging: false,
        },
        // 8: Mécanicien — vapeur blanche & panaches d'étincelles cuivre
        8 => ClassFxStyle {
            wind_primary: [0.76, 0.82, 0.86],
            wind_secondary: [1.0, 0.62, 0.24],
            wind_sprite: "fx:spark",
            wind_turbulence: 0.95,
            wing_wake: false,
            burst_color: [1.0, 0.65, 0.26],
            burst_sprite: "fx:spark",
            flame_color: [1.0, 0.62, 0.22],
            smoke_color: [0.58, 0.62, 0.66],
            flame_sprite: "fx:spark",
            smoke_sprite: "fx:smoke",
            raging: true,
        },
        // 9: Chasseur de monstres — cendres argentées & flammes vert pâle
        9 => ClassFxStyle {
            wind_primary: [0.54, 0.82, 0.46],
            wind_secondary: [0.84, 0.90, 0.96],
            wind_sprite: "fx:shard",
            wind_turbulence: 0.9,
            wing_wake: false,
            burst_color: [0.82, 0.94, 0.76],
            burst_sprite: "fx:shard",
            flame_color: [0.58, 0.92, 0.48],
            smoke_color: [0.38, 0.44, 0.42],
            flame_sprite: "fx:flame",
            smoke_sprite: "fx:smoke",
            raging: false,
        },
        // 10: Lame du vent — cyclone blanc de plumes lumineuses & fumée légère
        10 => ClassFxStyle {
            wind_primary: [0.86, 0.98, 0.64],
            wind_secondary: [0.96, 1.0, 0.94],
            wind_sprite: "fx:feather",
            wind_turbulence: 1.15,
            wing_wake: false,
            burst_color: [0.92, 1.0, 0.78],
            burst_sprite: "fx:feather",
            flame_color: [0.92, 1.0, 0.82],
            smoke_color: [0.74, 0.84, 0.78],
            flame_sprite: "fx:feather",
            smoke_sprite: "fx:smoke",
            raging: false,
        },
        // 11: Soldat — vent minéral & étincelles d'acier / fumée de bataille
        11 => ClassFxStyle {
            wind_primary: [0.88, 0.82, 0.42],
            wind_secondary: [0.72, 0.74, 0.78],
            wind_sprite: "fx:spark",
            wind_turbulence: 0.75,
            wing_wake: false,
            burst_color: [1.0, 0.86, 0.44],
            burst_sprite: "fx:spark",
            flame_color: [0.96, 0.84, 0.44],
            smoke_color: [0.34, 0.34, 0.36],
            flame_sprite: "fx:spark",
            smoke_sprite: "fx:smoke",
            raging: false,
        },
        // 12: Champion — souffle de braises dorées & flammes nobles ambre/or
        12 => ClassFxStyle {
            wind_primary: [1.0, 0.68, 0.28],
            wind_secondary: [1.0, 0.88, 0.48],
            wind_sprite: "fx:flame",
            wind_turbulence: 0.65,
            wing_wake: false,
            burst_color: [1.0, 0.76, 0.32],
            burst_sprite: "fx:flame",
            flame_color: [1.0, 0.72, 0.26],
            smoke_color: [0.48, 0.28, 0.12],
            flame_sprite: "fx:flame",
            smoke_sprite: "fx:smoke",
            raging: false,
        },
        // 13: Berserker — vent brûlant de suie & explosion rouge volcanique + fumée noire
        13 => ClassFxStyle {
            wind_primary: [0.96, 0.24, 0.16],
            wind_secondary: [0.16, 0.08, 0.08],
            wind_sprite: "fx:flame",
            wind_turbulence: 1.35,
            wing_wake: false,
            burst_color: [1.0, 0.28, 0.12],
            burst_sprite: "fx:blood",
            flame_color: [1.0, 0.24, 0.12],
            smoke_color: [0.06, 0.04, 0.04],
            flame_sprite: "fx:flame",
            smoke_sprite: "fx:smoke",
            raging: true,
        },
        // 14: Paladin — grand courant d'air ailé blanc-or & feu nacré blanc/rose-or
        _ => ClassFxStyle {
            wind_primary: [1.0, 0.90, 0.94],
            wind_secondary: [1.0, 0.84, 0.56],
            wind_sprite: "fx:feather",
            wind_turbulence: 0.6,
            wing_wake: true,
            burst_color: [1.0, 0.92, 0.82],
            burst_sprite: "fx:spark",
            flame_color: [1.0, 0.92, 0.88],
            smoke_color: [0.92, 0.72, 0.78],
            flame_sprite: "fx:flame",
            smoke_sprite: "fx:wisp",
            raging: false,
        },
    }
}

/// Construit le sol de l'Arène de la Roue (sans halos, rayons de runes ni cylindres autour des socles).
pub(crate) fn push_arena_floor(opaque: &mut VoidMesh, ethereal: &mut VoidMesh, crystal_mesh: &mut VoidMesh, time: f32) {
    let c = ARENA_CENTER;

    // 1. Disque sombre d'obsidienne avec gradins & quille sous l'arène
    let segs = 32;
    let ring_step = TAU / segs as f32;
    let r_out = ARENA_RADIUS - 0.55;
    for i in 0..segs {
        let a0 = i as f32 * ring_step;
        let a1 = (i + 1) as f32 * ring_step;
        for (r_in, r_hi, col) in [(3.0_f32, 10.6_f32, [0.58, 0.50, 0.82, 1.0]), (10.6_f32, r_out, [0.66, 0.58, 0.90, 1.0])] {
            let q = [
                c + vec3(a0.sin() * r_in, -0.01, a0.cos() * r_in),
                c + vec3(a1.sin() * r_in, -0.01, a1.cos() * r_in),
                c + vec3(a1.sin() * r_hi, -0.01, a1.cos() * r_hi),
                c + vec3(a0.sin() * r_hi, -0.01, a0.cos() * r_hi),
            ];
            opaque.push_tile_quad(q, col, Tile::WheelFloor, 0.08);
        }
        let rq = [
            c + vec3(a0.sin() * 10.45, 0.002, a0.cos() * 10.45),
            c + vec3(a1.sin() * 10.45, 0.002, a1.cos() * 10.45),
            c + vec3(a1.sin() * 10.75, 0.002, a1.cos() * 10.75),
            c + vec3(a0.sin() * 10.75, 0.002, a0.cos() * 10.75),
        ];
        opaque.push_tile_quad(rq, [0.82, 0.72, 1.0, 1.0], Tile::Pedestal, 0.16);

        let r_rim = ARENA_RADIUS + 0.65;
        let bq = [
            c + vec3(a0.sin() * r_out, -0.01, a0.cos() * r_out),
            c + vec3(a1.sin() * r_out, -0.01, a1.cos() * r_out),
            c + vec3(a1.sin() * r_rim, 0.16, a1.cos() * r_rim),
            c + vec3(a0.sin() * r_rim, 0.16, a0.cos() * r_rim),
        ];
        opaque.push_tile_quad(bq, [0.76, 0.68, 0.96, 1.0], Tile::Pedestal, 0.12);

        let a_mid = (a0 + a1) * 0.5;
        let a_signed = a_mid.sin().atan2(a_mid.cos());
        let is_corridor = a_signed.abs() < GAP_HALF || (PI - a_signed.abs()) < GAP_HALF;
        if !is_corridor {
            let wall_p = c + vec3(a_mid.sin() * (ARENA_RADIUS + 0.3), 0.55, a_mid.cos() * (ARENA_RADIUS + 0.3));
            opaque.push_box(
                wall_p,
                vec3(1.85, 0.55, 0.35),
                Quat::from_rotation_y(-a_mid),
                [0.76, 0.70, 0.96, 1.0],
                Some(Tile::Pedestal),
                0.12,
            );
        }
    }
    opaque.push_box(
        c + vec3(0.0, -1.9, 0.0),
        vec3(10.0, 1.4, 10.0),
        Quat::from_rotation_y(PI / 8.0),
        [0.54, 0.48, 0.78, 1.0],
        Some(Tile::Obsidian),
        0.08,
    );
    opaque.push_box(
        c + vec3(0.0, -4.6, 0.0),
        vec3(4.5, 1.8, 4.5),
        Quat::from_rotation_y(PI / 4.0),
        [0.46, 0.40, 0.72, 1.0],
        Some(Tile::Obsidian),
        0.08,
    );

    // Avenues d'entrée (-Z) et de sortie (+Z) pavées en dalles carrées 2×2m avec rails latéraux fins
    for z_band in [(123.0_f32, 139.0_f32), (145.0_f32, 161.2_f32)] {
        let mut z = z_band.0;
        while z < z_band.1 {
            let z1 = (z + 2.0).min(z_band.1);
            for (x0, x1) in [(-2.6_f32, 0.0_f32), (0.0_f32, 2.6_f32)] {
                opaque.push_tile_quad(
                    [vec3(x0, 0.0, z), vec3(x1, 0.0, z), vec3(x1, 0.0, z1), vec3(x0, 0.0, z1)],
                    [0.64, 0.58, 0.90, 1.0],
                    Tile::WheelFloor,
                    0.12,
                );
            }
            for sx in [-2.6_f32, 2.48] {
                ethereal.push_untextured_quad(
                    [vec3(sx, 0.012, z), vec3(sx + 0.12, 0.012, z), vec3(sx + 0.12, 0.012, z1), vec3(sx, 0.012, z1)],
                    [0.58, 0.78, 1.0, 0.72],
                    1.15,
                );
            }
            z = z1;
        }
    }

    // 2. Jointures radiales & piédestaux de pierre (aucun anneau, halo ou rayon au sol)
    for (i, spec) in STATUE_RING.iter().enumerate() {
        let (a0, a1, a_center) = wedge_span(i);
        let rgb = spec.color.map(|v| (v as f32 / 255.0).powf(2.2));
        for edge_a in [a0, a1] {
            let p0 = c + vec3(edge_a.sin() * 3.1, 0.008, edge_a.cos() * 3.1);
            let p1 = c + vec3(edge_a.sin() * (ARENA_RADIUS - 0.6), 0.008, edge_a.cos() * (ARENA_RADIUS - 0.6));
            let perp = vec3(-edge_a.cos(), 0.0, edge_a.sin()) * 0.07;
            opaque.push_untextured_quad([p0 - perp, p0 + perp, p1 + perp, p1 - perp], [0.40, 0.32, 0.62, 1.0], 0.16);
        }

        let ped = pedestal_pos(i);
        let ped_rot = Quat::from_rotation_y(a_center + PI);
        opaque.push_box(ped + vec3(0.0, 0.22, 0.0), vec3(1.18, 0.22, 1.18), ped_rot, [0.82, 0.78, 0.96, 1.0], Some(Tile::Pedestal), 0.14);
        opaque.push_box(ped + vec3(0.0, 0.64, 0.0), vec3(0.88, 0.26, 0.88), ped_rot, [0.90, 0.86, 1.0, 1.0], Some(Tile::Pedestal), 0.16);
        opaque.push_box(ped + vec3(0.0, 0.89, 0.0), vec3(0.92, 0.035, 0.92), ped_rot, [rgb[0], rgb[1], rgb[2], 1.0], None, 0.22);
    }

    // 3. Moyeu central en relief + authentique Cristal du Néant (voidStonePlaced)
    opaque.push_box(
        c + vec3(0.0, -0.02, 0.0),
        vec3(3.1, 0.10, 3.1),
        Quat::from_rotation_y(PI / 4.0),
        [0.68, 0.64, 0.86, 1.0],
        Some(Tile::Obsidian),
        0.10,
    );
    opaque.push_box(c + vec3(0.0, 0.35, 0.0), vec3(0.72, 0.35, 0.72), Quat::IDENTITY, [0.72, 0.68, 0.88, 1.0], Some(Tile::Pedestal), 0.16);
    push_void_crystal(crystal_mesh, ethereal, c + vec3(0.0, 0.76, 0.0), 0.95, time);
}

fn silhouette_half_width(h_norm: f32) -> f32 {
    if h_norm < 0.35 {
        0.44
    } else if h_norm < 0.62 {
        0.58 + (h_norm - 0.35) * 0.55
    } else if h_norm < 0.78 {
        0.74
    } else {
        0.38 * (1.0 - (h_norm - 0.78) * 1.4).max(0.45)
    }
}

fn push_sprite_quad(mesh: &mut VoidMesh, center: Vec3, eye: Vec3, size: f32, rot_z: f32, color: [f32; 4], emissive: f32) {
    let to_eye = (eye - center).normalize_or(Vec3::Z);
    let mut right = Vec3::Y.cross(to_eye).normalize_or(Vec3::X);
    let mut up = to_eye.cross(right).normalize_or(Vec3::Y);
    if rot_z.abs() > 1e-3 {
        let (s, c) = rot_z.sin_cos();
        (right, up) = (right * c + up * s, up * c - right * s);
    }
    let rx = right * size;
    let uy = up * size;
    mesh.push_quad(
        [center - rx - uy, center + rx - uy, center + rx + uy, center - rx + uy],
        color,
        [[0.0, 1.0], [1.0, 1.0], [1.0, 0.0], [0.0, 0.0]],
        emissive,
    );
}

/// Effets uniques des 15 statues : vent directionnel joueur->statue dessinant le contour au survol,
/// puis explosion et flammes/fumées persistantes uniques à la sélection.
pub(crate) fn push_statue_class_fx(
    fx_meshes: &mut HashMap<&'static str, VoidMesh>,
    player_pos: Vec3,
    eye: Vec3,
    hovered_idx: Option<usize>,
    selected_class: Option<PlayerClass>,
    selection_elapsed: f32,
    time: f32,
) {
    let mut emit = |tex: &'static str, f: &mut dyn FnMut(&mut VoidMesh)| {
        let mesh = fx_meshes.entry(tex).or_default();
        f(mesh);
    };

    // 1. Survol uniquement : vent violent prenant naissance au bord exact de la statue et filant derrière
    if let Some(idx) = hovered_idx {
        let ped = pedestal_pos(idx);
        let style = fx_style_for_idx(idx);
        let to_statue = glam::vec2(ped.x - player_pos.x, ped.z - player_pos.z).normalize_or(glam::vec2(0.0, 1.0));
        let wind_fwd = vec3(to_statue.x, 0.0, to_statue.y);
        let wind_right = vec3(-wind_fwd.z, 0.0, wind_fwd.x);
        let base_y = 0.92_f32;
        let stat_h = 2.60_f32;

        // 18 filets aérodynamiques nés au bord latéral de la silhouette et filant dans son sillage (along >= 0)
        for i in 0..18 {
            let fi = i as f32;
            let h_norm = ((i / 2) as f32 + 0.5) / 9.0;
            let side = if i % 2 == 0 { -1.0_f32 } else { 1.0 };
            let r_contour = silhouette_half_width(h_norm);
            let col = if i % 3 == 0 { style.wind_secondary } else { style.wind_primary };
            let prog = (time * 2.6 + fi * 0.29) % 1.0;

            let segs = 9_usize;
            for s in 0..segs {
                let t0 = s as f32 / segs as f32;
                let t1 = (s + 1) as f32 / segs as f32;
                let pt = |t: f32| -> (Vec3, f32) {
                    let along = t * 2.35;
                    let spread = r_contour * 0.98 + t * (0.26 + 0.18 * style.wind_turbulence);
                    let flutter = (t * 6.5 - time * 11.5 + fi * 1.3).sin() * 0.08 * style.wind_turbulence * t;
                    let y = base_y + h_norm * stat_h + flutter * 0.45 + t * 0.12;
                    let pos = ped + vec3(0.0, y, 0.0) + wind_fwd * along + wind_right * (side * spread + flutter);
                    let travel = 1.0 - (((t - prog).abs()).min(1.0 - (t - prog).abs()) * 2.5).clamp(0.0, 1.0);
                    let w = 0.044 * (1.0 - t * 0.65) + 0.022 * travel;
                    (pos, w)
                };
                let (p0, w0) = pt(t0);
                let (p1, w1) = pt(t1);
                let a = (t0 * 8.0).min(1.0) * (1.0 - t0).powf(1.25) * 0.90;
                let n_off = vec3(0.0, w0, 0.0);
                let n_off1 = vec3(0.0, w1, 0.0);
                emit("white", &mut |m| {
                    m.push_untextured_quad([p0 - n_off, p0 + n_off, p1 + n_off1, p1 - n_off1], [col[0], col[1], col[2], a], 1.25);
                });
            }
        }

        // 4 filets naissant au sommet du crâne et des épaules, soulignant le bord supérieur
        for (c_idx, x_off) in [-0.32_f32, -0.11, 0.11, 0.32].into_iter().enumerate() {
            let fc = c_idx as f32;
            let y0 = base_y + stat_h * (0.98 - x_off.abs() * 0.35);
            let col = if c_idx % 2 == 0 { style.wind_primary } else { style.wind_secondary };
            let segs = 7_usize;
            for s in 0..segs {
                let t0 = s as f32 / segs as f32;
                let t1 = (s + 1) as f32 / segs as f32;
                let pt = |t: f32| -> (Vec3, f32) {
                    let along = t * 1.95;
                    let flutter = (t * 6.0 - time * 11.0 + fc * 1.7).sin() * 0.07 * style.wind_turbulence * t;
                    let pos = ped
                        + vec3(0.0, y0 + t * 0.24 + flutter * 0.5, 0.0)
                        + wind_fwd * along
                        + wind_right * (x_off * (1.0 + t * 0.55) + flutter);
                    let w = 0.036 * (1.0 - t * 0.6);
                    (pos, w)
                };
                let (p0, w0) = pt(t0);
                let (p1, w1) = pt(t1);
                let a = (t0 * 8.0).min(1.0) * (1.0 - t0).powf(1.25) * 0.85;
                let n0 = vec3(0.0, w0, 0.0);
                let n1 = vec3(0.0, w1, 0.0);
                emit("white", &mut |m| {
                    m.push_untextured_quad([p0 - n0, p0 + n0, p1 + n1, p1 - n1], [col[0], col[1], col[2], a], 1.25);
                });
            }
        }

        // 28 particules rapides arrachées au contour exact de la statue (aucune devant)
        for p_i in 0..28 {
            let fp = p_i as f32;
            let phase = (time * 2.25 + fp * 0.17) % 1.0;
            let h_norm = ((p_i * 7) % 19) as f32 / 19.0;
            let side = if p_i % 2 == 0 { -1.0_f32 } else { 1.0 };
            let r_c = silhouette_half_width(h_norm);
            let along = phase * 2.25;
            let flutter = (phase * 7.0 + fp).sin() * 0.06 * style.wind_turbulence * phase;
            let pos = ped
                + vec3(0.0, base_y + h_norm * stat_h + flutter, 0.0)
                + wind_fwd * along
                + wind_right * (side * (r_c * 0.98 + phase * (0.34 + 0.16 * style.wind_turbulence)));
            let alpha = (phase * 7.0).min(1.0) * (1.0 - phase).powf(1.1);
            let c = if p_i % 2 == 0 { style.wind_primary } else { style.wind_secondary };
            let sz = 0.17 + 0.09 * (1.0 - phase);
            emit(style.wind_sprite, &mut |m| {
                push_sprite_quad(m, pos, eye, sz, time * 2.0 + fp, [c[0], c[1], c[2], alpha * 0.94], 1.25);
            });
        }

        // Sillage ailé spécial du Paladin derrière ses épaules
        if style.wing_wake {
            for side in [-1.0_f32, 1.0] {
                for f in 0..8 {
                    let ff = f as f32;
                    let phase = (time * 1.9 + ff * 0.125) % 1.0;
                    let pos = ped
                        + vec3(0.0, base_y + 1.85 + ff * 0.10, 0.0)
                        + wind_fwd * (0.20 + phase * 2.15)
                        + wind_right * (side * (0.62 + phase * 1.15));
                    let a = (1.0 - phase) * 0.90;
                    emit("fx:feather", &mut |m| {
                        push_sprite_quad(m, pos, eye, 0.25, side * 0.5 + time, [1.0, 0.92, 0.82, a], 1.15);
                    });
                }
            }
        }
    }

    // 2. Sélection : explosion franche au choix + flammes et fumées persistantes propres à la classe
    if let Some(cls) = selected_class
        && let Some(idx) = STATUE_RING.iter().position(|s| s.class == cls)
    {
        let ped = pedestal_pos(idx);
        let style = fx_style_for_idx(idx);
        let origin = ped + vec3(0.0, 2.05, 0.0);

        // Explosion initiale (0.0 .. 0.85 s)
        if (0.0..0.85).contains(&selection_elapsed) {
            let p = (selection_elapsed / 0.85).clamp(0.0, 1.0);
            let ease = 1.0 - (1.0 - p).powi(3);
            let fade = (1.0 - p).powf(1.35);
            for b in 0..40 {
                let fb = b as f32;
                let theta = fb * 2.39996;
                let elev = ((b % 9) as f32 / 8.0 - 0.35) * 1.3;
                let dir = vec3(theta.cos(), elev, theta.sin()).normalize();
                let dist = (0.40 + (b % 5) as f32 * 0.48) * ease * 3.3;
                let pos = origin + dir * dist + vec3(0.0, -0.55 * p * p, 0.0);
                let sz = (0.26 + (b % 3) as f32 * 0.11) * (1.0 - 0.35 * p);
                let spr = if b % 3 == 0 {
                    "fx:smoke"
                } else if b % 2 == 0 {
                    style.burst_sprite
                } else {
                    "fx:spark"
                };
                let col = if spr == "fx:smoke" { style.smoke_color } else { style.burst_color };
                emit(spr, &mut |m| {
                    push_sprite_quad(
                        m,
                        pos,
                        eye,
                        sz,
                        fb + time * 4.0,
                        [col[0], col[1], col[2], fade * 0.96],
                        if spr == "fx:smoke" { 0.12 } else { 1.95 },
                    );
                });
            }
        }

        // Flammes, braises & panaches de fumée continus qui s'échappent de la statue choisie
        for k in 0..32 {
            let fk = k as f32;
            let spd = if style.raging { 0.88 } else { 0.56 };
            let phase = (time * spd + fk / 32.0) % 1.0;
            let ang = fk * 2.39996 + time * if style.raging { 1.4 } else { 0.7 };
            let is_smoke = k % 2 == 0;
            let spawn_r = 0.30 + ((k * 3) % 5) as f32 * 0.12;
            let sway = if style.raging { (time * 7.0 + fk).sin() * 0.25 * phase } else { (time * 2.6 + fk).sin() * 0.15 * phase };
            let pos = ped
                + vec3(
                    ang.cos() * (spawn_r + phase * 0.42) + sway,
                    1.05 + ((k % 6) as f32 * 0.28) + phase * (if is_smoke { 2.85 } else { 2.05 }),
                    ang.sin() * (spawn_r + phase * 0.42),
                );
            let alpha = (phase * 5.0).min(1.0) * (1.0 - phase).powf(0.85);
            if is_smoke {
                let sz = 0.30 + 0.38 * phase;
                let sc = style.smoke_color;
                emit(style.smoke_sprite, &mut |m| {
                    push_sprite_quad(m, pos, eye, sz, time * 0.6 + fk, [sc[0], sc[1], sc[2], alpha * 0.92], 0.06);
                });
            } else {
                let sz = 0.26 + 0.18 * (1.0 - phase);
                let fc = style.flame_color;
                emit(style.flame_sprite, &mut |m| {
                    push_sprite_quad(m, pos, eye, sz, -time * 1.4 + fk, [fc[0], fc[1], fc[2], alpha * 0.96], 1.65);
                });
            }
        }
    }
}

pub(crate) fn draw_arena_banner(ctx: &egui::Context, focused_idx: Option<usize>, selected_class: Option<PlayerClass>, near_statue: bool) {
    let class_to_show = focused_idx.map(|i| STATUE_RING[i].class).or(selected_class);
    let Some(cls) = class_to_show else { return };
    let Some(sheet) = hero::class_sheet(cls) else { return };
    let is_chosen = selected_class == Some(cls);
    let family_label = Family::ALL.iter().find(|(f, _, _)| *f == sheet.family).map(|(_, l, _)| *l).unwrap_or("");
    let c_rgb = STATUE_RING.iter().find(|s| s.class == cls).map(|s| s.color).unwrap_or([212, 175, 55]);
    let accent = egui::Color32::from_rgb(c_rgb[0], c_rgb[1], c_rgb[2]);

    let screen = ctx.content_rect();
    let w = 520.0_f32.min(screen.width() - 32.0);
    let pos = egui::pos2((screen.width() - w) * 0.5, screen.bottom() - 154.0);

    egui::Area::new(egui::Id::unique("void_arena_class_banner")).fixed_pos(pos).order(egui::Order::Foreground).show(ctx, |ui| {
        let frame = egui::Frame::NONE
            .fill(PANEL)
            .stroke(egui::Stroke::new(1.5, if is_chosen { GOLD } else { EDGE }))
            .corner_radius(6.0)
            .inner_margin(egui::Margin::symmetric(16, 12));
        frame.show(ui, |ui| {
            ui.set_width(w - 32.0);
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(family_label.to_uppercase()).size(11.0).strong().color(accent));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let status = if is_chosen {
                        "Voie choisie — Rejoignez la Brèche au nord (+Z)"
                    } else if near_statue {
                        "[E] ou Clic : Choisir cette voie"
                    } else {
                        "Approchez la statue pour la choisir"
                    };
                    ui.label(egui::RichText::new(status).size(11.5).strong().color(if is_chosen { GOLD_BRIGHT } else { INK_DIM }));
                });
            });
            ui.label(egui::RichText::new(sheet.name).size(20.0).strong().color(INK));
            ui.label(egui::RichText::new(format!("« {} »", sheet.role)).size(12.5).italics().color(INK_SOFT));
            ui.label(egui::RichText::new(sheet.armament).size(11.5).color(INK_DIM));
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                draw_stat_pill(ui, "Mêlée", sheet.melee, egui::Color32::from_rgb(224, 156, 79));
                draw_stat_pill(ui, "Distance", sheet.ranged, egui::Color32::from_rgb(93, 224, 216));
                draw_stat_pill(ui, "Magie", sheet.magic, egui::Color32::from_rgb(156, 124, 240));
            });
        });
    });
}

fn draw_stat_pill(ui: &mut egui::Ui, label: &str, value: u32, color: egui::Color32) {
    ui.label(egui::RichText::new(format!("{label} {value}%")).size(11.5).strong().color(color));
    ui.add_space(10.0);
}

#[cfg(test)]
mod tests {
    use super::*;
    use herocraft_common::hero::CLASSES;

    #[test]
    fn arena_covers_all_15_classes_and_valid_grafts() {
        assert_eq!(STATUE_RING.len(), CLASSES.len());
        for c in &CLASSES {
            assert!(STATUE_RING.iter().any(|s| s.class == c.class), "Manque statue pour {:?}", c.class);
        }
        // Dégagement large devant le sud (-Z = PI) et le nord (+Z = 0)
        for i in 0..15 {
            let a = wedge_angle(i);
            assert!(a.abs() >= GAP_HALF, "Statue {i} encombre l'allée nord");
            assert!((PI - a.abs()) >= GAP_HALF, "Statue {i} encombre l'allée sud");
        }
        let sorc = STATUE_RING.iter().find(|s| s.class == PlayerClass::Sorcerer).unwrap();
        assert_eq!(sorc.grafts, ["runicGauntlets"]);
        let druid = STATUE_RING.iter().find(|s| s.class == PlayerClass::Druid).unwrap();
        assert!(druid.grafts.contains(&"wolfPaw"));
        assert!(druid.grafts.contains(&"elkLegs"));
        assert!(druid.grafts.contains(&"bearHide"));
        assert!(druid.grafts.contains(&"druidTotemBelt"));
    }

    #[test]
    fn all_statue_graft_models_load_with_valid_bones() {
        for spec in &STATUE_RING {
            for &gid in spec.grafts {
                let g = graft(gid).unwrap_or_else(|| panic!("Greffe manquante pour {:?} : {gid}", spec.class));
                assert!(!g.model.vertices.is_empty(), "{gid}");
                for v in &g.model.vertices {
                    let b = g.model.joint_name(v.joints[0]).and_then(Bone::from_name);
                    assert!(b.is_some(), "{gid} référence un os inconnu");
                }
            }
        }
        let dir = herocraft_common::paths::asset_dir("assets/skills/models")
            .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/skills/models"));
        assert!(SkinnedModel::load(&dir.join("ballisticTurret.gltf")).is_ok());
    }
}
