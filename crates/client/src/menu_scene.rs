//! Scène 3D préconstruite des menus (diorama du campement au pôle Nord de la planète) :
//! maillée une seule fois puis réutilisée sur chaque écran du menu avec les vrais shaders du jeu
//! (`shader.wgsl`, ciel, nuages 3D, ombres, créatures, particules HDR et tonemapping).

use glam::{Quat, Vec3, vec3};
use herocraft_common::{BlockId, blocks, tangent_frame};
use herocraft_meshing::diorama_mesh::VoxelDiorama;
use herocraft_world::BlockGeometry;

use crate::camera::CinematicView;
use crate::creature_render::SheetSource;
use crate::creatures::CreatureFrame;
use crate::effects::{EffectQuad, KIND_SPRITE};
use crate::menu_models::{self, Model};
use crate::planet_mesh::PlanetVertex;
use crate::renderer::State;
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

/// Les modèles de la scène placés dans le monde, une suite de triangles par matière
struct ModelBatch {
    groups: Vec<BatchGroup>,
}

struct BatchGroup {
    texture: Option<&'static str>,
    vertices: Vec<PlanetVertex>,
    uvs: Vec<[f32; 2]>,
}

/// État de la scène préconstruite des menus, réutilisé entre `Accueil`, `Solo`, `Multijoueur` et `Options`
pub(crate) struct MenuScene {
    clock: f32,
    anchors: Option<DioramaAnchors>,
    models: Option<ModelBatch>,
    smooth_eye: Option<Vec3>,
    smooth_target: Option<Vec3>,
    smooth_fov: Option<f32>,
    smooth_sky_time: f32,
    /// Où le héros tient sa Pierre du Néant (monde)
    crystal: Option<Vec3>,
}

impl Default for MenuScene {
    fn default() -> Self {
        Self {
            clock: 0.0,
            anchors: None,
            models: None,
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
        let (models, crystal) = place_models(&anchors);
        self.models = Some(models);
        self.crystal = crystal;
        self.anchors = Some(anchors);
        self.smooth_eye = None;
        self.smooth_target = None;
        self.smooth_fov = None;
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
        // L'œil et la visée bougent ensemble : la caméra glisse sans tourner, sinon le ciel (Lune
        // comprise) sautille au rythme de la respiration par rapport au décor
        let sway = right * (px * preset.parallax * anchors.block) + up * ((-py * 0.55 * preset.parallax + breath) * anchors.block);
        let desired_eye = desired_eye_base + sway;
        let desired_target = desired_target + sway;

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

    /// Dessine les modèles de la scène (héros, tente, feu de camp, matériel) avec les créatures
    pub(crate) fn push_models(&self, state: &mut State) -> CreatureFrame {
        let mut frame = CreatureFrame::default();
        let Some(batch) = self.models.as_ref() else {
            return frame;
        };
        for group in &batch.groups {
            let texture =
                group.texture.and_then(|file| menu_models::texture(file).map(|t| state.villager_texture(SheetSource::Fixed(file, t))));
            let base = frame.vertices.len() as u32;
            let start = frame.indices.len() as u32;
            frame.vertices.extend_from_slice(&group.vertices);
            frame.uvs.extend_from_slice(&group.uvs);
            frame.indices.extend(base..base + group.vertices.len() as u32);
            frame.draws.push((texture, start..frame.indices.len() as u32));
        }
        frame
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

/// Feux de camp lointains dans les bois (visibles sur 03 · Multijoueur)
const COMPANION_FEET: [Vec3; 2] = [vec3(31.5, GROUND_TOP, 19.5), vec3(33.5, GROUND_TOP, 28.5)];

/// Les accessoires du campement : modèle et pied dans le diorama
const CAMP_PROPS: [(&str, Vec3); 12] = [
    ("feu-de-camp", FIRE_FOOT),
    ("buche", vec3(16.6, GROUND_TOP, 21.85)),
    ("tente", vec3(18.4, GROUND_TOP, 17.6)),
    ("lanterne", LANTERN_FOOT),
    ("coffre", vec3(15.9, GROUND_TOP, 19.6)),
    ("bouclier", vec3(15.25, GROUND_TOP, 20.1)),
    ("couchage", vec3(14.45, GROUND_TOP, 20.1)),
    ("sac", vec3(16.9, GROUND_TOP, 19.1)),
    ("epee", vec3(15.8, GROUND_TOP, 20.35)),
    ("marmite", vec3(20.3, GROUND_TOP, 24.35)),
    ("reserve-de-bois", vec3(21.4, GROUND_TOP, 25.4)),
    ("champignons-luisants", MUSHROOMS_FOOT),
];

/// Ajoute les triangles d'un modèle placé par `place`
fn add_model(groups: &mut Vec<BatchGroup>, model: &Model, place: &dyn Fn(Vec3) -> Vec3) {
    for g in &model.groups {
        let mut out = BatchGroup { texture: g.texture, vertices: Vec::new(), uvs: Vec::new() };
        for tri in &g.triangles {
            let w = tri.map(|(p, _)| place(p));
            let normal = (w[1] - w[0]).cross(w[2] - w[0]).normalize_or_zero().to_array();
            for (k, (_, uv)) in tri.iter().enumerate() {
                out.vertices.push(PlanetVertex {
                    position: w[k].to_array(),
                    normal,
                    color: [g.color[0], g.color[1], g.color[2], 1.0],
                    texture: PlanetVertex::UNTEXTURED,
                    light: 0.0,
                });
                out.uvs.push(*uv);
            }
        }
        groups.push(out);
    }
}

/// Place les modèles de la scène dans le monde ; rend aussi où brille la Pierre du héros
fn place_models(anchors: &DioramaAnchors) -> (ModelBatch, Option<Vec3>) {
    let (r, b) = (anchors.base_radius, anchors.block);
    let mut groups = Vec::new();
    let feet = CAMP_PROPS.iter().copied().chain(COMPANION_FEET.iter().map(|&f| ("feu-de-camp", f)));
    for (name, foot) in feet {
        if let Some(model) = menu_models::model(name) {
            add_model(&mut groups, model, &|p| local_to_world(foot + p, r, b));
        }
    }
    // Le héros, modelé assis face au nord : tourné vers le feu
    let mut crystal = None;
    if let Some(hero) = menu_models::model("heros") {
        let seat = anchors.hero_seat;
        let (east, north) = tangent_frame(seat.normalize_or(Vec3::Y));
        let forward = north * anchors.hero_yaw.cos() + east * anchors.hero_yaw.sin();
        let turn = Quat::from_rotation_arc(north, forward);
        let place = |p: Vec3| seat + turn * (p * b);
        add_model(&mut groups, hero, &place);
        crystal = hero.glow_center().map(place);
    }
    (ModelBatch { groups }, crystal)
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
    let mut companion_fires = [Vec3::ZERO; 2];
    for (idx, local) in COMPANION_FEET.into_iter().enumerate() {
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

/// Halos cyan au-dessus des champignons luisants
fn push_mushroom_glow(at: Vec3, b: f32, time: f32, eye: Vec3, out: &mut Vec<EffectQuad>) {
    // Chapeaux des champignons : décalage (x, z) et hauteur, en blocs
    const CAPS: [(f32, f32, f32); 6] =
        [(-0.01, -0.01, 0.33), (0.26, 0.21, 0.215), (-0.2, 0.3, 0.175), (0.39, -0.255, 0.25), (-0.34, -0.16, 0.135), (0.15, 0.56, 0.115)];
    for (i, (dx, dz, h)) in CAPS.iter().enumerate() {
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
