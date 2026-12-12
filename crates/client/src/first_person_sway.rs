//! Petits mouvements de l'objet tenu à la première personne : il se balance au rythme des pas
//! et recule d'un coup sec quand il frappe (bloc miné, bête touchée)

use glam::Vec3;

/// Écart sur le côté au plus fort de la marche, en blocs
const BOB_SIDE: f32 = 0.035;
/// Écart vertical au plus fort de la marche, en blocs (deux creux par cycle : un par pas)
const BOB_UP: f32 = 0.025;
/// Temps de montée du recul, en secondes
const KICK_RISE: f32 = 0.035;
/// Temps de retour du recul (décroissance exponentielle), en secondes
const KICK_FALL: f32 = 0.09;
/// Recul vers soi au plus fort d'un coup plein, en blocs
const KICK_BACK: f32 = 0.09;
/// Le poing qui remonte au plus fort d'un coup plein, en blocs
const KICK_UP: f32 = 0.03;
/// Le bras qui se relève au plus fort d'un coup plein, en radians
const KICK_TILT: f32 = 9.0 * std::f32::consts::PI / 180.0;

/// Décalage du moment, dans le repère de la vue
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Sway {
    /// Vers la droite de la vue, en blocs
    pub(crate) right: f32,
    /// Vers le haut de la vue, en blocs
    pub(crate) up: f32,
    /// Vers l'avant de la vue, en blocs (négatif : vers soi)
    pub(crate) forward: f32,
    /// Le bras droit levé en plus, en radians
    pub(crate) tilt: f32,
}

impl Sway {
    /// L'œil `eye` déplacé de ce décalage, la vue regardant vers `look`
    pub(crate) fn shift_eye(&self, eye: Vec3, look: Vec3) -> Vec3 {
        let up_hint = eye.normalize_or_zero();
        let forward = look.normalize_or(up_hint.any_orthonormal_vector());
        let right = forward.cross(up_hint).normalize_or(forward.any_orthonormal_vector());
        let up = right.cross(forward);
        eye + right * self.right + up * self.up + forward * self.forward
    }
}

/// Le balancement et le recul de l'objet tenu
#[derive(Debug)]
pub(crate) struct FirstPersonSway {
    /// Temps depuis le dernier coup, en secondes
    since_kick: f32,
    /// Force du dernier coup (0 à 1)
    kick: f32,
}

impl Default for FirstPersonSway {
    fn default() -> Self {
        Self { since_kick: f32::INFINITY, kick: 0.0 }
    }
}

impl FirstPersonSway {
    /// Un coup porté, de force `strength` (0 à 1) : l'objet recule
    pub(crate) fn kick(&mut self, strength: f32) {
        // Un coup qui tombe pendant le retour du précédent repart de la position atteinte, sans
        // revenir d'abord vers l'avant
        let carried = self.kick * envelope(self.since_kick);
        self.kick = strength.clamp(0.0, 1.0).max(carried);
        self.since_kick = if self.kick > 0.0 { carried / self.kick * KICK_RISE } else { 0.0 };
    }

    /// Avance de `dt` secondes
    pub(crate) fn update(&mut self, dt: f32) {
        self.since_kick += dt.max(0.0);
    }

    /// Le décalage du moment, pour un pas à la phase `phase` (un cycle complet : deux pas) et une
    /// allure `walk` (0 à l'arrêt, 1 en marche pleine) ; `block` : taille d'un bloc
    pub(crate) fn sway(&self, phase: f32, walk: f32, block: f32) -> Sway {
        let walk = walk.clamp(0.0, 1.0);
        let k = self.kick * envelope(self.since_kick);
        Sway {
            right: BOB_SIDE * walk * phase.sin() * block,
            // Le poing descend à chaque appui, deux fois par cycle
            up: (-BOB_UP * walk * (1.0 - (2.0 * phase).cos()) * 0.5 + KICK_UP * k) * block,
            forward: -KICK_BACK * k * block,
            tilt: KICK_TILT * k,
        }
    }
}

/// Courbe du recul : montée brève, puis retour amorti (1 au plus fort)
fn envelope(t: f32) -> f32 {
    if !t.is_finite() || t < 0.0 {
        0.0
    } else if t < KICK_RISE {
        t / KICK_RISE
    } else {
        (-(t - KICK_RISE) / KICK_FALL).exp()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn at_rest_nothing_moves() {
        let sway = FirstPersonSway::default();
        assert_eq!(sway.sway(1.3, 0.0, 1.0), Sway::default());
    }

    #[test]
    fn walking_sways_side_to_side_and_dips() {
        let sway = FirstPersonSway::default();
        let quarter = sway.sway(std::f32::consts::FRAC_PI_2, 1.0, 1.0);
        assert!(quarter.right > 0.03 && quarter.up < -0.02);
        let three = sway.sway(3.0 * std::f32::consts::FRAC_PI_2, 1.0, 1.0);
        assert!(three.right < -0.03 && three.up < -0.02);
        // Entre deux pas, le poing revient en haut
        assert!(sway.sway(0.0, 1.0, 1.0).up.abs() < 1e-6);
    }

    #[test]
    fn a_hit_kicks_back_then_settles() {
        let mut sway = FirstPersonSway::default();
        sway.kick(1.0);
        sway.update(KICK_RISE);
        let peak = sway.sway(0.0, 0.0, 1.0);
        assert!((peak.forward + KICK_BACK).abs() < 1e-4 && peak.tilt > 0.0);
        sway.update(0.6);
        assert!(sway.sway(0.0, 0.0, 1.0).forward.abs() < 1e-3);
    }

    #[test]
    fn a_hit_during_the_return_never_snaps_forward() {
        let mut sway = FirstPersonSway::default();
        sway.kick(1.0);
        sway.update(KICK_RISE);
        sway.update(0.1);
        let before = sway.sway(0.0, 0.0, 1.0).forward;
        sway.kick(1.0);
        // Le recul reprend d'où il en était, puis repart vers soi
        assert!((sway.sway(0.0, 0.0, 1.0).forward - before).abs() < 1e-5);
        sway.update(0.01);
        assert!(sway.sway(0.0, 0.0, 1.0).forward < before);
    }

    #[test]
    fn shift_follows_the_view() {
        let eye = Vec3::new(0.0, 100.0, 0.0);
        let look = Vec3::Z;
        let s = Sway { right: 1.0, up: 0.0, forward: -2.0, tilt: 0.0 };
        let moved = s.shift_eye(eye, look) - eye;
        assert!((moved.z + 2.0).abs() < 1e-5);
        assert!((moved.x.abs() - 1.0).abs() < 1e-5 && moved.y.abs() < 1e-5);
    }
}
