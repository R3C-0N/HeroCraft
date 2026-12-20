//! Scène 3D préconstruite des menus (diorama du campement au pôle Nord de la planète) :
//! maillée une seule fois puis réutilisée sur chaque écran du menu avec les vrais shaders du jeu
//! (`shader.wgsl`, ciel, nuages 3D, ombres, créatures, particules HDR et tonemapping).

use glam::{EulerRot, Mat4, Quat, Vec3, vec3};
use herocraft_common::{BlockId, blocks, tangent_frame};
use herocraft_meshing::diorama_mesh::VoxelDiorama;
use herocraft_world::BlockGeometry;

use crate::camera::CinematicView;
use crate::creature_render::SheetSource;
use crate::creatures::CreatureFrame;
use crate::effects::{EffectQuad, FX_GLOW, FX_MIST, FX_STAR, FX_TRAIL, KIND_FX};
use crate::fire_render::PlacedFire;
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

/// Onde violette de la Pierre du héros : toutes les `WAVE_PERIOD` secondes (la première à
/// `WAVE_FIRST`), elle court au sol pendant `WAVE_SECONDS` jusqu'à `WAVE_REACH` blocs
const WAVE_PERIOD: f32 = 12.0;
const WAVE_FIRST: f32 = 4.0;
const WAVE_SECONDS: f32 = 3.0;
const WAVE_REACH: f32 = 14.0;
/// Bras du héros qui tient la Pierre (repère du modèle, en blocs) : épaule, main, Pierre, et
/// l'angle dont il se lève quand on survole « Solo »
const ARM_PIVOT: Vec3 = vec3(0.29, 0.586, -0.088);
const ARM_HAND: Vec3 = vec3(0.370, 0.464, -0.618);
const ARM_RAISE: f32 = 0.95;
/// Lucioles autour du feu
const FIREFLIES: usize = 12;
/// La silhouette encapuchonnée : passe toutes les `HOODED_PERIOD` secondes, le long de x
const HOODED_PERIOD: f32 = 46.0;
const HOODED_FIRST: f32 = 9.0;
const HOODED_X: f32 = 34.2;

/// Sons de la scène, joués par l'appli
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MenuSound {
    Owl,
    Crickets,
    Rumble,
}

/// Le bras du héros qui tient la Pierre, dessiné à chaque image (il se lève)
struct HeroArm {
    groups: Vec<BatchGroupSource>,
    seat: Vec3,
    turn: Quat,
    block: f32,
    /// Centre de la Pierre, dans le repère du modèle
    crystal: Option<Vec3>,
}

struct BatchGroupSource {
    /// La Pierre reste droite quand le bras se lève : elle suit la main sans tourner
    upright: bool,
    texture: Option<&'static str>,
    color: [f32; 3],
    emission: f32,
    triangles: Vec<[(Vec3, [f32; 2]); 3]>,
}

impl HeroArm {
    /// Point du bras (repère du modèle) dans le monde, bras levé de `raise` (0 à 1)
    fn place(&self, p: Vec3, raise: f32) -> Vec3 {
        let lift = Quat::from_rotation_x(raise * ARM_RAISE);
        self.seat + self.turn * ((ARM_PIVOT + lift * (p - ARM_PIVOT)) * self.block)
    }

    /// Point de la Pierre : elle suit la main sans tourner
    fn place_upright(&self, p: Vec3, raise: f32) -> Vec3 {
        let Some(c) = self.crystal else { return self.place(p, raise) };
        let lift = Quat::from_rotation_x(raise * ARM_RAISE);
        let moved = ARM_PIVOT + lift * (c - ARM_PIVOT);
        self.seat + self.turn * ((p - c + moved) * self.block)
    }
}

/// Valeur pseudo-aléatoire dans [0, 1] tirée d'un entier
fn rand01(seed: u32) -> f32 {
    let mut h = seed.wrapping_mul(0x9E37_79B9) ^ 0x85EB_CA6B;
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    (h & 0xFFFF) as f32 / 65535.0
}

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
    /// Le bras qui tient la Pierre du Néant
    arm: Option<HeroArm>,
    /// Bras levé (0 à 1), et éclat de la Pierre au clic sur « Solo » (1 puis s'éteint)
    raise: f32,
    flash: f32,
    last_page: MenuPage,
    fireflies: Vec<Vec3>,
    /// Œil, avant, droite, haut, tan(fov / 2) et rapport largeur / hauteur de la caméra
    camera: Option<(Vec3, Vec3, Vec3, Vec3, f32, f32)>,
    cursor: [f32; 2],
    sounds: Vec<MenuSound>,
    owl_in: f32,
    crickets_in: f32,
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
            arm: None,
            raise: 0.0,
            flash: 0.0,
            last_page: MenuPage::Main,
            fireflies: Vec::new(),
            camera: None,
            cursor: [0.0; 2],
            sounds: Vec::new(),
            owl_in: 7.0,
            crickets_in: 2.0,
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
        let (models, arm) = place_models(&anchors);
        self.models = Some(models);
        self.arm = arm;
        self.fireflies.clear();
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
        aspect: f32,
        solo_hovered: bool,
    ) -> Option<(CinematicView, Vec3, f32, [[f32; 4]; 8])> {
        let anchors = self.anchors.as_ref()?;
        let step = dt.clamp(0.0, 0.1);
        let before = self.clock;
        self.clock += step;
        self.cursor = cursor_norm;

        // La Pierre se lève au survol de « Solo », et éclate au clic
        if page == MenuPage::Singleplayer && self.last_page == MenuPage::Main {
            self.flash = 1.0;
        }
        self.last_page = page;
        self.flash = (self.flash - step * 0.8).max(0.0);
        let raise_goal = if solo_hovered || page == MenuPage::Singleplayer { 1.0 } else { 0.0 };
        self.raise += (raise_goal - self.raise) * (1.0 - (-step * 4.0).exp());

        // Sons : grondement à chaque onde, hulotte et grillons de temps en temps
        let wave_index = |t: f32| ((t - WAVE_FIRST) / WAVE_PERIOD).floor();
        if wave_index(self.clock) > wave_index(before) {
            self.sounds.push(MenuSound::Rumble);
        }
        self.owl_in -= step;
        if self.owl_in <= 0.0 {
            self.sounds.push(MenuSound::Owl);
            self.owl_in = 16.0 + 18.0 * rand01(self.clock.to_bits());
        }
        self.crickets_in -= step;
        if self.crickets_in <= 0.0 {
            self.sounds.push(MenuSound::Crickets);
            self.crickets_in = 2.5 + 4.5 * rand01(self.clock.to_bits() ^ 0x55);
        }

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
        let fwd = (target - eye).normalize_or(Vec3::X);
        let cam_right = fwd.cross(Vec3::Y).normalize_or(Vec3::Z);
        let cam_up = cam_right.cross(fwd);
        self.camera = Some((eye, fwd, cam_right, cam_up, (fov_deg.to_radians() * 0.5).tan(), aspect.max(0.1)));
        self.update_fireflies(step);
        let anchors = self.anchors.as_ref()?;
        let lights = self.dynamic_lights(anchors);
        Some((view, anchors.hero_seat, self.smooth_sky_time, lights))
    }

    /// Sons à jouer depuis l'image précédente
    pub(crate) fn take_sounds(&mut self) -> Vec<MenuSound> {
        std::mem::take(&mut self.sounds)
    }

    /// Temps écoulé dans l'onde violette en cours (`None` entre deux ondes)
    fn wave(&self) -> Option<f32> {
        let t = self.clock - WAVE_FIRST;
        (t >= 0.0).then(|| t.rem_euclid(WAVE_PERIOD)).filter(|t| *t < WAVE_SECONDS)
    }

    /// Respiration de la Pierre, de 0 à 1
    fn breath(&self) -> f32 {
        0.5 + 0.5 * (self.clock * std::f32::consts::TAU / 3.6).sin()
    }

    /// Où brille la Pierre du héros, bras levé ou non
    fn crystal(&self) -> Option<Vec3> {
        let arm = self.arm.as_ref()?;
        arm.crystal.map(|c| arm.place_upright(c, self.raise))
    }

    /// Point de la scène sous la souris, à `distance` blocs de l'œil
    fn cursor_point(&self, distance: f32) -> Option<Vec3> {
        let (eye, fwd, right, up, t, aspect) = self.camera?;
        let b = self.anchors.as_ref()?.block;
        let dir = (fwd + right * (self.cursor[0] * t * aspect) - up * (self.cursor[1] * t)).normalize_or(fwd);
        Some(eye + dir * distance * b)
    }

    /// Les lucioles suivent la souris
    fn update_fireflies(&mut self, dt: f32) {
        let Some(anchors) = self.anchors.as_ref() else { return };
        let (fire, b) = (anchors.campfire, anchors.block);
        let homes: Vec<Vec3> = (0..FIREFLIES)
            .map(|i| {
                let a = i as f32 * 2.399 + 0.4;
                let r = 2.5 + 4.5 * rand01(i as u32 * 7 + 1);
                fire + vec3(a.cos() * r + 2.0, 1.4 + 2.2 * rand01(i as u32 * 13 + 5), a.sin() * r) * b
            })
            .collect();
        if self.fireflies.len() != FIREFLIES {
            self.fireflies = homes.clone();
        }
        let mouse = self.cursor_point(9.0);
        for (i, &home) in homes.iter().enumerate() {
            let mut goal = home;
            if let Some(m) = mouse {
                let a = i as f32 * 2.399 + self.clock * (0.3 + 0.05 * i as f32);
                let ring = vec3(a.cos(), (a * 1.3).sin() * 0.6, a.sin()) * (1.2 + 0.8 * rand01(i as u32 * 31)) * b;
                goal = goal.lerp(m + ring, 0.55);
            }
            let speed = 1.2 + 0.8 * rand01(i as u32 * 3 + 2);
            let p = &mut self.fireflies[i];
            *p += (goal - *p) * (1.0 - (-dt * speed).exp());
        }
    }

    /// 1 en pleine nuit, 0 à l'heure dorée des onglets graphiques
    pub(crate) fn night_weight(&self) -> f32 {
        let span = (GOLDEN_HOUR_TIME - NIGHT_FULL_MOON_TIME).abs();
        let from_night = ((self.smooth_sky_time - NIGHT_FULL_MOON_TIME + 600.0).rem_euclid(1200.0) - 600.0).abs();
        (1.0 - from_night / span).clamp(0.0, 1.0)
    }

    /// Où en est l'onde violette au point `at` : 1 quand elle y passe, 0 loin d'elle
    fn wave_touch(&self, at: Vec3) -> f32 {
        let (Some(w), Some(anchors)) = (self.wave(), self.anchors.as_ref()) else { return 0.0 };
        let reach = w / WAVE_SECONDS * WAVE_REACH;
        let d = (at - anchors.hero_seat).with_y(0.0).length() / anchors.block;
        (1.0 - (d - reach).abs() / 1.8).clamp(0.0, 1.0)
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
        // L'onde de la Pierre les teinte de violet en passant
        let touch = self.wave_touch(anchors.glowbells);
        let cyan = Vec3::new(0.16, 0.62, 0.85);
        let violet = Vec3::new(0.62, 0.22, 1.1);
        let c = cyan.lerp(violet, touch) * glow_pulse * (1.0 + 0.6 * touch);
        lights[4] = [glow.x, glow.y, glow.z, 5.2 * b];
        lights[5] = [c.x, c.y, c.z, 0.0];

        // 3 : Lueur violette de la Pierre du Néant que tient le héros
        let void_pos = self.crystal().unwrap_or(anchors.void_stone.center + Vec3::Y * (0.4 * b));
        // La Pierre respire ; l'onde, le bras levé et le clic la font briller plus fort
        let surge = self.wave().map_or(0.0, |w| (1.0 - w / WAVE_SECONDS).powi(2));
        let void_pulse = 0.75 + 0.35 * self.breath() + 1.2 * surge + 0.15 * self.raise + 2.0 * self.flash;
        lights[6] =
            [void_pos.x, void_pos.y, void_pos.z, (2.2 + 1.2 * self.breath() + 3.0 * surge + 0.8 * self.raise + 4.0 * self.flash) * b];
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
        // Le bras qui tient la Pierre, levé ou non
        if let Some(arm) = self.arm.as_ref() {
            for g in &arm.groups {
                let mut out = BatchGroup { texture: g.texture, vertices: Vec::new(), uvs: Vec::new() };
                if g.upright {
                    add_triangles(&mut out, g.color, g.emission, &g.triangles, &|p| arm.place_upright(p, self.raise));
                } else {
                    add_triangles(&mut out, g.color, g.emission, &g.triangles, &|p| arm.place(p, self.raise));
                }
                let texture =
                    g.texture.and_then(|file| menu_models::texture(file).map(|t| state.villager_texture(SheetSource::Fixed(file, t))));
                let base = frame.vertices.len() as u32;
                let start = frame.indices.len() as u32;
                frame.indices.extend(base..base + out.vertices.len() as u32);
                frame.vertices.extend(out.vertices);
                frame.uvs.extend(out.uvs);
                frame.draws.push((texture, start..frame.indices.len() as u32));
            }
        }
        // La silhouette encapuchonnée qui traverse le fond des bois
        if let Some((pose, _)) = self.hooded() {
            let base = frame.vertices.len() as u32;
            let start = frame.indices.len() as u32;
            push_hooded(&pose, &mut frame.vertices);
            let n = frame.vertices.len() as u32 - base;
            frame.uvs.extend(std::iter::repeat_n([0.0, 0.0], n as usize));
            frame.indices.extend(base..base + n);
            frame.draws.push((None, start..frame.indices.len() as u32));
        }
        self.push_fox(state, &mut frame);
        frame
    }

    /// Le renard-esprit, translucide, qui respire et regarde autour de lui, et son halo
    fn push_fox(&self, state: &mut State, frame: &mut CreatureFrame) {
        let (Some(anchors), Some(fox)) = (self.anchors.as_ref(), menu_models::model("renard-esprit")) else { return };
        let (r, b, t) = (anchors.base_radius, anchors.block, self.clock);
        let turn = Quat::from_rotation_y(FOX_YAW);
        let parts = fox_pose(fox, t);
        let place = |part: Option<usize>, p: Vec3| {
            let p = part.map_or(p, |i| parts[i].transform_point3(p));
            local_to_world(FOX_FOOT + turn * p, r, b)
        };
        let glow = FOX_GLOW * (1.0 + 0.12 * (t * 1.7).sin());
        for g in &fox.groups {
            let mut out = BatchGroup { texture: g.texture, vertices: Vec::new(), uvs: Vec::new() };
            add_triangles(&mut out, g.color, if g.glow { glow } else { 0.0 }, &g.triangles, &|p| place(g.part, p));
            let texture =
                g.texture.and_then(|file| menu_models::texture(file).map(|t| state.villager_texture(SheetSource::Fixed(file, t))));
            let base = frame.vertices.len() as u32;
            let start = frame.indices.len() as u32;
            frame.indices.extend(base..base + out.vertices.len() as u32);
            frame.vertices.extend(out.vertices);
            frame.uvs.extend(out.uvs);
            frame.ghosts.push((texture, start..frame.indices.len() as u32));
        }
        // Halo : coques gonflées autour de chaque partie, de plus en plus pâles
        let centres = part_centres(fox);
        let k = FOX_HALO * (1.0 + 0.2 * (t * 1.7).sin());
        let start = frame.indices.len() as u32;
        for (grow, share) in [(0.03, 0.45), (0.07, 0.33), (0.12, 0.22)] {
            let c = FOX_HALO_RGB * (k * share);
            for g in &fox.groups {
                let centre = g.part.map_or(Vec3::ZERO, |i| centres[i]);
                let centre_world = place(g.part, centre);
                for tri in &g.triangles {
                    let w = tri.map(|(p, _)| place(g.part, p + (p - centre).normalize_or_zero() * grow));
                    let mut n = (w[1] - w[0]).cross(w[2] - w[0]).normalize_or_zero();
                    if n.dot((w[0] + w[1] + w[2]) / 3.0 - centre_world) < 0.0 {
                        n = -n;
                    }
                    let base = frame.vertices.len() as u32;
                    for p in w {
                        frame.vertices.push(PlanetVertex {
                            position: p.to_array(),
                            normal: n.to_array(),
                            color: [c.x, c.y, c.z, 1.0],
                            texture: PlanetVertex::UNTEXTURED,
                            light: 0.0,
                        });
                        frame.uvs.push([0.5, 0.5]);
                    }
                    frame.indices.extend(base..base + 3);
                }
            }
        }
        frame.halo = start..frame.indices.len() as u32;
    }

    /// Pose de la silhouette encapuchonnée (pied, avant, droite, côté d'un bloc), et force de
    /// ses yeux quand elle regarde la caméra ; `None` quand elle n'est pas là
    fn hooded(&self) -> Option<(HoodedPose, f32)> {
        let anchors = self.anchors.as_ref()?;
        let t = self.clock - HOODED_FIRST;
        if t < 0.0 {
            return None;
        }
        let t = t.rem_euclid(HOODED_PERIOD);
        let (z0, z_stop, z1) = (12.0, 22.5, 35.0);
        // Marche, s'arrête, se tourne vers la caméra, la fixe, se détourne, repart
        let (z, look) = match t {
            t if t < 7.0 => (z0 + (z_stop - z0) * t / 7.0, 0.0),
            t if t < 11.5 => {
                let k = (t - 7.0) / 4.5;
                (z_stop, (k * std::f32::consts::PI).sin().powf(0.4))
            }
            t if t < 22.0 => (z_stop + (z1 - z_stop) * (t - 11.5) / 10.5, 0.0),
            _ => return None,
        };
        let b = anchors.block;
        let walking = look == 0.0;
        let bob = if walking { (t * 6.0).sin().abs() * 0.05 } else { 0.0 };
        let foot = local_to_world(vec3(HOODED_X, GROUND_TOP + bob, z), anchors.base_radius, b);
        // De profil en marchant (vers +z), face à la caméra (-x) quand elle s'arrête
        let walk_dir = Vec3::Z;
        let face_dir = -Vec3::X;
        let forward = walk_dir.lerp(face_dir, look.min(1.0)).normalize_or(walk_dir);
        let right = forward.cross(Vec3::Y).normalize_or(Vec3::X);
        let sway = if walking { (t * 3.0).sin() * 0.04 } else { 0.0 };
        Some((HoodedPose { foot, forward, right, block: b, sway }, look))
    }

    /// Les feux de camp, dessinés avec les flammes des feux du jeu
    pub(crate) fn placed_fires(&self) -> Vec<PlacedFire> {
        let Some(anchors) = self.anchors.as_ref() else {
            return Vec::new();
        };
        let b = anchors.block;
        let main = PlacedFire { foot: anchors.campfire, block: b, level: 1.0, size: 0.72, width: 0.85, variant: 0 };
        let companions = anchors.companion_fires.iter().enumerate().map(|(i, &foot)| PlacedFire {
            foot,
            block: b,
            level: 0.9,
            size: 0.55,
            width: 0.65,
            variant: i + 1,
        });
        std::iter::once(main).chain(companions).collect()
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
        self.push_fireflies(eye, out);
        push_site_quads(&anchors.void_stone, 1, t, eye, b, out);
        let touches: Vec<f32> =
            MUSHROOM_CAPS.iter().map(|(dx, dz, _)| self.wave_touch(anchors.glowbells + vec3(*dx, 0.0, *dz) * b)).collect();
        push_mushroom_glow(anchors.glowbells, b, t, eye, &touches, out);
        if let Some(c) = self.crystal() {
            let swell = 0.7 + 0.35 * self.breath() + 0.5 * self.raise + 2.0 * self.flash;
            push_crystal_glow(c, b, t, eye, swell, out);
        }
        push_mist(anchors, t, out);
        push_forest_eyes(anchors, t, eye, out);
        if let Some((pose, look)) = self.hooded().filter(|(_, look)| *look > 0.05) {
            push_hooded_eyes(&pose, look, eye, out);
        }
        push_ruin_glow(anchors, t, eye, out);
        // Petite lueur bleue au sol, devant les pattes du renard
        let paws = local_to_world(FOX_FOOT + Quat::from_rotation_y(FOX_YAW) * vec3(0.0, 0.03, 0.5), anchors.base_radius, b);
        let up = paws.normalize_or(Vec3::Y);
        let (east, north) = tangent_frame(up);
        let pulse = 1.0 + 0.12 * (t * 1.7).sin();
        out.push(fx(paws, east * (0.55 * b), north * (0.55 * b), FOX_HALO_RGB, 0.35 * pulse, 0.0, 1.5, 1.0, t, FX_GLOW));
        if self.night_weight() > 0.3 {
            self.push_moon_veil(out);
            self.push_falling_star(out);
        }
    }
}

impl MenuScene {
    /// Lucioles : de petits points qui s'allument et s'éteignent en douceur
    fn push_fireflies(&self, eye: Vec3, out: &mut Vec<EffectQuad>) {
        let Some(anchors) = self.anchors.as_ref() else { return };
        let (b, t) = (anchors.block, self.clock);
        for (i, &base) in self.fireflies.iter().enumerate() {
            let phase = t * 0.75 + i as f32 * 1.7;
            let wobble = vec3((phase * 0.9).sin() * 0.3, (phase * 1.2).cos() * 0.2, (phase * 0.7 + 1.0).sin() * 0.3) * b;
            let p = base + wobble;
            let (u, v) = billboard_axes(p, eye, Vec3::Y);
            // Clignement lent et doux : longue lueur, courte extinction
            let blink = (0.5 + 0.5 * (phase * 1.3).sin()).powf(0.4);
            let alpha = blink;
            let rgb = if i % 3 != 2 { Vec3::new(1.3, 1.6, 0.5) } else { Vec3::new(0.5, 1.3, 1.8) };
            let size = 0.07 * b;
            out.push(fx(p, u * size, v * size, rgb, alpha, 0.0, 1.0, 1.0, t, FX_STAR));
            let halo = 0.22 * b;
            out.push(fx(p, u * halo, v * halo, rgb * 0.6, alpha * 0.5, 0.0, 1.0, 1.0, t, FX_GLOW));
        }
    }

    /// Un voile de nuage fin qui passe lentement devant la Lune
    fn push_moon_veil(&self, out: &mut Vec<EffectQuad>) {
        let (Some((eye, ..)), Some(anchors)) = (self.camera, self.anchors.as_ref()) else { return };
        let b = anchors.block;
        let sun = crate::renderer::compute_sun_dir(self.smooth_sky_time);
        let (moon, _) = crate::renderer::compute_moon_data(self.smooth_sky_time, sun);
        let centre = eye + moon * (150.0 * b);
        let side = moon.cross(Vec3::Y).normalize_or(Vec3::X);
        let up = side.cross(moon).normalize_or(Vec3::Y);
        for i in 0..3 {
            let s = ((self.clock * 0.006 + i as f32 * 0.33).fract() - 0.5) * 2.0;
            let p = centre + side * (s * 26.0 * b) + up * ((i as f32 - 1.0) * 2.0 * b);
            let size = (9.0 + 3.0 * i as f32) * b;
            let erosion = 0.3 + 0.6 * s.abs().powf(1.5);
            out.push(fx(
                p,
                side * size * 1.5,
                up * size * 0.5,
                Vec3::new(0.3, 0.32, 0.42),
                0.8,
                erosion,
                1.3,
                0.1,
                self.clock + i as f32 * 11.0,
                FX_MIST,
            ));
        }
    }

    /// Un éclat du Néant qui file dans le ciel, toutes les dix secondes environ : il ralentit, et
    /// sa traînée se ronge depuis la queue
    fn push_falling_star(&self, out: &mut Vec<EffectQuad>) {
        let (Some((eye, fwd, right, up, ..)), Some(anchors)) = (self.camera, self.anchors.as_ref()) else { return };
        let b = anchors.block;
        let period = 10.0;
        let n = (self.clock / period).floor();
        let t = self.clock - n * period;
        let life = 1.6;
        if t > life {
            return;
        }
        let seed = n as u32;
        let start_dir = (fwd + up * (0.32 + 0.22 * rand01(seed)) + right * (-0.75 + 0.7 * rand01(seed ^ 9))).normalize_or(fwd);
        let motion = (right * 0.85 - up * (0.3 + 0.2 * rand01(seed ^ 5))).normalize_or(right);
        let x = t / life;
        let travel = ease_out(x / 0.75);
        let head = eye + start_dir * (140.0 * b) + motion * (travel * 50.0 * b);
        let length = 14.0 * b * (x * 5.0).min(1.0);
        let violet = n as i64 % 2 == 0;
        let rgb = if violet { Vec3::new(1.5, 0.8, 2.8) } else { Vec3::new(2.2, 2.0, 2.5) };
        let mid = head - motion * (length * 0.5);
        let across = motion.cross(mid - eye).normalize_or_zero() * 0.3 * b;
        out.push(fx(mid, across, motion * length * 0.5, rgb, 1.0, x.powf(1.5), 2.0, 1.0, t, FX_TRAIL));
        let (u, v) = billboard_axes(head, eye, Vec3::Y);
        let r = 1.4 * b * (1.0 - x * 0.6);
        out.push(fx(head, u * r, v * r, rgb, 1.0 - x.powf(2.0), 0.0, 1.0, 1.0, t, FX_STAR));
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

/// Cœur de la lueur du Néant entre les piliers de la ruine
const RUIN_GLOW: Vec3 = vec3(44.5, GROUND_TOP + 2.5, 21.5);

/// Feux de camp lointains dans les bois (visibles sur 03 · Multijoueur)
const COMPANION_FEET: [Vec3; 2] = [vec3(31.5, GROUND_TOP, 19.5), vec3(33.5, GROUND_TOP, 28.5)];

/// Le renard-esprit, assis sur un bloc moussu derrière la tente, de profil (image de référence)
const FOX_FOOT: Vec3 = vec3(21.5, GROUND_TOP + 1.0, 17.5);
const FOX_YAW: f32 = -2.05;
/// Éclat du renard, et force et couleur (#7fd0ff) de son halo
const FOX_GLOW: f32 = 1.4;
const FOX_HALO: f32 = 0.4;
const FOX_HALO_RGB: Vec3 = vec3(0.498, 0.816, 1.0);

/// Les accessoires du campement : modèle et pied dans le diorama
const CAMP_PROPS: [(&str, Vec3); 14] = [
    ("feu-de-camp", FIRE_FOOT),
    ("cercle-pierres", FIRE_FOOT),
    ("arbre-geant", vec3(62.0, GROUND_TOP, 21.0)),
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

/// Ajoute des triangles placés par `place` à un lot
/// `emission` : éclat propre (matières `_lumiere`), passé au shader dans l'opacité du sommet
fn add_triangles(
    out: &mut BatchGroup,
    color: [f32; 3],
    emission: f32,
    triangles: &[[(Vec3, [f32; 2]); 3]],
    place: &dyn Fn(Vec3) -> Vec3,
) {
    let alpha = 1.0 - (emission / 4.0).clamp(0.0, 1.0);
    for tri in triangles {
        let w = tri.map(|(p, _)| place(p));
        let normal = (w[1] - w[0]).cross(w[2] - w[0]).normalize_or_zero().to_array();
        for (k, (_, uv)) in tri.iter().enumerate() {
            out.vertices.push(PlanetVertex {
                position: w[k].to_array(),
                normal,
                color: [color[0], color[1], color[2], alpha],
                texture: PlanetVertex::UNTEXTURED,
                light: 0.0,
            });
            out.uvs.push(*uv);
        }
    }
}

/// Ajoute les triangles d'un modèle placé par `place`
fn add_model(groups: &mut Vec<BatchGroup>, model: &Model, place: &dyn Fn(Vec3) -> Vec3) {
    for g in &model.groups {
        let mut out = BatchGroup { texture: g.texture, vertices: Vec::new(), uvs: Vec::new() };
        // L'écorce de l'arbre géant luit à peine : sa silhouette se détache du ciel noir
        let emission = match (g.glow, model.name) {
            (true, name) => glow_of(name),
            (false, "arbre-geant") => 0.25,
            _ => 0.0,
        };
        add_triangles(&mut out, g.color, emission, &g.triangles, place);
        groups.push(out);
    }
}

/// Éclat propre des matières `_lumiere` de chaque modèle
fn glow_of(name: &str) -> f32 {
    match name {
        "arbre-geant" => 1.6,
        "tente" | "epee" => 1.3,
        "lanterne" => 1.0,
        "champignons-luisants" => 0.9,
        "feu-de-camp" => 0.8,
        // La Pierre du héros : sa lumière et ses effets la font déjà briller
        "heros" => 0.4,
        _ => 0.0,
    }
}

/// Pose d'attente du renard-esprit à l'instant `t` (réglages validés sur le visualiseur) : une
/// transformation par partie, dans le repère du modèle
fn fox_pose(fox: &Model, t: f32) -> Vec<Mat4> {
    use std::f32::consts::PI;
    let ease = |x: f32| if x <= 0.0 || x >= 1.0 { 0.0 } else { (PI * x).sin().powi(2) };
    let twitch = |period: f32, offset: f32| {
        let x = ((t + offset) % period) / 0.35;
        if x < 1.0 { (PI * x).sin() * (1.0 - x) } else { 0.0 }
    };
    let breath = (t * 2.2).sin();
    let tilt = ease(((t % 9.0) - 6.0) / 1.6);
    let local = |name: &str| -> (Vec3, Quat, Vec3) {
        match name {
            "corps" => (Vec3::ZERO, Quat::IDENTITY, vec3(1.0 - 0.006 * breath, 1.0 + 0.014 * breath, 1.0 - 0.006 * breath)),
            "tete" => (
                Vec3::Y * (0.006 * breath),
                Quat::from_euler(
                    EulerRot::XYZ,
                    0.03 * (t * 0.9).sin() - 0.06 * tilt,
                    0.15 * (t * 0.45).sin() + 0.04 * (t * 1.1).sin(),
                    0.18 * tilt,
                ),
                Vec3::ONE,
            ),
            "oreille_g" => (Vec3::ZERO, Quat::from_rotation_z(0.3 * twitch(3.1, 0.0)), Vec3::ONE),
            "oreille_d" => (Vec3::ZERO, Quat::from_rotation_z(-0.3 * twitch(4.3, 1.7)), Vec3::ONE),
            "queue" => (
                Vec3::ZERO,
                Quat::from_euler(EulerRot::XYZ, 0.03 * (t * 2.2).sin(), 0.14 * (t * 1.1).sin(), 0.02 * (t * 1.1 + 1.0).sin()),
                Vec3::ONE,
            ),
            "etincelles" => (Vec3::Y * (0.015 * (t * 1.5).sin()), Quat::from_rotation_y(t * 0.2), Vec3::ONE),
            _ => (Vec3::ZERO, Quat::IDENTITY, Vec3::ONE),
        }
    };
    let own: Vec<Mat4> = fox
        .parts
        .iter()
        .map(|p| {
            let (shift, turn, scale) = local(&p.name);
            Mat4::from_translation(p.pivot + shift) * Mat4::from_scale_rotation_translation(scale, turn, Vec3::ZERO) * Mat4::from_translation(-p.pivot)
        })
        .collect();
    (0..fox.parts.len())
        .map(|i| {
            let mut m = own[i];
            let mut parent = fox.parts[i].parent;
            while let Some(j) = parent {
                m = own[j] * m;
                parent = fox.parts[j].parent;
            }
            m
        })
        .collect()
}

/// Centre de chaque partie d'un modèle (milieu de sa boîte), d'où le halo se gonfle
fn part_centres(model: &Model) -> Vec<Vec3> {
    let mut bounds = vec![(Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)); model.parts.len()];
    for g in &model.groups {
        if let Some(i) = g.part {
            for (p, _) in g.triangles.iter().flatten() {
                bounds[i] = (bounds[i].0.min(*p), bounds[i].1.max(*p));
            }
        }
    }
    bounds.into_iter().map(|(lo, hi)| if lo.x <= hi.x { (lo + hi) * 0.5 } else { Vec3::ZERO }).collect()
}

/// Un triangle du héros appartient-il au bras qui tient la Pierre (ou à la Pierre) ?
fn in_arm(tri: &[(Vec3, [f32; 2]); 3], crystal: Option<Vec3>) -> bool {
    let c = (tri[0].0 + tri[1].0 + tri[2].0) / 3.0;
    let axis = ARM_HAND - ARM_PIVOT;
    let length = axis.length();
    let along = (c - ARM_PIVOT).dot(axis / length).clamp(0.1, length + 0.1);
    let near_arm = (c - (ARM_PIVOT + axis / length * along)).length() < 0.13 && (c - ARM_PIVOT).dot(axis) > 0.06 * length;
    near_arm || in_crystal(tri, crystal)
}

/// Un triangle du héros appartient-il à la Pierre ?
fn in_crystal(tri: &[(Vec3, [f32; 2]); 3], crystal: Option<Vec3>) -> bool {
    let c = (tri[0].0 + tri[1].0 + tri[2].0) / 3.0;
    crystal.is_some_and(|k| (c - k).length() < 0.26)
}

/// Place les modèles de la scène dans le monde ; le bras du héros qui tient la Pierre est mis à
/// part, pour qu'il puisse se lever
fn place_models(anchors: &DioramaAnchors) -> (ModelBatch, Option<HeroArm>) {
    let (r, b) = (anchors.base_radius, anchors.block);
    let mut groups = Vec::new();
    let feet = CAMP_PROPS.iter().copied().chain(COMPANION_FEET.iter().map(|&f| ("feu-de-camp", f)));
    for (name, foot) in feet {
        if let Some(model) = menu_models::model(name) {
            add_model(&mut groups, model, &|p| local_to_world(foot + p, r, b));
        }
    }
    // Le héros, modelé assis face au nord : tourné vers le feu
    let mut arm = None;
    if let Some(hero) = menu_models::model("heros") {
        let seat = anchors.hero_seat;
        let (east, north) = tangent_frame(seat.normalize_or(Vec3::Y));
        let forward = north * anchors.hero_yaw.cos() + east * anchors.hero_yaw.sin();
        let turn = Quat::from_rotation_arc(north, forward);
        let place = |p: Vec3| seat + turn * (p * b);
        let crystal = hero.glow_center();
        let mut moving = Vec::new();
        for g in &hero.groups {
            let (arm_tris, body): (Vec<_>, Vec<_>) = g.triangles.iter().partition(|t| in_arm(t, crystal));
            let mut out = BatchGroup { texture: g.texture, vertices: Vec::new(), uvs: Vec::new() };
            let emission = if g.glow { glow_of(hero.name) } else { 0.0 };
            add_triangles(&mut out, g.color, emission, &body, &place);
            groups.push(out);
            let (stone, limb): (Vec<_>, Vec<_>) = arm_tris.into_iter().partition(|t| in_crystal(t, crystal));
            for (upright, triangles) in [(false, limb), (true, stone)] {
                if !triangles.is_empty() {
                    moving.push(BatchGroupSource { upright, texture: g.texture, color: g.color, emission, triangles });
                }
            }
        }
        arm = Some(HeroArm { groups: moving, seat, turn, block: b, crystal });
    }
    (ModelBatch { groups }, arm)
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

    // 4 bis. Bloc moussu derrière la tente, où le renard-esprit est assis
    dio.set(FOX_FOOT.x as i32, GROUND_Y + 1, FOX_FOOT.z as i32, blk.dark_leaf);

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

    // 6 bis. Ruine d'un temple au fond des bois : deux piliers brisés, un linteau tombé, et la
    // lueur du Néant entre eux
    let (rx, rz) = (RUIN_GLOW.x as i32, RUIN_GLOW.z as i32);
    dio.fill_box(rx - 1, GROUND_Y + 1, rz - 3, rx + 1, GROUND_Y + 1, rz + 3, blk.basalt);
    for (dz, height) in [(-2, 8), (2, 6)] {
        dio.fill_box(rx, GROUND_Y + 2, rz + dz, rx, GROUND_Y + 1 + height, rz + dz, blk.hard_stone_cut);
    }
    dio.fill_box(rx, GROUND_Y + 9, rz - 3, rx, GROUND_Y + 9, rz - 1, blk.hard_stone_cut);
    dio.set(rx + 1, GROUND_Y + 2, rz + 3, blk.hard_stone_cut);
    dio.set(rx - 1, GROUND_Y + 2, rz + 1, blk.void_rock);
    dio.set(rx, GROUND_Y + 2, rz, blk.void_rock);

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
        // (bas, pour laisser voir le ciel, ses aurores et l'arbre géant au loin)
        (35, 18, 11),
        (37, 21, 9),
        (38, 26, 10),
        (36, 30, 11),
        (34, 35, 12),
        (41, 28, 10),
        (39, 34, 9),
        (31, 24, 8),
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

/// Ralentit en fin de course
fn ease_out(x: f32) -> f32 {
    1.0 - (1.0 - x.clamp(0.0, 1.0)).powi(3)
}

/// Un effet « de studio » (`KIND_FX`) : tache de bruit rongée par `erosion`, colorée selon son
/// intensité ; `glow` : part ajoutée à la lumière (1 : lueur, 0 : voile)
#[allow(clippy::too_many_arguments)]
fn fx(c: Vec3, u: Vec3, v: Vec3, rgb: Vec3, alpha: f32, erosion: f32, scale: f32, glow: f32, time: f32, mode: f32) -> EffectQuad {
    EffectQuad {
        center: [c.x, c.y, c.z, KIND_FX as f32],
        axis_u: u.extend(erosion.clamp(0.0, 1.0)).to_array(),
        axis_v: v.extend(scale).to_array(),
        color: [rgb.x, rgb.y, rgb.z, alpha.clamp(0.0, 1.0)],
        extra: [255.0, glow, time, mode],
    }
}

/// Le feu : halo chaud au sol, braises qui jaillissent puis ralentissent en refroidissant, fumée
/// qui se ronge en montant (les flammes sont celles des feux du jeu)
fn push_campfire_fx(center: Vec3, b: f32, time: f32, eye: Vec3, scale: f32, out: &mut Vec<EffectQuad>) {
    let (u, v) = billboard_axes(center, eye, Vec3::Y);
    let breathe = 0.92 + 0.05 * (time * 5.3).sin() + 0.03 * (time * 11.7).sin();
    let r = 1.6 * b * scale * breathe;
    let c = center + Vec3::Y * (0.35 * b * scale);
    out.push(fx(c, u * r, v * r * 0.8, Vec3::new(1.5, 0.55, 0.15), 0.35, 0.05, 1.5, 1.0, time, FX_GLOW));

    // Braises : chacune sa vie, sa vitesse et sa taille ; jaillit vite, ralentit, refroidit
    for i in 0..14 {
        let k = i as u32;
        let life = 1.4 + 1.2 * rand01(k * 7 + 1);
        let age = (time + rand01(k * 13 + 3) * 10.0) % life;
        let x = age / life;
        let seed = ((time + rand01(k * 13 + 3) * 10.0) / life).floor() as u32 ^ k;
        let a = rand01(seed * 31 + 5) * std::f32::consts::TAU;
        let spread = 0.15 + 0.5 * rand01(seed * 17 + 9);
        let rise = (1.2 + 2.6 * rand01(seed * 11 + 2)) * ease_out(x);
        let wander = (time * 3.0 + i as f32).sin() * 0.15 * x;
        let p = center + vec3(a.cos() * spread * x + wander, 0.4 + rise, a.sin() * spread * x) * b * scale;
        let (pu, pv) = billboard_axes(p, eye, Vec3::Y);
        let size = (0.05 + 0.05 * rand01(seed * 3)) * b * scale * (1.0 - 0.6 * x);
        let hot = Vec3::new(2.6, 1.6, 0.6).lerp(Vec3::new(1.6, 0.35, 0.08), x);
        let blink = 0.75 + 0.25 * (time * 23.0 + i as f32 * 1.7).sin();
        out.push(fx(p, pu * size, pv * size, hot, (1.0 - x).powf(0.5) * blink, 0.0, 1.0, 1.0, time, FX_STAR));
    }

    // Fumée : de grandes volutes sombres qui montent, s'élargissent et se rongent
    for i in 0..5 {
        let life = 6.0;
        let age = (time + i as f32 * life / 5.0) % life;
        let x = age / life;
        let drift = (time * 0.3 + i as f32 * 1.3).sin() * 0.8 * x;
        let p = center + Vec3::Y * ((1.6 + ease_out(x) * 4.5) * b * scale) + u * (drift * b * scale);
        let (pu, pv) = billboard_axes(p, eye, Vec3::Y);
        let size = (0.7 + 1.6 * x) * b * scale;
        let erosion = 0.15 + 0.85 * x.powf(1.4);
        out.push(fx(
            p,
            pu * size,
            pv * size,
            Vec3::new(0.12, 0.12, 0.14),
            0.55 * (x * 6.0).min(1.0),
            erosion,
            1.4,
            0.0,
            time + i as f32 * 7.0,
            FX_MIST,
        ));
    }
}

/// Chapeaux des champignons luisants : décalage (x, z) et hauteur, en blocs
const MUSHROOM_CAPS: [(f32, f32, f32); 6] =
    [(-0.01, -0.01, 0.33), (0.26, 0.21, 0.215), (-0.2, 0.3, 0.175), (0.39, -0.255, 0.25), (-0.34, -0.16, 0.135), (0.15, 0.56, 0.115)];

/// Halos cyan au-dessus des champignons luisants, violets quand l'onde de la Pierre passe
fn push_mushroom_glow(at: Vec3, b: f32, time: f32, eye: Vec3, touches: &[f32], out: &mut Vec<EffectQuad>) {
    for (i, (dx, dz, h)) in MUSHROOM_CAPS.iter().enumerate() {
        let touch = touches.get(i).copied().unwrap_or(0.0);
        let p = at + vec3(*dx, *h + 0.04, *dz) * b;
        let (u, v) = billboard_axes(p, eye, Vec3::Y);
        let r = (0.2 + 0.35 * h) * b * (0.92 + 0.08 * (time * 1.3 + i as f32).sin()) * (1.0 + 0.4 * touch);
        let c = Vec3::new(0.2, 0.75, 1.3).lerp(Vec3::new(0.9, 0.3, 1.7), touch);
        out.push(fx(p, u * r, v * r, c, 0.5 + 0.3 * touch, 0.0, 2.0, 1.0, time + i as f32, FX_GLOW));
    }
}

/// Lueur de la Pierre du Néant tenue par le héros, et éclats qui s'en détachent et se rongent
fn push_crystal_glow(c: Vec3, b: f32, time: f32, eye: Vec3, swell: f32, out: &mut Vec<EffectQuad>) {
    let (u, v) = billboard_axes(c, eye, Vec3::Y);
    let r = 0.45 * b * swell;
    out.push(fx(c, u * r, v * r, Vec3::new(0.6, 0.22, 1.4), 0.45, 0.05, 2.5, 1.0, time, FX_GLOW));
    for i in 0..5 {
        let life = 2.2;
        let age = (time + i as f32 * life / 5.0) % life;
        let x = age / life;
        let a = i as f32 * 2.4 + time * 0.6;
        let p = c + vec3(a.cos() * 0.25 * ease_out(x), 0.1 + 0.5 * ease_out(x), a.sin() * 0.25 * ease_out(x)) * b;
        let (pu, pv) = billboard_axes(p, eye, Vec3::Y);
        let size = 0.06 * b * (1.0 - 0.5 * x);
        out.push(fx(p, pu * size, pv * size, Vec3::new(1.4, 0.7, 2.4), 1.0 - x, 0.0, 1.0, 1.0, time, FX_STAR));
    }
}

/// Brume au ras du sol : des nappes couchées (elles ne coupent pas le sol), qui dérivent et se
/// rongent lentement
fn push_mist(anchors: &DioramaAnchors, time: f32, out: &mut Vec<EffectQuad>) {
    let b = anchors.block;
    for i in 0..12 {
        let k = i as u32;
        let x = 18.0 + 24.0 * rand01(k * 17 + 3);
        let z = 9.0 + (rand01(k * 29 + 7) * 30.0 + time * (0.08 + 0.06 * rand01(k))) % 30.0;
        let p = local_to_world(vec3(x, GROUND_TOP + 0.2 + 0.25 * rand01(k * 5), z), anchors.base_radius, b);
        let size = (4.0 + 3.0 * rand01(k * 11)) * b;
        // Naît et s'efface en se rongeant, aux bouts de sa course et au fil du temps
        let ends = ((z - 9.0) / 30.0 * std::f32::consts::PI).sin();
        let erosion = 0.25 + 0.2 * (time * 0.1 + i as f32).sin() + 0.5 * (1.0 - ends);
        out.push(fx(
            p,
            Vec3::X * size,
            Vec3::Z * size,
            Vec3::new(0.2, 0.18, 0.32),
            0.5,
            erosion,
            1.6,
            0.15,
            time + i as f32 * 13.0,
            FX_MIST,
        ));
    }
}

/// Des yeux qui s'allument doucement dans les bois, clignent, puis s'éteignent
fn push_forest_eyes(anchors: &DioramaAnchors, time: f32, eye: Vec3, out: &mut Vec<EffectQuad>) {
    const EYES: [(f32, f32, f32, f32, bool); 4] =
        [(36.6, 6.2, 31.8, 17.0, false), (37.8, 6.6, 17.2, 13.0, true), (40.5, 5.8, 23.0, 19.0, false), (33.8, 5.6, 33.4, 23.0, false)];
    let b = anchors.block;
    for (i, (x, y, z, period, violet)) in EYES.into_iter().enumerate() {
        let t = (time + i as f32 * 5.3) % period;
        let shown = 4.5;
        if t > shown {
            continue;
        }
        let fade = ease_out(t / 1.2) * ease_out((shown - t) / 0.8);
        let blink = 1.0 - (1.0 - ((t - 2.2).abs() / 0.12).min(1.0)) * 0.9;
        let p = local_to_world(vec3(x, y, z), anchors.base_radius, b);
        let (u, v) = billboard_axes(p, eye, Vec3::Y);
        let rgb = if violet { Vec3::new(1.4, 0.45, 2.4) } else { Vec3::new(2.2, 1.4, 0.3) };
        for side in [-1.0, 1.0] {
            let q = p + u * (side * 0.11 * b);
            out.push(fx(q, u * 0.09 * b, v * 0.06 * b * blink, rgb, fade, 0.0, 1.0, 1.0, time, FX_GLOW));
        }
    }
}

/// Pose de la silhouette encapuchonnée
struct HoodedPose {
    foot: Vec3,
    forward: Vec3,
    right: Vec3,
    block: f32,
    sway: f32,
}

/// La silhouette : une grande cape qui s'évase vers le bas et un capuchon pointu, presque noirs
fn push_hooded(pose: &HoodedPose, out: &mut Vec<PlanetVertex>) {
    let (f, r, b) = (pose.forward, pose.right, pose.block);
    let up = Vec3::Y;
    let color = [0.05, 0.04, 0.065, 1.0];
    // (largeur, profondeur, bas, haut, avancée), en blocs
    let boxes: [(f32, f32, f32, f32, f32); 6] = [
        (0.66, 0.52, 0.0, 0.45, 0.0),
        (0.58, 0.46, 0.45, 0.95, 0.0),
        (0.54, 0.42, 0.95, 1.42, 0.02),
        (0.42, 0.44, 1.42, 1.82, 0.05),
        (0.3, 0.3, 1.82, 1.96, -0.04),
        (0.16, 0.16, 1.96, 2.04, -0.09),
    ];
    for (k, (w, d, y0, y1, ahead)) in boxes.into_iter().enumerate() {
        let lean = pose.sway * (y0 + y1) * 0.5;
        let centre = pose.foot + (up * ((y0 + y1) * 0.5) + f * ahead + r * lean) * b;
        let half = [r * (w * 0.5 * b), up * ((y1 - y0) * 0.5 * b), f * (d * 0.5 * b)];
        let shade = if k == 3 { 0.6 } else { 1.0 };
        push_box(out, centre, half, [color[0] * shade, color[1] * shade, color[2] * shade, 1.0]);
    }
}

/// Un pavé : centre et ses trois demi-côtés
fn push_box(out: &mut Vec<PlanetVertex>, c: Vec3, half: [Vec3; 3], color: [f32; 4]) {
    for axis in 0..3 {
        for sign in [-1.0_f32, 1.0] {
            let n = half[axis] * sign;
            let (a, bb) = (half[(axis + 1) % 3], half[(axis + 2) % 3]);
            let o = c + n;
            let corners = [o - a - bb, o + a - bb, o + a + bb, o - a + bb];
            let normal = n.normalize_or_zero();
            // Faces tournées vers l'extérieur
            let flip = (a.cross(bb)).dot(n) < 0.0;
            let order: [usize; 6] = if flip { [0, 2, 1, 0, 3, 2] } else { [0, 1, 2, 0, 2, 3] };
            for i in order {
                out.push(PlanetVertex {
                    position: corners[i].to_array(),
                    normal: normal.to_array(),
                    color,
                    texture: PlanetVertex::UNTEXTURED,
                    light: 0.0,
                });
            }
        }
    }
}

/// Les yeux violets de la silhouette, quand elle regarde la caméra
fn push_hooded_eyes(pose: &HoodedPose, look: f32, eye: Vec3, out: &mut Vec<EffectQuad>) {
    let b = pose.block;
    let head = pose.foot + (Vec3::Y * 1.64 + pose.forward * 0.3) * b;
    let (u, v) = billboard_axes(head, eye, Vec3::Y);
    for side in [-1.0, 1.0] {
        let q = head + pose.right * (side * 0.08 * b);
        out.push(fx(q, u * 0.08 * b, v * 0.055 * b, Vec3::new(1.6, 0.45, 2.8), ease_out(look), 0.0, 1.0, 1.0, 0.0, FX_GLOW));
    }
}

/// Lueur du Néant entre les piliers de la ruine, au fond des bois, et poussières qui en montent
fn push_ruin_glow(anchors: &DioramaAnchors, time: f32, eye: Vec3, out: &mut Vec<EffectQuad>) {
    let b = anchors.block;
    let c = local_to_world(RUIN_GLOW, anchors.base_radius, b);
    let (u, v) = billboard_axes(c, eye, Vec3::Y);
    let pulse = 0.9 + 0.1 * (time * 0.9).sin();
    out.push(fx(c, u * 1.6 * b * pulse, v * 2.2 * b * pulse, Vec3::new(0.5, 0.15, 1.1), 0.4, 0.1, 1.8, 1.0, time, FX_GLOW));
    for i in 0..6 {
        let life = 5.0;
        let x = ((time + i as f32 * life / 6.0) % life) / life;
        let a = i as f32 * 2.4;
        let p = c + vec3(a.cos() * 0.8, -1.0 + ease_out(x) * 4.0, a.sin() * 0.8) * b;
        let (pu, pv) = billboard_axes(p, eye, Vec3::Y);
        let size = 0.07 * b;
        out.push(fx(p, pu * size, pv * size, Vec3::new(1.1, 0.4, 2.0), (x * std::f32::consts::PI).sin(), 0.0, 1.0, 1.0, time, FX_STAR));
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
            let (view, hero_seat, sky_time, lights) =
                scene.update(0.016, page, tab, [0.25, -0.15], 16.0 / 9.0, page == MenuPage::Main).unwrap();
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
