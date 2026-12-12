//! Créateur de personnage jouable dans le Néant :
//! Zoom depuis la planète sur une vraie Pierre du Néant -> Chemin lumineux sinueux ->
//! Plongée dans la Fontaine des Âmes -> Arène de la Roue et ses 15 Statues en pierre ->
//! Ouverture du Portail (secousse caméra + diorama 3D planétaire) -> 1re Vision.

pub(crate) mod fountain;
pub(crate) mod geometry;
pub(crate) mod render;
pub(crate) mod rift;
pub(crate) mod statues;

use std::collections::{HashMap, HashSet};
use std::f32::consts::PI;

use glam::{Mat4, Vec3, Vec3Swizzles, vec3};
use herocraft_common::{BlockId, PlayerClass};
use herocraft_common::hero::{self, Appearance, Dice, Legend, SHEET_SIZE, atlas};
use herocraft_world::{BlockGeometry, BlockPos};
use winit::keyboard::KeyCode;

use crate::camera::CinematicView;
use crate::hero_creator::{EDGE, ForgeTab, GOLD_BRIGHT, INK, PANEL};
use crate::hero_model::{Figure, FigurePose, figure};
use crate::input::{Action, Controls};
use crate::skill_models::graft;
use geometry::VoidMesh;
pub(crate) use render::VoidCreatorRenderer;
use render::VoidUniforms;

const GRAVITY: f32 = 22.0;
const JUMP_SPEED: f32 = 7.4;
const WALK_SPEED: f32 = 6.2;
const SPRINT_SPEED: f32 = 9.8;
const LEAN_MOVE_DUR: f32 = 0.85;
const LEAN_HOLD_DUR: f32 = 1.50;
const LEAN_DUR: f32 = LEAN_MOVE_DUR + LEAN_HOLD_DUR;
const DIVE_ENTER_DUR: f32 = 1.85;
const DIVE_EXIT_DUR: f32 = 1.25;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum VoidPhase {
    /// Planète réelle : zoom sur un vrai cristal `voidStonePlaced` jusqu'à plonger dans son cœur
    StoneZoom { elapsed: f32 },
    /// Âme informe (ou modelée après la Fontaine) marchant sur le chemin sinueux de lumière
    VoidPath,
    /// Le héros s'incline au bord du bassin pour contempler son reflet réel dans l'eau
    FountainLean { elapsed: f32 },
    /// Transition aquatique plongeant dans l'eau ou en ressortant
    FountainDive { elapsed: f32, entering: bool },
    /// Chambre du Miroir sous l'eau : vrai reflet solide en couleur + panneau à droite
    Fountain { tab: ForgeTab },
    /// L'Arène de la Roue et ses 15 statues sculptées en pierre
    WheelArena,
    /// Séquence d'ouverture du portail : la caméra pivote vers la Brèche qui s'ouvre avec tremblement
    RiftReveal { elapsed: f32 },
    /// Dernière allée vers la Brèche ouverte
    RiftWalk,
    /// Invite rapide pour nommer le héros au seuil de la Brèche si le nom était vide
    RiftNamePrompt,
    /// Traversée lumineuse de la Brèche avant de basculer dans la Vision
    Transition { elapsed: f32 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum VoidAudioCue {
    Chime,
    TileStep,
    Select,
    Rift,
}

#[derive(Debug, Clone)]
pub(crate) enum VoidCreatorEvent {
    Complete(Box<Legend>),
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct PlanetCrystalPlacement {
    pub pos: BlockPos,
    pub previous: BlockId,
    pub previous_forced_weather: Option<herocraft_world::WeatherKind>,
    pub center: Vec3,
    pub up: Vec3,
    pub block: f32,
    pub eye_start: Vec3,
    pub eye_end: Vec3,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct PortalVista {
    pub center: Vec3,
    pub up: Vec3,
    pub forward: Vec3,
    pub right: Vec3,
    pub block: f32,
}

#[derive(Default)]
struct MoveState {
    forward: bool,
    backward: bool,
    left: bool,
    right: bool,
    sprint: bool,
}

pub(crate) struct VoidCreator {
    pub phase: VoidPhase,
    pub time: f32,
    player_pos: Vec3,
    player_vy: f32,
    on_ground: bool,
    player_yaw: f32,
    cam_yaw: f32,
    cam_pitch: f32,
    gait_phase: f32,
    gait_amp: f32,
    move_state: MoveState,

    cfg: Appearance,
    name: String,
    dice: Dice,
    hero_fig: Figure,
    hero_sheet_rgba: Vec<u8>,
    hero_sheet_dirty: bool,

    body_molded: bool,
    auto_fountain_done: bool,
    rift_revealed: bool,
    rift_progress: f32,
    selected_class: Option<PlayerClass>,
    hovered_wedge: Option<usize>,
    near_statue: Option<usize>,
    near_fountain: bool,

    last_tile_step_z: f32,
    dive_start_eye: Vec3,
    dive_start_target: Vec3,
    refusal: Option<String>,
    pending_cues: Vec<VoidAudioCue>,
    pending_event: Option<VoidCreatorEvent>,

    pub(crate) planet_crystal: Option<PlanetCrystalPlacement>,
    pub(crate) portal_vista: Option<PortalVista>,
    pub(crate) frozen_sun_time: Option<f32>,
    selection_fx: Option<(usize, f32)>,
    statues_cache: Option<statues::StatuesCache>,
    uploaded_graft_tex: HashSet<String>,

    opaque_mesh: VoidMesh,
    crystal_mesh: VoidMesh,
    ethereal_flat_mesh: VoidMesh,
    refl_mesh: VoidMesh,
    water_mirror_mesh: VoidMesh,
    portal_mesh: VoidMesh,
    refl_hero_mesh: VoidMesh,
    fx_meshes: HashMap<&'static str, VoidMesh>,
    player_front_mesh: VoidMesh,
    spectral_graft_meshes: Vec<(String, VoidMesh)>,
}

impl VoidCreator {
    pub fn new() -> Self {
        let mut cfg = atlas().defaut("humain");
        cfg.retouch(true);
        let sheet = hero::paint(&cfg);
        let hero_fig = figure(&cfg, &sheet);
        Self {
            phase: VoidPhase::StoneZoom { elapsed: 0.0 },
            time: 0.0,
            player_pos: vec3(0.0, 0.0, -0.4),
            player_vy: 0.0,
            on_ground: true,
            player_yaw: 0.0,
            cam_yaw: 0.0,
            cam_pitch: -0.22,
            gait_phase: 0.0,
            gait_amp: 0.0,
            move_state: MoveState::default(),
            cfg,
            name: String::new(),
            dice: Dice::from_clock(),
            hero_fig,
            hero_sheet_rgba: sheet.rgba,
            hero_sheet_dirty: true,
            body_molded: false,
            auto_fountain_done: false,
            rift_revealed: false,
            rift_progress: 0.0,
            selected_class: None,
            hovered_wedge: None,
            near_statue: None,
            near_fountain: false,
            last_tile_step_z: -1.0,
            dive_start_eye: Vec3::ZERO,
            dive_start_target: Vec3::ZERO,
            refusal: None,
            pending_cues: vec![VoidAudioCue::Chime],
            pending_event: None,
            planet_crystal: None,
            portal_vista: None,
            frozen_sun_time: None,
            selection_fx: None,
            statues_cache: None,
            uploaded_graft_tex: HashSet::new(),
            opaque_mesh: VoidMesh::default(),
            crystal_mesh: VoidMesh::default(),
            ethereal_flat_mesh: VoidMesh::default(),
            refl_mesh: VoidMesh::default(),
            water_mirror_mesh: VoidMesh::default(),
            portal_mesh: VoidMesh::default(),
            refl_hero_mesh: VoidMesh::default(),
            fx_meshes: HashMap::new(),
            player_front_mesh: VoidMesh::default(),
            spectral_graft_meshes: Vec::new(),
        }
    }

    pub fn stone_zoom_engulf(&self) -> f32 {
        let VoidPhase::StoneZoom { elapsed } = self.phase else { return 0.0 };
        let t = ((elapsed - 2.25) / (3.25 - 2.25)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    }

    pub fn is_submerged(&self) -> bool {
        match self.phase {
            VoidPhase::Fountain { .. } => true,
            VoidPhase::FountainDive { elapsed, entering } => {
                let dur = if entering { DIVE_ENTER_DUR } else { DIVE_EXIT_DUR };
                let s = (elapsed / dur).clamp(0.0, 1.0);
                if entering { s >= 0.46 } else { s <= 0.54 }
            }
            _ => false,
        }
    }

    pub fn selected_culture(&self) -> herocraft_world::Culture {
        herocraft_world::Culture::from_espece_id(&self.cfg.espece).unwrap_or(herocraft_world::Culture::Humains)
    }

    pub fn wants_portal_render(&self) -> bool {
        self.uses_void_world() && self.body_molded && !self.is_submerged() && self.rift_progress > 0.05
    }

    pub fn portal_planet_view(&self, aspect: f32) -> Option<CinematicView> {
        let vista = self.portal_vista?;
        if !self.wants_portal_render() {
            return None;
        }
        let (eye, target, _) = self.camera_transform(aspect);
        let map_vec = |v: Vec3| vista.right * (-v.x) + vista.up * v.y + vista.forward * v.z;
        let portal_origin = rift::RIFT_CENTER + vec3(0.0, 2.2, 0.0);
        let rel = eye - portal_origin;
        let rel_clamped = vec3(rel.x.clamp(-8.0, 8.0), rel.y.clamp(-0.6, 5.0), rel.z.clamp(-6.0, -0.8));
        let p_origin = vista.center - vista.forward * (11.5 * vista.block) + vista.up * (6.2 * vista.block);
        let mut p_eye = p_origin + map_vec(rel_clamped) * (0.28 * vista.block);
        let min_r = vista.center.length() + 2.5 * vista.block;
        if p_eye.length() < min_r {
            p_eye = p_eye.normalize_or(vista.up) * min_r;
        }
        let base_look = (vista.forward * 16.0 - vista.up * 1.4).normalize_or(vista.forward);
        let user_look = map_vec((target - eye).normalize_or(Vec3::Z)).normalize_or(vista.forward);
        let look_dir = base_look.lerp(user_look, 0.35).normalize_or(vista.forward);
        let p_target = p_eye + look_dir * (18.0 * vista.block);
        Some(CinematicView { eye: p_eye, target: p_target, up: vista.up, fov: 58.0_f32.to_radians() })
    }

    pub fn uses_void_world(&self) -> bool {
        !matches!(self.phase, VoidPhase::StoneZoom { .. })
    }

    pub fn wants_cursor_capture(&self) -> bool {
        matches!(self.phase, VoidPhase::VoidPath | VoidPhase::WheelArena | VoidPhase::RiftWalk)
    }

    pub fn is_fountain_open(&self) -> bool {
        matches!(self.phase, VoidPhase::Fountain { .. })
    }

    pub fn drain_audio_cues(&mut self) -> Vec<VoidAudioCue> {
        std::mem::take(&mut self.pending_cues)
    }

    pub fn take_event(&mut self) -> Option<VoidCreatorEvent> {
        self.pending_event.take()
    }

    pub fn clear_inputs(&mut self) {
        self.move_state = MoveState::default();
    }

    /// Caméra cinématique utilisée pendant `StoneZoom` sur la vraie planète devant le cristal `voidStonePlaced`.
    pub fn planet_zoom_view(&self) -> Option<CinematicView> {
        let VoidPhase::StoneZoom { elapsed } = self.phase else { return None };
        let c = self.planet_crystal?;
        let t = ((elapsed - 0.35) / 3.15).clamp(0.0, 1.0);
        let s = t * t * (3.0 - 2.0 * t);
        let arc_lift = c.up * (s * (1.0 - s) * 0.45 * c.block);
        let eye = c.eye_start.lerp(c.eye_end, s) + arc_lift;
        let target = (c.center + c.up * (0.75 * c.block)).lerp(c.center, s);
        let fov = (56.0 + 12.0 * s).to_radians();
        Some(CinematicView { eye, target, up: c.up, fov })
    }

    /// Permet à `/void_creator [phase]` de sauter directement à un jalon précis (ou `statue_<n>`, `select_<n>`, `reveal_<n>`).
    pub fn jump_to_phase(&mut self, target: Option<&str>) {
        self.clear_inputs();
        let raw = target.map(str::to_ascii_lowercase);
        if let Some(arg) = raw.as_deref() {
            if let Some(idx) = arg.strip_prefix("statue_").and_then(|s| s.parse::<usize>().ok()).filter(|&i| i < 15) {
                self.body_molded = true;
                self.auto_fountain_done = true;
                self.selected_class = None;
                self.selection_fx = None;
                let ped = statues::pedestal_pos(idx);
                let to_center = (statues::ARENA_CENTER - ped).xz().normalize_or(glam::vec2(0.0, 1.0));
                self.player_pos = ped + vec3(to_center.x * 3.8, 0.0, to_center.y * 3.8);
                let look = (-to_center).x.atan2((-to_center).y);
                self.player_yaw = look;
                self.cam_yaw = look;
                self.cam_pitch = -0.10;
                self.hovered_wedge = Some(idx);
                self.near_statue = Some(idx);
                self.phase = VoidPhase::WheelArena;
                return;
            }
            if let Some(idx) = arg.strip_prefix("select_").and_then(|s| s.parse::<usize>().ok()).filter(|&i| i < 15) {
                self.body_molded = true;
                self.auto_fountain_done = true;
                self.rift_revealed = true;
                self.rift_progress = 1.0;
                self.selected_class = Some(statues::STATUE_RING[idx].class);
                self.selection_fx = Some((idx, 0.28));
                let ped = statues::pedestal_pos(idx);
                let to_center = (statues::ARENA_CENTER - ped).xz().normalize_or(glam::vec2(0.0, 1.0));
                self.player_pos = ped + vec3(to_center.x * 4.2, 0.0, to_center.y * 4.2);
                let look = (-to_center).x.atan2((-to_center).y);
                self.player_yaw = look;
                self.cam_yaw = look;
                self.cam_pitch = -0.10;
                self.hovered_wedge = Some(idx);
                self.near_statue = Some(idx);
                self.phase = VoidPhase::WheelArena;
                return;
            }
            if let Some(idx) = arg.strip_prefix("reveal_").and_then(|s| s.parse::<usize>().ok()).filter(|&i| i < 15) {
                self.body_molded = true;
                self.auto_fountain_done = true;
                self.rift_revealed = false;
                self.rift_progress = 0.55;
                self.selected_class = Some(statues::STATUE_RING[idx].class);
                self.player_pos = vec3(0.0, 0.0, 148.0);
                self.player_yaw = 0.0;
                self.cam_yaw = 0.0;
                self.cam_pitch = -0.08;
                self.phase = VoidPhase::RiftReveal { elapsed: 0.95 };
                return;
            }
        }

        match raw.as_deref() {
            Some("stone") => {
                self.phase = VoidPhase::StoneZoom { elapsed: 0.0 };
                self.player_pos = vec3(0.0, 0.0, -0.4);
                self.cam_yaw = 0.0;
            }
            Some("stone_end") => {
                self.phase = VoidPhase::StoneZoom { elapsed: 3.30 };
                self.player_pos = vec3(0.0, 0.0, -0.4);
                self.cam_yaw = 0.0;
            }
            Some("path") => {
                self.phase = VoidPhase::VoidPath;
                self.body_molded = false;
                self.auto_fountain_done = false;
                self.player_pos = vec3(0.0, 0.0, 3.0);
                self.cam_yaw = 0.0;
                self.cam_pitch = -0.22;
            }
            Some("fountain_ext") => {
                self.phase = VoidPhase::VoidPath;
                self.body_molded = false;
                self.auto_fountain_done = true;
                self.player_pos = fountain::FOUNTAIN_CENTER + vec3(0.0, 0.0, -3.55);
                self.player_yaw = 0.0;
                self.cam_yaw = 0.0;
                self.cam_pitch = -0.34;
                self.near_fountain = true;
            }
            Some("lean") => {
                self.body_molded = false;
                self.auto_fountain_done = true;
                let dir = glam::vec2(0.0, -1.0);
                self.player_pos = fountain::FOUNTAIN_CENTER + vec3(0.0, 0.0, -2.82);
                self.player_yaw = 0.0;
                self.cam_yaw = 0.0;
                self.cam_pitch = -0.32;
                let (le, lt) = self.lean_camera(dir);
                self.dive_start_eye = le;
                self.dive_start_target = lt;
                self.phase = VoidPhase::FountainLean { elapsed: 1.4 };
            }
            Some("dive") => {
                self.body_molded = false;
                self.auto_fountain_done = true;
                let dir = glam::vec2(0.0, -1.0);
                self.player_pos = fountain::FOUNTAIN_CENTER + vec3(0.0, 0.0, -2.82);
                self.player_yaw = 0.0;
                self.cam_yaw = 0.0;
                self.cam_pitch = -0.32;
                let (le, lt) = self.lean_camera(dir);
                self.dive_start_eye = le;
                self.dive_start_target = lt;
                self.phase = VoidPhase::FountainDive { elapsed: 0.72, entering: true };
            }
            Some("fountain") => {
                self.player_pos = fountain::FOUNTAIN_CENTER + vec3(0.0, 0.0, -4.2);
                self.player_yaw = 0.0;
                self.cam_yaw = 0.0;
                self.auto_fountain_done = true;
                self.phase = VoidPhase::Fountain { tab: ForgeTab::Species };
            }
            Some("after_fountain") => {
                self.body_molded = true;
                self.auto_fountain_done = true;
                self.player_pos = fountain::FOUNTAIN_CENTER + vec3(0.0, 0.0, 6.2);
                self.player_yaw = 0.0;
                self.cam_yaw = 0.0;
                self.cam_pitch = -0.14;
                self.phase = VoidPhase::VoidPath;
            }
            Some("arena") => {
                self.body_molded = true;
                self.auto_fountain_done = true;
                self.player_pos = vec3(0.0, 0.0, 128.0);
                self.player_yaw = 0.0;
                self.cam_yaw = 0.0;
                self.cam_pitch = -0.14;
                self.hovered_wedge = Some(4);
                self.phase = VoidPhase::WheelArena;
            }
            Some("rift") => {
                self.body_molded = true;
                self.auto_fountain_done = true;
                self.rift_revealed = true;
                self.rift_progress = 1.0;
                if self.selected_class.is_none() {
                    self.selected_class = Some(PlayerClass::Sorcerer);
                }
                self.player_pos = vec3(0.0, 0.0, 202.0);
                self.player_yaw = 0.0;
                self.cam_yaw = 0.0;
                self.cam_pitch = -0.10;
                self.phase = VoidPhase::RiftWalk;
            }
            Some("rift_prompt") => {
                self.body_molded = true;
                self.auto_fountain_done = true;
                self.rift_revealed = true;
                self.rift_progress = 1.0;
                if self.selected_class.is_none() {
                    self.selected_class = Some(PlayerClass::Sorcerer);
                }
                self.player_pos = vec3(0.0, 0.0, rift::RIFT_TRIGGER_Z - 0.8);
                self.player_yaw = 0.0;
                self.cam_yaw = 0.0;
                self.cam_pitch = -0.08;
                self.phase = VoidPhase::RiftNamePrompt;
            }
            _ => {}
        }
    }

    pub fn handle_mouse_motion(&mut self, dx: f32, dy: f32, sensitivity: f32, invert_y: bool) {
        if !self.wants_cursor_capture() {
            return;
        }
        let step = 0.0022 * sensitivity;
        let pitch_sign = if invert_y { 1.0 } else { -1.0 };
        self.cam_yaw = (self.cam_yaw - dx * step).rem_euclid(std::f32::consts::TAU);
        self.cam_pitch = (self.cam_pitch + dy * step * pitch_sign).clamp(-1.05, 0.55);
    }

    pub fn handle_primary_click(&mut self) {
        match self.phase {
            VoidPhase::StoneZoom { .. } => {
                self.phase = VoidPhase::VoidPath;
                self.pending_cues.push(VoidAudioCue::Chime);
            }
            VoidPhase::RiftReveal { .. } => {
                self.rift_revealed = true;
                self.rift_progress = 1.0;
                self.cam_yaw = 0.0;
                self.phase = VoidPhase::WheelArena;
            }
            VoidPhase::VoidPath | VoidPhase::WheelArena | VoidPhase::RiftWalk => {
                self.try_interact();
            }
            _ => {}
        }
    }

    pub fn handle_key(&mut self, key: KeyCode, pressed: bool, repeat: bool, controls: &Controls, egui_wants_kb: bool) {
        if egui_wants_kb && pressed {
            if key == KeyCode::Escape {
                if matches!(self.phase, VoidPhase::Fountain { .. }) {
                    self.exit_fountain();
                } else if matches!(self.phase, VoidPhase::RiftNamePrompt) {
                    self.phase = VoidPhase::RiftWalk;
                    self.player_pos.z = rift::RIFT_TRIGGER_Z - 1.5;
                }
            }
            return;
        }

        if pressed && !repeat {
            match key {
                KeyCode::Escape => {
                    if matches!(self.phase, VoidPhase::Fountain { .. }) {
                        self.exit_fountain();
                        return;
                    }
                    if matches!(self.phase, VoidPhase::RiftNamePrompt) {
                        self.phase = VoidPhase::RiftWalk;
                        self.player_pos.z = rift::RIFT_TRIGGER_Z - 1.5;
                        return;
                    }
                }
                KeyCode::Space | KeyCode::Enter => {
                    if matches!(self.phase, VoidPhase::StoneZoom { .. }) {
                        self.phase = VoidPhase::VoidPath;
                        self.pending_cues.push(VoidAudioCue::Chime);
                        return;
                    }
                    if matches!(self.phase, VoidPhase::RiftReveal { .. }) {
                        self.rift_revealed = true;
                        self.rift_progress = 1.0;
                        self.cam_yaw = 0.0;
                        self.phase = VoidPhase::WheelArena;
                        return;
                    }
                }
                KeyCode::KeyE => {
                    self.try_interact();
                    return;
                }
                _ => {}
            }
        }

        if let Some(action) = controls.action_for(key) {
            match action {
                Action::MoveForward => self.move_state.forward = pressed,
                Action::MoveBackward => self.move_state.backward = pressed,
                Action::MoveLeft => self.move_state.left = pressed,
                Action::MoveRight => self.move_state.right = pressed,
                Action::Sprint => self.move_state.sprint = pressed,
                Action::Jump => {
                    if pressed && !repeat && self.on_ground && self.wants_cursor_capture() {
                        self.player_vy = JUMP_SPEED;
                        self.on_ground = false;
                    }
                }
                _ => {}
            }
        }
    }

    fn try_interact(&mut self) {
        if self.near_fountain && matches!(self.phase, VoidPhase::VoidPath | VoidPhase::WheelArena) {
            self.enter_fountain();
            return;
        }
        if let Some(idx) = self.near_statue {
            let cls = statues::STATUE_RING[idx].class;
            self.selected_class = Some(cls);
            self.selection_fx = Some((idx, 0.0));
            self.pending_cues.push(VoidAudioCue::Select);
            if !self.rift_revealed {
                self.clear_inputs();
                self.phase = VoidPhase::RiftReveal { elapsed: 0.0 };
                self.pending_cues.push(VoidAudioCue::Rift);
            }
        }
    }

    fn lean_camera(&self, dir: glam::Vec2) -> (Vec3, Vec3) {
        let right = glam::vec2(dir.y, -dir.x);
        let lean_eye = fountain::FOUNTAIN_CENTER + vec3(dir.x * 3.15 + right.x * 0.72, 2.28, dir.y * 3.15 + right.y * 0.72);
        let lean_tg = fountain::FOUNTAIN_CENTER + vec3(dir.x * 1.48 - right.x * 0.08, fountain::WATER_Y - 0.12, dir.y * 1.48 - right.y * 0.08);
        (lean_eye, lean_tg)
    }

    fn enter_fountain(&mut self) {
        self.clear_inputs();
        self.auto_fountain_done = true;
        let (se, st) = self.tps_eye_target();
        self.dive_start_eye = se;
        self.dive_start_target = st;
        let dir = (self.player_pos - fountain::FOUNTAIN_CENTER).xz().normalize_or(glam::vec2(0.0, -1.0));
        self.player_pos.x = fountain::FOUNTAIN_CENTER.x + dir.x * 3.15;
        self.player_pos.z = fountain::FOUNTAIN_CENTER.z + dir.y * 3.15;
        self.player_pos.y = 0.0;
        self.player_yaw = (-dir.x).atan2(-dir.y);
        self.phase = VoidPhase::FountainLean { elapsed: 0.0 };
        self.pending_cues.push(VoidAudioCue::Chime);
    }

    fn exit_fountain(&mut self) {
        self.body_molded = true;
        self.rebuild_hero_figure();
        self.phase = VoidPhase::FountainDive { elapsed: 0.0, entering: false };
        self.pending_cues.push(VoidAudioCue::Chime);
    }

    fn rebuild_hero_figure(&mut self) {
        self.cfg.retouch(false);
        let sheet = hero::paint(&self.cfg);
        self.hero_fig = figure(&self.cfg, &sheet);
        self.hero_sheet_rgba = sheet.rgba;
        self.hero_sheet_dirty = true;
    }

    fn verify_legend(&self, cls: PlayerClass) -> Result<Legend, hero::LegendError> {
        let mut legend = Legend { appearance: self.cfg.clone(), class: cls };
        legend.appearance.nom = self.name.clone();
        legend.verify()?;
        Ok(legend)
    }

    fn try_complete_legend(&mut self) {
        let Some(cls) = self.selected_class else { return };
        if self.name.trim().is_empty() {
            self.clear_inputs();
            self.refusal = None;
            self.phase = VoidPhase::RiftNamePrompt;
            return;
        }
        match self.verify_legend(cls) {
            Ok(legend) => {
                self.pending_cues.push(VoidAudioCue::Rift);
                self.phase = VoidPhase::Transition { elapsed: 0.0 };
                self.cfg = legend.appearance.clone();
                self.name = legend.appearance.nom.clone();
            }
            Err(err) => {
                self.clear_inputs();
                self.refusal = Some(err.to_string());
                self.phase = VoidPhase::RiftNamePrompt;
            }
        }
    }

    pub fn update(&mut self, dt: f32) {
        let dt = dt.clamp(0.0, 0.05);
        self.time += dt;
        if let Some((_, ref mut e)) = self.selection_fx {
            *e += dt;
        }

        match self.phase {
            VoidPhase::StoneZoom { elapsed } => {
                let next = elapsed + dt;
                if next >= 3.5 {
                    self.phase = VoidPhase::VoidPath;
                    self.pending_cues.push(VoidAudioCue::Chime);
                } else {
                    self.phase = VoidPhase::StoneZoom { elapsed: next };
                }
            }
            VoidPhase::FountainLean { elapsed } => {
                let next = elapsed + dt;
                let lean_t = (next / LEAN_MOVE_DUR).clamp(0.0, 1.0);
                let s = lean_t * lean_t * (3.0 - 2.0 * lean_t);
                let dir = (self.player_pos - fountain::FOUNTAIN_CENTER).xz().normalize_or(glam::vec2(0.0, -1.0));
                let r = 3.15 - 0.33 * s;
                self.player_pos.x = fountain::FOUNTAIN_CENTER.x + dir.x * r;
                self.player_pos.z = fountain::FOUNTAIN_CENTER.z + dir.y * r;
                self.player_yaw = (-dir.x).atan2(-dir.y);
                if next >= LEAN_DUR {
                    let (le, lt) = self.lean_camera(dir);
                    self.dive_start_eye = le;
                    self.dive_start_target = lt;
                    self.phase = VoidPhase::FountainDive { elapsed: 0.0, entering: true };
                } else {
                    self.phase = VoidPhase::FountainLean { elapsed: next };
                }
            }
            VoidPhase::FountainDive { elapsed, entering } => {
                let next = elapsed + dt;
                let dur = if entering { DIVE_ENTER_DUR } else { DIVE_EXIT_DUR };
                if next >= dur {
                    if entering {
                        self.phase = VoidPhase::Fountain { tab: ForgeTab::Species };
                    } else {
                        self.phase = VoidPhase::VoidPath;
                    }
                } else {
                    self.phase = VoidPhase::FountainDive { elapsed: next, entering };
                }
            }
            VoidPhase::RiftReveal { elapsed } => {
                let next = elapsed + dt;
                self.rift_progress = (next / 1.9).clamp(0.0, 1.0);
                if next >= 2.35 {
                    self.rift_revealed = true;
                    self.rift_progress = 1.0;
                    self.cam_yaw = 0.0;
                    self.phase = VoidPhase::WheelArena;
                } else {
                    self.phase = VoidPhase::RiftReveal { elapsed: next };
                }
            }
            VoidPhase::VoidPath | VoidPhase::WheelArena | VoidPhase::RiftWalk => {
                self.step_player_movement(dt);
            }
            VoidPhase::Fountain { .. } | VoidPhase::RiftNamePrompt => {}
            VoidPhase::Transition { elapsed } => {
                let next = elapsed + dt;
                if next >= 0.85 {
                    if let Some(cls) = self.selected_class
                        && let Ok(legend) = self.verify_legend(cls)
                    {
                        self.pending_event = Some(VoidCreatorEvent::Complete(Box::new(legend)));
                    }
                } else {
                    self.phase = VoidPhase::Transition { elapsed: next };
                }
            }
        }
    }

    fn step_player_movement(&mut self, dt: f32) {
        let forward = vec3(self.cam_yaw.sin(), 0.0, self.cam_yaw.cos());
        let right = vec3(-self.cam_yaw.cos(), 0.0, self.cam_yaw.sin());
        let mut wish = Vec3::ZERO;
        if self.move_state.forward {
            wish += forward;
        }
        if self.move_state.backward {
            wish -= forward;
        }
        if self.move_state.right {
            wish += right;
        }
        if self.move_state.left {
            wish -= right;
        }

        let speed = if self.move_state.sprint { SPRINT_SPEED } else { WALK_SPEED };
        let prev = self.player_pos;
        if wish.length_squared() > 1e-4 {
            let dir = wish.normalize();
            let candidate = self.player_pos + dir * speed * dt;
            self.player_pos = clamp_to_walkable(self.player_pos, candidate, self.body_molded, self.selected_class.is_some());
            let target_yaw = dir.x.atan2(dir.z);
            let diff = (target_yaw - self.player_yaw + PI).rem_euclid(std::f32::consts::TAU) - PI;
            self.player_yaw += diff * (dt * 12.0).min(1.0);
        }

        self.player_vy -= GRAVITY * dt;
        self.player_pos.y += self.player_vy * dt;
        if self.player_pos.y <= 0.0 {
            self.player_pos.y = 0.0;
            self.player_vy = 0.0;
            self.on_ground = true;
        }

        let step_xz = (self.player_pos.xz() - prev.xz()).length();
        let cur_speed = if dt > 1e-5 { step_xz / dt } else { 0.0 };
        self.gait_phase = (self.gait_phase + step_xz * 2.4) % std::f32::consts::TAU;
        let target_amp = (cur_speed / WALK_SPEED).clamp(0.0, 1.0) * 0.52;
        self.gait_amp += (target_amp - self.gait_amp) * (dt * 10.0).min(1.0);

        if self.player_pos.z > self.last_tile_step_z + 2.0 && (2.0..204.0).contains(&self.player_pos.z) {
            self.last_tile_step_z = self.player_pos.z;
            self.pending_cues.push(VoidAudioCue::TileStep);
        }

        self.near_fountain = self.player_pos.distance(fountain::FOUNTAIN_CENTER) <= fountain::FOUNTAIN_INTERACT_RADIUS;
        self.hovered_wedge = statues::wedge_at(self.player_pos);
        self.near_statue = statues::interactable_statue(self.player_pos);

        // Plongée automatique à l'approche du bord la première fois
        if !self.auto_fountain_done
            && !self.body_molded
            && self.player_pos.distance(fountain::FOUNTAIN_CENTER) <= 3.75
            && matches!(self.phase, VoidPhase::VoidPath)
        {
            self.enter_fountain();
            return;
        }

        if self.body_molded && self.player_pos.z >= 123.5 && self.player_pos.z <= 160.8 && matches!(self.phase, VoidPhase::VoidPath | VoidPhase::RiftWalk) {
            self.phase = VoidPhase::WheelArena;
        } else if self.player_pos.z < 122.5 && matches!(self.phase, VoidPhase::WheelArena) {
            self.phase = VoidPhase::VoidPath;
        } else if self.player_pos.z > 161.2 && self.selected_class.is_some() && matches!(self.phase, VoidPhase::WheelArena) {
            self.phase = VoidPhase::RiftWalk;
        } else if self.player_pos.z >= rift::RIFT_TRIGGER_Z && self.selected_class.is_some() && matches!(self.phase, VoidPhase::RiftWalk) {
            self.try_complete_legend();
        }
    }

    fn camera_transform(&self, aspect: f32) -> (Vec3, Vec3, Mat4) {
        let cubic_bezier = |p0: Vec3, p1: Vec3, p2: Vec3, p3: Vec3, t: f32| -> Vec3 {
            let u = 1.0 - t;
            p0 * (u * u * u) + p1 * (3.0 * u * u * t) + p2 * (3.0 * u * t * t) + p3 * (t * t * t)
        };
        let smootherstep = |x: f32| -> f32 {
            let s = x.clamp(0.0, 1.0);
            s * s * s * (s * (s * 6.0 - 15.0) + 10.0)
        };
        let (eye, target) = match self.phase {
            VoidPhase::FountainLean { elapsed } => {
                let dir = (self.player_pos - fountain::FOUNTAIN_CENTER).xz().normalize_or(glam::vec2(0.0, -1.0));
                let (lean_eye, lean_tg) = self.lean_camera(dir);
                let s = smootherstep(elapsed / LEAN_MOVE_DUR);
                let start_eye = if self.dive_start_eye.length_squared() > 0.1 {
                    self.dive_start_eye
                } else {
                    self.tps_eye_target().0
                };
                let start_tg = if self.dive_start_eye.length_squared() > 0.1 {
                    self.dive_start_target
                } else {
                    self.tps_eye_target().1
                };
                (start_eye.lerp(lean_eye, s), start_tg.lerp(lean_tg, s))
            }
            VoidPhase::FountainDive { elapsed, entering } => {
                let mirror_eye = fountain::MIRROR_STAGE_POS + vec3(0.35, 1.55, -3.55);
                let mirror_tg = fountain::MIRROR_STAGE_POS + vec3(-1.35, 1.05, 0.15);
                let dir = (self.player_pos - fountain::FOUNTAIN_CENTER).xz().normalize_or(glam::vec2(0.0, -1.0));
                if entering {
                    let s = smootherstep(elapsed / DIVE_ENTER_DUR);
                    let start_eye = if self.dive_start_eye.length_squared() > 0.1 {
                        self.dive_start_eye
                    } else {
                        self.tps_eye_target().0
                    };
                    let start_tg = if self.dive_start_eye.length_squared() > 0.1 {
                        self.dive_start_target
                    } else {
                        self.tps_eye_target().1
                    };
                    let eye = cubic_bezier(
                        start_eye,
                        fountain::FOUNTAIN_CENTER + vec3(dir.x * 1.65, 1.35, dir.y * 1.65),
                        fountain::FOUNTAIN_CENTER + vec3(dir.x * 0.45, -3.4, dir.y * 0.45),
                        mirror_eye,
                        s,
                    );
                    let tg = cubic_bezier(
                        start_tg,
                        fountain::FOUNTAIN_CENTER + vec3(dir.x * 0.95, 0.25, dir.y * 0.95),
                        fountain::MIRROR_STAGE_POS + vec3(-0.6, 1.8, 0.0),
                        mirror_tg,
                        s,
                    );
                    (eye, tg)
                } else {
                    let s = smootherstep(elapsed / DIVE_EXIT_DUR);
                    let tps = self.tps_eye_target();
                    let eye = cubic_bezier(
                        mirror_eye,
                        fountain::FOUNTAIN_CENTER + vec3(0.0, -2.5, -1.6),
                        fountain::FOUNTAIN_CENTER + vec3(0.0, 2.1, -2.6),
                        tps.0,
                        s,
                    );
                    let tg = cubic_bezier(
                        mirror_tg,
                        fountain::MIRROR_STAGE_POS + vec3(-0.6, 1.8, 0.0),
                        fountain::FOUNTAIN_CENTER + vec3(0.0, 0.9, 0.0),
                        tps.1,
                        s,
                    );
                    (eye, tg)
                }
            }
            VoidPhase::Fountain { .. } => {
                let eye = fountain::MIRROR_STAGE_POS + vec3(0.35, 1.55, -3.55);
                let target = fountain::MIRROR_STAGE_POS + vec3(-1.35, 1.05, 0.15);
                (eye, target)
            }
            VoidPhase::RiftReveal { elapsed } => {
                let s = (elapsed / 2.35).clamp(0.0, 1.0);
                let turn = (s / 0.42).clamp(0.0, 1.0);
                let ts = turn * turn * (3.0 - 2.0 * turn);
                let tps = self.tps_eye_target();
                let focus_eye = self.player_pos + vec3(0.0, 2.8, -5.2);
                let focus_tg = rift::RIFT_CENTER + vec3(0.0, 2.8, 0.0);
                let mut e = tps.0.lerp(focus_eye, ts);
                let mut tg = tps.1.lerp(focus_tg, ts);
                // Tremblement de caméra décroissant pendant l'ouverture du portail
                let shake_amp = (1.0 - s).powf(1.2) * (elapsed > 0.25) as u8 as f32 * 0.28;
                let shake = vec3((self.time * 41.0).sin() * shake_amp, (self.time * 53.0).cos() * shake_amp * 0.7, 0.0);
                e += shake;
                tg += shake * 0.4;
                (e, tg)
            }
            VoidPhase::Transition { elapsed } => {
                let s = (elapsed / 0.85).clamp(0.0, 1.0);
                let start = self.player_pos + vec3(0.0, 1.6, -2.5);
                let end = rift::RIFT_CENTER + vec3(0.0, 2.2, 2.4);
                (start.lerp(end, s * s), rift::RIFT_CENTER + vec3(0.0, 2.2, 10.0))
            }
            _ => {
                let (mut e, mut tg) = self.tps_eye_target();
                if let Some((_, sel_e)) = self.selection_fx
                    && sel_e < 0.45
                {
                    let amp = ((0.45 - sel_e) / 0.45).powi(2) * 0.12;
                    let shake = vec3((self.time * 47.0).sin() * amp, (self.time * 59.0).cos() * amp * 0.7, 0.0);
                    e += shake;
                    tg += shake * 0.35;
                }
                (e, tg)
            }
        };

        let proj = Mat4::perspective_rh(58.0_f32.to_radians(), aspect.max(0.1), 0.12, 320.0);
        let view = Mat4::look_at_rh(eye, target, Vec3::Y);
        (eye, target, proj * view)
    }

    fn tps_eye_target(&self) -> (Vec3, Vec3) {
        let focus = self.player_pos + vec3(0.0, 1.48, 0.0);
        let horiz = self.cam_pitch.cos() * 3.8;
        let vert = -self.cam_pitch.sin() * 3.8;
        let offset = vec3(-self.cam_yaw.sin() * horiz, vert.max(-0.45), -self.cam_yaw.cos() * horiz);
        let mut eye = focus + offset;
        for i in 0..15 {
            let ped = statues::pedestal_pos(i);
            if (eye.xz() - ped.xz()).length() < 1.45 && eye.y < 3.4 {
                eye.y = eye.y.max(2.6);
            }
        }
        let forward = vec3(self.cam_yaw.sin(), self.cam_pitch.sin() * 0.65, self.cam_yaw.cos());
        (eye, focus + forward * 3.0)
    }

    pub fn sync_renderer(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, renderer: &mut VoidCreatorRenderer, aspect: f32) {
        if self.statues_cache.is_none() {
            let cache = statues::StatuesCache::build();
            for (key, w, h, rgba) in &cache.stone_textures {
                renderer.upload_texture(device, queue, key, *w, *h, rgba);
            }
            // Textures colorées originales conservées pour les échos d'armes spectraux dans les mains du joueur
            for spec in &statues::STATUE_RING {
                for &gid in spec.grafts {
                    if self.uploaded_graft_tex.insert(gid.to_string())
                        && let Some(g) = graft(gid)
                    {
                        renderer.upload_texture(device, queue, &format!("graft:{gid}"), g.texture.width, g.texture.height, &g.texture.rgba);
                    }
                }
            }
            self.statues_cache = Some(cache);
        }
        if !renderer.has_static_statues()
            && let Some(cache) = &self.statues_cache
        {
            let refs: Vec<(&str, &VoidMesh)> = cache.static_batches.iter().map(|b| (b.tex_key.as_str(), &b.mesh)).collect();
            renderer.set_static_statues(device, queue, &refs);
        }

        if self.hero_sheet_dirty {
            renderer.upload_texture(device, queue, "hero_live", SHEET_SIZE as u32, SHEET_SIZE as u32, &self.hero_sheet_rgba);
            self.hero_sheet_dirty = false;
        }

        self.opaque_mesh.clear();
        self.crystal_mesh.clear();
        self.ethereal_flat_mesh.clear();
        self.refl_mesh.clear();
        self.water_mirror_mesh.clear();
        self.portal_mesh.clear();
        self.refl_hero_mesh.clear();
        for m in self.fx_meshes.values_mut() {
            m.clear();
        }
        self.player_front_mesh.clear();
        self.spectral_graft_meshes.clear();

        let sel_col = self.selected_class.map(statues::class_linear_color);
        let in_mirror = matches!(self.phase, VoidPhase::Fountain { .. });
        let submerged = self.is_submerged();
        let in_fountain_area = matches!(self.phase, VoidPhase::Fountain { .. } | VoidPhase::FountainDive { .. });
        let dist_basin = self.player_pos.distance(fountain::FOUNTAIN_CENTER);
        let near_basin = dist_basin <= 7.0;
        let lean_s = if let VoidPhase::FountainLean { elapsed } = self.phase {
            let t = (elapsed / LEAN_MOVE_DUR).clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        } else {
            0.0
        };
        let p_pose = if matches!(self.phase, VoidPhase::FountainLean { .. }) {
            fountain::leaning_pose(lean_s, self.time)
        } else {
            FigurePose { swing: self.gait_amp * self.gait_phase.sin(), ..FigurePose::default() }
        };
        let render_planar_reflection = (near_basin || matches!(self.phase, VoidPhase::FountainLean { .. })) && !submerged;

        // Isolation totale sous la surface / dans la Chambre du Miroir : zéro décor extérieur visible sous l'eau
        if !submerged {
            geometry::push_start_and_abyss(&mut self.opaque_mesh, &mut self.crystal_mesh, &mut self.ethereal_flat_mesh, self.time);
            geometry::push_light_ribbon_paths(
                &mut self.opaque_mesh,
                &mut self.ethereal_flat_mesh,
                self.player_pos.z,
                self.body_molded,
                self.rift_progress,
                sel_col,
                self.time,
            );
        }

        fountain::push_fountain_geometry(
            &mut self.opaque_mesh,
            &mut self.ethereal_flat_mesh,
            &mut self.crystal_mesh,
            &mut self.refl_mesh,
            &mut self.water_mirror_mesh,
            &mut self.refl_hero_mesh,
            &self.cfg,
            &self.hero_fig,
            self.player_pos,
            self.player_yaw,
            &p_pose,
            submerged,
            render_planar_reflection,
            lean_s * 0.45,
            self.time,
        );

        let (eye, target, view_proj) = self.camera_transform(aspect);

        // L'Arène de la Roue et ses statues restent totalement invisibles avant la sortie de la Fontaine (et masquées sous l'eau)
        let show_arena = self.body_molded && !submerged;
        if show_arena {
            statues::push_arena_floor(
                &mut self.opaque_mesh,
                &mut self.ethereal_flat_mesh,
                &mut self.crystal_mesh,
                self.time,
            );
            statues::push_statue_class_fx(
                &mut self.fx_meshes,
                self.player_pos,
                eye,
                self.hovered_wedge.or(self.near_statue),
                self.selected_class,
                self.selection_fx.map_or(99.0, |(_, e)| e),
                self.time,
            );
            rift::push_rift_geometry(
                &mut self.opaque_mesh,
                &mut self.ethereal_flat_mesh,
                &mut self.crystal_mesh,
                &mut self.portal_mesh,
                self.player_pos,
                self.rift_progress,
                self.time,
            );
        }

        // Joueur : masse d'âme informe avant la Fontaine (face-avant), silhouette modelée ensuite
        let player_front_tex = if self.body_molded { "hero_live" } else { "white" };
        if !in_fountain_area {
            if !self.body_molded {
                let soul_offset = if lean_s > 0.0 {
                    vec3(self.player_yaw.sin(), -0.10, self.player_yaw.cos()) * (0.28 * lean_s)
                } else {
                    Vec3::ZERO
                };
                geometry::push_amorphous_soul(&mut self.player_front_mesh, &mut self.ethereal_flat_mesh, self.player_pos + soul_offset, self.time);
            } else {
                let player_tint = match sel_col {
                    Some(c) => [0.58 + 0.42 * c[0], 0.70 + 0.30 * c[1], 0.86 + 0.14 * c[2], 0.88],
                    None => [0.68, 0.92, 1.0, 0.86],
                };
                self.player_front_mesh.push_cartesian_figure(
                    &self.cfg,
                    &self.hero_fig,
                    self.player_pos,
                    self.player_yaw,
                    &p_pose,
                    1.0,
                    player_tint,
                    0.92,
                );
                if let Some(cls) = self.selected_class
                    && let Some(spec) = statues::STATUE_RING.iter().find(|s| s.class == cls)
                {
                    let lc = statues::class_linear_color(cls);
                    for &gid in spec.grafts {
                        if let Some(g) = graft(gid) {
                            let mut m = VoidMesh::default();
                            m.push_cartesian_graft(
                                &g.model,
                                &self.cfg,
                                &self.hero_fig,
                                self.player_pos,
                                self.player_yaw,
                                &p_pose,
                                1.0,
                                [0.5 + 0.5 * lc[0], 0.6 + 0.4 * lc[1], 0.8 + 0.2 * lc[2], 0.88],
                                1.25,
                            );
                            self.spectral_graft_meshes.push((format!("graft:{gid}"), m));
                        }
                    }
                }
            }
        }

        let smooth_step = |e0: f32, e1: f32, x: f32| -> f32 {
            let s = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
            s * s * (3.0 - 2.0 * s)
        };
        let (water_dive, mirror_mode) = match self.phase {
            VoidPhase::FountainDive { elapsed, entering } => {
                let dur = if entering { DIVE_ENTER_DUR } else { DIVE_EXIT_DUR };
                let x = (elapsed / dur).clamp(0.0, 1.0);
                let peak = ((x * PI).sin()).powf(1.35) * 0.85;
                let mirror = if entering { smooth_step(0.30, 0.68, x) } else { 1.0 - smooth_step(0.32, 0.70, x) };
                (peak, mirror)
            }
            VoidPhase::Fountain { .. } => (0.0, 1.0),
            _ => (0.0, 0.0),
        };
        let flash = match self.phase {
            VoidPhase::Transition { elapsed } => (elapsed / 0.85).clamp(0.0, 1.0).powf(2.0) * 1.4,
            VoidPhase::RiftReveal { elapsed } if elapsed < 0.7 => ((0.7 - elapsed) / 0.7).powi(2) * 0.55,
            _ => 0.0,
        };
        let rift_col = sel_col.unwrap_or([0.95, 0.65, 0.35]);
        // Aucun spot lumineux au survol des statues : uniquement un bref éclat lors de l'explosion de sélection
        let (focus_pos, focus_col, focus_on) = if show_arena
            && let Some((idx, e)) = self.selection_fx
            && e < 0.65
        {
            let p = statues::pedestal_pos(idx);
            let lc = statues::STATUE_RING[idx].color.map(|v| (v as f32 / 255.0).powf(2.2));
            let boost = ((0.65 - e) / 0.65).powi(2) * 2.2;
            ([p.x, 3.0, p.z, 12.0], [lc[0] * boost, lc[1] * boost, lc[2] * boost, 1.0], true)
        } else {
            ([0.0; 4], [0.0; 4], false)
        };
        let uniforms = VoidUniforms {
            view_proj: view_proj.to_cols_array_2d(),
            inv_view_proj: view_proj.inverse().to_cols_array_2d(),
            camera_pos: [eye.x, eye.y, eye.z, self.time],
            ambient_params: [0.22, 0.18, 0.38, flash],
            fx_params: [water_dive, self.rift_progress, mirror_mode, -1000.0],
            light_pos: [
                [self.player_pos.x, 2.2, self.player_pos.z, 11.0],
                [fountain::FOUNTAIN_CENTER.x, 3.0, fountain::FOUNTAIN_CENTER.z, 28.0],
                [fountain::MIRROR_STAGE_POS.x + 1.4, fountain::MIRROR_STAGE_POS.y + 2.2, fountain::MIRROR_STAGE_POS.z - 2.6, 16.0],
                [fountain::MIRROR_STAGE_POS.x - 1.9, fountain::MIRROR_STAGE_POS.y + 0.8, fountain::MIRROR_STAGE_POS.z - 1.8, 14.0],
                [fountain::MIRROR_STAGE_POS.x, fountain::MIRROR_STAGE_POS.y + 2.4, fountain::MIRROR_STAGE_POS.z + 2.2, 14.0],
                [statues::ARENA_CENTER.x, 5.2, statues::ARENA_CENTER.z, 38.0],
                focus_pos,
                [rift::RIFT_CENTER.x, 3.2, rift::RIFT_CENTER.z - 1.0, 34.0],
            ],
            light_color: [
                [0.45, 0.72, 1.05, if !in_mirror { 1.0 } else { 0.0 }],
                [0.52, 0.92, 1.38, if !in_mirror { 1.0 } else { 0.0 }],
                [1.35, 1.28, 1.22, if in_fountain_area { 1.0 } else { 0.0 }],
                [0.45, 0.95, 1.32, if in_fountain_area { 1.0 } else { 0.0 }],
                [0.85, 0.75, 1.25, if in_fountain_area { 1.0 } else { 0.0 }],
                [rift_col[0] * 1.15 + 0.35, rift_col[1] * 1.15 + 0.35, rift_col[2] * 1.15 + 0.55, if show_arena { 1.0 } else { 0.0 }],
                if focus_on { focus_col } else { [0.0; 4] },
                [1.45, 0.92, 0.50, if show_arena && self.rift_progress > 0.05 { 1.0 } else { 0.0 }],
            ],
        };

        let mirror_uniforms = render_planar_reflection.then(|| {
            let wy = fountain::WATER_Y;
            let m_eye = vec3(eye.x, 2.0 * wy - eye.y, eye.z);
            let m_target = vec3(target.x, 2.0 * wy - target.y, target.z);
            let m_vp = Mat4::perspective_rh(58.0_f32.to_radians(), aspect.max(0.1), 0.12, 320.0)
                * Mat4::look_at_rh(m_eye, m_target, Vec3::Y);
            let mut ru = uniforms;
            ru.view_proj = m_vp.to_cols_array_2d();
            ru.inv_view_proj = m_vp.inverse().to_cols_array_2d();
            ru.camera_pos = [m_eye.x, m_eye.y, m_eye.z, self.time];
            ru.fx_params[3] = wy - 0.02;
            let key_pos = self.player_pos + vec3(self.player_yaw.sin() * 1.1, 1.15, self.player_yaw.cos() * 1.1);
            ru.light_pos[2] = [key_pos.x, key_pos.y, key_pos.z, 12.0];
            ru.light_color[2] = [1.65, 1.58, 1.50, 1.0];
            ru
        });

        let opaque_batches = [
            ("void_atlas", &self.opaque_mesh),
            ("pierre_du_neant", &self.crystal_mesh),
            ("hero_live", &self.refl_mesh),
        ];
        let ethereal_flat_batches = [("void_atlas", &self.ethereal_flat_mesh)];
        let mut ethereal_front_batches: Vec<(&str, &VoidMesh)> = vec![(player_front_tex, &self.player_front_mesh)];
        for (k, m) in &self.spectral_graft_meshes {
            ethereal_front_batches.push((k.as_str(), m));
        }
        let fx_batches: Vec<(&str, &VoidMesh)> = self.fx_meshes.iter().filter(|(_, m)| !m.indices.is_empty()).map(|(k, m)| (*k, m)).collect();
        let water_batches = [("fountain_refl", &self.water_mirror_mesh)];
        let portal_batches = [("rift_portal", &self.portal_mesh)];
        let refl_hero_batches = [("hero_live", &self.refl_hero_mesh)];

        renderer.update_dynamic(
            device,
            queue,
            &uniforms,
            mirror_uniforms.as_ref(),
            show_arena,
            &opaque_batches,
            &ethereal_flat_batches,
            &ethereal_front_batches,
            &fx_batches,
            &water_batches,
            &portal_batches,
            &refl_hero_batches,
        );
    }

    pub fn draw_ui(&mut self, ctx: &egui::Context) {
        match self.phase {
            VoidPhase::StoneZoom { .. } => {
                draw_top_caption(ctx, "UNE PIERRE DU NÉANT S’ÉVEILLE…", "Espace / Clic pour passer");
            }
            VoidPhase::VoidPath => {
                if !self.body_molded {
                    draw_top_caption(ctx, "LE NÉANT — SUIVEZ LA LUMIÈRE", "Avancez le long du chemin vers la Fontaine des Âmes");
                } else if self.selected_class.is_none() {
                    draw_top_caption(ctx, "LE NÉANT — VERS L’ARÈNE DE LA ROUE", "L’arène se dessine au loin au nord (+Z)");
                } else {
                    draw_top_caption(ctx, "LE CHEMIN DU NÉANT", "Rejoignez la Brèche au nord ou ajustez votre reflet");
                }
                if self.near_fountain {
                    draw_interact_hint(ctx, "[E] ou Clic : Plonger dans la Fontaine des Âmes");
                }
            }
            VoidPhase::FountainLean { .. } | VoidPhase::FountainDive { .. } => {}
            VoidPhase::Fountain { mut tab } => {
                let res = fountain::draw_fountain_ui(ctx, &mut self.name, &mut self.dice, &mut self.cfg, &mut tab);
                self.phase = VoidPhase::Fountain { tab };
                if res.appearance_changed {
                    self.rebuild_hero_figure();
                }
                if res.stand_up {
                    self.exit_fountain();
                }
            }
            VoidPhase::WheelArena => {
                draw_top_caption(
                    ctx,
                    "L’ARÈNE DE LA ROUE",
                    if self.selected_class.is_some() {
                        "Changez de voie devant une statue ou franchissez l’allée nord vers la Brèche"
                    } else {
                        "Approchez une des 15 statues pour embrasser votre voie"
                    },
                );
                statues::draw_arena_banner(ctx, self.hovered_wedge.or(self.near_statue), self.selected_class, self.near_statue.is_some());
            }
            VoidPhase::RiftReveal { .. } => {
                draw_top_caption(ctx, "LA BRÈCHE S’OUVRE DANS LE NÉANT…", "Espace / Clic pour passer");
            }
            VoidPhase::RiftWalk => {
                draw_top_caption(ctx, "LA BRÈCHE DU NÉANT", "Traversez le portail vers votre première vision");
            }
            VoidPhase::RiftNamePrompt => {
                if let Some(act) = rift::draw_rift_name_prompt(ctx, &mut self.name, &mut self.dice, self.refusal.as_deref()) {
                    match act {
                        rift::RiftNameAction::Confirm => self.try_complete_legend(),
                        rift::RiftNameAction::Cancel => {
                            self.phase = VoidPhase::RiftWalk;
                            self.player_pos.z = rift::RIFT_TRIGGER_Z - 1.5;
                        }
                    }
                }
            }
            VoidPhase::Transition { .. } => {}
        }
    }
}

fn draw_top_caption(ctx: &egui::Context, title: &str, subtitle: &str) {
    let screen = ctx.content_rect();
    let w = 480.0_f32.min(screen.width() - 32.0);
    egui::Area::new(egui::Id::unique("void_top_caption"))
        .fixed_pos(egui::pos2((screen.width() - w) * 0.5, 16.0))
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            egui::Frame::NONE
                .fill(PANEL)
                .stroke(egui::Stroke::new(1.0, EDGE))
                .corner_radius(6.0)
                .inner_margin(egui::Margin::symmetric(14, 8))
                .show(ui, |ui| {
                    ui.set_width(w - 28.0);
                    ui.vertical_centered(|ui| {
                        ui.label(egui::RichText::new(title).size(12.5).strong().color(GOLD_BRIGHT));
                        ui.label(egui::RichText::new(subtitle).size(11.5).color(INK));
                    });
                });
        });
}

fn draw_interact_hint(ctx: &egui::Context, text: &str) {
    let screen = ctx.content_rect();
    let w = 390.0_f32.min(screen.width() - 32.0);
    egui::Area::new(egui::Id::unique("void_interact_hint"))
        .fixed_pos(egui::pos2((screen.width() - w) * 0.5, screen.bottom() - 64.0))
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            egui::Frame::NONE
                .fill(PANEL)
                .stroke(egui::Stroke::new(1.2, GOLD_BRIGHT))
                .corner_radius(6.0)
                .inner_margin(egui::Margin::symmetric(12, 7))
                .show(ui, |ui| {
                    ui.set_width(w - 24.0);
                    ui.vertical_centered(|ui| {
                        ui.label(egui::RichText::new(text).size(12.5).strong().color(GOLD_BRIGHT));
                    });
                });
        });
}

/// Maintient le joueur sur le chemin lumineux sinueux, le grand parvis, l'Arène (dégagée aux axes) et la Brèche.
pub(crate) fn clamp_to_walkable(cur: Vec3, candidate: Vec3, body_molded: bool, bridge_unlocked: bool) -> Vec3 {
    let adjust = |p: Vec3| -> Option<Vec3> {
        let mut p = p;
        // Exclusion du bassin octogonal de la Fontaine
        let fc = fountain::FOUNTAIN_CENTER;
        let fdx = p.x - fc.x;
        let fdz = p.z - fc.z;
        let fdist = (fdx * fdx + fdz * fdz).sqrt();
        if fdist < 3.12 && fdist > 1e-4 {
            p.x = fc.x + fdx / fdist * 3.12;
            p.z = fc.z + fdz / fdist * 3.12;
        }

        if body_molded {
            let ac = statues::ARENA_CENTER;
            let adx = p.x - ac.x;
            let adz = p.z - ac.z;
            let adist = (adx * adx + adz * adz).sqrt();
            if adist < 1.2 && adist > 1e-4 {
                p.x = ac.x + adx / adist * 1.2;
                p.z = ac.z + adz / adist * 1.2;
            }
            for i in 0..15 {
                let ped = statues::pedestal_pos(i);
                let dx = p.x - ped.x;
                let dz = p.z - ped.z;
                let d = (dx * dx + dz * dz).sqrt();
                if d < 1.42 && d > 1e-4 {
                    p.x = ped.x + dx / d * 1.42;
                    p.z = ped.z + dz / d * 1.42;
                }
            }
        }

        is_on_walkway(p.x, p.z, body_molded, bridge_unlocked).then_some(p)
    };

    if let Some(p) = adjust(candidate) {
        return p;
    }
    if let Some(p) = adjust(vec3(candidate.x, candidate.y, cur.z)) {
        return p;
    }
    if let Some(p) = adjust(vec3(cur.x, candidate.y, candidate.z)) {
        return p;
    }
    cur
}

fn is_on_walkway(x: f32, z: f32, body_molded: bool, bridge_unlocked: bool) -> bool {
    // Plateforme de départ
    if (-3.2..=2.8).contains(&z) && x.abs() <= 2.4 {
        return true;
    }
    // Pont sinueux 1 -> Fontaine (recouvre largement le parvis pour zéro mur invisible)
    if (1.5..=44.0).contains(&z) && (x - geometry::path_center_x(z)).abs() <= 1.35 {
        return true;
    }
    // Grand parvis de la Fontaine
    let fdz = z - fountain::FOUNTAIN_CENTER.z;
    if x * x + fdz * fdz <= (fountain::FOUNTAIN_PLAZA_RADIUS - 0.5).powi(2) {
        return true;
    }
    if !body_molded {
        return false;
    }
    // Pont sinueux 2 -> Arène (recouvre la Fontaine et l'Arène pour zéro couture)
    if (60.0..=125.5).contains(&z) && (x - geometry::path_center_x(z)).abs() <= 1.50 {
        return true;
    }
    // Arène de la Roue
    let adz = z - statues::ARENA_CENTER.z;
    if x * x + adz * adz <= (statues::ARENA_RADIUS - 0.6).powi(2) {
        return true;
    }
    if bridge_unlocked {
        // Pont 3 -> Brèche (joint parfaitement la plateforme du portail)
        if (158.5..=209.5).contains(&z) && (x - geometry::path_center_x(z)).abs() <= 1.65 {
            return true;
        }
        // Parvis de la Brèche
        if (206.5..=211.8).contains(&z) && x.abs() <= 3.6 {
            return true;
        }
    }
    false
}

/// Hauteur radiale réelle et bloc du plus haut voxel non-AIR le long d'une direction unitaire.
fn column_solid_top_r(
    dir: Vec3,
    base_r: f32,
    block: f32,
    geometry: &BlockGeometry,
    edits: &herocraft_world::TerrainEdits,
    generator: &herocraft_world::PlanetWorldGenerator,
) -> (f32, BlockId) {
    let mut highest = base_r;
    let mut top_block = BlockId::AIR;
    for step in -2_i32..=22 {
        let r = base_r + step as f32 * block;
        if let Some(bp) = geometry.block_at_point((dir * r).as_dvec3()) {
            let b = edits.block(generator, bp);
            if b != BlockId::AIR {
                highest = r + block;
                top_block = b;
            }
        }
    }
    (highest, top_block)
}

fn is_scenic_land_biome(biome: herocraft_world::BiomeType, elev: f64) -> bool {
    use herocraft_world::BiomeType;
    let sea = herocraft_world::SEA_LEVEL_BLOCKS;
    matches!(biome, BiomeType::Plains | BiomeType::Forest | BiomeType::Taiga | BiomeType::Savanna | BiomeType::Jungle)
        && elev >= sea + 8.0
        && elev <= 200.0
}

fn find_scenic_land_dir(generator: &herocraft_world::PlanetWorldGenerator) -> Vec3 {
    use herocraft_world::cubed_sphere::unit_sphere_to_lat_lon;
    use herocraft_world::BiomeType;
    let sea = herocraft_world::SEA_LEVEL_BLOCKS;
    let golden = std::f64::consts::PI * (3.0 - 5.0_f64.sqrt());
    let n = 96_usize;
    let mut best_dir = Vec3::new(1.0, 0.2, 0.2).normalize();
    let mut best_score = f64::NEG_INFINITY;

    for i in 0..n {
        let y = 1.0 - (i as f64 + 0.5) * 2.0 / n as f64;
        let radius = (1.0 - y * y).max(0.0).sqrt();
        let theta = golden * i as f64;
        let d = glam::DVec3::new(theta.cos() * radius, y, theta.sin() * radius).normalize();
        let (lat, _) = unit_sphere_to_lat_lon(d);
        let (elev, biome) = generator.sample_elevation_and_biome(d, lat);
        if biome.is_water() || elev <= sea + 6.0 {
            continue;
        }
        // Vérifie 4 voisins tangents pour éviter le bord d'une falaise océanique et préférer une crête/prairie douce
        let up_v = d.as_vec3();
        let ref_v = if up_v.y.abs() < 0.9 { Vec3::Y } else { Vec3::X };
        let t1 = up_v.cross(ref_v).normalize();
        let t2 = up_v.cross(t1).normalize();
        let mut dry_neighbors = 0_i32;
        let mut max_slope = 0.0_f64;
        for (sx, sy) in [(1.0_f32, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
            let nd = (up_v + (t1 * sx + t2 * sy) * 0.045).normalize().as_dvec3();
            let (nlat, _) = unit_sphere_to_lat_lon(nd);
            let (nelev, nbiome) = generator.sample_elevation_and_biome(nd, nlat);
            max_slope = max_slope.max((nelev - elev).abs());
            if !nbiome.is_water() && nelev >= sea + 4.0 {
                dry_neighbors += 1;
            }
        }
        let mut score = dry_neighbors as f64 * 25.0 + (12.0 - max_slope).max(0.0) * 6.0;
        if is_scenic_land_biome(biome, elev) {
            score += 100.0;
        }
        if (sea + 10.0..=sea + 65.0).contains(&elev) {
            score += 40.0;
        }
        score += match biome {
            BiomeType::Plains => 60.0,
            BiomeType::Savanna => 35.0,
            BiomeType::Forest | BiomeType::Taiga => 10.0,
            _ => 0.0,
        };
        if score > best_score {
            best_score = score;
            best_dir = up_v;
        }
    }
    best_dir
}

/// Place le cristal temporaire `voidStonePlaced` sur terre ferme et dégagée devant le joueur.
pub(crate) fn ensure_planet_stone(
    vc: &mut VoidCreator,
    camera: &mut crate::camera::OrbitCamera,
    generator: &herocraft_world::PlanetWorldGenerator,
    lod_manager: &mut crate::lod::PlanetLodManager,
    void_sites: &mut crate::void_stones::VoidStoneSites,
    state: &mut crate::renderer::State,
    client_weather: &mut crate::weather::ClientWeather,
) {
    if vc.planet_crystal.is_some() {
        return;
    }
    let current_scenic = if camera.distance <= camera.base_radius && camera.target_distance <= camera.base_radius {
        let d = camera.player_pos.normalize_or_zero().as_dvec3();
        let (lat, _) = herocraft_world::cubed_sphere::unit_sphere_to_lat_lon(d);
        let (elev, biome) = generator.sample_elevation_and_biome(d, lat);
        is_scenic_land_biome(biome, elev)
    } else {
        false
    };
    if !current_scenic {
        let scenic_dir = find_scenic_land_dir(generator);
        let scenic_r = camera.ground_radius_at(scenic_dir, generator);
        // `teleport` met `distance = 0.0` & `target_distance = 0.0` SANS écraser `player_pos` par `orbit_direction()`
        camera.teleport(scenic_dir * scenic_r, generator);
    } else if camera.target_distance > camera.base_radius || camera.distance > camera.base_radius {
        camera.teleport(camera.player_pos, generator);
    }

    let Some(stone_block) = crate::void_stones::placed_block() else { return };
    let up = camera.player_pos.normalize_or_zero();
    let (_, forward, _, _) = camera.look_vectors();
    let geometry = BlockGeometry::new(camera.base_radius as f64);
    let block = geometry.block_height as f32;

    // Cherche devant le joueur (ou à proximité) un sol sec et dégagé (pas d'eau, de lave ni de canopée)
    let edits = lod_manager.terrain_edits();
    let mut ahead = (camera.player_pos + forward * 5.0 * block).normalize_or_zero();
    let ground_r = camera.ground_radius_at(ahead, generator);
    let (mut solid_top_r, top_block) = column_solid_top_r(ahead, ground_r, block, &geometry, edits, generator);
    let is_open_ground = |tb: BlockId, top_r: f32, g_r: f32| {
        matches!(tb, BlockId::GRASS | BlockId::DIRT | BlockId::STONE | BlockId::SAND | BlockId::SNOW)
            && top_r <= g_r + 2.5 * block
    };
    if !is_open_ground(top_block, solid_top_r, ground_r) {
        let perp = up.cross(forward).normalize_or_zero();
        'search: for dist in [6.0_f32, 8.0, 10.0] {
            for a in 0..8 {
                let ang = a as f32 * std::f32::consts::TAU / 8.0;
                let cand = (camera.player_pos + (forward * ang.cos() + perp * ang.sin()) * dist * block).normalize_or_zero();
                let gr = camera.ground_radius_at(cand, generator);
                let (tr, tb) = column_solid_top_r(cand, gr, block, &geometry, edits, generator);
                if is_open_ground(tb, tr, gr) {
                    ahead = cand;
                    solid_top_r = tr;
                    break 'search;
                }
            }
        }
        if matches!(top_block, BlockId::WATER | BlockId::LAVA | BlockId::AIR) {
            for a in 0..8 {
                let ang = a as f32 * std::f32::consts::TAU / 8.0;
                let cand = (camera.player_pos + (forward * ang.cos() + perp * ang.sin()) * 8.0 * block).normalize_or_zero();
                let gr = camera.ground_radius_at(cand, generator);
                let (tr, tb) = column_solid_top_r(cand, gr, block, &geometry, edits, generator);
                if !matches!(tb, BlockId::WATER | BlockId::LAVA | BlockId::AIR) {
                    ahead = cand;
                    solid_top_r = tr;
                    break;
                }
            }
        }
    }

    let Some(pos) = geometry.block_at_point((ahead * (solid_top_r + 0.45 * block)).as_dvec3()) else { return };
    let previous = edits.block(generator, pos);
    let _ = lod_manager.set_block(generator, pos, stone_block);
    let corners = geometry.block_corners(pos);
    let center = (corners.iter().copied().sum::<glam::DVec3>() / 8.0).as_vec3();

    // Ciel dégagé et figé à 8h locale jusqu'à la sortie du portail
    let previous_forced_weather = client_weather.model.forced;
    client_weather.model.forced = Some(herocraft_world::WeatherKind::Clear);
    client_weather.sample = None;
    if let Some(day_time) = herocraft_world::sky::time_for_local_hour(state.simulated_time, ahead, 8.0) {
        state.simulated_time = day_time;
        vc.frozen_sun_time = Some(day_time);
    }

    camera.lod_focus = Some(center);
    lod_manager.warm_ground_view(center, generator);
    for _ in 0..32 {
        state.sync_lod_meshes(lod_manager);
        if !state.has_pending_lod_uploads() {
            break;
        }
    }
    void_sites.scan(lod_manager.terrain_edits(), &geometry, center);

    // Choisit parmi 8 azimuts celui dont la ligne de vue avant (y compris canopées latérales) et l'horizon arrière sont dégagés
    let tang1 = (camera.player_pos - center - up * (camera.player_pos - center).dot(up)).normalize_or(-forward);
    let tang2 = ahead.cross(tang1).normalize_or_zero();
    let center_r = center.length();
    let mut best_dir = tang1;
    let mut best_max_r = solid_top_r;
    let mut best_score = f32::INFINITY;

    let edits_after = lod_manager.terrain_edits();
    for i in 0..8 {
        let ang = i as f32 * std::f32::consts::TAU / 8.0;
        let cand_dir = (tang1 * ang.cos() + tang2 * ang.sin()).normalize_or(tang1);
        let side_dir = ahead.cross(cand_dir).normalize_or_zero();
        let mut fg_max_r = center_r;
        for d in [2.0_f32, 4.5, 7.0, 9.0] {
            for lat in [0.0_f32, -1.8, 1.8] {
                let sample_dir = (center + (cand_dir * d + side_dir * lat) * block).normalize_or_zero();
                let base_g = camera.ground_radius_at(sample_dir, generator);
                let (top, _) = column_solid_top_r(sample_dir, base_g, block, &geometry, edits_after, generator);
                fg_max_r = fg_max_r.max(top);
            }
        }
        let mut bg_max_r = center_r;
        for d in [5.0_f32, 10.0, 16.0] {
            let sample_dir = (center - cand_dir * d * block).normalize_or_zero();
            let base_g = camera.ground_radius_at(sample_dir, generator);
            let (top, _) = column_solid_top_r(sample_dir, base_g, block, &geometry, edits_after, generator);
            bg_max_r = bg_max_r.max(top);
        }
        let score = (fg_max_r - center_r).max(0.0) * 3.0 + (bg_max_r - center_r).max(0.0) * 1.8;
        if score < best_score {
            best_score = score;
            best_dir = cand_dir;
            best_max_r = fg_max_r;
        }
    }

    let start_dir = (center + best_dir * 8.5 * block).normalize_or_zero();
    let start_r = (best_max_r + 1.65 * block).max(center_r + 1.85 * block);
    let eye_start = start_dir * start_r;
    let end_dir = (center + best_dir * 1.15 * block).normalize_or_zero();
    let eye_end = end_dir * (center_r + 0.04 * block);

    vc.planet_crystal = Some(PlanetCrystalPlacement {
        pos,
        previous,
        previous_forced_weather,
        center,
        up: ahead,
        block,
        eye_start,
        eye_end,
    });
}

/// Prépare le panorama planétaire en direct vu à travers la Brèche (terre ferme, plein soleil, LOD chaud).
pub(crate) fn ensure_portal_vista(
    vc: &mut VoidCreator,
    camera: &mut crate::camera::OrbitCamera,
    generator: &herocraft_world::PlanetWorldGenerator,
    lod_manager: &mut crate::lod::PlanetLodManager,
    state: &mut crate::renderer::State,
    client_weather: &mut crate::weather::ClientWeather,
) {
    if vc.portal_vista.is_some() {
        return;
    }
    let scenic_dir = find_scenic_land_dir(generator);
    let ground_r = camera.ground_radius_at(scenic_dir, generator);
    camera.teleport(scenic_dir * ground_r, generator);

    client_weather.model.forced = Some(herocraft_world::WeatherKind::Clear);
    client_weather.sample = None;
    if let Some(day_time) = herocraft_world::sky::time_for_local_hour(state.simulated_time, scenic_dir, 8.0) {
        state.simulated_time = day_time;
        vc.frozen_sun_time = Some(day_time);
    }

    let geometry = BlockGeometry::new(camera.base_radius as f64);
    let block = geometry.block_height as f32;
    let center = scenic_dir * ground_r;
    camera.lod_focus = Some(center);
    lod_manager.warm_ground_view(center, generator);
    for _ in 0..32 {
        state.sync_lod_meshes(lod_manager);
        if !state.has_pending_lod_uploads() {
            break;
        }
    }

    let ref_v = if scenic_dir.y.abs() < 0.9 { Vec3::Y } else { Vec3::X };
    let t1 = scenic_dir.cross(ref_v).normalize_or(Vec3::X);
    let t2 = scenic_dir.cross(t1).normalize_or(Vec3::Z);
    let edits = lod_manager.terrain_edits();
    let mut best_fwd = t1;
    let mut best_score = f32::INFINITY;
    for i in 0..8 {
        let ang = i as f32 * std::f32::consts::TAU / 8.0;
        let cand = (t1 * ang.cos() + t2 * ang.sin()).normalize_or(t1);
        let mut max_h = ground_r;
        for d in [6.0_f32, 12.0, 20.0] {
            let s_dir = (scenic_dir + cand * (d * block / ground_r.max(1.0))).normalize_or(scenic_dir);
            let bg = camera.ground_radius_at(s_dir, generator);
            let (top, _) = column_solid_top_r(s_dir, bg, block, &geometry, edits, generator);
            max_h = max_h.max(top);
        }
        let score = (max_h - ground_r).max(0.0);
        if score < best_score {
            best_score = score;
            best_fwd = cand;
        }
    }
    let right = best_fwd.cross(scenic_dir).normalize_or(t2);
    vc.portal_vista = Some(PortalVista { center, up: scenic_dir, forward: best_fwd, right, block });
}

/// Retire le cristal temporaire `voidStonePlaced` de la planète.
pub(crate) fn restore_planet_stone(
    vc: &mut VoidCreator,
    camera: &mut crate::camera::OrbitCamera,
    generator: &herocraft_world::PlanetWorldGenerator,
    lod_manager: &mut crate::lod::PlanetLodManager,
    void_sites: &mut crate::void_stones::VoidStoneSites,
    state: &mut crate::renderer::State,
    client_weather: &mut crate::weather::ClientWeather,
) {
    camera.cinematic = None;
    camera.lod_focus = None;
    let Some(placed) = vc.planet_crystal.take() else { return };
    client_weather.model.forced = placed.previous_forced_weather;
    client_weather.sample = None;
    if lod_manager.set_block(generator, placed.pos, placed.previous) {
        state.sync_lod_meshes(lod_manager);
        let geometry = BlockGeometry::new(camera.base_radius as f64);
        void_sites.scan(lod_manager.terrain_edits(), &geometry, camera.player_pos);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn walkable_clamping_keeps_player_on_curved_bridges_and_out_of_fountain() {
        let mid_curve_x = geometry::path_center_x(18.0);
        let on_bridge = vec3(mid_curve_x, 0.0, 18.0);
        let fell_off = clamp_to_walkable(on_bridge, vec3(mid_curve_x + 6.0, 0.0, 18.0), false, false);
        assert!(is_on_walkway(fell_off.x, fell_off.z, false, false));

        let near_basin = vec3(0.0, 0.0, 48.0);
        let pushed = clamp_to_walkable(near_basin, vec3(0.0, 0.0, 51.0), false, false);
        assert!(pushed.distance(fountain::FOUNTAIN_CENTER) >= 3.0);
    }

    #[test]
    fn walkable_path_has_no_invisible_walls_from_start_to_rift() {
        let mut z = -2.5_f32;
        while z <= 211.0 {
            let cx = geometry::path_center_x(z);
            let test_x = if (z - fountain::FOUNTAIN_CENTER.z).abs() <= 3.2 {
                3.6
            } else if (z - statues::ARENA_CENTER.z).abs() <= 1.3 {
                2.0
            } else {
                cx
            };
            assert!(is_on_walkway(test_x, z, true, true), "Mur invisible détecté à ({test_x}, {z})");
            if (2.0..=42.0).contains(&z) || (62.0..=123.0).contains(&z) || (162.0..=205.0).contains(&z) {
                assert!(is_on_walkway(cx - 0.85, z, true, true), "Bord gauche bloqué à z={z}");
                assert!(is_on_walkway(cx + 0.85, z, true, true), "Bord droit bloqué à z={z}");
            }
            z += 0.05;
        }

        // Simulation de marche continue aux jonctions de l'Arène (entrée Z=123.6, sortie Z=160.4)
        let mut p = vec3(0.0, 0.0, 120.0);
        for _ in 0..95 {
            p = clamp_to_walkable(p, p + vec3(0.0, 0.0, 0.09), true, true);
        }
        assert!(p.z >= 128.0, "Bloqué à l'entrée de l'Arène à z={}", p.z);

        let mut p_exit = vec3(0.0, 0.0, 158.0);
        for _ in 0..70 {
            p_exit = clamp_to_walkable(p_exit, p_exit + vec3(0.0, 0.0, 0.09), true, true);
        }
        assert!(p_exit.z >= 164.0, "Bloqué à la sortie de l'Arène à z={}", p_exit.z);
    }

    #[test]
    fn phase_transitions_reach_legend_completion() {
        let mut vc = VoidCreator::new();
        assert!(matches!(vc.phase, VoidPhase::StoneZoom { .. }));
        for _ in 0..75 {
            vc.update(0.05);
        }
        assert!(matches!(vc.phase, VoidPhase::VoidPath));

        vc.jump_to_phase(Some("fountain"));
        assert!(vc.is_fountain_open());
        vc.exit_fountain();
        assert!(matches!(vc.phase, VoidPhase::FountainDive { entering: false, .. }));
        for _ in 0..14 {
            vc.update(0.05);
        }
        assert!(vc.body_molded);

        vc.jump_to_phase(Some("arena"));
        assert!(matches!(vc.phase, VoidPhase::WheelArena));
        vc.selected_class = Some(PlayerClass::Druid);
        vc.name = "Aelwen".to_string();
        vc.try_complete_legend();
        assert!(matches!(vc.phase, VoidPhase::Transition { .. }));

        for _ in 0..20 {
            vc.update(0.05);
        }
        match vc.take_event() {
            Some(VoidCreatorEvent::Complete(legend)) => {
                assert_eq!(legend.class, PlayerClass::Druid);
                assert_eq!(legend.appearance.nom, "Aelwen");
            }
            other => panic!("Attendu Complete, reçu {other:?}"),
        }
    }
}
