//! Ce qui monte d'un feu, au menu comme dans le monde : halo chaud au sol, braises qui jaillissent
//! puis ralentissent en refroidissant, un ruban de braises qui s'enroule dans le courant
//! d'air chaud, et fumée qui se ronge en montant (les flammes sont celles de `fire_render`).
//!
//! Tout est posé dans le repère local du feu (sa verticale `up` et deux axes tirés d'elle) : les
//! braises suivent le feu, pas la caméra.

use glam::{Vec3, vec3};
use herocraft_common::tangent_frame;

use crate::effects::{EffectQuad, FX_GLOW, FX_MIST, FX_STAR, KIND_FX};

/// Valeur pseudo-aléatoire dans [0, 1] tirée d'un entier
pub(crate) fn rand01(seed: u32) -> f32 {
    let mut h = seed.wrapping_mul(0x9E37_79B9) ^ 0x85EB_CA6B;
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    (h & 0xFFFF) as f32 / 65535.0
}

/// Axes d'un quad tourné vers l'œil, gardé droit selon `up_world`
pub(crate) fn billboard_axes(pos: Vec3, eye: Vec3, up_world: Vec3) -> (Vec3, Vec3) {
    let to_p = (pos - eye).normalize_or(Vec3::X);
    let mut v = (up_world - to_p * up_world.dot(to_p)).normalize_or_zero();
    if v == Vec3::ZERO {
        v = tangent_frame(up_world).0;
    }
    let u = v.cross(to_p).normalize_or_zero();
    (u, v)
}

/// Ralentit en fin de course
pub(crate) fn ease_out(x: f32) -> f32 {
    1.0 - (1.0 - x.clamp(0.0, 1.0)).powi(3)
}

/// Un effet « de studio » (`KIND_FX`) : tache de bruit rongée par `erosion`, colorée selon son
/// intensité ; `glow` : part ajoutée à la lumière (1 : lueur, 0 : voile)
#[allow(clippy::too_many_arguments)]
pub(crate) fn fx(
    c: Vec3,
    u: Vec3,
    v: Vec3,
    rgb: Vec3,
    alpha: f32,
    erosion: f32,
    scale: f32,
    glow: f32,
    time: f32,
    mode: f32,
) -> EffectQuad {
    EffectQuad {
        center: [c.x, c.y, c.z, KIND_FX as f32],
        axis_u: u.extend(erosion.clamp(0.0, 1.0)).to_array(),
        axis_v: v.extend(scale).to_array(),
        color: [rgb.x, rgb.y, rgb.z, alpha.clamp(0.0, 1.0)],
        extra: [255.0, glow, time, mode],
    }
}

/// Point d'un des deux rubans de braises, à la part `x` (0 : au ras des flammes, 1 : en haut) de
/// sa montée, dans le repère du feu (x, hauteur, z), en blocs. Le ruban tourne lentement sur
/// lui-même ; son rayon s'ouvre en montant.
pub(crate) fn spiral_point(arm: usize, x: f32, time: f32) -> Vec3 {
    let turn = time * 0.9 + arm as f32 * std::f32::consts::PI + x * 9.5;
    let radius = 0.18 + 0.55 * x;
    vec3(turn.cos() * radius, 1.0 + 5.5 * x, turn.sin() * radius)
}

/// Les effets d'un feu posé en `center` (le pied des flammes), de verticale `up`. `b` : taille
/// d'un bloc, `scale` : taille du feu (1 : un feu de camp).
pub(crate) fn push_fire_fx(center: Vec3, up: Vec3, b: f32, time: f32, eye: Vec3, scale: f32, out: &mut Vec<EffectQuad>) {
    let up = up.normalize_or(Vec3::Y);
    let (east, north) = tangent_frame(up);
    let local = |p: Vec3| center + (east * p.x + up * p.y + north * p.z) * (b * scale);
    let (u, v) = billboard_axes(center, eye, up);
    let breathe = 0.92 + 0.05 * (time * 5.3).sin() + 0.03 * (time * 11.7).sin();
    let r = 1.6 * b * scale * breathe;
    out.push(fx(local(vec3(0.0, 0.35, 0.0)), u * r, v * r * 0.8, Vec3::new(1.5, 0.55, 0.15), 0.35, 0.05, 1.5, 1.0, time, FX_GLOW));

    // Braises : chacune sa vie, sa vitesse et sa taille ; jaillit vite, ralentit, refroidit
    for i in 0..28 {
        let k = i as u32;
        let life = 1.4 + 1.2 * rand01(k * 7 + 1);
        let age = (time + rand01(k * 13 + 3) * 10.0) % life;
        let x = age / life;
        let seed = ((time + rand01(k * 13 + 3) * 10.0) / life).floor() as u32 ^ k;
        let a = rand01(seed * 31 + 5) * std::f32::consts::TAU;
        let spread = 0.15 + 0.5 * rand01(seed * 17 + 9);
        let rise = (1.2 + 2.6 * rand01(seed * 11 + 2)) * ease_out(x);
        let wander = (time * 3.0 + i as f32).sin() * 0.15 * x;
        let p = local(vec3(a.cos() * spread * x + wander, 0.4 + rise, a.sin() * spread * x));
        let (pu, pv) = billboard_axes(p, eye, up);
        let size = (0.05 + 0.05 * rand01(seed * 3)) * b * scale * (1.0 - 0.6 * x);
        let hot = Vec3::new(2.6, 1.6, 0.6).lerp(Vec3::new(1.6, 0.35, 0.08), x);
        let blink = 0.75 + 0.25 * (time * 23.0 + i as f32 * 1.7).sin();
        out.push(fx(p, pu * size, pv * size, hot, (1.0 - x).powf(0.5) * blink, 0.0, 1.0, 1.0, time, FX_STAR));
    }

    // Ruban de braises : un chapelet serré d'étincelles le long de la spirale, qui monte en
    // continu (chacune glisse le long du ruban) et pâlit vers le haut
    const SPARKS: usize = 70;
    for arm in 0..1 {
        for i in 0..SPARKS {
            let x = ((i as f32 + time * 2.2) / SPARKS as f32).fract();
            // Un peu d'écart autour du ruban : un nuage d'étincelles qui le suit
            let jitter = vec3(rand01(i as u32 * 7 + 1) - 0.5, 0.0, rand01(i as u32 * 7 + 2) - 0.5) * (0.7 * x);
            let p = local(spiral_point(arm, x, time) + jitter);
            let (pu, pv) = billboard_axes(p, eye, up);
            let size = (0.07 - 0.035 * x) * b * scale;
            let hot = Vec3::new(2.4, 1.7, 0.7).lerp(Vec3::new(1.8, 0.6, 0.12), x);
            let fade = (x * 8.0).min(1.0) * (1.0 - x).powf(1.3);
            out.push(fx(p, pu * size, pv * size, hot, 0.85 * fade, 0.0, 1.0, 1.0, time, FX_STAR));
        }
    }

    // Traînées dorées : de fines étincelles qui suivent le ruban un peu plus au large
    for i in 0..30 {
        let x = ((i as f32 + time * 1.4) / 30.0).fract();
        let along = spiral_point(0, x, time - 0.35);
        let p = local(vec3(along.x * 1.5, along.y, along.z * 1.5));
        let (pu, pv) = billboard_axes(p, eye, up);
        let size = 0.055 * b * scale;
        let fade = (x * 6.0).min(1.0) * (1.0 - x);
        out.push(fx(p, pu * size, pv * size, Vec3::new(2.8, 2.0, 0.8), 0.85 * fade, 0.0, 1.0, 1.0, time, FX_STAR));
    }

    // Fumée : de grandes volutes sombres qui montent, s'élargissent et se rongent
    for i in 0..5 {
        let life = 6.0;
        let age = (time + i as f32 * life / 5.0) % life;
        let x = age / life;
        let drift = (time * 0.3 + i as f32 * 1.3).sin() * 0.8 * x;
        let p = local(vec3(0.0, 1.6 + ease_out(x) * 4.5, 0.0)) + u * (drift * b * scale);
        let (pu, pv) = billboard_axes(p, eye, up);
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

/// Cercle de runes allumé autour d'un feu : un anneau fin et continu posé au sol (rayon `radius`
/// en blocs), doublé d'un second plus mince à l'intérieur, qui respire doucement
pub(crate) fn push_rune_ring(center: Vec3, up: Vec3, radius: f32, b: f32, time: f32, out: &mut Vec<EffectQuad>) {
    let up = up.normalize_or(Vec3::Y);
    let (east, north) = tangent_frame(up);
    let breathe = 0.85 + 0.15 * (time * 1.3).sin();
    for (ring, (r, size, k)) in [(radius, 0.11, 0.55), (radius - 0.28, 0.06, 0.35)].into_iter().enumerate() {
        let n = (r * 40.0) as usize;
        for i in 0..n {
            let a = i as f32 / n as f32 * std::f32::consts::TAU;
            // Les runes : l'anneau extérieur s'épaissit par endroits
            let rune = if ring == 0 && (i % 6) < 2 { 1.6 } else { 1.0 };
            let p = center + (east * a.cos() + north * a.sin()) * (r * b) + up * (0.03 * b);
            let s = size * rune * b;
            out.push(fx(p, east * s, north * s, Vec3::new(1.6, 1.25, 0.55), k * breathe, 0.0, 1.0, 1.0, time, FX_GLOW));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_spiral_rises_and_widens() {
        let low = spiral_point(0, 0.1, 3.0);
        let high = spiral_point(0, 0.9, 3.0);
        assert!(high.y > low.y + 3.0);
        assert!(high.x.hypot(high.z) > low.x.hypot(low.z));
        // Les deux bras se font face
        let a = spiral_point(0, 0.5, 1.0);
        let b = spiral_point(1, 0.5, 1.0);
        assert!((a.x + b.x).abs() < 1e-4 && (a.z + b.z).abs() < 1e-4);
    }

    #[test]
    fn test_fire_fx_follow_the_fire_not_the_camera() {
        // Les braises sont posées dans le repère du feu : la caméra ne change que l'orientation
        // des quads, pas leur place
        let center = vec3(10.0, 500.0, -3.0);
        let mut a = Vec::new();
        let mut b = Vec::new();
        push_fire_fx(center, center, 1.0, 2.0, center + vec3(5.0, 1.0, 0.0), 1.0, &mut a);
        push_fire_fx(center, center, 1.0, 2.0, center + vec3(-3.0, 2.0, 7.0), 1.0, &mut b);
        assert_eq!(a.len(), b.len());
        for (qa, qb) in a.iter().zip(&b).skip(1) {
            if qa.extra[3] == FX_STAR {
                assert_eq!(qa.center, qb.center);
            }
        }
    }
}
