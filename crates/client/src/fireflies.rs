//! Lucioles : au ras du sol, autour du joueur, les nuits chaudes de la belle saison quand il ne
//! pleut pas. Chacune flotte autour de sa place, s'allume et s'éteint à son rythme, puis s'en va.

use glam::Vec3;
use herocraft_world::weather::SNOW_TEMPERATURE;
use herocraft_world::{BlockGeometry, PlanetWorldGenerator, Season, WeatherSample};

use crate::audio::synth::Noise;
use crate::collision::VoxelCollider;
use crate::effects::{EffectQuad, KIND_SPRITE, NO_TEXTURE};

/// Lucioles au plus, par une nuit idéale
const MAX_FLIES: usize = 48;
/// Distance de leur place au joueur, en blocs
const RANGE_BLOCKS: f32 = 14.0;
/// Nouvelles lucioles par seconde, au plus
const SPAWN_PER_SECOND: f32 = 12.0;

#[derive(Debug, Clone, Copy)]
struct Fly {
    /// Sa place, au-dessus du sol
    home: Vec3,
    up: Vec3,
    east: Vec3,
    north: Vec3,
    seed: f32,
    age: f32,
    life: f32,
}

pub(crate) struct Fireflies {
    flies: Vec<Fly>,
    rng: Noise,
    spawn_debt: f32,
    /// Part des lucioles de cette nuit (0 à 1), pour le test
    pub density: f32,
}

impl Default for Fireflies {
    fn default() -> Self {
        Self { flies: Vec::new(), rng: Noise::new(0x1F1E), spawn_debt: 0.0, density: 0.0 }
    }
}

/// Lucioles de cette nuit, de 0 à 1 : nuit noire, belle saison, chaleur, sans pluie
pub(crate) fn firefly_density(sample: &WeatherSample, sun_height: f32) -> f32 {
    let s = |a: f32, b: f32, x: f32| {
        let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    let night = s(-0.02, -0.15, sun_height);
    let season = match sample.season {
        Season::Summer => 1.0,
        Season::Spring => 0.25 + 0.6 * sample.season_progress,
        Season::Autumn => 0.6 * (1.0 - sample.season_progress),
        Season::Winter => 0.0,
    };
    // Sans saisons sous les tropiques : toute l'année
    let season = season.max(1.0 - sample.season_strength);
    let warm = s(SNOW_TEMPERATURE + 0.12, SNOW_TEMPERATURE + 0.3, sample.temperature);
    let dry = 1.0 - s(0.05, 0.3, sample.precipitation);
    let calm = 1.0 - s(0.5, 0.85, sample.wind);
    night * season * warm * dry * calm
}

impl Fireflies {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn update(
        &mut self,
        dt: f32,
        density: f32,
        collider: Option<&VoxelCollider>,
        generator: &PlanetWorldGenerator,
        feet: Vec3,
        base_radius: f32,
    ) {
        self.density = density;
        let geometry = BlockGeometry::new(base_radius as f64);
        let block = geometry.block_height as f32;
        let up = feet.normalize_or_zero();
        let range = (RANGE_BLOCKS + 4.0) * block;
        for f in &mut self.flies {
            f.age += dt;
        }
        self.flies.retain(|f| f.age < f.life && (f.home - feet).length() < range);

        let wanted = (MAX_FLIES as f32 * density) as usize;
        let Some(collider) = collider else { return };
        if self.flies.len() >= wanted {
            self.spawn_debt = 0.0;
            return;
        }
        let Some(at) = geometry.block_at_point(feet.as_dvec3()) else { return };
        self.spawn_debt = (self.spawn_debt + dt * SPAWN_PER_SECOND).min(4.0);
        let (east, north) = herocraft_common::tangent_frame(up);
        while self.spawn_debt >= 1.0 && self.flies.len() < wanted {
            self.spawn_debt -= 1.0;
            let dx = ((self.rng.unit() * 2.0 - 1.0) * RANGE_BLOCKS) as i32;
            let dz = ((self.rng.unit() * 2.0 - 1.0) * RANGE_BLOCKS) as i32;
            let (x, z) = (at.x + dx, at.z + dz);
            let face_blocks = herocraft_world::FACE_BLOCKS;
            if !(0..face_blocks).contains(&x) || !(0..face_blocks).contains(&z) {
                continue;
            }
            let Some(&(top, water)) = collider.support_tops(generator, at.face, &[(x, z)]).first() else { continue };
            if water || !top.is_finite() || top == f32::MAX {
                continue;
            }
            let (u, v) = (self.rng.unit() as f64, self.rng.unit() as f64);
            let dir = geometry.corner(at.face, x as f64 + u, 0.0, z as f64 + v).normalize().as_vec3();
            let height = 0.3 + 1.6 * self.rng.unit() * self.rng.unit();
            self.flies.push(Fly {
                home: dir * (top + height * block),
                up: dir,
                east,
                north,
                seed: self.rng.unit() * 100.0,
                age: 0.0,
                life: 8.0 + 14.0 * self.rng.unit(),
            });
        }
    }

    /// Les lucioles allumées : un point vif et un halo, qui ajoutent leur lumière
    pub(crate) fn push_quads(&self, clock: f32, eye: Vec3, block: f32, out: &mut Vec<EffectQuad>) {
        for f in &self.flies {
            let t = clock + f.seed;
            // Elle erre lentement autour de sa place
            let wander = f.east * (t * 0.31).sin() * 0.7 + f.north * (t * 0.23 + 1.3).cos() * 0.7 + f.up * (t * 0.47).sin() * 0.25;
            let pos = f.home + wander * block;
            // Un éclair d'une seconde, puis l'obscurité
            let pulse = ((t * (0.9 + 0.02 * f.seed)).sin() * 0.5 + 0.5).powf(6.0);
            let fade = (f.age / 1.5).min(1.0) * ((f.life - f.age) / 1.5).min(1.0);
            // Pas collée à l'œil : une tache floue qui cache l'écran
            let near = ((eye - pos).length() / block - 1.0).clamp(0.0, 1.0);
            let glow = pulse * fade * near;
            if glow < 0.02 {
                continue;
            }
            let view = (eye - pos).normalize_or(f.up);
            let u = f.up.cross(view).normalize_or(f.east);
            let v = view.cross(u).normalize_or(f.up);
            for (size, strength) in [(0.056, 4.0), (0.22, 0.3)] {
                let half = size * block;
                out.push(EffectQuad {
                    center: [pos.x, pos.y, pos.z, KIND_SPRITE as f32],
                    axis_u: [u.x * half, u.y * half, u.z * half, 0.0],
                    axis_v: [v.x * half, v.y * half, v.z * half, 0.0],
                    color: [0.78 * strength * glow, 1.0 * strength * glow, 0.32 * strength * glow, glow],
                    extra: [NO_TEXTURE as f32, 1.0, 0.0, 0.0],
                });
            }
        }
    }
}
