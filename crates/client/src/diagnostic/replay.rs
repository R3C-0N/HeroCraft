//! Le lecteur : rejoue une séquence enregistrée (F10) ou un parcours, image par image.
//!
//! 1. Préparation : le joueur est remis à la pose de départ, et y reste quelques secondes (et au
//!    moins quelques images) le temps que le relief se charge autour de lui.
//! 2. Lecture : chaque image dure ce qu'elle a duré à l'enregistrement, et reçoit les entrées
//!    reçues alors. En mode `poses` (séquences, par défaut), la caméra est remise à la pose
//!    enregistrée après la physique : la vue est exactement celle du joueur, même si le monde a
//!    un peu changé. En mode `entrees` (parcours, ou demandé), la physique rejoue seule et l'écart
//!    avec la pose enregistrée est mesuré.
//! 3. Fin : un rapport (`rapport.txt`) avec l'écart et les signalements des détecteurs pendant la
//!    lecture, dans le dossier de la lecture, avec ses captures.
//!
//! Le joueur ne peut rien faire pendant la lecture ; Échap l'arrête.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use super::parcours::Parcours;
use super::sentinel::Anomaly;
use super::{FrameRec, InputEvent, Pose, ReplayFile};

/// Préparation : au moins tant de secondes et tant d'images
const PREP_SECS: f32 = 3.0;
const PREP_FRAMES: u32 = 20;
/// Écart (en blocs) au-delà duquel la lecture en mode `entrees` a divergé
const DIVERGED_BLOCKS: f32 = 0.5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mode {
    /// La caméra reprend la pose enregistrée à chaque image
    Poses,
    /// Seules les entrées sont rejouées
    Inputs,
}

/// Ce que demande la ligne de commande : `--replay <nom>` ou `--parcours <nom>`, avec
/// `--rafale <N>` (une capture toutes les N images), `--entrees` et `--quitter-apres`
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct LaunchRequest {
    pub replay: Option<String>,
    pub parcours: Option<String>,
    pub every: Option<u32>,
    pub inputs: bool,
    pub quit: bool,
}

impl LaunchRequest {
    pub(crate) fn from_args(args: &[String]) -> Option<Self> {
        let value = |flag: &str| args.iter().position(|a| a == flag).and_then(|i| args.get(i + 1)).cloned();
        let request = Self {
            replay: value("--replay"),
            parcours: value("--parcours"),
            every: value("--rafale").and_then(|v| v.parse().ok()),
            inputs: args.iter().any(|a| a == "--entrees"),
            quit: args.iter().any(|a| a == "--quitter-apres"),
        };
        (request.replay.is_some() || request.parcours.is_some()).then_some(request)
    }

    /// La graine de la planète à charger au lancement
    pub(crate) fn seed(&self) -> Option<u64> {
        if let Some(name) = &self.replay {
            return ReplayFile::load(&super::replay_path(name)).ok().map(|f| f.header.seed);
        }
        let path = super::parcours::parcours_path(self.parcours.as_deref()?)?;
        let text = std::fs::read_to_string(path).ok()?;
        text.lines()
            .map(|l| l.split('#').next().unwrap_or("").trim())
            .find_map(|l| l.strip_prefix("graine").and_then(|rest| rest.trim().parse::<u64>().ok()))
    }
}

/// Ce que fait l'image qui commence
pub(crate) enum Tick {
    /// Préparation : le joueur est tenu à la pose de départ
    Prepare,
    /// Une image de la lecture, avec sa durée et ses entrées
    Play { dt: f32, events: Vec<InputEvent>, first: bool },
    /// La lecture est finie
    Done,
}

pub(crate) struct Playback {
    pub name: String,
    pub mode: Mode,
    frames: Vec<FrameRec>,
    pub start: Option<Pose>,
    pub seed: Option<u64>,
    pub weather_forced: Option<Option<herocraft_common::WeatherKind>>,
    /// Temps imposé avant la lecture, remis à la fin
    pub weather_before: Option<Option<herocraft_common::WeatherKind>>,
    next: usize,
    prep_secs: f32,
    prep_frames: u32,
    /// Dossier des captures et du rapport de la lecture
    pub out_dir: PathBuf,
    /// Une capture toutes les tant d'images, pendant toute la lecture
    pub every: Option<u32>,
    pub quit_at_end: bool,
    /// Image des détecteurs au début de la lecture
    pub sentinel_frame: u64,
    /// Arrêt demandé (Échap)
    pub stop: bool,
    max_gap: f32,
    first_gap: Option<(usize, f32)>,
}

impl Playback {
    /// Une séquence enregistrée, lue depuis `path`
    pub(crate) fn from_replay(path: &Path, mode: Mode) -> anyhow::Result<Self> {
        let file = ReplayFile::load(path)?;
        let dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
        let name = dir.file_name().map_or_else(|| "sequence".into(), |n| n.to_string_lossy().into_owned());
        Ok(Self {
            out_dir: dir.join(super::dated("lecture")),
            name,
            mode,
            frames: file.frames,
            start: Some(file.header.start),
            seed: Some(file.header.seed),
            weather_forced: Some(file.header.weather_forced),
            ..Self::empty()
        })
    }

    /// Un parcours : ses entrées seules, depuis où est le joueur
    pub(crate) fn from_parcours(parcours: Parcours) -> Self {
        let base = herocraft_common::paths::data_path(crate::capture::CAPTURES_DIR);
        Self {
            out_dir: base.join(super::dated(&format!("parcours-{}", super::clean_name(&parcours.name)))),
            name: parcours.name,
            mode: Mode::Inputs,
            frames: parcours.frames,
            seed: parcours.seed,
            // Le relief est déjà là : une courte préparation pour que tout soit posé
            prep_secs: 0.5,
            ..Self::empty()
        }
    }

    fn empty() -> Self {
        Self {
            name: String::new(),
            mode: Mode::Poses,
            frames: Vec::new(),
            start: None,
            seed: None,
            weather_forced: None,
            weather_before: None,
            next: 0,
            prep_secs: PREP_SECS,
            prep_frames: PREP_FRAMES,
            out_dir: PathBuf::new(),
            every: None,
            quit_at_end: false,
            sentinel_frame: 0,
            stop: false,
            max_gap: 0.0,
            first_gap: None,
        }
    }

    /// Une image commence, après `real_dt` secondes réelles
    pub(crate) fn tick(&mut self, real_dt: f32) -> Tick {
        if self.stop || self.next >= self.frames.len() {
            return Tick::Done;
        }
        if self.prep_secs > 0.0 || self.prep_frames > 0 {
            self.prep_secs -= real_dt;
            self.prep_frames = self.prep_frames.saturating_sub(1);
            return Tick::Prepare;
        }
        let frame = &self.frames[self.next];
        let first = self.next == 0;
        self.next += 1;
        Tick::Play { dt: frame.dt.clamp(1e-4, 0.5), events: frame.events.clone(), first }
    }

    /// La pose enregistrée à la fin de l'image en cours
    pub(crate) fn expected_pose(&self) -> Option<Pose> {
        self.next.checked_sub(1).and_then(|i| self.frames.get(i)).and_then(|f| f.pose)
    }

    pub(crate) fn playing(&self) -> bool {
        self.prep_secs <= 0.0 && self.prep_frames == 0 && self.next > 0
    }

    pub(crate) fn len(&self) -> usize {
        self.frames.len()
    }

    /// Mode `entrees` : écart entre les pieds du joueur et ceux de l'enregistrement
    pub(crate) fn measure(&mut self, feet: glam::Vec3, block: f32) {
        let Some(pose) = self.expected_pose().filter(|_| self.mode == Mode::Inputs && self.playing()) else { return };
        let gap = (feet - pose.position()).length() / block.max(1e-6);
        self.max_gap = self.max_gap.max(gap);
        if gap > DIVERGED_BLOCKS && self.first_gap.is_none() {
            self.first_gap = Some((self.next, gap));
        }
    }

    /// Le rapport de fin, avec les signalements des détecteurs pendant la lecture
    pub(crate) fn report(&self, anomalies: &[Anomaly], captures: &[PathBuf]) -> String {
        let seconds: f32 = self.frames[..self.next.min(self.frames.len())].iter().map(|f| f.dt).sum();
        let mut out = String::new();
        let _ = writeln!(out, "Lecture de « {} » ({})", self.name, if self.mode == Mode::Poses { "poses" } else { "entrées" });
        let _ = writeln!(
            out,
            "Images lues : {} sur {} ({seconds:.1} s){}",
            self.next,
            self.frames.len(),
            if self.stop { ", arrêtée" } else { "" }
        );
        if self.mode == Mode::Inputs && self.frames.iter().any(|f| f.pose.is_some()) {
            match self.first_gap {
                Some((frame, gap)) => {
                    let _ = writeln!(out, "Écart avec l'enregistrement : {:.2} blocs au plus, {gap:.2} dès l'image {frame}", self.max_gap);
                }
                None => {
                    let _ = writeln!(out, "Écart avec l'enregistrement : {:.3} bloc au plus (fidèle)", self.max_gap);
                }
            }
        }
        if anomalies.is_empty() {
            let _ = writeln!(out, "Détecteurs : rien à signaler");
        } else {
            let _ = writeln!(out, "Détecteurs : {} signalements", anomalies.len());
            // Les lenteurs (images longues, saccades) en une ligne : elles noieraient les bugs
            let slow: Vec<&Anomaly> = anomalies.iter().filter(|a| !a.kind.serious()).collect();
            if let Some(worst) = slow.iter().max_by(|a, b| a.detail.len().cmp(&b.detail.len()).then(a.frame.cmp(&b.frame))) {
                let mut kinds: Vec<&str> = slow.iter().map(|a| a.kind.name()).collect();
                kinds.dedup();
                let _ = writeln!(out, "  lenteurs : {} relevés ({}), par exemple : {}", slow.len(), kinds.join(", "), worst.detail);
            }
            for a in anomalies.iter().filter(|a| a.kind.serious()) {
                let frame = a.frame.saturating_sub(self.sentinel_frame);
                let _ = writeln!(out, "  image {frame:>5}  {:<16} {}", a.kind.name(), a.detail);
            }
        }
        if !captures.is_empty() {
            let _ = writeln!(out, "Captures : {} dans {}", captures.len(), self.out_dir.display());
        }
        out
    }

    /// Une ligne pour le chat
    pub(crate) fn summary(&self, anomalies: usize) -> String {
        format!(
            "Replay \"{}\" finished: {} frames, {} detector reports{} — {}",
            self.name,
            self.next,
            anomalies,
            match (self.mode, self.first_gap) {
                (Mode::Inputs, Some((frame, _))) if self.frames.iter().any(|f| f.pose.is_some()) => format!(", diverged at frame {frame}"),
                _ => String::new(),
            },
            self.out_dir.display()
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frames(n: usize) -> Vec<FrameRec> {
        (0..n)
            .map(|i| FrameRec { dt: 0.02, events: vec![], pose: Some(Pose { pos: [i as f32, 0.0, 0.0], ..Default::default() }) })
            .collect()
    }

    #[test]
    fn playback_prepares_then_plays_every_frame_once() {
        let mut p = Playback { frames: frames(3), mode: Mode::Inputs, ..Playback::empty() };
        let mut prepared = 0;
        let mut played = Vec::new();
        loop {
            match p.tick(0.5) {
                Tick::Prepare => prepared += 1,
                Tick::Play { dt, first, .. } => {
                    played.push((dt, first));
                    p.measure(glam::Vec3::new(p.next as f32 - 1.0 + if p.next == 3 { 2.0 } else { 0.0 }, 0.0, 0.0), 1.0);
                }
                Tick::Done => break,
            }
        }
        assert_eq!(prepared, PREP_FRAMES as usize);
        assert_eq!(played, vec![(0.02, true), (0.02, false), (0.02, false)]);
        assert_eq!(p.first_gap, Some((3, 2.0)));
        let report = p.report(&[], &[]);
        assert!(report.contains("dès l'image 3"), "{report}");
    }

    #[test]
    fn launch_flags_are_read() {
        let args: Vec<String> =
            ["herocraft", "--replay", "bug-1", "--rafale", "2", "--quitter-apres"].iter().map(|s| s.to_string()).collect();
        let r = LaunchRequest::from_args(&args).unwrap();
        assert_eq!(r.replay.as_deref(), Some("bug-1"));
        assert_eq!(r.every, Some(2));
        assert!(r.quit && !r.inputs);
        assert_eq!(LaunchRequest::from_args(&["herocraft".to_string()]), None);
    }
}
