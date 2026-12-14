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
use crate::effects::{EffectQuad, KIND_BEAM, KIND_RING, KIND_SPRITE};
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

/// Indices des textures de particules dans `crate::effects::TEXTURES`
const TEX_SOFT: f32 = 0.0;
const TEX_SPARK: f32 = 1.0;
const TEX_SMOKE: f32 = 3.0;
const TEX_WISP: f32 = 16.0;
const TEX_STAR: f32 = 5.0;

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
/// Lucioles : autant que d'étoiles de la constellation de l'épée
const FIREFLIES: usize = 12;
/// La constellation de l'épée (droite, haut), en blocs, et les traits qui la relient
const CONSTELLATION: [(f32, f32); FIREFLIES] = [
    (0.0, 2.6),
    (0.0, 1.9),
    (0.0, 1.2),
    (0.0, 0.5),
    (0.0, -0.3),
    (-0.5, -0.3),
    (-1.0, -0.45),
    (0.5, -0.3),
    (1.0, -0.45),
    (0.0, -0.9),
    (0.0, -1.45),
    (1.7, 1.6),
];
const CONSTELLATION_LINES: [(usize, usize); 10] = [(0, 1), (1, 2), (2, 3), (3, 4), (4, 5), (5, 6), (4, 7), (7, 8), (4, 9), (9, 10)];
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
    /// Survol de « Solo » lissé : les lucioles dessinent la constellation de l'épée
    constellation: f32,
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
            constellation: 0.0,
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
        let star_goal = if solo_hovered { 1.0 } else { 0.0 };
        self.constellation += (star_goal - self.constellation) * (1.0 - (-step * 2.5).exp());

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

    /// Étoile `i` de la constellation de l'épée, dans le ciel au-dessus du feu
    fn constellation_point(&self, i: usize) -> Option<Vec3> {
        let (eye, fwd, right, up, _, _) = self.camera?;
        let b = self.anchors.as_ref()?.block;
        let centre = eye + (fwd + up * 0.12 - right * 0.38).normalize_or(fwd) * 12.0 * b;
        // Inclinée, pour qu'on lise une épée et pas une croix
        let (x, y) = CONSTELLATION[i];
        let (sin, cos) = (-0.6_f32).sin_cos();
        let (x, y) = (x * cos - y * sin, x * sin + y * cos);
        Some(centre + (right * x + up * y) * 0.95 * b)
    }

    /// Les lucioles suivent la souris ; au survol de « Solo », elles dessinent l'épée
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
            if let Some(star) = self.constellation_point(i) {
                goal = goal.lerp(star, self.constellation);
            }
            let speed = 1.2 + 0.8 * rand01(i as u32 * 3 + 2) + 2.0 * self.constellation;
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
                    add_triangles(&mut out, g.color, &g.triangles, &|p| arm.place_upright(p, self.raise));
                } else {
                    add_triangles(&mut out, g.color, &g.triangles, &|p| arm.place(p, self.raise));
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
        frame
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
            push_crystal_glow(c, b, t, eye, out);
            let swell = 0.6 + 0.5 * self.breath() + 0.8 * self.raise + 2.5 * self.flash;
            let (u, v) = billboard_axes(c, eye, Vec3::Y);
            let r = 0.55 * b * swell;
            out.push(EffectQuad {
                center: [c.x, c.y, c.z, KIND_SPRITE as f32],
                axis_u: (u * r).extend(0.0).to_array(),
                axis_v: (v * r).extend(0.0).to_array(),
                color: [0.55, 0.2, 1.3, 0.22 + 0.25 * self.flash],
                extra: [TEX_SOFT, 1.0, 0.0, 0.0],
            });
        }
        self.push_wave(out);
        push_runes(anchors.campfire, b, t, eye, out);
        push_mist(anchors, t, eye, out);
        push_forest_eyes(anchors, t, eye, out);
        if let Some((pose, look)) = self.hooded().filter(|(_, look)| *look > 0.05) {
            push_hooded_eyes(&pose, look, eye, out);
        }
        push_ruin_glow(anchors, t, eye, out);
        if self.night_weight() > 0.3 {
            self.push_moon_veil(out);
            self.push_falling_star(out);
        }
    }
}

impl MenuScene {
    /// Lucioles : libres, elles clignotent ; en constellation, elles brillent comme des étoiles
    /// reliées par des traits pâles
    fn push_fireflies(&self, eye: Vec3, out: &mut Vec<EffectQuad>) {
        let Some(anchors) = self.anchors.as_ref() else { return };
        let (b, t, k) = (anchors.block, self.clock, self.constellation);
        for (i, &base) in self.fireflies.iter().enumerate() {
            let phase = t * 0.75 + i as f32 * 1.7;
            let wobble = vec3((phase * 0.9).sin() * 0.3, (phase * 1.2).cos() * 0.2, (phase * 0.7 + 1.0).sin() * 0.3) * b * (1.0 - k);
            let p = base + wobble;
            let (u, v) = billboard_axes(p, eye, Vec3::Y);
            let blink = 0.35 + 0.65 * (0.5 + 0.5 * (phase * 1.9).sin());
            let twinkle = 0.8 + 0.2 * (t * 5.0 + i as f32).sin();
            let alpha = blink + (twinkle - blink) * k;
            let size = (0.13 + 0.04 * (phase * 1.3).cos()) * b * (1.0 + 0.25 * k);
            let warm = i % 3 != 2;
            let free = if warm { Vec3::new(1.45, 1.65, 0.65) } else { Vec3::new(0.55, 1.35, 1.85) };
            let rgb = free.lerp(Vec3::new(1.6, 1.55, 1.9), k);
            out.push(EffectQuad {
                center: [p.x, p.y, p.z, KIND_SPRITE as f32],
                axis_u: (u * size).extend(0.0).to_array(),
                axis_v: (v * size).extend(0.0).to_array(),
                color: [rgb.x, rgb.y, rgb.z, alpha * 0.9],
                extra: [if k > 0.5 { TEX_STAR } else { TEX_WISP }, 1.0, t * 0.3, 0.0],
            });
        }
        if k < 0.2 {
            return;
        }
        let Some((eye_pos, ..)) = self.camera else { return };
        for (a, c) in CONSTELLATION_LINES {
            let (pa, pc) = (self.fireflies[a], self.fireflies[c]);
            let mid = (pa + pc) * 0.5;
            let along = (pc - pa) * 0.5;
            let across = along.cross(mid - eye_pos).normalize_or_zero() * 0.035 * b;
            out.push(EffectQuad {
                center: [mid.x, mid.y, mid.z, KIND_BEAM as f32],
                axis_u: across.extend(0.0).to_array(),
                axis_v: along.extend(0.0).to_array(),
                color: [0.8, 0.9, 1.6, (k - 0.2) * 0.8],
                extra: [255.0, 1.0, 0.0, 0.0],
            });
        }
    }

    /// L'onde violette qui part de la Pierre et court au sol
    fn push_wave(&self, out: &mut Vec<EffectQuad>) {
        let (Some(w), Some(anchors)) = (self.wave(), self.anchors.as_ref()) else { return };
        let b = anchors.block;
        let x = w / WAVE_SECONDS;
        let r = (0.5 + x * WAVE_REACH) * b;
        let c = anchors.hero_seat.with_y(local_to_world(vec3(0.0, GROUND_TOP + 0.06, 0.0), anchors.base_radius, b).y);
        out.push(EffectQuad {
            center: [c.x, c.y, c.z, KIND_RING as f32],
            axis_u: (Vec3::X * r).extend(0.9 - 0.08 * (1.0 - x)).to_array(),
            axis_v: (Vec3::Z * r).extend(0.0).to_array(),
            color: [0.75, 0.3, 1.6, (1.0 - x).powf(1.3) * 0.55],
            extra: [255.0, 1.0, 0.0, 0.0],
        });
    }

    /// Un voile de nuage fin qui passe lentement devant la Lune
    fn push_moon_veil(&self, out: &mut Vec<EffectQuad>) {
        let (Some((eye, ..)), Some(anchors)) = (self.camera, self.anchors.as_ref()) else { return };
        let b = anchors.block;
        let sun = crate::renderer::compute_sun_dir(self.smooth_sky_time);
        let (moon, _) = crate::renderer::compute_moon_data(self.smooth_sky_time, sun);
        let distance = 150.0 * b;
        let centre = eye + moon * distance;
        let side = moon.cross(Vec3::Y).normalize_or(Vec3::X);
        let up = side.cross(moon).normalize_or(Vec3::Y);
        for i in 0..4 {
            let s = ((self.clock * 0.006 + i as f32 * 0.27).fract() - 0.5) * 2.0;
            let p = centre + side * (s * 26.0 * b) + up * ((i as f32 - 1.5) * 1.6 * b);
            let size = (8.0 + 2.5 * i as f32) * b;
            let alpha = (1.0 - s.abs()).powf(0.7) * 0.42;
            out.push(EffectQuad {
                center: [p.x, p.y, p.z, KIND_SPRITE as f32],
                axis_u: (side * size * 1.6).extend(0.0).to_array(),
                axis_v: (up * size * 0.45).extend(0.0).to_array(),
                color: [0.3, 0.32, 0.4, alpha],
                extra: [TEX_SMOKE, 0.15, i as f32 * 1.3, 0.0],
            });
        }
    }

    /// Un éclat du Néant qui file dans le ciel, toutes les dix secondes environ
    fn push_falling_star(&self, out: &mut Vec<EffectQuad>) {
        let (Some((eye, fwd, right, up, ..)), Some(anchors)) = (self.camera, self.anchors.as_ref()) else { return };
        let b = anchors.block;
        let period = 10.0;
        let n = (self.clock / period).floor();
        let t = self.clock - n * period;
        let life = 1.3;
        if t > life {
            return;
        }
        let seed = n as u32;
        let start_dir = (fwd + up * (0.32 + 0.22 * rand01(seed)) + right * (-0.75 + 0.7 * rand01(seed ^ 9))).normalize_or(fwd);
        let distance = 140.0 * b;
        let motion = (right * 0.85 - up * (0.3 + 0.2 * rand01(seed ^ 5))).normalize_or(right);
        let x = t / life;
        let head = eye + start_dir * distance + motion * (x * 55.0 * b);
        let length = 12.0 * b * (x * 4.0).min(1.0);
        let fade = (1.0 - x).powf(0.6) * (x * 10.0).min(1.0);
        let violet = n as i64 % 2 == 0;
        let rgb = if violet { [1.7, 0.9, 3.0] } else { [2.4, 2.2, 2.6] };
        let mid = head - motion * (length * 0.5);
        let across = motion.cross(mid - eye).normalize_or_zero() * 0.22 * b;
        out.push(EffectQuad {
            center: [mid.x, mid.y, mid.z, KIND_BEAM as f32],
            axis_u: across.extend(0.0).to_array(),
            axis_v: (motion * length * 0.5).extend(0.0).to_array(),
            color: [rgb[0], rgb[1], rgb[2], fade * 0.8],
            extra: [255.0, 1.0, 0.0, 0.0],
        });
        let (u, v) = billboard_axes(head, eye, Vec3::Y);
        let r = 1.1 * b;
        out.push(EffectQuad {
            center: [head.x, head.y, head.z, KIND_SPRITE as f32],
            axis_u: (u * r).extend(0.0).to_array(),
            axis_v: (v * r).extend(0.0).to_array(),
            color: [rgb[0], rgb[1], rgb[2], fade],
            extra: [TEX_STAR, 1.0, t * 3.0, 0.0],
        });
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

/// Ajoute des triangles placés par `place` à un lot
fn add_triangles(out: &mut BatchGroup, color: [f32; 3], triangles: &[[(Vec3, [f32; 2]); 3]], place: &dyn Fn(Vec3) -> Vec3) {
    for tri in triangles {
        let w = tri.map(|(p, _)| place(p));
        let normal = (w[1] - w[0]).cross(w[2] - w[0]).normalize_or_zero().to_array();
        for (k, (_, uv)) in tri.iter().enumerate() {
            out.vertices.push(PlanetVertex {
                position: w[k].to_array(),
                normal,
                color: [color[0], color[1], color[2], 1.0],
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
        add_triangles(&mut out, g.color, &g.triangles, place);
        groups.push(out);
    }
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
            add_triangles(&mut out, g.color, &body, &place);
            groups.push(out);
            let (stone, limb): (Vec<_>, Vec<_>) = arm_tris.into_iter().partition(|t| in_crystal(t, crystal));
            for (upright, triangles) in [(false, limb), (true, stone)] {
                if !triangles.is_empty() {
                    moving.push(BatchGroupSource { upright, texture: g.texture, color: g.color, triangles });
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

/// Chapeaux des champignons luisants : décalage (x, z) et hauteur, en blocs
const MUSHROOM_CAPS: [(f32, f32, f32); 6] =
    [(-0.01, -0.01, 0.33), (0.26, 0.21, 0.215), (-0.2, 0.3, 0.175), (0.39, -0.255, 0.25), (-0.34, -0.16, 0.135), (0.15, 0.56, 0.115)];

/// Halos cyan au-dessus des champignons luisants, violets quand l'onde de la Pierre passe
fn push_mushroom_glow(at: Vec3, b: f32, time: f32, eye: Vec3, touches: &[f32], out: &mut Vec<EffectQuad>) {
    for (i, (dx, dz, h)) in MUSHROOM_CAPS.iter().enumerate() {
        let touch = touches.get(i).copied().unwrap_or(0.0);
        let p = at + vec3(*dx, *h + 0.05, *dz) * b;
        let (u, v) = billboard_axes(p, eye, Vec3::Y);
        let r = (0.22 + 0.4 * h) * b * (0.9 + 0.1 * (time * 1.7 + i as f32).sin()) * (1.0 + 0.5 * touch);
        let c = Vec3::new(0.25, 0.85, 1.4).lerp(Vec3::new(1.0, 0.35, 1.8), touch);
        out.push(EffectQuad {
            center: [p.x, p.y, p.z, KIND_SPRITE as f32],
            axis_u: (u * r).extend(0.0).to_array(),
            axis_v: (v * r).extend(0.0).to_array(),
            color: [c.x, c.y, c.z, 0.45 + 0.3 * touch],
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

/// Runes tracées en traits de lumière (x, y dans [-1, 1])
type Stroke = ((f32, f32), (f32, f32));
const RUNE_GLYPHS: [&[Stroke]; 4] = [
    &[((-0.3, -1.0), (-0.3, 1.0)), ((-0.3, 0.25), (0.5, 0.75)), ((-0.3, -0.3), (0.5, 0.2))],
    &[((0.0, -1.0), (0.0, 1.0)), ((0.0, 0.2), (-0.6, 0.9)), ((0.0, 0.2), (0.6, 0.9))],
    &[((-0.4, -1.0), (-0.4, 1.0)), ((-0.4, 1.0), (0.4, 0.5)), ((0.4, 0.5), (-0.4, 0.0)), ((-0.4, 0.0), (0.4, -1.0))],
    &[
        ((0.0, 1.0), (0.55, 0.35)),
        ((0.55, 0.35), (0.0, -0.3)),
        ((0.0, -0.3), (-0.55, 0.35)),
        ((-0.55, 0.35), (0.0, 1.0)),
        ((0.0, -0.3), (-0.5, -1.0)),
        ((0.0, -0.3), (0.5, -1.0)),
    ],
];

/// Runes qui montent dans la fumée du feu, s'allument puis s'effacent
fn push_runes(fire: Vec3, b: f32, time: f32, eye: Vec3, out: &mut Vec<EffectQuad>) {
    let period = 7.0;
    for i in 0..3 {
        let cycle = (time + i as f32 * period / 3.0) / period;
        let x = cycle.fract();
        let glyph = RUNE_GLYPHS[(cycle.floor() as i64 * 3 + i as i64).rem_euclid(RUNE_GLYPHS.len() as i64) as usize];
        let drift = (time * 0.5 + i as f32 * 2.0).sin() * 0.6 * x * b;
        let (u0, _) = billboard_axes(fire, eye, Vec3::Y);
        let p = fire + Vec3::Y * ((1.9 + x * 3.2) * b) + u0 * drift;
        let (u, v) = billboard_axes(p, eye, Vec3::Y);
        let alpha = (x * std::f32::consts::PI).sin().powf(1.5) * 0.85;
        let size = 0.16 * b;
        let tilt = (time * 0.4 + i as f32).sin() * 0.25;
        let (ru, rv) = (u * tilt.cos() + v * tilt.sin(), v * tilt.cos() - u * tilt.sin());
        let rgb = if i % 2 == 0 { [2.2, 1.3, 0.5] } else { [1.4, 0.6, 2.6] };
        for &((x0, y0), (x1, y1)) in glyph {
            let a = p + (ru * x0 + rv * y0) * size;
            let c = p + (ru * x1 + rv * y1) * size;
            let mid = (a + c) * 0.5;
            let along = (c - a) * 0.5;
            let across = along.cross(mid - eye).normalize_or_zero() * 0.022 * b;
            out.push(EffectQuad {
                center: [mid.x, mid.y, mid.z, KIND_BEAM as f32],
                axis_u: across.extend(0.0).to_array(),
                axis_v: (along * 1.15).extend(0.0).to_array(),
                color: [rgb[0], rgb[1], rgb[2], alpha],
                extra: [255.0, 1.0, 0.0, 0.0],
            });
        }
    }
}

/// Brume violette au ras du sol, qui dérive lentement entre les arbres
fn push_mist(anchors: &DioramaAnchors, time: f32, eye: Vec3, out: &mut Vec<EffectQuad>) {
    let b = anchors.block;
    for i in 0..16 {
        let k = i as u32;
        let x = 19.0 + 21.0 * rand01(k * 17 + 3);
        let z = 10.0 + ((rand01(k * 29 + 7) * 28.0 + time * (0.12 + 0.1 * rand01(k))) % 28.0);
        let p = local_to_world(vec3(x, GROUND_TOP + 0.35 + 0.3 * rand01(k * 5), z), anchors.base_radius, b);
        let (u, v) = billboard_axes(p, eye, Vec3::Y);
        let size = (2.2 + 1.8 * rand01(k * 11)) * b;
        // Plus dense au milieu de sa course, pour qu'elle naisse et s'efface sans saut
        let edge = ((z - 10.0) / 28.0 * std::f32::consts::PI).sin();
        out.push(EffectQuad {
            center: [p.x, p.y, p.z, KIND_SPRITE as f32],
            axis_u: (u * size * 1.4).extend(0.0).to_array(),
            axis_v: (v * size * 0.5).extend(0.0).to_array(),
            color: [0.42, 0.22, 0.75, 0.14 * edge],
            extra: [TEX_SMOKE, 0.4, time * 0.03 + i as f32, 0.0],
        });
    }
}

/// Des yeux qui s'allument dans les bois, clignent, puis disparaissent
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
        let fade = (t / 0.6).min(1.0) * ((shown - t) / 0.6).min(1.0);
        // Un clignement au milieu
        let blink = if (t - 2.2).abs() < 0.09 { 0.1 } else { 1.0 };
        let p = local_to_world(vec3(x, y, z), anchors.base_radius, b);
        let (u, v) = billboard_axes(p, eye, Vec3::Y);
        let rgb = if violet { [1.6, 0.5, 2.6] } else { [2.4, 1.6, 0.3] };
        for side in [-1.0, 1.0] {
            let q = p + u * (side * 0.11 * b);
            out.push(EffectQuad {
                center: [q.x, q.y, q.z, KIND_SPRITE as f32],
                axis_u: (u * 0.055 * b).extend(0.0).to_array(),
                axis_v: (v * 0.04 * b * blink).extend(0.0).to_array(),
                color: [rgb[0], rgb[1], rgb[2], fade],
                extra: [255.0, 1.0, 0.0, 0.0],
            });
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
        out.push(EffectQuad {
            center: [q.x, q.y, q.z, KIND_SPRITE as f32],
            axis_u: (u * 0.05 * b).extend(0.0).to_array(),
            axis_v: (v * 0.035 * b).extend(0.0).to_array(),
            color: [1.8, 0.5, 3.0, look],
            extra: [255.0, 1.0, 0.0, 0.0],
        });
    }
}

/// Lueur du Néant entre les piliers de la ruine, au fond des bois, et poussières qui en montent
fn push_ruin_glow(anchors: &DioramaAnchors, time: f32, eye: Vec3, out: &mut Vec<EffectQuad>) {
    let b = anchors.block;
    let c = local_to_world(RUIN_GLOW, anchors.base_radius, b);
    let (u, v) = billboard_axes(c, eye, Vec3::Y);
    let pulse = 0.8 + 0.2 * (time * 1.3).sin();
    for (r, a) in [(3.2, 0.25), (1.5, 0.5)] {
        out.push(EffectQuad {
            center: [c.x, c.y, c.z, KIND_SPRITE as f32],
            axis_u: (u * r * b * pulse).extend(0.0).to_array(),
            axis_v: (v * r * 1.3 * b * pulse).extend(0.0).to_array(),
            color: [0.7, 0.22, 1.5, a],
            extra: [TEX_SOFT, 1.0, 0.0, 0.0],
        });
    }
    for i in 0..8 {
        let x = (time * 0.18 + i as f32 / 8.0).fract();
        let a = i as f32 * 2.4;
        let p = c + vec3(a.cos() * 0.9, -1.2 + x * 5.0, a.sin() * 0.9) * b;
        let size = 0.09 * b;
        out.push(EffectQuad {
            center: [p.x, p.y, p.z, KIND_SPRITE as f32],
            axis_u: (u * size).extend(0.0).to_array(),
            axis_v: (v * size).extend(0.0).to_array(),
            color: [1.3, 0.5, 2.4, (x * std::f32::consts::PI).sin()],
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
