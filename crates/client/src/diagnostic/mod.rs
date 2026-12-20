//! Outils pour voir les bugs qui ne se montrent qu'en jouant : un saut de caméra en marchant, une
//! saccade en tournant la tête, un motif qui glisse au sol quand le joueur avance, un son coupé.
//! Une capture d'écran isolée tombe rarement au bon moment ; ces outils gardent la trace de ce qui
//! s'est passé pour le revoir ensuite, image par image.
//!
//! - `recorder` : l'enregistreur. Il garde en continu les entrées (clavier, souris, chat) et la
//!   pose de la caméra des 12 dernières secondes. **F10** (ou `/replay save [nom]`) écrit les 10
//!   dernières dans `replays/<nom>/` avec ce qu'ont relevé les détecteurs.
//! - `replay` : le lecteur. `/replay play <nom>` (ou `--replay <nom>` au lancement) remet le joueur
//!   où il était et rejoue la séquence image par image, avec les mêmes durées d'image. Par défaut la
//!   caméra reprend exactement les poses enregistrées (mode `poses`) ; en mode `entrees`, seules les
//!   entrées sont rejouées et l'écart avec la partie d'origine est mesuré.
//! - `parcours` : des trajets écrits à la main (`assets/parcours/*.txt`) : marcher, tourner la tête,
//!   sauter, frapper, à graine et heure fixes, avec des captures. `/parcours <nom>` ou
//!   `--parcours <nom>`.
//! - `burst` : la rafale de captures. **F8** (ou `/burst [images] [tous_les] [nom] [ui]`) prend une
//!   image toutes les N images et en fait une planche et un GIF au rythme réel.
//! - `sentinel` : les détecteurs, à chaque image : saut de l'angle de vue que la souris n'explique
//!   pas, téléportation inattendue, vue qui bouge sans entrée, œil dans un bloc, NaN, image longue,
//!   saccade, son invalide. Le journal est écrit dans `diagnostics/`.

pub(crate) mod burst;
pub(crate) mod geste;
pub(crate) mod parcours;
pub(crate) mod recorder;
pub(crate) mod replay;
pub(crate) mod sentinel;

use std::path::PathBuf;

use glam::Vec3;
use serde::{Deserialize, Serialize};
use winit::keyboard::{KeyCode, ModifiersState};

use crate::camera::{CameraViewMode, OrbitCamera};

/// Dossier des séquences enregistrées, sous le dossier des données du jeu
pub(crate) const REPLAYS_DIR: &str = "replays";
/// Dossier du journal des détecteurs
pub(crate) const JOURNAL_DIR: &str = "diagnostics";
/// Version du format des séquences
pub(crate) const REPLAY_VERSION: u32 = 1;

/// L'état des outils, tenu par la boucle du jeu
#[derive(Default)]
pub(crate) struct Diagnostics {
    pub recorder: recorder::Recorder,
    pub sentinel: sentinel::Sentinel,
    pub playback: Option<replay::Playback>,
    /// Lecture demandée au lancement, commencée à la première image en jeu
    pub launch: Option<replay::LaunchRequest>,
    pub bursts: Vec<burst::Burst>,
    /// Captures prises par la lecture en cours
    pub playback_captures: Vec<PathBuf>,
    /// Rotation du regard demandée par la souris depuis l'image précédente, en radians
    pub look_input: f32,
    /// Une coupe voulue de la vue à cette image (commande, action de l'interface, glisser)
    pub cut: bool,
    /// `OrbitCamera::view_cuts` à l'image précédente
    pub last_view_cuts: u32,
    /// F10 et F8, traités au début de l'image suivante
    pub save_requested: bool,
    pub burst_requested: bool,
    /// Lecture finie avec `--quitter-apres` : le jeu quitte une fois les captures écrites
    pub quit_pending: bool,
    /// Pendant une lecture : heure du ciel au début de l'image, et durées réelle et imposée de
    /// l'image. Le rendu avance le ciel au temps réel ; il est ramené au temps de la lecture.
    pub sky_clock: Option<(f32, f32, f32)>,
}

impl Diagnostics {
    pub(crate) fn replaying(&self) -> bool {
        self.playback.is_some()
    }
}

/// Les commandes du chat de ces outils
pub(crate) fn is_command(line: &str) -> bool {
    let word = line.split_whitespace().next().unwrap_or("");
    matches!(word, "/replay" | "/burst" | "/rafale" | "/parcours" | "/detect" | "/reglage")
}

/// Une entrée du joueur, telle que la boucle du jeu la reçoit
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "e", rename_all = "snake_case")]
pub(crate) enum InputEvent {
    /// Touche physique enfoncée ou relâchée
    Key {
        code: KeyCode,
        pressed: bool,
        #[serde(default, skip_serializing_if = "is_false")]
        repeat: bool,
    },
    /// Bouton de la souris : 0 gauche, 1 droit, 2 milieu
    Mouse { button: u8, pressed: bool },
    /// Mouvement brut de la souris
    Motion { dx: f32, dy: f32 },
    /// Molette : en crans, ou en pixels (pavé tactile)
    Wheel {
        y: f32,
        #[serde(default, skip_serializing_if = "is_false")]
        pixels: bool,
    },
    /// Touches Maj, Ctrl, Alt, Super
    Modifiers { bits: u32 },
    /// Ligne validée dans le chat (message ou commande)
    Chat { line: String },
    /// Parcours : le regard tourne de tant de radians (pitch positif : vers le haut)
    Look { yaw: f32, pitch: f32 },
    /// Parcours : le regard est posé sur ce cap et cette inclinaison, en radians
    SetLook { yaw: f32, pitch: f32 },
    /// Parcours : une capture d'écran
    Capture {
        name: String,
        #[serde(default)]
        ui: bool,
    },
    /// Parcours : une rafale de captures
    Burst {
        images: u32,
        every: u32,
        name: String,
        #[serde(default)]
        ui: bool,
    },
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// Bits de `Pose::held`
pub(crate) mod held {
    pub const FORWARD: u16 = 1 << 0;
    pub const BACKWARD: u16 = 1 << 1;
    pub const LEFT: u16 = 1 << 2;
    pub const RIGHT: u16 = 1 << 3;
    pub const SPRINT: u16 = 1 << 4;
    pub const ASCEND: u16 = 1 << 5;
    pub const DESCEND: u16 = 1 << 6;
    pub const CAPTURED: u16 = 1 << 7;
}

/// L'état du joueur et de sa caméra à la fin d'une image : de quoi le remettre exactement au même
/// endroit, regardant au même endroit, à la même heure
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Pose {
    /// Pieds du joueur, repère du centre de la planète
    pub pos: [f32; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub vvel: f32,
    pub grounded: bool,
    pub flying: bool,
    /// Distance de la caméra (0 : première personne) et distance visée par le zoom
    pub distance: f32,
    pub target_distance: f32,
    pub orbit_yaw: f32,
    pub orbit_pitch: f32,
    /// Heure du ciel (`State::simulated_time`)
    pub sky_time: f32,
    /// Touches tenues (bits de `held`) et touches de modification (`ModifiersState`)
    pub held: u16,
    pub modifiers: u32,
}

impl Pose {
    pub(crate) fn of(camera: &OrbitCamera, sky_time: f32, modifiers: ModifiersState, captured: bool) -> Self {
        let mut bits = 0;
        for (on, bit) in [
            (camera.move_forward, held::FORWARD),
            (camera.move_backward, held::BACKWARD),
            (camera.move_left, held::LEFT),
            (camera.move_right, held::RIGHT),
            (camera.is_sprinting, held::SPRINT),
            (camera.ascend_held, held::ASCEND),
            (camera.descend_held, held::DESCEND),
            (captured, held::CAPTURED),
        ] {
            if on {
                bits |= bit;
            }
        }
        Self {
            pos: camera.player_pos.to_array(),
            yaw: camera.player_yaw,
            pitch: camera.player_pitch,
            vvel: camera.vertical_velocity,
            grounded: camera.is_grounded,
            flying: camera.is_flying,
            distance: camera.distance,
            target_distance: camera.target_distance,
            orbit_yaw: camera.orbit_yaw,
            orbit_pitch: camera.orbit_pitch,
            sky_time,
            held: bits,
            modifiers: modifiers.bits(),
        }
    }

    pub(crate) fn position(&self) -> Vec3 {
        Vec3::from_array(self.pos)
    }

    /// Remet la caméra dans cette pose. `with_held` remet aussi les touches tenues (début d'une
    /// séquence : les touches enfoncées avant elle n'ont pas d'événement dans l'enregistrement).
    pub(crate) fn apply(&self, camera: &mut OrbitCamera, generator: &herocraft_world::PlanetWorldGenerator, with_held: bool) {
        camera.player_pos = self.position();
        camera.player_yaw = self.yaw;
        camera.player_pitch = self.pitch;
        camera.vertical_velocity = self.vvel;
        camera.is_grounded = self.grounded;
        camera.is_flying = self.flying;
        camera.distance = self.distance;
        camera.target_distance = self.target_distance;
        camera.orbit_yaw = self.orbit_yaw;
        camera.orbit_pitch = self.orbit_pitch;
        camera.auto_rotate = false;
        if with_held {
            camera.move_forward = self.held & held::FORWARD != 0;
            camera.move_backward = self.held & held::BACKWARD != 0;
            camera.move_left = self.held & held::LEFT != 0;
            camera.move_right = self.held & held::RIGHT != 0;
            camera.is_sprinting = self.held & held::SPRINT != 0;
            camera.ascend_held = self.held & held::ASCEND != 0;
            camera.descend_held = self.held & held::DESCEND != 0;
        }
        if camera.view_mode() != CameraViewMode::SatelliteOrbit {
            camera.sync_orbit_to_ground();
        }
        camera.update_camera_bounds(generator);
    }
}

/// Une image enregistrée : sa durée, les entrées reçues avant elle, et la pose à sa fin
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct FrameRec {
    pub dt: f32,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub events: Vec<InputEvent>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pose: Option<Pose>,
}

/// L'en-tête d'une séquence enregistrée
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct ReplayHeader {
    pub version: u32,
    /// Graine de la planète
    pub seed: u64,
    /// Date de l'enregistrement, en secondes depuis 1970
    pub created: u64,
    /// Pose au début de la séquence
    pub start: Pose,
    /// Temps imposé (`/weather`), s'il y en avait un
    pub weather_forced: Option<herocraft_common::WeatherKind>,
    /// Réglages vidéo au moment de l'enregistrement (pour mémoire)
    pub video: String,
    /// Partie en ligne : les autres joueurs et les créatures ne seront pas rejoués
    pub online: bool,
    /// Nombre d'images et durée totale
    pub frames: usize,
    pub seconds: f32,
}

/// Une séquence : en-tête et images
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct ReplayFile {
    pub header: ReplayHeader,
    pub frames: Vec<FrameRec>,
}

impl ReplayFile {
    /// Le texte du fichier : en-tête lisible, puis une ligne par image (facile à lire et à comparer)
    pub(crate) fn to_text(&self) -> anyhow::Result<String> {
        let mut out = String::from("{\n\"header\": ");
        out.push_str(&serde_json::to_string_pretty(&self.header)?);
        out.push_str(",\n\"frames\": [\n");
        for (i, frame) in self.frames.iter().enumerate() {
            out.push_str(&serde_json::to_string(frame)?);
            out.push_str(if i + 1 < self.frames.len() { ",\n" } else { "\n" });
        }
        out.push_str("]\n}\n");
        Ok(out)
    }

    pub(crate) fn load(path: &std::path::Path) -> anyhow::Result<Self> {
        let text = std::fs::read_to_string(path).map_err(|e| anyhow::anyhow!("{} : {e}", path.display()))?;
        let file: Self = serde_json::from_str(&text).map_err(|e| anyhow::anyhow!("{} : {e}", path.display()))?;
        anyhow::ensure!(file.header.version <= REPLAY_VERSION, "{} : format {} trop récent", path.display(), file.header.version);
        Ok(file)
    }
}

/// Le fichier `replay.json` d'une séquence : `nom` (dossier sous `replays/`), un dossier, ou le
/// fichier lui-même
pub(crate) fn replay_path(name: &str) -> PathBuf {
    let direct = PathBuf::from(name);
    let candidates = [direct.clone(), herocraft_common::paths::data_path(REPLAYS_DIR).join(name)];
    for c in candidates {
        if c.is_file() {
            return c;
        }
        if c.join("replay.json").is_file() {
            return c.join("replay.json");
        }
    }
    herocraft_common::paths::data_path(REPLAYS_DIR).join(name).join("replay.json")
}

/// Un nom de fichier sûr
pub(crate) fn clean_name(name: &str) -> String {
    let clean: String = name.chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { c } else { '-' }).collect();
    if clean.is_empty() { "sans-nom".into() } else { clean }
}

/// Un nom daté : `prefixe-20261219-203015`
pub(crate) fn dated(prefix: &str) -> String {
    let secs = now_secs();
    let (days, rem) = (secs / 86_400, secs % 86_400);
    let (y, m, d) = civil_from_days(days as i64);
    format!("{prefix}-{y:04}{m:02}{d:02}-{:02}{:02}{:02}", rem / 3600, rem % 3600 / 60, rem % 60)
}

pub(crate) fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// Date du calendrier d'un nombre de jours depuis 1970 (algorithme de H. Hinnant), en UTC
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

/// Le bouton de souris d'un événement, en nombre
pub(crate) fn button_index(button: winit::event::MouseButton) -> Option<u8> {
    match button {
        winit::event::MouseButton::Left => Some(0),
        winit::event::MouseButton::Right => Some(1),
        winit::event::MouseButton::Middle => Some(2),
        _ => None,
    }
}

pub(crate) fn button_of(index: u8) -> winit::event::MouseButton {
    match index {
        0 => winit::event::MouseButton::Left,
        1 => winit::event::MouseButton::Right,
        _ => winit::event::MouseButton::Middle,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_replay_file_reads_back_what_was_written() {
        let pose = Pose { pos: [1.0, 2.0, 3.0], yaw: 0.5, held: held::FORWARD, ..Default::default() };
        let file = ReplayFile {
            header: ReplayHeader {
                version: REPLAY_VERSION,
                seed: 42,
                created: 0,
                start: pose,
                weather_forced: Some(herocraft_common::WeatherKind::Rain),
                video: String::new(),
                online: false,
                frames: 2,
                seconds: 0.033,
            },
            frames: vec![
                FrameRec {
                    dt: 0.016,
                    events: vec![
                        InputEvent::Key { code: KeyCode::KeyW, pressed: true, repeat: false },
                        InputEvent::Motion { dx: 3.0, dy: -1.0 },
                        InputEvent::Chat { line: "/time set noon".into() },
                    ],
                    pose: Some(pose),
                },
                FrameRec { dt: 0.017, events: vec![], pose: None },
            ],
        };
        let text = file.to_text().unwrap();
        // Une ligne par image
        assert!(text.lines().any(|l| l.starts_with("{\"dt\":0.016,\"events\":[{\"e\":\"key\",\"code\":\"KeyW\"")), "{text}");
        let back: ReplayFile = serde_json::from_str(&text).unwrap();
        assert_eq!(back, file);
    }

    #[test]
    fn dated_names_use_the_calendar() {
        assert_eq!(civil_from_days(0), (1970, 1, 1));
        assert_eq!(civil_from_days(20_806), (2026, 12, 19));
    }
}
