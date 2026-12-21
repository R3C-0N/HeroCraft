//! Les détecteurs : à chaque image, quelques mesures sur la caméra, la durée de l'image et le son,
//! et un signalement dans le journal quand l'une sort de ce qu'expliquent les entrées du joueur.
//!
//! - `saut_camera` : la vue a tourné plus que ce que la souris demandait (le demi-tour au pôle de
//!   la PR 142) ;
//! - `teleportation` : le joueur a bougé de plusieurs blocs en une image sans téléportation voulue ;
//! - `vue_sans_entree` : rien ne devrait bouger (aucune touche, au sol, aucune secousse) et la vue
//!   bouge quand même, trois images de suite (tremblement, dérive, bras de caméra qui oscille) ;
//! - `oeil_dans_bloc` : l'œil de la caméra est entré dans un bloc plein ;
//! - `plan_proche_dans_bloc` : un coin du plan de coupe proche est dans un bloc plein (l'écran
//!   montre l'intérieur du relief, un coin noir), signalé à chaque image où il y entre ;
//! - `nan` : une valeur NaN ou infinie dans la caméra ;
//! - `image_longue` (plus de 50 ms) et `saccade` (2,5 fois la durée habituelle) ;
//! - `son_invalide`, `son_sature`, `volume_invalide` : ce qu'a vu la sonde du son.
//!
//! Le journal (`diagnostics/journal-<date>.jsonl`, une ligne JSON par signalement) n'est créé
//! qu'au premier signalement. `/detect chat` les montre aussi dans le chat, `/detect auto` écrit
//! la séquence (F10) quelques secondes après un signalement grave.

use std::collections::{BTreeMap, VecDeque};
use std::io::Write as _;
use std::path::PathBuf;

use glam::{Mat4, Vec3};
use serde::Serialize;

use crate::camera::CameraViewMode;

/// Rotation de la vue non expliquée par la souris au-delà de laquelle c'est un saut, en degrés
const CAMERA_JUMP_DEG: f32 = 8.0;
/// Pas du joueur au-delà duquel c'est une téléportation : au moins tant de blocs…
const TELEPORT_BLOCKS: f32 = 3.0;
/// … et plus que cette vitesse, en blocs par seconde (vol sprinté : ~29)
const TELEPORT_SPEED: f32 = 60.0;
/// Vue au repos : mouvement de l'œil (blocs) ou rotation (degrés) qui ne devrait pas arriver
const REST_EYE_BLOCKS: f32 = 0.01;
const REST_ROT_DEG: f32 = 0.05;
/// Images de suite qui bougent au repos avant le signalement
const REST_FRAMES: u32 = 3;
/// Image longue, en millisecondes
const LONG_FRAME_MS: f32 = 50.0;
/// Saccade : tant de fois la durée médiane des dernières images, et au moins tant de ms
const STUTTER_FACTOR: f32 = 2.5;
const STUTTER_MIN_MS: f32 = 25.0;
/// Images retenues pour la médiane
const PACING_WINDOW: usize = 90;
/// Signalements gardés en mémoire (pour la séquence F10), en secondes
const KEEP_SECS: f32 = 15.0;
/// Au plus un signalement d'un même genre par tant de secondes dans le journal, et dans le chat
const JOURNAL_GAP: f32 = 0.25;
const CHAT_GAP: f32 = 2.0;
/// `/detect auto` : séquence écrite tant de secondes après le signalement, au plus une par minute
const AUTO_DELAY: f32 = 3.0;
const AUTO_GAP: f32 = 60.0;

/// Genre d'un signalement
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Kind {
    SautCamera,
    Teleportation,
    VueSansEntree,
    OeilDansBloc,
    PlanProcheDansBloc,
    Nan,
    ImageLongue,
    Saccade,
    SonInvalide,
    SonSature,
    VolumeInvalide,
}

impl Kind {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Kind::SautCamera => "saut_camera",
            Kind::Teleportation => "teleportation",
            Kind::VueSansEntree => "vue_sans_entree",
            Kind::OeilDansBloc => "oeil_dans_bloc",
            Kind::PlanProcheDansBloc => "plan_proche_dans_bloc",
            Kind::Nan => "nan",
            Kind::ImageLongue => "image_longue",
            Kind::Saccade => "saccade",
            Kind::SonInvalide => "son_invalide",
            Kind::SonSature => "son_sature",
            Kind::VolumeInvalide => "volume_invalide",
        }
    }

    /// Un signalement qui mérite une séquence (`/detect auto`) : un bug, pas une lenteur
    pub(crate) fn serious(self) -> bool {
        !matches!(self, Kind::ImageLongue | Kind::Saccade | Kind::SonSature)
    }
}

/// Un signalement
#[derive(Debug, Clone, Serialize)]
pub(crate) struct Anomaly {
    /// Secondes depuis le lancement du jeu
    pub t: f32,
    pub frame: u64,
    #[serde(rename = "type")]
    pub kind: Kind,
    pub detail: String,
}

/// Ce que les détecteurs voient d'une image
pub(crate) struct FrameView {
    /// Durée de l'image pour la simulation, et sa durée mesurée (ms)
    pub dt: f32,
    pub frame_ms: f32,
    /// Étapes les plus longues de l'image (pour une image longue)
    pub slowest: String,
    pub eye: Vec3,
    pub player_pos: Vec3,
    pub view_proj: Mat4,
    /// Rotation du regard demandée à cette image par la souris ou un parcours, en radians
    pub look_input: f32,
    /// Une coupe voulue : téléportation, cinématique, commande ou action de l'interface
    pub expected_cut: bool,
    /// Rien ne devrait faire bouger la vue (`OrbitCamera::at_rest`)
    pub at_rest: bool,
    pub eye_in_block: bool,
    /// Coins du plan de coupe proche dans un bloc plein (bits : haut gauche, haut droit, bas
    /// gauche, bas droit)
    pub near_in_block: u8,
    /// Hauteur d'un bloc, en unités du monde
    pub block: f32,
    pub view_mode: CameraViewMode,
    pub audio: herocraft_audio::probe::ProbeCounts,
}

#[derive(Default)]
pub(crate) struct Sentinel {
    clock: f32,
    frame: u64,
    prev: Option<(Vec3, Vec3, Vec3, Vec3, CameraViewMode)>,
    rest_frames: u32,
    eye_was_in_block: bool,
    near_was_in_block: u8,
    pacing: VecDeque<f32>,
    recent: VecDeque<Anomaly>,
    last_logged: BTreeMap<Kind, f32>,
    last_chat: BTreeMap<Kind, f32>,
    suppressed: BTreeMap<Kind, u32>,
    pub totals: BTreeMap<Kind, u32>,
    journal: Option<(PathBuf, std::fs::File)>,
    notices: Vec<String>,
    /// Montrer les signalements dans le chat
    pub chat: bool,
    /// Écrire la séquence après un signalement grave
    pub auto: bool,
    auto_at: Option<(f32, Kind)>,
    last_auto: Option<f32>,
    /// Coupé (`/detect off`)
    pub off: bool,
}

/// Les axes de la vue tirés d'une matrice vue-projection : devant, haut (ligne 3 et ligne 1). Le
/// champ de vision et la position ne comptent pas.
fn view_axes(view_proj: &Mat4) -> (Vec3, Vec3) {
    let forward = view_proj.row(3).truncate().normalize_or_zero();
    let up = view_proj.row(1).truncate().normalize_or_zero();
    (forward, up)
}

fn angle_deg(a: Vec3, b: Vec3) -> f32 {
    a.dot(b).clamp(-1.0, 1.0).acos().to_degrees()
}

fn mode_name(mode: CameraViewMode) -> &'static str {
    match mode {
        CameraViewMode::FirstPerson => "1re personne",
        CameraViewMode::ThirdPerson => "3e personne",
        CameraViewMode::SatelliteOrbit => "orbite",
    }
}

impl Sentinel {
    /// Une image : mesures et signalements
    pub(crate) fn check(&mut self, v: &FrameView) {
        self.frame += 1;
        self.clock += v.dt.max(0.0);
        if self.off {
            self.prev = None;
            return;
        }
        let (forward, up) = view_axes(&v.view_proj);
        let finite = v.eye.is_finite() && v.player_pos.is_finite() && v.view_proj.is_finite();
        if !finite {
            self.report(Kind::Nan, format!("caméra invalide : œil {:?}, pieds {:?}", v.eye, v.player_pos));
            self.prev = None;
        } else {
            if let Some((prev_eye, prev_pos, prev_fwd, prev_up, prev_mode)) = self.prev {
                // La vue satellite est une carte : elle tourne et glisse avec le globe, sans compter
                let same_mode = prev_mode == v.view_mode && v.view_mode != CameraViewMode::SatelliteOrbit;
                let rot = angle_deg(prev_fwd, forward).max(angle_deg(prev_up, up));
                let input = v.look_input.abs().to_degrees();
                let block = v.block.max(1e-6);
                if !v.expected_cut && same_mode && rot - input > CAMERA_JUMP_DEG {
                    self.report(
                        Kind::SautCamera,
                        format!(
                            "la vue a tourné de {rot:.1}° en une image (souris : {input:.1}°), {}, regard {:.0}° au-dessus de l'horizon",
                            mode_name(v.view_mode),
                            (forward.dot(v.player_pos.normalize_or_zero())).clamp(-1.0, 1.0).asin().to_degrees()
                        ),
                    );
                }
                let step = (v.player_pos - prev_pos).length() / block;
                if !v.expected_cut && step > TELEPORT_BLOCKS && step > TELEPORT_SPEED * v.dt.max(0.0) {
                    self.report(
                        Kind::Teleportation,
                        format!("le joueur a bougé de {step:.1} blocs en une image de {:.0} ms", v.dt * 1000.0),
                    );
                }
                let eye_step = (v.eye - prev_eye).length() / block;
                if v.at_rest && same_mode && !v.expected_cut && v.look_input == 0.0 && (eye_step > REST_EYE_BLOCKS || rot > REST_ROT_DEG) {
                    self.rest_frames += 1;
                    if self.rest_frames == REST_FRAMES {
                        self.report(
                            Kind::VueSansEntree,
                            format!(
                                "la vue bouge sans entrée depuis {REST_FRAMES} images : œil {eye_step:.3} bloc, rotation {rot:.2}° ({})",
                                mode_name(v.view_mode)
                            ),
                        );
                    }
                } else {
                    self.rest_frames = 0;
                }
            }
            self.prev = Some((v.eye, v.player_pos, forward, up, v.view_mode));
        }
        if v.eye_in_block && !self.eye_was_in_block {
            self.report(Kind::OeilDansBloc, format!("l'œil de la caméra est dans un bloc plein ({})", mode_name(v.view_mode)));
        }
        self.eye_was_in_block = v.eye_in_block;
        if v.near_in_block & !self.near_was_in_block != 0 && !v.eye_in_block {
            const CORNERS: [&str; 4] = ["haut gauche", "haut droit", "bas gauche", "bas droit"];
            let corners: Vec<&str> = (0..4).filter(|i| v.near_in_block & (1 << i) != 0).map(|i| CORNERS[i]).collect();
            self.report(
                Kind::PlanProcheDansBloc,
                format!("le plan proche de la caméra entre dans un bloc plein, coin {} ({})", corners.join(", "), mode_name(v.view_mode)),
            );
        }
        self.near_was_in_block = v.near_in_block;

        // Rythme des images
        let median = {
            let mut sorted: Vec<f32> = self.pacing.iter().copied().collect();
            sorted.sort_by(f32::total_cmp);
            sorted.get(sorted.len() / 2).copied()
        };
        if v.frame_ms >= LONG_FRAME_MS {
            self.report(Kind::ImageLongue, format!("image de {:.0} ms ({})", v.frame_ms, v.slowest));
        } else if let Some(median) = median.filter(|_| self.pacing.len() >= 30)
            && v.frame_ms > STUTTER_MIN_MS
            && v.frame_ms > STUTTER_FACTOR * median
        {
            self.report(Kind::Saccade, format!("image de {:.0} ms pour {:.1} ms d'habitude ({})", v.frame_ms, median, v.slowest));
        }
        self.pacing.push_back(v.frame_ms);
        if self.pacing.len() > PACING_WINDOW {
            self.pacing.pop_front();
        }

        // Son
        let a = v.audio;
        if a.invalid > 0 {
            self.report(Kind::SonInvalide, format!("{} échantillons NaN ou infinis remplacés par du silence", a.invalid));
        }
        if a.clipped > 0 {
            self.report(Kind::SonSature, format!("{} échantillons hors de [-1, 1]", a.clipped));
        }
        if a.bad_volumes > 0 {
            self.report(Kind::VolumeInvalide, format!("{} volumes NaN ou infinis remis à 0", a.bad_volumes));
        }

        while self.recent.front().is_some_and(|a| self.clock - a.t > KEEP_SECS) {
            self.recent.pop_front();
        }
    }

    fn report(&mut self, kind: Kind, detail: String) {
        *self.totals.entry(kind).or_default() += 1;
        // Les lenteurs reviennent à chaque image sur une machine lente : une par seconde suffit
        let gap = if kind.serious() || kind == Kind::SonSature { JOURNAL_GAP } else { 1.0 };
        if self.last_logged.get(&kind).is_some_and(|&t| self.clock - t < gap) {
            *self.suppressed.entry(kind).or_default() += 1;
            return;
        }
        self.last_logged.insert(kind, self.clock);
        let skipped = self.suppressed.remove(&kind).unwrap_or(0);
        let detail = if skipped > 0 { format!("{detail} (+{skipped} pareils juste avant)") } else { detail };
        let anomaly = Anomaly { t: self.clock, frame: self.frame, kind, detail };
        // Les lenteurs sont déjà signalées par « À-coup » dans la console
        if kind.serious() {
            log::warn!("Détecteur {} : {}", kind.name(), anomaly.detail);
        } else {
            log::debug!("Détecteur {} : {}", kind.name(), anomaly.detail);
        }
        self.write(&anomaly);
        if self.chat && self.last_chat.get(&kind).is_none_or(|&t| self.clock - t >= CHAT_GAP) {
            self.last_chat.insert(kind, self.clock);
            self.notices.push(format!("[{}] {}", kind.name(), anomaly.detail));
        }
        if self.auto && kind.serious() && self.auto_at.is_none() && self.last_auto.is_none_or(|t| self.clock - t >= AUTO_GAP) {
            self.auto_at = Some((self.clock + AUTO_DELAY, kind));
        }
        self.recent.push_back(anomaly);
    }

    fn write(&mut self, anomaly: &Anomaly) {
        if self.journal.is_none() {
            let dir = herocraft_common::paths::data_path(super::JOURNAL_DIR);
            let path = dir.join(format!("{}.jsonl", super::dated("journal")));
            match std::fs::create_dir_all(&dir).and_then(|_| std::fs::File::create(&path)) {
                Ok(file) => {
                    log::info!("Journal des détecteurs : {}", path.display());
                    self.journal = Some((path, file));
                }
                Err(e) => {
                    log::warn!("Journal des détecteurs impossible ({}) : {e}", path.display());
                    self.off = true;
                    return;
                }
            }
        }
        if let Some((_, file)) = self.journal.as_mut()
            && let Ok(line) = serde_json::to_string(anomaly)
        {
            let _ = writeln!(file, "{line}");
        }
    }

    /// Les signalements des `secs` dernières secondes, le temps compté depuis le début de la fenêtre
    pub(crate) fn recent(&self, secs: f32) -> Vec<Anomaly> {
        let from = self.clock - secs;
        self.recent.iter().filter(|a| a.t >= from).map(|a| Anomaly { t: a.t - from, ..a.clone() }).collect()
    }

    /// Les signalements depuis l'image `frame` (une lecture en cours)
    pub(crate) fn since_frame(&self, frame: u64) -> Vec<Anomaly> {
        self.recent.iter().filter(|a| a.frame >= frame).cloned().collect()
    }

    pub(crate) fn frame(&self) -> u64 {
        self.frame
    }

    /// Lignes à montrer dans le chat
    pub(crate) fn take_notices(&mut self) -> Vec<String> {
        std::mem::take(&mut self.notices)
    }

    /// `/detect auto` : le moment d'écrire la séquence est venu ; rend le genre du signalement
    pub(crate) fn take_auto_save(&mut self) -> Option<Kind> {
        let (at, kind) = self.auto_at?;
        if self.clock < at {
            return None;
        }
        self.auto_at = None;
        self.last_auto = Some(self.clock);
        Some(kind)
    }

    /// Une ligne d'état pour `/detect`
    pub(crate) fn status(&self) -> String {
        let journal = self.journal.as_ref().map_or_else(|| "pas encore de journal".to_string(), |(p, _)| p.display().to_string());
        let totals: Vec<String> = self.totals.iter().map(|(k, n)| format!("{} {n}", k.name())).collect();
        format!(
            "Detectors {} (chat {}, auto {}) : {} — {}",
            if self.off { "off" } else { "on" },
            if self.chat { "on" } else { "off" },
            if self.auto { "on" } else { "off" },
            if totals.is_empty() { "nothing reported".to_string() } else { totals.join(", ") },
            journal
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(eye: Vec3, yaw_deg: f32) -> FrameView {
        let dir = glam::Quat::from_rotation_y(yaw_deg.to_radians()) * Vec3::NEG_Z;
        FrameView {
            dt: 1.0 / 60.0,
            frame_ms: 16.0,
            slowest: String::new(),
            eye,
            player_pos: eye,
            view_proj: Mat4::perspective_rh(1.2, 1.6, 0.01, 100.0) * Mat4::look_at_rh(eye, eye + dir, Vec3::Y),
            look_input: 0.0,
            expected_cut: false,
            at_rest: false,
            eye_in_block: false,
            near_in_block: 0,
            block: 1.0,
            view_mode: CameraViewMode::FirstPerson,
            audio: Default::default(),
        }
    }

    fn quiet() -> Sentinel {
        // Pas de journal sur le disque pendant les tests
        Sentinel { journal: Some((PathBuf::new(), tempfile())), ..Default::default() }
    }

    fn tempfile() -> std::fs::File {
        let path = std::env::temp_dir().join(format!("herocraft-journal-{}-{:?}", std::process::id(), std::thread::current().id()));
        std::fs::File::create(path).unwrap()
    }

    #[test]
    fn a_turn_the_mouse_did_not_ask_for_is_reported() {
        let mut s = quiet();
        s.check(&view(Vec3::ZERO, 0.0));
        // Tourné de 2° à la souris : rien
        let mut v = view(Vec3::ZERO, 2.0);
        v.look_input = 2f32.to_radians();
        s.check(&v);
        assert!(s.totals.is_empty());
        // Demi-tour d'un coup, sans souris
        s.check(&view(Vec3::ZERO, 182.0));
        assert_eq!(s.totals.get(&Kind::SautCamera), Some(&1));
        // Le même demi-tour voulu (téléportation) : rien
        let mut v = view(Vec3::ZERO, 2.0);
        v.expected_cut = true;
        s.check(&v);
        assert_eq!(s.totals.get(&Kind::SautCamera), Some(&1));
    }

    #[test]
    fn the_near_plane_entering_a_block_is_reported_once_per_entry() {
        let mut s = quiet();
        s.check(&view(Vec3::ZERO, 0.0));
        let mut v = view(Vec3::ZERO, 0.0);
        v.near_in_block = 0b0100;
        s.check(&v);
        s.check(&v);
        assert_eq!(s.totals.get(&Kind::PlanProcheDansBloc), Some(&1));
        assert!(s.recent(10.0).iter().any(|a| a.detail.contains("bas gauche")));
    }

    #[test]
    fn a_jump_of_the_player_is_reported_unless_wanted() {
        let mut s = quiet();
        s.check(&view(Vec3::ZERO, 0.0));
        s.check(&view(Vec3::new(0.1, 0.0, 0.0), 0.0));
        assert!(s.totals.is_empty(), "un pas de marche");
        s.check(&view(Vec3::new(10.0, 0.0, 0.0), 0.0));
        assert_eq!(s.totals.get(&Kind::Teleportation), Some(&1));
    }

    #[test]
    fn a_view_that_moves_at_rest_is_reported_after_three_frames() {
        let mut s = quiet();
        for i in 0..5 {
            let mut v = view(Vec3::new(0.0, 0.02 * (i % 2) as f32, 0.0), 0.0);
            v.at_rest = true;
            s.check(&v);
        }
        assert_eq!(s.totals.get(&Kind::VueSansEntree), Some(&1));
    }

    #[test]
    fn stutters_long_frames_nan_and_sound_are_reported() {
        let mut s = quiet();
        for _ in 0..40 {
            s.check(&view(Vec3::ZERO, 0.0));
        }
        let mut v = view(Vec3::ZERO, 0.0);
        v.frame_ms = 45.0;
        s.check(&v);
        assert_eq!(s.totals.get(&Kind::Saccade), Some(&1));
        let mut v = view(Vec3::ZERO, 0.0);
        v.frame_ms = 80.0;
        v.audio.invalid = 12;
        s.check(&v);
        assert_eq!(s.totals.get(&Kind::ImageLongue), Some(&1));
        assert_eq!(s.totals.get(&Kind::SonInvalide), Some(&1));
        s.check(&view(Vec3::splat(f32::NAN), 0.0));
        assert_eq!(s.totals.get(&Kind::Nan), Some(&1));
        assert_eq!(s.recent(15.0).len(), 4);
    }

    #[test]
    fn auto_save_waits_a_few_seconds_after_a_serious_report() {
        let mut s = quiet();
        s.auto = true;
        s.check(&view(Vec3::ZERO, 0.0));
        s.check(&view(Vec3::ZERO, 90.0));
        assert_eq!(s.take_auto_save(), None);
        for _ in 0..200 {
            s.check(&view(Vec3::ZERO, 90.0));
        }
        assert_eq!(s.take_auto_save(), Some(Kind::SautCamera));
        assert_eq!(s.take_auto_save(), None);
    }
}
