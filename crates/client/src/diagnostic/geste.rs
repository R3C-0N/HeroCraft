//! Les gestes de souris « humains » des parcours : au lieu d'une rotation à vitesse constante
//! (`tourner`), des comptes de souris bruts comme ceux d'une vraie main, envoyés par le même
//! chemin que la souris du joueur (sensibilité, inversion, détecteurs).
//!
//! Un geste part doucement, accélère, dépasse un peu la cible puis revient (le profil à secousse
//! minimale des mouvements de la main), décrit un léger arc au lieu d'une droite, et tremble un
//! peu. Les comptes sont entiers, en paquets de souris à 1000 Hz. Le hasard vient de la ligne du
//! parcours : le même fichier donne toujours le même geste.

use crate::input::{Controls, LOOK_RADIANS_PER_COUNT};

/// Paquets de souris par image (une souris à 1000 Hz en envoie ~16 par image à 60 i/s)
const PACKETS: i32 = 8;
/// Part du geste passée à aller jusqu'au dépassement ; le reste corrige
const MAIN_SHARE: f32 = 0.72;

/// Hasard reproductible (xorshift), semé par la ligne du parcours
struct Rng(u64);

impl Rng {
    fn new((name, line): (&str, usize)) -> Self {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for b in name.bytes().chain(line.to_le_bytes()) {
            h = (h ^ b as u64).wrapping_mul(0x0100_0000_01b3);
        }
        Self(h | 1)
    }

    /// Entre -1 et 1
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        ((self.0 >> 40) as f32 / (1u64 << 24) as f32) * 2.0 - 1.0
    }
}

/// Profil à secousse minimale : de 0 à 1, vitesse nulle aux deux bouts
fn min_jerk(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * t * (10.0 + t * (-15.0 + 6.0 * t))
}

/// Les comptes de souris (dx, dy) de chacune des `frames` images d'un geste de `yaw_deg`
/// (vers la droite) et `pitch_deg` (vers le haut). Leur somme donne exactement le geste.
pub(crate) fn motion(yaw_deg: f32, pitch_deg: f32, frames: usize, controls: &Controls, seed: (&str, usize)) -> Vec<(i32, i32)> {
    let step = LOOK_RADIANS_PER_COUNT * controls.mouse_sensitivity.max(1e-3);
    let pitch_sign = if controls.invert_y { 1.0 } else { -1.0 };
    let total_x = yaw_deg.to_radians() / step;
    let total_y = pitch_deg.to_radians() / step * pitch_sign;
    let mut rng = Rng::new(seed);
    // Un geste rapide dépasse davantage ; un geste lent presque pas
    let secs = frames as f32 / 60.0;
    let speed = (yaw_deg.hypot(pitch_deg) / secs.max(1e-3) / 400.0).clamp(0.0, 1.0);
    let overshoot = (0.03 + 0.09 * speed) * (1.0 + 0.3 * rng.next());
    // L'arc : la main tourne autour du poignet, le trajet bombe sur le côté
    let length = total_x.hypot(total_y);
    let bow = length * (0.035 + 0.02 * rng.next());
    let (nx, ny) = if length > 0.0 { (-total_y / length, total_x / length) } else { (0.0, 0.0) };
    // Le tremblement : une ou deux unités, lissé pour ne pas vibrer d'une image à l'autre
    let tremor = 0.6 + 0.3 * rng.next();
    let (mut jx, mut jy) = (0.0f32, 0.0f32);

    let at = |t: f32, jx: f32, jy: f32| -> (f32, f32) {
        // Aller jusqu'à 1 + dépassement, puis revenir à 1
        let s = if t < MAIN_SHARE {
            (1.0 + overshoot) * min_jerk(t / MAIN_SHARE)
        } else {
            1.0 + overshoot * (1.0 - min_jerk((t - MAIN_SHARE) / (1.0 - MAIN_SHARE)))
        };
        let arc = bow * (std::f32::consts::PI * t.min(1.0)).sin();
        // Le tremblement s'éteint à l'arrivée : le geste finit pile sur sa cible
        let fade = (std::f32::consts::PI * t.min(1.0)).sin();
        (total_x * s + nx * arc + jx * fade, total_y * s + ny * arc + jy * fade)
    };

    let mut out = Vec::with_capacity(frames);
    let (mut sent_x, mut sent_y) = (0i32, 0i32);
    for f in 1..=frames {
        jx = 0.7 * jx + 0.3 * tremor * 3.0 * rng.next();
        jy = 0.7 * jy + 0.3 * tremor * 3.0 * rng.next();
        let (x, y) = if f == frames { (total_x, total_y) } else { at(f as f32 / frames as f32, jx, jy) };
        let (x, y) = (x.round() as i32, y.round() as i32);
        out.push((x - sent_x, y - sent_y));
        (sent_x, sent_y) = (x, y);
    }
    out
}

/// Les comptes d'une image, répartis en paquets d'entiers (aucun si la main ne bouge pas)
pub(crate) fn packets(dx: i32, dy: i32) -> Vec<(i32, i32)> {
    let n = PACKETS.min(dx.abs().max(dy.abs()));
    (0..n).map(|k| (dx * (k + 1) / n - dx * k / n, dy * (k + 1) / n - dy * k / n)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_gesture_lands_on_target_with_a_human_shape() {
        let controls = Controls::default();
        let step = LOOK_RADIANS_PER_COUNT * controls.mouse_sensitivity;
        let g = motion(120.0, 0.0, 21, &controls, ("essai", 3));
        assert_eq!(g.len(), 21);
        let sum_x: i32 = g.iter().map(|d| d.0).sum();
        let sum_y: i32 = g.iter().map(|d| d.1).sum();
        assert_eq!(sum_x, (120f32.to_radians() / step).round() as i32);
        assert_eq!(sum_y, 0);
        // Lent au départ, rapide au milieu, et un retour en arrière (le dépassement corrigé)
        let peak = g.iter().map(|d| d.0).max().unwrap();
        assert!(g[0].0 < peak / 3 && g[10].0 > peak / 2, "{g:?}");
        assert!(g.iter().any(|d| d.0 < 0), "pas de correction : {g:?}");
        // L'arc : de la hauteur en chemin, rendue à l'arrivée
        assert!(g.iter().any(|d| d.1 != 0));
        // Reproductible
        assert_eq!(g, motion(120.0, 0.0, 21, &controls, ("essai", 3)));
    }

    #[test]
    fn packets_add_up() {
        for (dx, dy) in [(0, 0), (3, -1), (-97, 12), (1, 0)] {
            let p = packets(dx, dy);
            assert_eq!(p.iter().map(|d| d.0).sum::<i32>(), dx);
            assert_eq!(p.iter().map(|d| d.1).sum::<i32>(), dy);
            assert!(p.len() <= PACKETS as usize);
        }
    }
}
