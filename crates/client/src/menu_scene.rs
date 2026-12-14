//! Scène 3D préconstruite des menus (diorama du campement au pôle Nord de la planète) :
//! maillée une seule fois puis réutilisée sur chaque écran du menu avec les vrais shaders du jeu
//! (`shader.wgsl`, ciel, nuages 3D, ombres, créatures, particules HDR et tonemapping).

use glam::{Vec3, vec3};
use herocraft_common::hero::{Appearance, Legend};
use herocraft_common::{BlockId, PlayerClass, blocks, items, tangent_frame};
use herocraft_meshing::diorama_mesh::VoxelDiorama;
use herocraft_world::BlockGeometry;

use crate::camera::CinematicView;
use crate::creatures::CreatureFrame;
use crate::effects::{EffectQuad, KIND_SPRITE};
use crate::equipment_models::{Outfit, Shown, push_outfit};
use crate::hero_model::{Bone, FigureCache, FigurePose, HERO_TEXTURE, push_figure_skinned, push_hero_posed, world_placement};
use crate::menu_props::{self, Props};
use crate::renderer::State;
use crate::saves::SoloWorldInfo;
use crate::ui::{MenuPage, OptionsTab};
use crate::void_stones::{StoneSite, push_site_quads};

/// Dimensions du diorama (en blocs) et niveau du sol de la clairière
const DIO_SX: usize = 48;
const DIO_SY: usize = 26;
const DIO_SZ: usize = 48;
const GROUND_Y: i32 = 4;

/// Temps du ciel au pôle Nord : nuit de pleine lune, la Lune basse à gauche du titre (442 s), ou
/// fin d'après-midi dorée
const NIGHT_FULL_MOON_TIME: f32 = 442.0;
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
    /// Où le héros tient sa Pierre du Néant (monde), mis à jour à chaque image
    crystal: Option<Vec3>,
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
            crystal: None,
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

    /// 1 en pleine nuit, 0 à l'heure dorée des onglets graphiques
    pub(crate) fn night_weight(&self) -> f32 {
        let span = (GOLDEN_HOUR_TIME - NIGHT_FULL_MOON_TIME).abs();
        let from_night = ((self.smooth_sky_time - NIGHT_FULL_MOON_TIME + 600.0).rem_euclid(1200.0) - 600.0).abs();
        (1.0 - from_night / span).clamp(0.0, 1.0)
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

        // 3 : Lueur violette de la Pierre du Néant que tient le héros
        let void_pos = self.crystal.unwrap_or(anchors.void_stone.center + Vec3::Y * (0.4 * b));
        let void_pulse = 0.88 + 0.12 * (t * 2.7).cos();
        lights[6] = [void_pos.x, void_pos.y, void_pos.z, 2.2 * b];
        lights[7] = [0.42 * void_pulse, 0.18 * void_pulse, 0.85 * void_pulse, 0.0];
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

        // Toujours en armure de plates (sans casque : on voit ses cheveux), la Pierre du Néant
        // à la main
        let outfit = Outfit::new(HERO_ARMOUR.into_iter().filter_map(|id| items().find(id)), None);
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

        self.crystal = Some(push_hero_extras(&mut frame, figure, &pose, &place, hero_seat, hero_yaw, block));
        frame
    }

    fn hero_for_worlds(&mut self, worlds: &[SoloWorldInfo]) -> &CachedHero {
        let seed = worlds.first().map(|w| w.seed);
        let stale = self.cached_hero.as_ref().is_none_or(|c| c.seed != seed);
        if stale {
            let loaded = seed.map(load_hero_from_save).unwrap_or_else(|| CachedHero { seed: None, appearance: default_campfire_hero() });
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

        push_campfire_fx(anchors.campfire, b, t, eye, 1.35, out);
        for (idx, &pos) in anchors.companion_fires.iter().enumerate() {
            push_campfire_fx(pos, b, t + idx as f32 * 1.9, eye, 0.72, out);
        }
        push_fireflies(anchors.campfire, b, t, eye, out);
        push_site_quads(&anchors.void_stone, 1, t, eye, b, out);
        push_mushroom_glow(anchors.glowbells, b, t, eye, out);
        if let Some(c) = self.crystal {
            push_crystal_glow(c, b, t, eye, out);
        }
    }
}

fn preset_for(page: MenuPage, tab: OptionsTab) -> CameraPreset {
    match page {
        MenuPage::Main => CameraPreset {
            eye_local: vec3(11.0, 7.0, 24.8),
            target_local: vec3(26.0, 8.05, 24.5),
            fov_deg: 60.0,
            sky_time: NIGHT_FULL_MOON_TIME,
            parallax: 0.32,
        },
        MenuPage::Singleplayer => CameraPreset {
            eye_local: vec3(19.8, 8.2, 11.4),
            target_local: vec3(25.2, 7.6, 5.4),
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
    CachedHero { seed: Some(seed), appearance: legend.appearance }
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
    // Le bras droit écarté du corps, la Pierre du Néant levée dans la main
    pose.bone_mut(Bone::RightArm).rotation = Bone::RightArm.rotation_from_degrees([10.0 + breathe * 0.5, 0.0, 46.0]);
    pose.bone_mut(Bone::LeftArm).rotation = Bone::LeftArm.rotation_from_degrees([30.0 + breathe * 0.5, 0.0, 5.0]);
    pose.bone_mut(Bone::RightForearm).rotation = Bone::RightForearm.rotation_from_degrees([18.0, 0.0, 0.0]);
    pose.bone_mut(Bone::LeftForearm).rotation = Bone::LeftForearm.rotation_from_degrees([26.0, 0.0, 0.0]);
    pose
}

#[derive(Clone, Copy)]
struct MenuBlocks {
    pine_log: BlockId,
    dark_leaf: BlockId,
    green_leaf: BlockId,
    hard_stone_cut: BlockId,
    basalt: BlockId,
    void_rock: BlockId,
    void_stone: BlockId,
    tall_grass: [BlockId; 3],
    red_shroom: BlockId,
    brown_shroom: BlockId,
    red_flower: BlockId,
}

impl MenuBlocks {
    fn resolve() -> Self {
        let reg = blocks();
        let find = |id: &str, fallback: BlockId| reg.find(id).unwrap_or(fallback);
        Self {
            pine_log: find("pineTrunk", BlockId::WOOD),
            dark_leaf: find("darkLeaf", BlockId::LEAVES),
            green_leaf: find("greenLeaf", BlockId::LEAVES),
            hard_stone_cut: find("hardStoneCut", BlockId::STONE),
            basalt: find("basalt", BlockId::STONE),
            void_rock: find("voidRock", BlockId::OBSIDIAN),
            void_stone: find("voidStonePlaced", BlockId::CRYSTAL),
            tall_grass: [find("tallGrass1", BlockId::AIR), find("tallGrass2", BlockId::AIR), find("tallGrass3", BlockId::AIR)],
            red_shroom: find("redShroom", BlockId::AIR),
            brown_shroom: find("brownShroom", BlockId::AIR),
            red_flower: find("redFlower", BlockId::AIR),
        }
    }
}

/// Sol de la clairière (dessus de l'herbe), en blocs
const GROUND_TOP: f32 = (GROUND_Y + 1) as f32;
const FIRE_FOOT: Vec3 = vec3(20.0, GROUND_TOP, 23.0);
const LANTERN_FOOT: Vec3 = vec3(17.2, GROUND_TOP, 19.3);
const MUSHROOMS_FOOT: Vec3 = vec3(16.6, GROUND_TOP, 29.4);

/// Un accessoire du campement : son nom, son pied dans le diorama et de quoi le construire
pub(crate) struct CampProp {
    #[cfg_attr(not(test), allow(dead_code))] // lu par l'export des modèles
    pub name: &'static str,
    pub foot: Vec3,
    pub build: fn(&mut Props, Vec3),
}

/// Les accessoires du campement du menu principal, chacun posé à son pied
pub(crate) fn camp_props() -> Vec<CampProp> {
    let at = |x: f32, z: f32| vec3(x, GROUND_TOP, z);
    vec![
        CampProp { name: "feu-de-camp", foot: FIRE_FOOT, build: menu_props::campfire },
        CampProp {
            name: "buche",
            foot: at(16.6, 21.85),
            build: |p, f| menu_props::log(p, f + vec3(0.0, 0.3, -0.95), f + vec3(0.0, 0.3, 0.95), 0.3),
        },
        CampProp { name: "tente", foot: at(18.4, 17.6), build: |p, f| menu_props::tent(p, f, vec3(-0.35, 0.0, 1.0), 2.6, 1.25, 1.75) },
        CampProp { name: "lanterne", foot: LANTERN_FOOT, build: menu_props::lantern },
        CampProp { name: "coffre", foot: at(15.9, 19.6), build: |p, f| menu_props::chest(p, f, 0.25) },
        CampProp {
            name: "bouclier",
            foot: at(15.25, 20.1),
            build: |p, f| menu_props::shield(p, f + Vec3::Y * 0.4, vec3(-1.0, 0.25, 0.25), 0.4),
        },
        CampProp {
            name: "couchage",
            foot: at(14.45, 20.1),
            build: |p, f| menu_props::bedroll(p, f + vec3(-0.05, 0.17, -0.6), f + vec3(0.05, 0.17, 0.6), 0.17),
        },
        CampProp { name: "sac", foot: at(16.9, 19.1), build: |p, f| menu_props::backpack(p, f, -0.4) },
        CampProp {
            name: "epee",
            foot: at(15.8, 20.35),
            build: |p, f| menu_props::sword(p, f, f + vec3(0.5, 0.95, 0.4), vec3(-1.0, 0.0, 0.3)),
        },
        CampProp { name: "marmite", foot: at(20.3, 24.35), build: menu_props::pot },
        CampProp { name: "reserve-de-bois", foot: at(21.4, 25.4), build: |p, f| menu_props::woodpile(p, f, vec3(1.0, 0.0, 0.3)) },
        CampProp { name: "champignons-luisants", foot: MUSHROOMS_FOOT, build: menu_props::glow_mushrooms },
    ]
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
            dio.set_ground_tint(x, z, [0.10 * tone * moss, 0.17 * tone * moss, 0.08 * tone, 1.0]);
        }
    }

    // 2. Feu de camp principal, devant le héros
    let ground = (GROUND_Y + 1) as f32;
    let fire_local = FIRE_FOOT;
    let (fx, fz) = (fire_local.x as i32, fire_local.z as i32);
    dio.add_light(fx, GROUND_Y + 1, fz, 15);
    let campfire = dio.local_to_world(fire_local + Vec3::Y * 0.1, base_radius, GROUND_Y, b);

    // 3. Bûche du héros, couchée en travers, et le héros assis dos à la caméra
    let seat_local = vec3(16.6, ground + 0.62, 21.8);
    let hero_seat = dio.local_to_world(seat_local, base_radius, GROUND_Y, b);
    // Tourné vers le feu, mais dans l'axe de la caméra d'accueil : on le voit bien de dos
    let main_eye = local_to_world(preset_for(MenuPage::Main, OptionsTab::Display).eye_local, base_radius, b);
    let to_fire = vec3(campfire.x - main_eye.x, 0.0, campfire.z - main_eye.z).normalize_or(Vec3::Z);
    let (east, north) = tangent_frame(hero_seat.normalize_or(Vec3::Y));
    let hero_yaw = to_fire.dot(east).atan2(to_fire.dot(north));

    // 4. Tente à gauche, ouverte vers le feu, et sa lanterne
    let lantern_local = LANTERN_FOOT;
    let tent_lantern = dio.local_to_world(lantern_local + Vec3::Y * 0.2, base_radius, GROUND_Y, b);

    // 5. Autel de Pierre du Néant (écran 02 · Solo) à gauche, en retrait derrière la tente
    dio.fill_box(23, GROUND_Y + 1, 4, 27, GROUND_Y + 1, 7, blk.void_rock);
    dio.fill_box(24, GROUND_Y + 2, 5, 26, GROUND_Y + 2, 6, blk.basalt);
    dio.set(25, GROUND_Y + 3, 5, blk.hard_stone_cut);
    let (vx, vy, vz) = (25, GROUND_Y + 4, 5);
    dio.set(vx, vy, vz, blk.void_stone);
    dio.add_light(vx, vy + 1, vz, 11);
    let void_stone = StoneSite {
        center: dio.local_to_world(vec3(vx as f32 + 0.5, vy as f32 + 0.5, vz as f32 + 0.5), base_radius, GROUND_Y, b),
        edges: [Vec3::X * b, Vec3::Y * b, Vec3::Z * b],
    };

    // 6. Feux de camp lointains dans les bois (visibles sur 03 · Multijoueur)
    let companion_locals = [vec3(31.5, ground, 19.5), vec3(33.5, ground, 28.5)];
    let mut companion_fires = [Vec3::ZERO; 2];
    for (idx, local) in companion_locals.into_iter().enumerate() {
        dio.add_light(local.x as i32, GROUND_Y + 1, local.z as i32, 13);
        companion_fires[idx] = dio.local_to_world(local + Vec3::Y * 0.1, base_radius, GROUND_Y, b);
    }

    // 7. Forêt de sapins encadrant le fond et le côté droit (en laissant une trouée centrale pour la Lune)
    let pines: &[(i32, i32, i32)] = &[
        // Premier/second plan à gauche
        (15, 11, 11),
        (16, 15, 10),
        (25, 8, 13),
        (29, 13, 9),
        // Colonne calme à droite (troncs foncés derrière les boutons flottants)
        (24, 29, 13),
        (26, 33, 14),
        (22, 34, 13),
        (19, 31, 12),
        (30, 32, 15),
        (28, 37, 14),
        // Anneau du fond (+X), ouvert autour de z = 23..25 pour la Lune et le titre
        (35, 18, 16),
        (37, 21, 14),
        (38, 26, 15),
        (36, 30, 16),
        (34, 35, 15),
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
    // Champignons bleus luisants en bas à droite (dessinés avec les accessoires)
    let glow_shrooms = MUSHROOMS_FOOT;
    let glowbells_pos = dio.local_to_world(glow_shrooms, base_radius, GROUND_Y, b);

    for z in 10..=36 {
        for x in 14..=36 {
            if !dio.get(x, GROUND_Y + 1, z).is_air() {
                continue;
            }
            if (x - fx).abs() <= 2 && (z - fz).abs() <= 2 {
                continue;
            }
            // Le campement : tente, matériel, bûche du héros et réserve de bois
            if (14..=22).contains(&x) && (17..=26).contains(&z) || (14..=24).contains(&x) && (26..=32).contains(&z) && (x + z) % 3 != 0 {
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

    let mut mesh = dio.mesh_at_north_pole(base_radius, GROUND_Y, b);
    let to_world = |p: Vec3| local_to_world(p, base_radius, b);
    let mut props = Props::new(&mut mesh, &to_world);
    for prop in camp_props() {
        (prop.build)(&mut props, prop.foot);
    }
    for local in companion_locals {
        menu_props::campfire(&mut props, local);
    }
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

    // Flammes animées : un cœur clair et des langues tout autour qui dansent
    for i in 0..7 {
        let fi = i as f32;
        let phase = time * (4.6 + fi * 0.55) + fi * 2.1;
        let ring = if i == 0 { 0.0 } else { 0.2 };
        let angle = fi * 0.9;
        let sway = phase.sin() * 0.1 * b * scale;
        let lift = (phase.cos() * 0.07 + 0.5 + if i == 0 { 0.12 } else { 0.0 }) * b * scale;
        let p = center
            + u * ((angle.cos() * ring) * b * scale + sway)
            + Vec3::Y * lift
            + (eye - center).normalize_or_zero() * (angle.sin() * ring * b * scale);
        let size = (if i == 0 { 0.8 } else { 0.55 - (i % 3) as f32 * 0.07 }) * b * scale * (0.9 + 0.12 * (phase * 1.4).sin());
        let (r, g, bl) = if i == 0 {
            (2.6, 1.7, 0.6)
        } else if i % 2 == 0 {
            (2.1, 1.0, 0.28)
        } else {
            (1.8, 0.7, 0.16)
        };
        out.push(EffectQuad {
            center: [p.x, p.y, p.z, KIND_SPRITE as f32],
            axis_u: (u * size * 0.9).extend(0.0).to_array(),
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

/// Armure du héros du menu (sans casque : on voit ses cheveux)
const HERO_ARMOUR: [&str; 3] = ["steelPlateChestplate", "steelPlateLeggings", "steelPlateBoots"];

/// Cape rouge et Pierre du Néant du héros assis ; rend le centre de la Pierre
fn push_hero_extras(
    frame: &mut CreatureFrame,
    figure: &crate::hero_model::Figure,
    pose: &FigurePose,
    place: &dyn Fn(Vec3) -> Vec3,
    hero_seat: Vec3,
    hero_yaw: f32,
    block: f32,
) -> Vec3 {
    let frames = figure.bone_frames(pose);
    let at = |bone: Bone, offset: Vec3| place(frames[bone.index()].apply(figure.pivot(bone) + offset));
    let start = frame.indices.len() as u32;
    // Cape rouge tombant des épaules dans le dos, puis sur la bûche derrière le héros
    let torso = frames[Bone::Torso.index()];
    let cape = |x: f32, y: f32, z: f32| place(torso.apply(vec3(x, y, z)));
    let (top_r, top_l) = (cape(-6.6, 24.2, -3.3), cape(6.6, 24.2, -3.3));
    let (mid_r, mid_l) = (cape(-7.2, 13.6, -4.2), cape(7.2, 13.6, -4.2));
    let up = hero_seat.normalize_or(Vec3::Y);
    let (e, n) = tangent_frame(up);
    let behind = -(n * hero_yaw.cos() + e * hero_yaw.sin());
    let drape = |p: Vec3| p + behind * (0.3 * block) - up * (0.32 * block);
    let (bot_r, bot_l) = (drape(mid_r), drape(mid_l));
    push_color_quad(frame, [top_l, top_r, mid_r, mid_l], [0.36, 0.045, 0.045, 1.0], 0.0);
    push_color_quad(frame, [mid_l, mid_r, bot_r, bot_l], [0.30, 0.035, 0.035, 1.0], 0.0);
    // La Pierre du Néant dans la main droite
    let hand = at(Bone::RightHand, vec3(-0.5, -2.6, 0.0));
    // Dressée sur la paume
    let s = 0.25 * block;
    let axis = up;
    push_crystal(frame, hand + axis * (s * 0.55), axis * s, s * 0.42, [0.62, 0.28, 1.0, 1.0]);
    if frame.indices.len() as u32 > start {
        frame.draws.push((None, start..frame.indices.len() as u32));
    }
    hand + axis * (s * 0.7)
}

/// Un quadrilatère d'une couleur sans texture dans le maillage des créatures
fn push_color_quad(frame: &mut CreatureFrame, corners: [Vec3; 4], color: [f32; 4], light: f32) {
    let normal = (corners[1] - corners[0]).cross(corners[3] - corners[0]).normalize_or_zero();
    let base = frame.vertices.len() as u32;
    for c in corners {
        frame.vertices.push(crate::planet_mesh::PlanetVertex {
            position: c.to_array(),
            normal: normal.to_array(),
            color,
            texture: crate::planet_mesh::PlanetVertex::UNTEXTURED,
            light,
        });
        frame.uvs.push([0.5, 0.5]);
    }
    frame.indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
}

/// Cristal taillé (bipyramide à six pans) de pointe `center + up`
fn push_crystal(frame: &mut CreatureFrame, center: Vec3, up: Vec3, radius: f32, color: [f32; 4]) {
    let axis = up.normalize_or(Vec3::Y);
    let helper = if axis.y.abs() < 0.9 { Vec3::Y } else { Vec3::X };
    let u = axis.cross(helper).normalize();
    let v = axis.cross(u);
    let ring = |i: usize| {
        let t = i as f32 / 6.0 * std::f32::consts::TAU;
        center + (u * t.cos() + v * t.sin()) * radius
    };
    for i in 0..6 {
        let (p0, p1) = (ring(i), ring(i + 1));
        let shade = 0.8 + 0.2 * (i % 2) as f32;
        let c = [color[0] * shade, color[1] * shade, color[2] * shade, color[3]];
        push_color_quad(frame, [center + up, p1, p0, p0], c, 0.0);
        push_color_quad(frame, [center - up * 0.7, p0, p1, p1], c, 0.0);
    }
}

/// Halos cyan au-dessus des champignons luisants
fn push_mushroom_glow(at: Vec3, b: f32, time: f32, eye: Vec3, out: &mut Vec<EffectQuad>) {
    for (i, (dx, dz, h)) in menu_props::GLOW_MUSHROOMS.iter().enumerate() {
        let p = at + vec3(*dx, *h + 0.05, *dz) * b;
        let (u, v) = billboard_axes(p, eye, Vec3::Y);
        let r = (0.22 + 0.4 * h) * b * (0.9 + 0.1 * (time * 1.7 + i as f32).sin());
        out.push(EffectQuad {
            center: [p.x, p.y, p.z, KIND_SPRITE as f32],
            axis_u: (u * r).extend(0.0).to_array(),
            axis_v: (v * r).extend(0.0).to_array(),
            color: [0.25, 0.85, 1.4, 0.45],
            extra: [TEX_SOFT, 1.0, 0.0, 0.0],
        });
    }
}

/// Halo violet et éclats autour de la Pierre du Néant tenue par le héros
fn push_crystal_glow(c: Vec3, b: f32, time: f32, eye: Vec3, out: &mut Vec<EffectQuad>) {
    let (u, v) = billboard_axes(c, eye, Vec3::Y);
    let pulse = 0.85 + 0.15 * (time * 2.3).sin();
    let r = 0.4 * b * pulse;
    out.push(EffectQuad {
        center: [c.x, c.y, c.z, KIND_SPRITE as f32],
        axis_u: (u * r).extend(0.0).to_array(),
        axis_v: (v * r).extend(0.0).to_array(),
        color: [0.6, 0.25, 1.3, 0.35],
        extra: [TEX_SOFT, 1.0, 0.0, 0.0],
    });
    for i in 0..6 {
        let phase = (time * 0.45 + i as f32 / 6.0).fract();
        let angle = i as f32 * 1.05 + time * 0.8;
        let p = c + vec3(angle.cos() * 0.25 * b * (1.0 - phase), (phase - 0.3) * 0.5 * b, angle.sin() * 0.25 * b * (1.0 - phase));
        let sz = 0.05 * b * (1.0 - phase);
        out.push(EffectQuad {
            center: [p.x, p.y, p.z, KIND_SPRITE as f32],
            axis_u: (u * sz).extend(0.0).to_array(),
            axis_v: (v * sz).extend(0.0).to_array(),
            color: [1.2, 0.6, 2.2, (1.0 - phase) * 0.9],
            extra: [TEX_SPARK, 1.0, 0.0, 0.0],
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

/// Export des modèles de la scène du menu, un fichier OBJ (et son MTL) par modèle :
/// `HEROCRAFT_EXPORT=dossier cargo test -p herocraft_client export_menu_models -- --ignored`
#[cfg(test)]
mod export {
    use std::collections::HashMap;
    use std::fmt::Write as _;
    use std::path::Path;

    use super::*;
    use crate::hero_model::figure_covered;
    use crate::planet_mesh::PlanetMesh;

    /// Écrit `nom.obj` et `nom.mtl` : positions en blocs, y vers le haut, une matière par
    /// couleur ; `textured` donne, pour chaque sommet, ses coordonnées dans la planche du héros
    fn write_obj(dir: &Path, name: &str, positions: &[Vec3], colors: &[[f32; 3]], uvs: Option<&[[f32; 2]]>, faces: &[([u32; 3], bool)]) {
        let mut obj = format!("# HeroCraft, scène du menu principal : {name} (unités : blocs)\nmtllib {name}.mtl\n");
        let mut mtl = String::new();
        for p in positions {
            let _ = writeln!(obj, "v {:.5} {:.5} {:.5}", p.x, p.y, p.z);
        }
        if let Some(uvs) = uvs {
            for uv in uvs {
                let _ = writeln!(obj, "vt {:.5} {:.5}", uv[0], 1.0 - uv[1]);
            }
        }
        let mut materials: HashMap<String, Vec<[u32; 3]>> = HashMap::new();
        let mut order = Vec::new();
        for &(tri, textured) in faces {
            let key = if textured {
                "planche_heros".to_string()
            } else {
                let c = colors[tri[0] as usize].map(|v| v.clamp(0.0, 1.0));
                format!("couleur_{:02x}{:02x}{:02x}", (c[0] * 255.0) as u8, (c[1] * 255.0) as u8, (c[2] * 255.0) as u8)
            };
            if !materials.contains_key(&key) {
                order.push(key.clone());
                if textured {
                    let _ = writeln!(mtl, "newmtl {key}\nKd 1 1 1\nmap_Kd {name}.png\n");
                } else {
                    let c = colors[tri[0] as usize].map(|v| v.clamp(0.0, 1.0));
                    let _ = writeln!(mtl, "newmtl {key}\nKd {:.4} {:.4} {:.4}\n", c[0], c[1], c[2]);
                }
            }
            materials.entry(key).or_default().push(tri);
        }
        for key in order {
            let _ = writeln!(obj, "usemtl {key}");
            for t in &materials[&key] {
                let [a, b, c] = t.map(|i| i + 1);
                if uvs.is_some() {
                    let _ = writeln!(obj, "f {a}/{a} {b}/{b} {c}/{c}");
                } else {
                    let _ = writeln!(obj, "f {a} {b} {c}");
                }
            }
        }
        std::fs::write(dir.join(format!("{name}.obj")), obj).unwrap();
        std::fs::write(dir.join(format!("{name}.mtl")), mtl).unwrap();
    }

    fn mesh_faces(mesh: &PlanetMesh) -> Vec<([u32; 3], bool)> {
        mesh.indices.chunks(3).filter(|t| t[0] != t[1] && t[1] != t[2] && t[0] != t[2]).map(|t| ([t[0], t[1], t[2]], false)).collect()
    }

    #[test]
    #[ignore]
    fn export_menu_models() {
        let Ok(dir) = std::env::var("HEROCRAFT_EXPORT") else {
            return;
        };
        let dir = Path::new(&dir);
        std::fs::create_dir_all(dir).unwrap();

        // Les accessoires, chacun centré sur son pied
        for prop in camp_props() {
            let mut mesh = PlanetMesh { vertices: Vec::new(), indices: Vec::new() };
            let foot = prop.foot;
            let to_local = move |p: Vec3| p - foot;
            let mut props = Props::new(&mut mesh, &to_local);
            (prop.build)(&mut props, foot);
            let positions: Vec<Vec3> = mesh.vertices.iter().map(|v| Vec3::from(v.position)).collect();
            let colors: Vec<[f32; 3]> = mesh.vertices.iter().map(|v| [v.color[0], v.color[1], v.color[2]]).collect();
            write_obj(dir, prop.name, &positions, &colors, None, &mesh_faces(&mesh));
        }

        // Le héros assis, en armure, avec sa cape et la Pierre du Néant
        let base_radius = 160.0_f32;
        let block = BlockGeometry::new(base_radius as f64).block_height as f32;
        let seat = Vec3::Y * (base_radius + 40.0 * block);
        let cfg = default_campfire_hero();
        let sheet = herocraft_common::hero::paint(&cfg);
        let outfit = Outfit::new(HERO_ARMOUR.into_iter().filter_map(|id| items().find(id)), None);
        let figure = figure_covered(&cfg, &sheet, outfit.cover());
        let mut pose = seated_pose(&figure, 0.0);
        pose.glow = 0.0;
        let mut frame = CreatureFrame::default();
        push_hero_posed(&mut frame, &cfg, &figure, seat, 0.0, &pose, block);
        let textured_end = frame.indices.len();
        let place = world_placement(&cfg, &figure, seat, 0.0, &pose, block);
        push_outfit(&mut frame, &cfg, &figure, &pose, &outfit, Shown::All, &place);
        push_hero_extras(&mut frame, &figure, &pose, &place, seat, 0.0, block);
        let positions: Vec<Vec3> = frame.vertices.iter().map(|v| (Vec3::from(v.position) - seat) / block).collect();
        let colors: Vec<[f32; 3]> = frame.vertices.iter().map(|v| [v.color[0], v.color[1], v.color[2]]).collect();
        let faces: Vec<([u32; 3], bool)> = frame
            .indices
            .chunks(3)
            .enumerate()
            .filter(|(_, t)| t[0] != t[1] && t[1] != t[2] && t[0] != t[2])
            .map(|(i, t)| ([t[0], t[1], t[2]], i * 3 < textured_end))
            .collect();
        write_obj(dir, "heros", &positions, &colors, Some(&frame.uvs), &faces);
        let size = herocraft_common::hero::SHEET_SIZE as u32;
        let file = std::fs::File::create(dir.join("heros.png")).unwrap();
        let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), size, size);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.write_header().unwrap().write_image_data(&sheet.rgba).unwrap();
    }
}
