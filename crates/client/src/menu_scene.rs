//! Scène 3D préconstruite des menus (diorama du campement au pôle Nord de la planète) :
//! maillée une seule fois puis réutilisée sur chaque écran du menu avec les vrais shaders du jeu
//! (`shader.wgsl`, ciel, nuages 3D, ombres, créatures, particules HDR et tonemapping).

use glam::{Vec3, vec3};
use herocraft_common::hero::{Appearance, Legend};
use herocraft_common::{BlockId, ItemId, PlayerClass, blocks, tangent_frame};
use herocraft_meshing::diorama_mesh::VoxelDiorama;
use herocraft_world::BlockGeometry;

use crate::camera::CinematicView;
use crate::creatures::CreatureFrame;
use crate::effects::{EffectQuad, KIND_SPRITE};
use crate::equipment_models::{Outfit, Shown, push_outfit};
use crate::hero_model::{Bone, FigureCache, FigurePose, HERO_TEXTURE, push_figure_skinned, push_hero_posed, world_placement};
use crate::renderer::State;
use crate::saves::SoloWorldInfo;
use crate::ui::{MenuPage, OptionsTab};
use crate::void_stones::{StoneSite, push_site_quads};

/// Dimensions du diorama (en blocs) et niveau du sol de la clairière
const DIO_SX: usize = 48;
const DIO_SY: usize = 26;
const DIO_SZ: usize = 48;
const GROUND_Y: i32 = 4;

/// Temps du ciel au pôle Nord : nuit de pleine lune face à `+X` (523,6 s) ou fin d'après-midi dorée
const NIGHT_FULL_MOON_TIME: f32 = 523.6;
const GOLDEN_HOUR_TIME: f32 = 915.0;

/// Indices des textures de particules dans `crate::effects::TEXTURES`
const TEX_SOFT: f32 = 0.0;
const TEX_SPARK: f32 = 1.0;
const TEX_FLAME: f32 = 2.0;
const TEX_SMOKE: f32 = 3.0;
const TEX_WISP: f32 = 16.0;

#[derive(Clone, Copy)]
struct CameraPreset {
    eye_local: Vec3,
    target_local: Vec3,
    fov_deg: f32,
    sky_time: f32,
    parallax: f32,
}

#[derive(Clone)]
struct DioramaAnchors {
    base_radius: f32,
    block: f32,
    campfire: Vec3,
    tent_lantern: Vec3,
    glowbells: Vec3,
    hero_seat: Vec3,
    hero_yaw: f32,
    companion_fires: [Vec3; 2],
    void_stone: StoneSite,
}

#[derive(Clone)]
struct CachedHero {
    seed: Option<u64>,
    appearance: Appearance,
    worn: Vec<ItemId>,
    held: Option<ItemId>,
}

/// État de la scène préconstruite des menus, réutilisé entre `Accueil`, `Solo`, `Multijoueur` et `Options`
pub(crate) struct MenuScene {
    clock: f32,
    anchors: Option<DioramaAnchors>,
    cached_hero: Option<CachedHero>,
    smooth_eye: Option<Vec3>,
    smooth_target: Option<Vec3>,
    smooth_fov: Option<f32>,
    smooth_sky_time: f32,
}

impl Default for MenuScene {
    fn default() -> Self {
        Self {
            clock: 0.0,
            anchors: None,
            cached_hero: None,
            smooth_eye: None,
            smooth_target: None,
            smooth_fov: None,
            smooth_sky_time: NIGHT_FULL_MOON_TIME,
        }
    }
}

impl MenuScene {
    /// Construit le maillage du diorama une seule fois et l'envoie au GPU
    pub(crate) fn ensure_uploaded(&mut self, state: &mut State, base_radius: f32) {
        if state.has_menu_diorama() && self.anchors.as_ref().is_some_and(|a| (a.base_radius - base_radius).abs() < 1e-3) {
            return;
        }
        let (mesh, anchors) = build_diorama(base_radius);
        log::info!("Diorama des menus construit une fois : {} sommets, {} triangles.", mesh.vertices.len(), mesh.indices.len() / 3);
        state.set_menu_diorama(&mesh);
        self.anchors = Some(anchors);
        self.smooth_eye = None;
        self.smooth_target = None;
        self.smooth_fov = None;
    }

    /// Force le rechargement du héros assis lors du retour au menu ou d'une suppression de monde
    pub(crate) fn invalidate_hero_cache(&mut self) {
        self.cached_hero = None;
    }

    /// Met à jour l'horloge, la caméra lissée, les lumières dynamiques et l'heure du ciel
    pub(crate) fn update(
        &mut self,
        dt: f32,
        page: MenuPage,
        tab: OptionsTab,
        cursor_norm: [f32; 2],
    ) -> Option<(CinematicView, Vec3, f32, [[f32; 4]; 8])> {
        let anchors = self.anchors.as_ref()?;
        self.clock += dt.clamp(0.0, 0.1);

        let preset = preset_for(page, tab);
        let desired_eye_base = local_to_world(preset.eye_local, anchors.base_radius, anchors.block);
        let desired_target = local_to_world(preset.target_local, anchors.base_radius, anchors.block);

        // Parallaxe douce de la souris et légère respiration de la caméra
        let (px, py) = (cursor_norm[0].clamp(-1.0, 1.0), cursor_norm[1].clamp(-1.0, 1.0));
        let forward = (desired_target - desired_eye_base).normalize_or(Vec3::X);
        let up = desired_eye_base.normalize_or(Vec3::Y);
        let right = forward.cross(up).normalize_or(Vec3::Z);
        let breath = (self.clock * 0.65).sin() * 0.04 + (self.clock * 1.1).cos() * 0.025;
        let desired_eye = desired_eye_base
            + right * (px * preset.parallax * anchors.block)
            + up * ((-py * 0.55 * preset.parallax + breath) * anchors.block);

        let alpha = 1.0 - (-dt.clamp(0.0, 0.25) * 5.5).exp();
        let eye = match self.smooth_eye {
            Some(prev) => prev.lerp(desired_eye, alpha),
            None => desired_eye,
        };
        let target = match self.smooth_target {
            Some(prev) => prev.lerp(desired_target, alpha),
            None => desired_target,
        };
        let fov_deg = match self.smooth_fov {
            Some(prev) => prev + (preset.fov_deg - prev) * alpha,
            None => preset.fov_deg,
        };

        // Transition douce entre la nuit lunaire et l'heure dorée sur les onglets graphiques
        let sky_diff = (preset.sky_time - self.smooth_sky_time + 600.0).rem_euclid(1200.0) - 600.0;
        self.smooth_sky_time = (self.smooth_sky_time + sky_diff * (alpha * 1.35).min(1.0)).rem_euclid(1200.0);

        self.smooth_eye = Some(eye);
        self.smooth_target = Some(target);
        self.smooth_fov = Some(fov_deg);

        let view = CinematicView { eye, target, up: Vec3::Y, fov: fov_deg.to_radians() };
        let lights = self.dynamic_lights(anchors);
        Some((view, anchors.hero_seat, self.smooth_sky_time, lights))
    }

    fn dynamic_lights(&self, anchors: &DioramaAnchors) -> [[f32; 4]; 8] {
        let t = self.clock;
        let flicker = 0.88 + 0.09 * (t * 7.3).sin() + 0.06 * (t * 13.7 + 1.1).sin();
        let ember_shift = Vec3::new((t * 5.1).sin() * 0.06, (t * 6.4).cos() * 0.05, (t * 4.3).cos() * 0.06) * anchors.block;
        let b = anchors.block;

        let mut lights = [[0.0; 4]; 8];
        // 0 : Feu de camp principal (chaud, vacillant)
        let fire_pos = anchors.campfire + Vec3::Y * (0.85 * b) + ember_shift;
        lights[0] = [fire_pos.x, fire_pos.y, fire_pos.z, 11.5 * b];
        lights[1] = [1.45 * flicker, 0.74 * flicker, 0.28 * flicker, 0.0];

        // 1 : Lanterne de tente / feux secondaires
        let lant = anchors.tent_lantern + Vec3::Y * (0.4 * b);
        lights[2] = [lant.x, lant.y, lant.z, 6.5 * b];
        lights[3] = [0.82, 0.56, 0.24, 0.0];

        // 2 : Lueur cyan des clochettes lumineuses en bas à droite
        let glow = anchors.glowbells + Vec3::Y * (0.5 * b);
        let glow_pulse = 0.85 + 0.15 * (t * 2.1).sin();
        lights[4] = [glow.x, glow.y, glow.z, 5.2 * b];
        lights[5] = [0.16 * glow_pulse, 0.62 * glow_pulse, 0.85 * glow_pulse, 0.0];

        // 3 : Lueur violette de la Pierre du Néant (écran Solo)
        let void_pos = anchors.void_stone.center + Vec3::Y * (0.4 * b);
        let void_pulse = 0.88 + 0.12 * (t * 2.7).cos();
        lights[6] = [void_pos.x, void_pos.y, void_pos.z, 6.8 * b];
        lights[7] = [0.58 * void_pulse, 0.28 * void_pulse, 1.05 * void_pulse, 0.0];
        lights
    }

    /// Dessine le héros de la dernière partie solo assis sur sa bûche devant le feu de camp
    pub(crate) fn push_hero(&mut self, state: &mut State, hero_figure: &mut FigureCache, worlds: &[SoloWorldInfo]) -> CreatureFrame {
        let mut frame = CreatureFrame::default();
        let Some((hero_seat, hero_yaw, block)) = self.anchors.as_ref().map(|a| (a.hero_seat, a.hero_yaw, a.block)) else {
            return frame;
        };
        let hero = self.hero_for_worlds(worlds).clone();
        state.set_hero_sheet(&hero.appearance);

        let outfit = Outfit::new(hero.worn.iter().copied(), hero.held);
        let cover = outfit.cover();
        let figure = hero_figure.get_covered(&hero.appearance, cover);
        let mut pose = seated_pose(figure, self.clock);
        pose.glow = 0.0;

        let key = cover.key(&hero.appearance);
        if let Some(handle) = state.villager_gpu_mesh(&key, figure) {
            push_figure_skinned(&mut frame, &hero.appearance, figure, &handle, hero_seat, hero_yaw, &pose, HERO_TEXTURE, block);
        } else {
            push_hero_posed(&mut frame, &hero.appearance, figure, hero_seat, hero_yaw, &pose, block);
        }
        let place = world_placement(&hero.appearance, figure, hero_seat, hero_yaw, &pose, block);
        push_outfit(&mut frame, &hero.appearance, figure, &pose, &outfit, Shown::All, &place);
        frame
    }

    fn hero_for_worlds(&mut self, worlds: &[SoloWorldInfo]) -> &CachedHero {
        let seed = worlds.first().map(|w| w.seed);
        let stale = self.cached_hero.as_ref().is_none_or(|c| c.seed != seed);
        if stale {
            let loaded = seed.map(load_hero_from_save).unwrap_or_else(|| CachedHero {
                seed: None,
                appearance: default_campfire_hero(),
                worn: Vec::new(),
                held: None,
            });
            self.cached_hero = Some(loaded);
        }
        self.cached_hero.as_ref().unwrap()
    }

    /// Ajoute les flammes HDR, braises, fumée, lucioles et la fenêtre du Néant de la scène
    pub(crate) fn push_effects(&self, eye: Vec3, out: &mut Vec<EffectQuad>) {
        out.clear();
        let Some(anchors) = self.anchors.as_ref() else {
            return;
        };
        let t = self.clock;
        let b = anchors.block;

        push_campfire_fx(anchors.campfire, b, t, eye, 1.0, out);
        for (idx, &pos) in anchors.companion_fires.iter().enumerate() {
            push_campfire_fx(pos, b, t + idx as f32 * 1.9, eye, 0.72, out);
        }
        push_fireflies(anchors.campfire, b, t, eye, out);
        push_site_quads(&anchors.void_stone, 1, t, eye, b, out);
    }
}

fn preset_for(page: MenuPage, tab: OptionsTab) -> CameraPreset {
    match page {
        MenuPage::Main => CameraPreset {
            eye_local: vec3(12.2, 7.45, 24.8),
            target_local: vec3(27.5, 7.65, 24.2),
            fov_deg: 52.0,
            sky_time: NIGHT_FULL_MOON_TIME,
            parallax: 0.32,
        },
        MenuPage::Singleplayer => CameraPreset {
            eye_local: vec3(17.8, 8.2, 18.2),
            target_local: vec3(25.2, 7.6, 15.2),
            fov_deg: 48.0,
            sky_time: NIGHT_FULL_MOON_TIME,
            parallax: 0.20,
        },
        MenuPage::Multiplayer => CameraPreset {
            eye_local: vec3(10.6, 11.1, 24.5),
            target_local: vec3(28.5, 6.4, 24.0),
            fov_deg: 56.0,
            sky_time: NIGHT_FULL_MOON_TIME,
            parallax: 0.24,
        },
        MenuPage::Options => {
            let show_day = matches!(
                tab,
                OptionsTab::Display
                    | OptionsTab::Lighting
                    | OptionsTab::Clouds
                    | OptionsTab::Hdr
                    | OptionsTab::Shadows
                    | OptionsTab::Atmosphere
            );
            CameraPreset {
                eye_local: vec3(11.6, 9.6, 21.4),
                target_local: vec3(27.5, 11.0, 26.8),
                fov_deg: 58.0,
                sky_time: if show_day { GOLDEN_HOUR_TIME } else { NIGHT_FULL_MOON_TIME },
                parallax: 0.14,
            }
        }
        MenuPage::Controls => CameraPreset {
            eye_local: vec3(12.6, 8.1, 23.8),
            target_local: vec3(26.5, 8.0, 23.8),
            fov_deg: 52.0,
            sky_time: NIGHT_FULL_MOON_TIME,
            parallax: 0.12,
        },
    }
}

fn local_to_world(local: Vec3, base_radius: f32, block: f32) -> Vec3 {
    let sea_radius = base_radius + herocraft_world::generator::SEA_LEVEL_BLOCKS as f32 * block;
    Vec3::new(
        (local.x - DIO_SX as f32 * 0.5) * block,
        sea_radius + (local.y - GROUND_Y as f32) * block,
        (local.z - DIO_SZ as f32 * 0.5) * block,
    )
}

fn default_campfire_hero() -> Appearance {
    let mut cfg = Appearance::default();
    if cfg.nom.trim().is_empty() {
        cfg.nom = "Aldric".into();
    }
    cfg
}

fn load_hero_from_save(seed: u64) -> CachedHero {
    let legend = crate::load_legend(&crate::legend_file(seed, false))
        .unwrap_or_else(|| Legend { appearance: default_campfire_hero(), class: PlayerClass::Adventurer });
    let inv = crate::inventory::Inventory::load_or_default(crate::inventory_file(seed, false));
    CachedHero { seed: Some(seed), appearance: legend.appearance, worn: inv.worn(), held: inv.selected_item() }
}

/// Posture assise naturelle sur la bûche : hanches abaissées au niveau du tronc, genoux pliés vers
/// le feu et léger balancement de respiration
fn seated_pose(figure: &crate::hero_model::Figure, time: f32) -> FigurePose {
    let mut pose = FigurePose::default();
    let hips = figure.pivot(Bone::RightLeg).y;
    pose.bone_mut(Bone::Body).translation.y -= hips * 0.94;

    let breathe = (time * 1.45).sin() * 1.4;
    pose.bone_mut(Bone::Torso).rotation = Bone::Torso.rotation_from_degrees([8.0 + breathe, 0.0, 0.0]);
    pose.bone_mut(Bone::Head).rotation = Bone::Head.rotation_from_degrees([4.5 - breathe * 0.4, (time * 0.42).sin() * 4.0, 0.0]);

    for (leg, shin) in [(Bone::RightLeg, Bone::RightShin), (Bone::LeftLeg, Bone::LeftShin)] {
        pose.bone_mut(leg).rotation = leg.rotation_from_degrees([82.0, 0.0, 3.0]);
        pose.bone_mut(shin).rotation = shin.rotation_from_degrees([82.0, 0.0, 0.0]);
    }
    pose.bone_mut(Bone::RightArm).rotation = Bone::RightArm.rotation_from_degrees([34.0 + breathe * 0.5, 0.0, 5.0]);
    pose.bone_mut(Bone::LeftArm).rotation = Bone::LeftArm.rotation_from_degrees([30.0 + breathe * 0.5, 0.0, 5.0]);
    pose.bone_mut(Bone::RightForearm).rotation = Bone::RightForearm.rotation_from_degrees([32.0, 0.0, 0.0]);
    pose.bone_mut(Bone::LeftForearm).rotation = Bone::LeftForearm.rotation_from_degrees([26.0, 0.0, 0.0]);
    pose
}

#[derive(Clone, Copy)]
struct MenuBlocks {
    pine_log: BlockId,
    oak_log: BlockId,
    dark_leaf: BlockId,
    green_leaf: BlockId,
    plank: BlockId,
    plank_stairs: BlockId,
    wood_panel: BlockId,
    cobble_slab: BlockId,
    cobble: BlockId,
    hard_stone_cut: BlockId,
    basalt: BlockId,
    lantern: BlockId,
    void_rock: BlockId,
    void_stone: BlockId,
    tall_grass: [BlockId; 3],
    red_shroom: BlockId,
    brown_shroom: BlockId,
    glowbell: BlockId,
    glowbell_bloom: BlockId,
    red_flower: BlockId,
}

impl MenuBlocks {
    fn resolve() -> Self {
        let reg = blocks();
        let find = |id: &str, fallback: BlockId| reg.find(id).unwrap_or(fallback);
        Self {
            pine_log: find("pineTrunk", BlockId::WOOD),
            oak_log: find("oakTrunk", BlockId::WOOD),
            dark_leaf: find("darkLeaf", BlockId::LEAVES),
            green_leaf: find("greenLeaf", BlockId::LEAVES),
            plank: find("plank", BlockId::WOOD),
            plank_stairs: find("plankStairs", BlockId::WOOD),
            wood_panel: find("woodPanel", BlockId::WOOD),
            cobble_slab: find("cobbleStoneSlab", BlockId::STONE),
            cobble: find("cobbleStone", BlockId::STONE),
            hard_stone_cut: find("hardStoneCut", BlockId::STONE),
            basalt: find("basalt", BlockId::STONE),
            lantern: find("lanterne", BlockId::GOLD_ORE),
            void_rock: find("voidRock", BlockId::OBSIDIAN),
            void_stone: find("voidStonePlaced", BlockId::CRYSTAL),
            tall_grass: [find("tallGrass1", BlockId::AIR), find("tallGrass2", BlockId::AIR), find("tallGrass3", BlockId::AIR)],
            red_shroom: find("redShroom", BlockId::AIR),
            brown_shroom: find("brownShroom", BlockId::AIR),
            glowbell: find("glowbell", BlockId::AIR),
            glowbell_bloom: find("glowbellBloom", BlockId::AIR),
            red_flower: find("redFlower", BlockId::AIR),
        }
    }
}

fn hash2(x: i32, z: i32) -> u32 {
    let mut h = (x as u32).wrapping_mul(374_761_393) ^ (z as u32).wrapping_mul(668_265_263);
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    h ^ (h >> 16)
}

fn build_diorama(base_radius: f32) -> (crate::planet_mesh::PlanetMesh, DioramaAnchors) {
    let b = BlockGeometry::new(base_radius as f64).block_height as f32;
    let blk = MenuBlocks::resolve();
    let mut dio = VoxelDiorama::new(DIO_SX, DIO_SY, DIO_SZ);

    // 1. Sol boisé sombre et léger talus en périphérie pour cacher l'horizon du diorama
    for z in 0..DIO_SZ as i32 {
        for x in 0..DIO_SX as i32 {
            let h = hash2(x, z);
            let edge_dx = (x - 24).abs() as f32 / 22.0;
            let edge_dz = (z - 24).abs() as f32 / 22.0;
            let rim = edge_dx.hypot(edge_dz);
            let hill = if rim > 0.88 && x > 14 { 1 } else { 0 };
            let top_y = GROUND_Y + hill;
            for y in 0..top_y - 1 {
                dio.set(x, y, z, BlockId::STONE);
            }
            dio.set(x, top_y - 1, z, BlockId::DIRT);
            dio.set(x, top_y, z, BlockId::GRASS);

            let tone = 0.86 + ((h & 31) as f32 / 31.0) * 0.24;
            let moss = if (x - 21).pow(2) + (z - 21).pow(2) <= 22 { 1.08 } else { 0.96 };
            dio.set_ground_tint(x, z, [0.16 * tone * moss, 0.29 * tone * moss, 0.14 * tone, 1.0]);
        }
    }

    // 2. Feu de camp principal (centre-gauche devant la caméra)
    let (fx, fz) = (21, 21);
    for (dx, dz) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
        dio.set(fx + dx, GROUND_Y + 1, fz + dz, blk.cobble_slab);
    }
    for (dx, dz) in [(-1, -1), (1, -1), (-1, 1), (1, 1)] {
        if hash2(fx + dx, fz + dz).is_multiple_of(3) {
            dio.set(fx + dx, GROUND_Y + 1, fz + dz, blk.cobble_slab);
        }
    }
    dio.set(fx, GROUND_Y, fz, blk.cobble);
    dio.set(fx, GROUND_Y + 1, fz, blk.oak_log);
    dio.add_light(fx, GROUND_Y + 2, fz, 15);
    let campfire = dio.local_to_world(vec3(fx as f32 + 0.5, (GROUND_Y + 1) as f32 + 0.65, fz as f32 + 0.5), base_radius, GROUND_Y, b);

    // 3. Bûche pour le héros assis (à gauche du feu)
    for lx in 18..=20 {
        dio.set(lx, GROUND_Y + 1, 18, blk.oak_log);
    }
    let seat_local = vec3(19.5, (GROUND_Y + 2) as f32 + 0.05, 18.5);
    let hero_seat = dio.local_to_world(seat_local, base_radius, GROUND_Y, b);
    let to_fire = vec3(campfire.x - hero_seat.x, 0.0, campfire.z - hero_seat.z).normalize_or(Vec3::Z);
    let (east, north) = tangent_frame(hero_seat.normalize_or(Vec3::Y));
    let hero_yaw = to_fire.dot(east).atan2(to_fire.dot(north));

    // 4. Campement à l'extrême gauche : tente en bois, caisse de provisions, lanterne
    dio.fill_box(19, GROUND_Y + 1, 12, 23, GROUND_Y + 1, 15, blk.plank);
    for tx in 19..=23 {
        dio.set(tx, GROUND_Y + 2, 12, blk.plank_stairs);
        dio.set(tx, GROUND_Y + 2, 15, blk.plank_stairs);
        dio.set(tx, GROUND_Y + 3, 13, blk.plank);
        dio.set(tx, GROUND_Y + 3, 14, blk.plank);
    }
    for py in GROUND_Y + 1..=GROUND_Y + 3 {
        dio.set(19, py, 13, blk.pine_log);
        dio.set(23, py, 13, blk.pine_log);
    }
    dio.set(20, GROUND_Y + 1, 16, blk.wood_panel);
    dio.set(22, GROUND_Y + 1, 16, blk.lantern);
    let tent_lantern = dio.local_to_world(vec3(22.5, (GROUND_Y + 1) as f32 + 0.6, 16.5), base_radius, GROUND_Y, b);

    // 5. Autel de Pierre du Néant (écran 02 · Solo) à gauche un peu en retrait
    dio.fill_box(23, GROUND_Y + 1, 11, 27, GROUND_Y + 1, 14, blk.void_rock);
    dio.fill_box(24, GROUND_Y + 2, 12, 26, GROUND_Y + 2, 13, blk.basalt);
    dio.set(25, GROUND_Y + 3, 12, blk.hard_stone_cut);
    let (vx, vy, vz) = (25, GROUND_Y + 4, 12);
    dio.set(vx, vy, vz, blk.void_stone);
    dio.add_light(vx, vy + 1, vz, 11);
    let void_stone = StoneSite {
        center: dio.local_to_world(vec3(vx as f32 + 0.5, vy as f32 + 0.5, vz as f32 + 0.5), base_radius, GROUND_Y, b),
        edges: [Vec3::X * b, Vec3::Y * b, Vec3::Z * b],
    };

    // 6. Feux de camp lointains dans les bois (visibles sur 03 · Multijoueur)
    let companion_coords = [(31, 19), (33, 28)];
    let mut companion_fires = [Vec3::ZERO; 2];
    for (idx, (cx, cz)) in companion_coords.into_iter().enumerate() {
        dio.set(cx, GROUND_Y + 1, cz, blk.oak_log);
        for (dx, dz) in [(-1, 0), (1, 0), (0, -1), (0, 1)] {
            dio.set(cx + dx, GROUND_Y + 1, cz + dz, blk.cobble_slab);
        }
        dio.add_light(cx, GROUND_Y + 2, cz, 14);
        companion_fires[idx] =
            dio.local_to_world(vec3(cx as f32 + 0.5, (GROUND_Y + 1) as f32 + 0.65, cz as f32 + 0.5), base_radius, GROUND_Y, b);
    }

    // 7. Forêt de sapins encadrant le fond et le côté droit (en laissant une trouée centrale pour la Lune)
    let pines: &[(i32, i32, i32)] = &[
        // Premier/second plan à gauche
        (15, 11, 11),
        (16, 15, 10),
        (25, 8, 13),
        (29, 13, 14),
        // Colonne calme à droite (troncs foncés derrière les boutons flottants)
        (24, 29, 13),
        (26, 33, 14),
        (22, 34, 13),
        (19, 31, 12),
        (30, 32, 15),
        (28, 37, 14),
        // Anneau du fond (+X), ouvert autour de z = 23..25 pour la Lune et le titre
        (33, 15, 15),
        (35, 18, 16),
        (37, 21, 14),
        (38, 26, 15),
        (36, 30, 16),
        (34, 35, 15),
        (40, 17, 15),
        (41, 28, 16),
        (39, 34, 14),
        (31, 24, 10), // sapin plus bas pour garder le ciel visible
    ];
    for &(tx, tz, height) in pines {
        let leaf = if (tx + tz) % 3 == 0 { blk.green_leaf } else { blk.dark_leaf };
        let trunk_top = GROUND_Y + height - 2;
        for y in GROUND_Y + 1..=trunk_top {
            dio.set(tx, y, tz, blk.pine_log);
        }
        // Couronne haute : laisse les troncs bien lisibles derrière l'interface à droite
        let crown_start = GROUND_Y + (height / 2).max(6);
        for y in crown_start..=(GROUND_Y + height + 1).min(DIO_SY as i32 - 2) {
            let rel = y - crown_start;
            let rad = if rel == 0 {
                2
            } else if rel <= 2 {
                2 - (rel % 2)
            } else if y < GROUND_Y + height {
                1
            } else {
                0
            };
            for dz in -rad..=rad {
                for dx in -rad..=rad {
                    if dx.abs() + dz.abs() <= rad + 1 && dio.get(tx + dx, y, tz + dz).is_air() {
                        dio.set(tx + dx, y, tz + dz, leaf);
                    }
                }
            }
        }
        dio.set(tx, (GROUND_Y + height + 2).min(DIO_SY as i32 - 1), tz, leaf);
    }

    // 8. Herbes hautes, champignons et clochettes bleues luisantes en bas à droite
    let glowbells_pos = dio.local_to_world(vec3(18.5, (GROUND_Y + 1) as f32, 31.5), base_radius, GROUND_Y, b);
    dio.set(18, GROUND_Y + 1, 31, blk.glowbell_bloom);
    dio.set(17, GROUND_Y + 1, 32, blk.glowbell);
    dio.set(19, GROUND_Y + 1, 32, blk.glowbell_bloom);
    dio.add_light(18, GROUND_Y + 1, 31, 9);

    for z in 10..=36 {
        for x in 14..=36 {
            if !dio.get(x, GROUND_Y + 1, z).is_air() {
                continue;
            }
            if (x - fx).abs() <= 2 && (z - fz).abs() <= 2 {
                continue;
            }
            if (x - 20).abs() <= 3 && (z - 15).abs() <= 4 {
                continue;
            }
            let h = hash2(x * 13 + 7, z * 19 + 3);
            if h.is_multiple_of(11) {
                let grass = blk.tall_grass[(h as usize / 11) % blk.tall_grass.len()];
                dio.set(x, GROUND_Y + 1, z, grass);
            } else if h % 37 == 1 {
                dio.set(x, GROUND_Y + 1, z, if h & 1 == 0 { blk.brown_shroom } else { blk.red_shroom });
            } else if h % 53 == 2 {
                dio.set(x, GROUND_Y + 1, z, blk.red_flower);
            }
        }
    }

    let mesh = dio.mesh_at_north_pole(base_radius, GROUND_Y, b);
    let anchors = DioramaAnchors {
        base_radius,
        block: b,
        campfire,
        tent_lantern,
        glowbells: glowbells_pos,
        hero_seat,
        hero_yaw,
        companion_fires,
        void_stone,
    };
    (mesh, anchors)
}

fn billboard_axes(pos: Vec3, eye: Vec3, up_world: Vec3) -> (Vec3, Vec3) {
    let to_p = (pos - eye).normalize_or(Vec3::X);
    let mut v = (up_world - to_p * up_world.dot(to_p)).normalize_or_zero();
    if v == Vec3::ZERO {
        v = tangent_frame(up_world).0;
    }
    let u = v.cross(to_p).normalize_or_zero();
    (u, v)
}

fn push_campfire_fx(center: Vec3, b: f32, time: f32, eye: Vec3, scale: f32, out: &mut Vec<EffectQuad>) {
    let (u, v) = billboard_axes(center, eye, Vec3::Y);
    // Halo chaud au sol
    let halo_pulse = 0.92 + 0.08 * (time * 6.5).sin();
    let halo_r = 1.15 * b * scale * halo_pulse;
    out.push(EffectQuad {
        center: [center.x, center.y + 0.12 * b, center.z, KIND_SPRITE as f32],
        axis_u: (u * halo_r).extend(0.0).to_array(),
        axis_v: (v * halo_r).extend(0.0).to_array(),
        color: [1.35, 0.56, 0.14, 0.55],
        extra: [TEX_SOFT, 1.0, 0.0, 0.0],
    });

    // Flammes animées en 3 langues
    for i in 0..3 {
        let phase = time * (4.8 + i as f32 * 0.9) + i as f32 * 2.1;
        let sway = phase.sin() * 0.12 * b * scale;
        let lift = (phase.cos() * 0.08 + 0.42 + i as f32 * 0.10) * b * scale;
        let p = center + u * ((i as f32 - 1.0) * 0.16 * b * scale + sway) + Vec3::Y * lift;
        let size = (0.62 - i as f32 * 0.10) * b * scale * (0.9 + 0.12 * (phase * 1.4).sin());
        let (r, g, bl) = if i == 1 { (2.4, 1.55, 0.55) } else { (1.9, 0.85, 0.22) };
        out.push(EffectQuad {
            center: [p.x, p.y, p.z, KIND_SPRITE as f32],
            axis_u: (u * size * 0.72).extend(0.0).to_array(),
            axis_v: (v * size).extend(0.0).to_array(),
            color: [r, g, bl, 0.92],
            extra: [TEX_FLAME, 1.0, sway * 0.3, 0.0],
        });
    }

    // Braises montantes + fumée légère
    for i in 0..10 {
        let p_t = (time * (0.34 + (i % 3) as f32 * 0.07) + i as f32 * 0.13).fract();
        let spin = time * 1.6 + i as f32 * 1.85;
        let spread = (0.14 + 0.35 * p_t) * b * scale;
        let height = (0.35 + p_t * 3.8) * b * scale;
        let p = center + vec3(spin.cos() * spread, height, spin.sin() * spread);
        let alpha = (p_t * 5.0).min(1.0) * (1.0 - p_t).powf(0.8);
        let sz = (0.09 + 0.05 * (1.0 - p_t)) * b * scale;
        out.push(EffectQuad {
            center: [p.x, p.y, p.z, KIND_SPRITE as f32],
            axis_u: (u * sz).extend(0.0).to_array(),
            axis_v: (v * sz).extend(0.0).to_array(),
            color: [2.2, 1.15, 0.32, alpha],
            extra: [TEX_SPARK, 1.0, 0.0, 0.0],
        });
    }
    for i in 0..4 {
        let p_t = (time * 0.16 + i as f32 * 0.25).fract();
        let drift = (time * 0.9 + i as f32).sin() * 0.4 * p_t * b * scale;
        let p = center + Vec3::Y * ((1.2 + p_t * 4.5) * b * scale) + u * drift;
        let sz = (0.55 + p_t * 0.85) * b * scale;
        let alpha = (p_t * 4.0).min(1.0) * (1.0 - p_t) * 0.22;
        out.push(EffectQuad {
            center: [p.x, p.y, p.z, KIND_SPRITE as f32],
            axis_u: (u * sz).extend(0.0).to_array(),
            axis_v: (v * sz).extend(0.0).to_array(),
            color: [0.28, 0.30, 0.36, alpha],
            extra: [TEX_SMOKE, 0.0, time * 0.2 + i as f32, 0.0],
        });
    }
}

fn push_fireflies(campfire: Vec3, b: f32, time: f32, eye: Vec3, out: &mut Vec<EffectQuad>) {
    let offsets: &[(f32, f32, f32, bool)] = &[
        (3.5, 1.8, 3.8, true),
        (5.0, 2.4, 5.2, true),
        (2.0, 3.1, 6.2, false),
        (-2.5, 2.0, 5.6, true),
        (4.5, 1.4, -1.5, false),
        (6.8, 2.8, 2.2, true),
        (1.0, 2.5, 7.6, false),
        (5.5, 3.6, 4.4, true),
        (-1.2, 1.6, 8.8, true),
        (7.2, 1.7, 6.5, false),
    ];
    for (idx, &(ox, oy, oz, warm)) in offsets.iter().enumerate() {
        let phase = time * 0.75 + idx as f32 * 1.7;
        let p = campfire
            + Vec3::new(
                (ox + (phase * 0.9).sin() * 0.85) * b,
                (oy + (phase * 1.2).cos() * 0.45) * b,
                (oz + (phase * 0.7 + 1.0).sin() * 0.85) * b,
            );
        let (u, v) = billboard_axes(p, eye, Vec3::Y);
        let blink = (0.35 + 0.65 * (0.5 + 0.5 * (phase * 1.9).sin())).clamp(0.0, 1.0);
        let size = (0.13 + 0.04 * (phase * 1.3).cos()) * b;
        let rgb = if warm { [1.45, 1.65, 0.65] } else { [0.55, 1.35, 1.85] };
        out.push(EffectQuad {
            center: [p.x, p.y, p.z, KIND_SPRITE as f32],
            axis_u: (u * size).extend(0.0).to_array(),
            axis_v: (v * size).extend(0.0).to_array(),
            color: [rgb[0], rgb[1], rgb[2], blink * 0.9],
            extra: [TEX_WISP, 1.0, 0.0, 0.0],
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::effects::MAX_QUADS;
    use crate::ui::OptionsTab;

    #[test]
    fn diorama_builds_valid_mesh_and_presets() {
        let base_radius = 160.0_f32;
        let (mesh, anchors) = build_diorama(base_radius);
        assert!(mesh.vertices.len() > 200);
        assert!(mesh.indices.len() > 300);
        assert!(anchors.block > 0.0);

        let mut scene = MenuScene { anchors: Some(anchors), ..Default::default() };

        for (page, tab) in [
            (MenuPage::Main, OptionsTab::Display),
            (MenuPage::Singleplayer, OptionsTab::Display),
            (MenuPage::Multiplayer, OptionsTab::Display),
            (MenuPage::Options, OptionsTab::Clouds),
            (MenuPage::Options, OptionsTab::Audio),
            (MenuPage::Controls, OptionsTab::Display),
        ] {
            let (view, hero_seat, sky_time, lights) = scene.update(0.016, page, tab, [0.25, -0.15]).unwrap();
            assert!(view.eye.is_finite());
            assert!(view.target.is_finite());
            assert!(view.fov > 0.2 && view.fov < 2.0);
            assert!(hero_seat.is_finite());
            assert!(sky_time.is_finite());
            assert!(lights.iter().flatten().all(|v| v.is_finite()));

            let mut quads = Vec::new();
            scene.push_effects(view.eye, &mut quads);
            assert!(!quads.is_empty());
            assert!(quads.len() <= MAX_QUADS);
        }
    }
}
