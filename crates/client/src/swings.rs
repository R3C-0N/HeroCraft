//! Gestes de l'objet tenu, hors des compétences : coup d'arme, minage, parade au bouclier.
//! Chaque geste est un fichier de `assets/hero/animations/` (`swing*.json`) en `"relative": "held"` :
//! il tourne les os depuis la pose de tenue (bras levé, arme en avant), si bien qu'un même geste
//! se joue à la première et à la troisième personne. Pour ajouter un mouvement (balancement de
//! la marche, recul à l'impact…), il suffit d'un fichier de plus et d'un appel à `Swings::play`.

use std::time::Instant;

use herocraft_common::WeaponKind;

use crate::gestures::GestureLibrary;
use crate::hero_model::{Bone, FigurePose};

/// Levée du bras de la pose de tenue à partir de laquelle on est à la première personne
const FIRST_PERSON_HOLD: f32 = crate::equipment_models::FIRST_PERSON_RAISE;
/// À la première personne, l'épaule est contre l'œil : les gestes y sont moins amples, pour que
/// l'arme reste dans le champ et que le bras ne bouche pas la vue
const FIRST_PERSON_AMPLITUDE: f32 = 0.5;

/// Les gestes de l'objet tenu, par famille
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SwingStyle {
    /// Épée, dague, bouclier : coup latéral
    Slash,
    /// Hache, masse, outils, bâton, crosse d'arc : de haut en bas ; aussi le minage
    Chop,
    /// Lance : estoc
    Thrust,
    /// Mains nues, gantelet
    Punch,
    /// Bouclier levé (clic droit tenu)
    Parry,
}

impl SwingStyle {
    /// Le coup de la famille d'arme `kind` (`None` : mains nues ou objet qui n'est pas une arme)
    pub(crate) fn strike(kind: Option<WeaponKind>) -> Self {
        match kind {
            Some(WeaponKind::Sword | WeaponKind::Dagger | WeaponKind::Shield) => SwingStyle::Slash,
            Some(WeaponKind::Spear) => SwingStyle::Thrust,
            Some(WeaponKind::Gauntlet) | None => SwingStyle::Punch,
            Some(WeaponKind::Axe | WeaponKind::Mace | WeaponKind::Tool | WeaponKind::Staff | WeaponKind::Bow | WeaponKind::Crossbow) => {
                SwingStyle::Chop
            }
        }
    }

    /// Le fichier du geste
    pub(crate) fn gesture(self) -> &'static str {
        match self {
            SwingStyle::Slash => "swingSlash",
            SwingStyle::Chop => "swingChop",
            SwingStyle::Thrust => "swingThrust",
            SwingStyle::Punch => "swingPunch",
            SwingStyle::Parry => "swingParry",
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct Swing {
    style: SwingStyle,
    started: Instant,
    duration: f32,
    /// Garde : l'instant où le bouton a été relâché (`None` : toujours tenue)
    released: Option<Instant>,
    /// Le geste frappe quelque chose (bête, bloc miné) : il recule à l'impact, s'il n'y est pas
    /// encore passé
    hit_pending: bool,
}

/// Le geste en cours de l'objet tenu du joueur local
#[derive(Debug, Default)]
pub(crate) struct Swings {
    current: Option<Swing>,
}

impl Swings {
    /// Joue le geste `style` en `duration` secondes (`None` : la durée du fichier), sauf garde en cours
    pub(crate) fn play(&mut self, library: &GestureLibrary, style: SwingStyle, duration: Option<f32>, now: Instant) {
        let Some(gesture) = library.get(style.gesture()) else { return };
        if self.current.is_some_and(|s| s.style == SwingStyle::Parry && s.released.is_none()) {
            return;
        }
        let duration = duration.unwrap_or(gesture.duration).max(0.05);
        self.current = Some(Swing { style, started: now, duration, released: None, hit_pending: false });
    }

    /// Le geste qui vient de partir frappe quelque chose : il reculera à son impact
    fn mark_hit(&mut self, now: Instant) {
        if let Some(s) = self.current.as_mut().filter(|s| s.started == now && s.style != SwingStyle::Parry) {
            s.hit_pending = true;
        }
    }

    /// Le geste en cours vient de passer son impact sur ce qu'il frappe (une seule fois par geste)
    pub(crate) fn take_impact(&mut self, library: &GestureLibrary, now: Instant) -> bool {
        let Some((style, u)) = self.progress(library, now) else { return false };
        let impact = library.get(style.gesture()).map_or(0.5, |g| g.impact);
        match self.current.as_mut() {
            Some(s) if s.hit_pending && u >= impact => {
                s.hit_pending = false;
                true
            }
            _ => false,
        }
    }

    /// Un coup porté (`strike` a réussi) : le geste de la famille, assez court pour finir avant
    /// le coup suivant (`interval`)
    pub(crate) fn strike(&mut self, library: &GestureLibrary, kind: Option<WeaponKind>, interval: f32, now: Instant) {
        let style = SwingStyle::strike(kind);
        let full = library.get(style.gesture()).map_or(0.5, |g| g.duration);
        self.play(library, style, Some(full.min(interval * 0.95)), now);
        self.mark_hit(now);
    }

    /// Le clic gauche tenu sans frapper de bête : sur un bloc, on mine de haut en bas, un geste
    /// par coup (`period`) ; dans le vide, le coup de l'arme tenue. Un nouveau geste part quand le
    /// précédent est fini.
    pub(crate) fn hold_attack(&mut self, library: &GestureLibrary, kind: Option<WeaponKind>, on_block: bool, period: f32, now: Instant) {
        if self.is_playing(now) {
            return;
        }
        if on_block {
            self.play(library, SwingStyle::Chop, Some(period), now);
            self.mark_hit(now);
        } else {
            // Dans le vide, le coup ne porte sur rien : pas de recul
            let style = SwingStyle::strike(kind);
            self.play(library, style, library.get(style.gesture()).map(|g| g.duration), now);
        }
    }

    /// Le clic droit tenu, bouclier en main : le bouclier se lève et reste levé ; relâché, il redescend
    pub(crate) fn guard(&mut self, library: &GestureLibrary, held: bool, now: Instant) {
        let guarding = self.current.filter(|s| s.style == SwingStyle::Parry);
        match (held, guarding) {
            (true, None) => self.play(library, SwingStyle::Parry, None, now),
            (true, Some(s)) if s.released.is_some() => {
                self.current = None;
                self.play(library, SwingStyle::Parry, None, now);
            }
            (false, Some(s)) if s.released.is_none() => {
                if let Some(c) = self.current.as_mut() {
                    c.released = Some(now);
                }
            }
            _ => {}
        }
    }

    /// Avancement du geste en cours, de 0 à 1 (une garde tenue reste dans sa boucle)
    fn progress(&self, library: &GestureLibrary, now: Instant) -> Option<(SwingStyle, f32)> {
        let s = self.current?;
        let elapsed = |from: Instant| now.saturating_duration_since(from).as_secs_f32() / s.duration;
        let looped = library.get(s.style.gesture()).and_then(|g| g.looped);
        let u = match (looped, s.released) {
            // Garde tenue : on monte jusqu'à la boucle et on y reste
            (Some([start, _]), None) => elapsed(s.started).min(start),
            // Relâchée : on repart de la fin de la boucle
            (Some([_, end]), Some(at)) => end + elapsed(at),
            (None, _) => elapsed(s.started),
        };
        (u < 1.0).then_some((s.style, u))
    }

    /// Un geste se joue
    pub(crate) fn is_playing(&self, now: Instant) -> bool {
        let Some(s) = self.current else { return false };
        s.released.is_none() && s.style == SwingStyle::Parry
            || now.saturating_duration_since(s.released.unwrap_or(s.started)).as_secs_f32() < s.duration
    }

    /// Pose le geste en cours par-dessus `pose`. Un bras droit au repos est d'abord levé de `hold`
    /// radians (la pose de tenue de la vue). Rend vrai si un geste se joue.
    pub(crate) fn layer(&self, library: &GestureLibrary, hold: f32, units_per_block: f32, pose: &mut FigurePose, now: Instant) -> bool {
        let amplitude = if hold >= FIRST_PERSON_HOLD { FIRST_PERSON_AMPLITUDE } else { 1.0 };
        let Some((style, u)) = self.progress(library, now) else { return false };
        let Some(gesture) = library.get(style.gesture()) else { return false };
        if pose.bone(Bone::RightArm).rotation == glam::Quat::IDENTITY {
            pose.raise_right_arm(hold);
        }
        gesture.layer(u, units_per_block, amplitude, pose);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;
    use std::time::Duration;

    fn library() -> GestureLibrary {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/hero/animations");
        GestureLibrary::load_dir(&dir).0
    }

    fn arm(pose: &FigurePose) -> f32 {
        pose.arm_raise(Bone::RightArm).to_degrees()
    }

    #[test]
    fn each_family_has_its_gesture() {
        let lib = library();
        for kind in [None, Some(WeaponKind::Sword), Some(WeaponKind::Axe), Some(WeaponKind::Spear), Some(WeaponKind::Tool)] {
            assert!(lib.get(SwingStyle::strike(kind).gesture()).is_some_and(|g| g.relative), "{kind:?}");
        }
        assert_eq!(SwingStyle::strike(Some(WeaponKind::Sword)), SwingStyle::Slash);
        assert_eq!(SwingStyle::strike(Some(WeaponKind::Tool)), SwingStyle::Chop);
        assert_eq!(SwingStyle::strike(Some(WeaponKind::Spear)), SwingStyle::Thrust);
        assert!(lib.get("swingParry").is_some_and(|g| g.looped.is_some()));
    }

    #[test]
    fn chop_winds_up_strikes_down_and_returns_to_the_hold() {
        let lib = library();
        let t0 = Instant::now();
        let mut swings = Swings::default();
        swings.play(&lib, SwingStyle::Chop, Some(1.0), t0);
        let at = |s: f32| {
            let mut pose = FigurePose::default();
            assert!(swings.layer(&lib, 60f32.to_radians(), 10.0, &mut pose, t0 + Duration::from_secs_f32(s)));
            arm(&pose)
        };
        assert!((at(0.0) - 60.0).abs() < 1.0, "part de la pose de tenue");
        assert!(at(0.35) > 100.0, "armé haut, moins ample à la première personne");
        assert!(at(0.55) < 50.0, "abattu sous la tenue");
        assert!((at(0.999) - 60.0).abs() < 3.0, "revient à la tenue");
        assert!(!swings.is_playing(t0 + Duration::from_secs_f32(1.1)));
    }

    #[test]
    fn mining_repeats_while_held_and_strike_fits_the_weapon_rhythm() {
        let lib = library();
        let t0 = Instant::now();
        let mut swings = Swings::default();
        swings.hold_attack(&lib, Some(WeaponKind::Tool), true, 0.25, t0);
        let first = swings.current.unwrap().started;
        swings.hold_attack(&lib, Some(WeaponKind::Tool), true, 0.25, t0 + Duration::from_millis(100));
        assert_eq!(swings.current.unwrap().started, first, "pas de nouveau coup avant la fin du précédent");
        let later = t0 + Duration::from_millis(260);
        swings.hold_attack(&lib, Some(WeaponKind::Tool), true, 0.25, later);
        assert_eq!(swings.current.unwrap().started, later, "le coup suivant part");
        swings.strike(&lib, Some(WeaponKind::Dagger), 0.3, later);
        let s = swings.current.unwrap();
        assert_eq!(s.style, SwingStyle::Slash);
        assert!(s.duration <= 0.3);
    }

    #[test]
    fn recoil_only_when_something_is_hit_once_at_impact() {
        let lib = library();
        let t0 = Instant::now();
        let impact = lib.get("swingChop").unwrap().impact;
        let mut swings = Swings::default();
        swings.hold_attack(&lib, Some(WeaponKind::Tool), true, 1.0, t0);
        assert!(!swings.take_impact(&lib, t0 + Duration::from_secs_f32(impact * 0.9)));
        assert!(swings.take_impact(&lib, t0 + Duration::from_secs_f32(impact + 0.01)));
        assert!(!swings.take_impact(&lib, t0 + Duration::from_secs_f32(impact + 0.05)), "une fois par coup");
        // Dans le vide : le geste se joue, sans recul
        let t1 = t0 + Duration::from_secs(2);
        swings.hold_attack(&lib, Some(WeaponKind::Sword), false, 1.0, t1);
        assert!((0..20).all(|i| !swings.take_impact(&lib, t1 + Duration::from_millis(i * 50))));
    }

    #[test]
    fn guard_holds_while_pressed_then_lowers() {
        let lib = library();
        let t0 = Instant::now();
        let mut swings = Swings::default();
        swings.guard(&lib, true, t0);
        let late = t0 + Duration::from_secs(5);
        assert!(swings.is_playing(late), "tenue tant que le bouton est enfoncé");
        let mut pose = FigurePose::default();
        assert!(swings.layer(&lib, 0.0, 10.0, &mut pose, late));
        assert!(pose.bone(Bone::RightArm).rotation.angle_between(glam::Quat::IDENTITY) > 0.3, "bras levé");
        swings.guard(&lib, false, late);
        assert!(!swings.is_playing(late + Duration::from_secs(1)));
    }
}
