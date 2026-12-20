//! Météo vue par le joueur : le temps qu'il fait là où il est (`herocraft_world::weather`), lissé
//! pour que les changements se fassent en douceur, les éclairs et le tonnerre des orages, la
//! neige qui tient au sol et le sol mouillé, les couleurs des saisons, et ce que le rendu en tire
//! (lumière voilée, nuages, colonnes où tombe la pluie).

use glam::Vec3;
use herocraft_world::weather::{SNOW_TEMPERATURE, year_phase};
use herocraft_world::{BlockGeometry, PlanetWorldGenerator, WeatherModel, WeatherSample};

use crate::audio::synth::Noise;
use crate::collision::VoxelCollider;
use crate::precipitation::{self, Column};
use crate::ui::LightingSettings;

/// Temps entre deux lectures du temps qu'il fait au joueur, en secondes
const SAMPLE_PERIOD: f32 = 0.5;
/// Constante de temps du lissage des changements de temps, en secondes
const SMOOTHING: f32 = 6.0;
/// Durée de l'éclair, en secondes
const FLASH_TIME: f32 = 0.35;
/// Distance des impacts d'éclair au joueur, en blocs
const BOLT_NEAREST: f32 = 45.0;
const BOLT_FARTHEST: f32 = 1400.0;
/// Vitesse du son, en blocs (mètres) par seconde : le tonnerre suit l'éclair
const SOUND_BLOCKS_PER_SECOND: f32 = 343.0;

/// Ce que le rendu et le son tirent de la météo, à chaque image
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct WeatherVisual {
    /// Couverture nuageuse, de 0 à 1
    pub cloud_cover: f32,
    /// Force de la pluie ou de la neige, de 0 à 1
    pub precipitation: f32,
    /// Part de neige dans ce qui tombe, de 0 à 1
    pub snow: f32,
    /// Force de l'orage, de 0 à 1
    pub storm: f32,
    /// Vent, de 0 à 1
    pub wind: f32,
    /// Sol mouillé, de 0 à 1 (monte sous la pluie, sèche ensuite)
    pub wetness: f32,
    /// Neige tombée sur le dessus des blocs, de 0 à 1 (monte sous la neige, fond au chaud)
    pub snow_cover: f32,
    /// Éclair en cours, de 0 à 1
    pub flash: f32,
    /// Saisons pour les feuillages et l'herbe : (automne, hiver) au nord puis au sud, de 0 à 1
    pub season: [f32; 4],
    /// Brouillard, de 0 à 1
    pub fog: f32,
    /// Sable dans l'air (tempête de sable), de 0 à 1
    pub dust: f32,
    /// Blizzard, de 0 à 1
    pub blizzard: f32,
    /// Orage qui approche : lumière jaune-vert et ciel plombé, de 0 à 1
    pub pre_storm: f32,
    /// Arc-en-ciel, de 0 à 1 : le soleil revient juste après une averse
    pub rainbow: f32,
    /// Temps réel écoulé, en secondes (balancement des feuillages au vent)
    pub clock: f32,
    /// Ciel de nuit (sky_shader.wgsl) : x = rotation des étoiles (radians), y = moment de l'année,
    /// z = pluie d'étoiles filantes (0 à 1), w = numéro de la nuit (modulo 997)
    pub night_sky: [f32; 4],
    /// x = activité des aurores cette nuit (0 à 1, avant la latitude), y = éblouissement par les
    /// lumières alentour, qui cache les étoiles (0 à 1)
    pub night_extra: [f32; 4],
}

impl WeatherVisual {
    /// Ciel voilé : assombrit et grise le ciel, de 0 à 1
    pub(crate) fn overcast(&self) -> f32 {
        ((self.cloud_cover - 0.55).max(0.0) * 0.9 + self.precipitation * 0.45 + self.storm * 0.3 + self.pre_storm * 0.25).clamp(0.0, 1.0)
    }

    /// Pour l'uniforme caméra (common.wgsl, `camera.weather_ext`) : brouillard, sable, blizzard,
    /// orage qui approche
    pub(crate) fn weather_ext_uniform(&self) -> [f32; 4] {
        [self.fog, self.dust, self.blizzard, self.pre_storm]
    }

    /// Pour l'uniforme caméra (common.wgsl, `camera.weather`) : voile, sol mouillé, neige au sol,
    /// éclair
    pub(crate) fn weather_uniform(&self) -> [f32; 4] {
        [self.overcast(), self.wetness, self.snow_cover, self.flash]
    }

    /// Éclairage sous ce temps : soleil voilé par les nuages, brume de l'averse, ciel éclairé par
    /// l'éclair. La brume entre dans les tables de l'atmosphère : elle change par paliers, pour ne
    /// pas les recalculer à chaque image.
    pub(crate) fn lighting(&self, base: &LightingSettings) -> LightingSettings {
        let overcast = self.overcast();
        let mut lighting = *base;
        lighting.sun_intensity *= 1.0 - 0.85 * overcast;
        // Le ciel gris éclaire encore : l'ambiance baisse moins que le soleil direct
        lighting.day_ambient *= (1.0 + 0.6 * overcast) * (1.0 + 2.5 * self.flash);
        // Brouillard, sable et blizzard voilent aussi le soleil
        lighting.sun_intensity *= 1.0 - 0.55 * self.fog.max(self.dust).max(self.blizzard);
        let haze = 1.0 + 2.0 * self.precipitation + 1.0 * self.snow * self.precipitation + 3.0 * self.fog + 3.0 * self.dust;
        lighting.fog_intensity *= (haze * 4.0).round() / 4.0;
        lighting
    }
}

/// Valeurs des saisons pour le shader, d'après le moment de l'année : rougeur d'automne et
/// dépouillement d'hiver des feuillus, au nord puis au sud
pub(crate) fn season_uniform(time: f64) -> [f32; 4] {
    let tint = |phase: f64| -> (f32, f32) {
        let s = |a: f64, b: f64, x: f64| {
            let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        };
        // Printemps 0 à 0,25, été à 0,5, automne à 0,75, hiver jusqu'à 1
        let autumn = s(0.47, 0.58, phase) * (1.0 - s(0.72, 0.80, phase));
        let winter = s(0.72, 0.80, phase).max(1.0 - s(0.0, 0.07, phase));
        (autumn as f32, winter as f32)
    };
    let phase = year_phase(time);
    let (na, nw) = tint(phase);
    let (sa, sw) = tint((phase + 0.5).rem_euclid(1.0));
    [na, nw, sa, sw]
}

/// Météo du joueur
pub(crate) struct ClientWeather {
    pub model: WeatherModel,
    /// Dernier temps lu au joueur
    pub sample: Option<WeatherSample>,
    visual: WeatherVisual,
    sample_in: f32,
    /// Temps avant le prochain éclair, en secondes
    next_flash: f32,
    flash_age: f32,
    /// Coups de tonnerre à venir : (délai, force)
    thunder: Vec<(f32, f32)>,
    rng: Noise,
    /// Le temps réel écoulé (mouvement de la pluie)
    pub clock: f32,
    /// Éclair dessiné : où il tombe, son âge, sa forme
    pub bolt: Option<Bolt>,
    /// Il a plu récemment (de 0 à 1) : d'où l'arc-en-ciel quand le soleil revient
    rain_memory: f32,
    /// Orage qui approche, lu avec le temps
    storm_ahead: f32,
    /// Spectacle du ciel forcé par `/sky` : étoiles filantes, aurores
    pub sky_show: SkyShow,
}

/// Spectacles du ciel de nuit forcés par la commande `/sky`, pour les voir sans attendre
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub(crate) struct SkyShow {
    pub meteors: bool,
    pub aurora: bool,
}

/// Pluies d'étoiles filantes : deux par an, à ces moments de l'année, sur environ trois nuits
const METEOR_SHOWERS: [f64; 2] = [0.58, 0.93];
const METEOR_SHOWER_DAYS: f64 = 1.2;

/// Ce que le ciel de nuit tire du temps du ciel : rotation des étoiles, pluies d'étoiles filantes,
/// aurores de la nuit (`WeatherVisual::night_sky`, `night_extra`)
pub(crate) fn night_sky_uniform(time: f64, show: SkyShow) -> ([f32; 4], f32) {
    use herocraft_world::sky::SUN_PERIOD;
    let period = SUN_PERIOD as f64;
    let phase = year_phase(time);
    // Les étoiles tournent avec le Soleil, plus un tour de plus par an : le ciel de la nuit change
    // avec les saisons
    let angle =
        ((time / period + phase) * std::f64::consts::TAU + herocraft_world::sky::SUN_PHASE as f64).rem_euclid(std::f64::consts::TAU);
    let days_per_year = herocraft_world::weather::YEAR_SECONDS / period;
    let shower = METEOR_SHOWERS
        .iter()
        .map(|&peak| {
            let mut d = (phase - peak).abs();
            d = d.min(1.0 - d);
            let days = d * days_per_year / METEOR_SHOWER_DAYS;
            (-days * days).exp()
        })
        .fold(0.0_f64, f64::max);
    let night = (time / period + 0.5).floor();
    let hash = |k: f64| ((night * 12.9898 + k * 78.233).sin() * 43_758.545).fract().abs();
    // Une nuit sur trente, une averse d'étoiles filantes imprévue
    let outburst = if hash(1.0) > 0.967 { 0.6 } else { 0.0 };
    let shower = if show.meteors { 1.0 } else { shower.max(outburst) };
    // Aurores : faibles la plupart des nuits, fortes certaines, et une nuit sur quinze une grande
    // aurore (1,45) qui embrase le ciel des pôles
    // Forcées (`/sky aurora`) : 2, une grande aurore vue à toutes les latitudes
    let aurora = if show.aurora {
        2.0
    } else if hash(3.0) > 0.933 {
        1.45
    } else {
        0.25 + 0.75 * ((hash(2.0) - 0.55) / 0.4).clamp(0.0, 1.0)
    };
    ([angle as f32, phase as f32, shower as f32, night.rem_euclid(997.0) as f32], aurora as f32)
}

/// Un éclair qui frappe le sol
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Bolt {
    /// Direction du point d'impact depuis le centre de la planète
    pub dir: Vec3,
    /// Rayon du sol à l'impact (`None` : pas encore lu, le rendu le cherche)
    pub ground_radius: Option<f32>,
    /// Distance au joueur, en blocs
    pub distance_blocks: f32,
    /// Âge, en secondes
    pub age: f32,
    pub seed: u32,
}

impl Bolt {
    /// Durée à l'écran : le trait, puis son rebond
    pub(crate) const LIFE: f32 = 0.45;
}

impl ClientWeather {
    pub(crate) fn new(seed: u64) -> Self {
        Self {
            model: WeatherModel::new(seed),
            sample: None,
            visual: WeatherVisual::default(),
            sample_in: 0.0,
            next_flash: 5.0,
            flash_age: FLASH_TIME,
            thunder: Vec::new(),
            rng: Noise::new(seed as u32 ^ 0x7E47),
            clock: 0.0,
            bolt: None,
            rain_memory: 0.0,
            storm_ahead: 0.0,
            sky_show: SkyShow::default(),
        }
    }

    /// Nouvelle planète : la météo de sa graine, sans transition
    pub(crate) fn reset(&mut self, seed: u64) {
        let forced = self.model.forced;
        let show = self.sky_show;
        *self = Self::new(seed);
        self.model.forced = forced;
        self.sky_show = show;
    }

    pub(crate) fn visual(&self) -> &WeatherVisual {
        &self.visual
    }

    /// Éblouissement par les lumières alentour (0 à 1), lissé : l'œil s'y fait en quelques secondes
    pub(crate) fn set_glare(&mut self, glare: f32, dt: f32) {
        // Une lumière à moins de huit blocs éblouit tout à fait, une plus lointaine un peu
        let t = ((glare - 0.08) / 0.37).clamp(0.0, 1.0);
        let glare = t * t * (3.0 - 2.0 * t);
        let g = &mut self.visual.night_extra[1];
        let rate = if glare > *g { 1.5 } else { 0.4 };
        *g += (glare - *g) * (1.0 - (-dt * rate).exp());
    }

    /// Avance d'une image : `time` est le temps du ciel, `feet` les pieds du joueur. Au sol
    /// seulement (`ground`) : en orbite, ni pluie ni éclairs.
    pub(crate) fn update(&mut self, dt: f32, time: f64, feet: Vec3, base_radius: f32, ground: bool) {
        self.clock += dt;
        self.sample_in -= dt;
        let first = self.sample.is_none();
        if self.sample_in <= 0.0 || first {
            self.sample_in = SAMPLE_PERIOD;
            let block = BlockGeometry::new(base_radius as f64).block_height;
            let altitude = (feet.length() as f64 - base_radius as f64) / block - herocraft_world::generator::SEA_LEVEL_BLOCKS;
            self.sample = Some(self.model.sample(feet.as_dvec3(), altitude, time));
            self.storm_ahead = self.model.storm_ahead(feet.as_dvec3(), altitude, time);
        }
        let Some(sample) = self.sample else { return };
        let v = &mut self.visual;
        v.clock = self.clock;
        let k = if first { 1.0 } else { 1.0 - (-dt / SMOOTHING).exp() };
        let toward = |value: &mut f32, target: f32| *value += (target - *value) * k;
        toward(&mut v.cloud_cover, sample.cloud_cover);
        toward(&mut v.precipitation, if ground { sample.precipitation } else { 0.0 });
        toward(&mut v.snow, if sample.snow { 1.0 } else { 0.0 });
        toward(&mut v.storm, sample.storm);
        toward(&mut v.wind, sample.wind);
        toward(&mut v.fog, if ground { sample.fog } else { 0.0 });
        toward(&mut v.dust, if ground { sample.dust } else { 0.0 });
        toward(&mut v.blizzard, if ground { sample.blizzard } else { 0.0 });
        toward(&mut v.pre_storm, if ground { self.storm_ahead * (1.0 - sample.storm) } else { 0.0 });

        // Sol mouillé et neige au sol : ils viennent avec l'averse et partent lentement après
        let raining = sample.precipitation * (1.0 - v.snow);
        let snowing = sample.precipitation * v.snow;
        let thawing = sample.temperature > SNOW_TEMPERATURE + 0.03;
        if first {
            v.wetness = (raining > 0.05) as u8 as f32;
            v.snow_cover = (snowing > 0.05 || (sample.temperature < SNOW_TEMPERATURE - 0.05 && sample.cloud_cover > 0.5)) as u8 as f32;
        } else {
            v.wetness = (v.wetness + dt * (raining / 15.0 - 1.0 / 150.0 - v.snow_cover / 60.0)).clamp(0.0, 1.0);
            // La neige fond d'elle-même en zone chaude, et la pluie la lave partout
            let melt = if thawing { 1.0 / 120.0 } else { 0.0 } + raining / 30.0;
            v.snow_cover = (v.snow_cover + dt * (snowing / 40.0 - melt)).clamp(0.0, 1.0);
        }
        // Les tropiques n'ont presque pas de saisons : le shader module selon la latitude
        v.season = season_uniform(time);
        let (night_sky, aurora) = night_sky_uniform(time, self.sky_show);
        v.night_sky = night_sky;
        v.night_extra[0] = aurora;

        // Arc-en-ciel : après une vraie averse, quand la pluie cesse et que le ciel s'ouvre
        let rain_now = v.precipitation * (1.0 - v.snow);
        if first {
            self.rain_memory = 0.0;
        } else if rain_now > 0.3 {
            self.rain_memory = (self.rain_memory + dt / 10.0).min(1.0);
        } else {
            self.rain_memory = (self.rain_memory - dt / 150.0).max(0.0);
        }
        let s = |a: f32, b: f32, x: f32| {
            let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        };
        v.rainbow = if ground { self.rain_memory * (1.0 - s(0.04, 0.30, rain_now)) * (1.0 - s(0.70, 0.92, v.cloud_cover)) } else { 0.0 };

        // Éclairs : d'autant plus fréquents que l'orage est fort, le tonnerre suit avec un délai
        // qui dit la distance de l'impact
        self.flash_age += dt;
        // L'éclair précédent vieillit avant qu'un nouveau ne tombe : celui de cette image se voit
        if let Some(bolt) = &mut self.bolt {
            bolt.age += dt;
            if bolt.age > Bolt::LIFE || !ground {
                self.bolt = None;
            }
        }
        if ground && v.storm > 0.15 {
            self.next_flash -= dt * v.storm;
            if self.next_flash <= 0.0 {
                self.next_flash = 3.0 + 14.0 * self.rng.unit();
                self.flash_age = 0.0;
                // Où il tombe : plus souvent loin que près. Le son (343 blocs par seconde, un
                // bloc faisant un mètre) arrive d'autant plus tard et plus faible.
                let u = self.rng.unit();
                let distance_blocks = BOLT_NEAREST + (BOLT_FARTHEST - BOLT_NEAREST) * u * u;
                let angle = self.rng.unit() * std::f32::consts::TAU;
                let up = feet.normalize_or_zero();
                let (east, north) = herocraft_common::tangent_frame(up);
                let block = BlockGeometry::new(base_radius as f64).block_height as f32;
                let along = (east * angle.cos() + north * angle.sin()) * (distance_blocks * block / base_radius);
                let dir = (up + along).normalize_or_zero();
                let seed = (self.rng.unit() * 65535.0) as u32;
                self.bolt = Some(Bolt { dir, ground_radius: None, distance_blocks, age: 0.0, seed });
                let near = (distance_blocks / BOLT_FARTHEST).min(1.0);
                self.thunder.push((distance_blocks / SOUND_BLOCKS_PER_SECOND, (1.0 - 0.65 * near) * v.storm.min(1.0)));
            }
        }

        // Éclair : un premier coup, un rebond plus faible
        let a = self.flash_age;
        v.flash = if a < FLASH_TIME {
            let first_strike = (1.0 - a / 0.12).max(0.0);
            let second = if a > 0.16 { (1.0 - (a - 0.16) / 0.19).max(0.0) * 0.6 } else { 0.0 };
            // Un éclair proche illumine bien plus qu'un éclair au loin
            let near = self.bolt.map_or(0.5, |b| 1.0 - 0.6 * (b.distance_blocks / BOLT_FARTHEST).min(1.0));
            first_strike.max(second) * (1.0 - 0.5 * (1.0 - v.storm.min(1.0))) * (0.4 + 0.75 * near)
        } else {
            0.0
        };
        for t in &mut self.thunder {
            t.0 -= dt;
        }
    }

    /// Coups de tonnerre arrivés à l'oreille du joueur à cette image (force de 0 à 1)
    pub(crate) fn take_thunder(&mut self) -> Vec<f32> {
        let arrived: Vec<f32> = self.thunder.iter().filter(|t| t.0 <= 0.0).map(|t| t.1).collect();
        self.thunder.retain(|t| t.0 > 0.0);
        arrived
    }
}

/// Bas de la couche nuageuse, en blocs au-dessus du fond du monde : d'où part l'éclair
const BOLT_TOP_BLOCKS: f32 = 372.0;

impl Bolt {
    /// Éclat de l'éclair à son âge : le trait, un noir, puis un second coup plus faible
    fn brightness(&self) -> f32 {
        let a = self.age;
        let first = if a < 0.14 { 1.0 - (a / 0.14) * 0.5 } else { 0.0 };
        let second = if (0.2..Self::LIFE).contains(&a) { 0.8 * (1.0 - (a - 0.2) / (Self::LIFE - 0.2)) } else { 0.0 };
        first.max(second)
    }

    /// Le trait de l'éclair, du bas des nuages au sol, ses ramifications et son halo, en rubans
    /// tournés vers l'œil (passe des effets)
    pub(crate) fn push_quads(&self, base_radius: f32, block: f32, eye: Vec3, out: &mut Vec<crate::effects::EffectQuad>) {
        let Some(ground_radius) = self.ground_radius else { return };
        let glow = self.brightness();
        if glow <= 0.0 {
            return;
        }
        let mut rng = Noise::new(self.seed.wrapping_mul(2_654_435_761) ^ 0xB017);
        let up = self.dir;
        let (east, north) = herocraft_common::tangent_frame(up);
        let ground = self.dir * ground_radius;
        let cloud = base_radius + BOLT_TOP_BLOCKS * block;
        // Le haut du trait n'est pas juste au-dessus de l'impact : il penche un peu
        let lean = (east * (rng.unit() - 0.5) + north * (rng.unit() - 0.5)) * (cloud - ground_radius) * 0.35;
        let top = self.dir * cloud + lean;
        let zigzag = |rng: &mut Noise, from: Vec3, to: Vec3, segments: usize, roughness: f32| -> Vec<Vec3> {
            let along = to - from;
            let length = along.length();
            let dir = along / length.max(1e-6);
            let a = dir.any_orthonormal_vector();
            let b = dir.cross(a);
            let mut offset = Vec3::ZERO;
            let mut points: Vec<Vec3> = (0..=segments)
                .map(|i| {
                    let t = i as f32 / segments as f32;
                    offset += (a * (rng.unit() - 0.5) + b * (rng.unit() - 0.5)) * length * roughness;
                    from + along * t + offset
                })
                .collect();
            // Le bout retombe juste sur sa cible
            let end = offset;
            for (i, p) in points.iter_mut().enumerate() {
                *p -= end * (i as f32 / segments as f32);
            }
            points
        };
        let main = zigzag(&mut rng, top, ground, 30, 0.035);
        let near = (self.distance_blocks / BOLT_FARTHEST).min(1.0);
        let width = (0.35 + self.distance_blocks * 0.0028) * block;
        let core = [1.7 * glow, 1.8 * glow, 2.3 * glow, 1.0];
        let halo = [0.55 * glow, 0.62 * glow, 1.0 * glow, 0.22 * (1.0 - 0.5 * near)];
        crate::effects::ribbon(out, &main, eye, up, halo, 1.0, |_| width * 7.0, |_| 1.0);
        crate::effects::ribbon(out, &main, eye, up, core, 1.0, |_| width, |_| 1.0);
        let n = main.len();
        let branches = 4 + (rng.unit() * 4.0) as usize;
        for _ in 0..branches {
            let start = main[1 + (rng.unit() * (n as f32 * 0.7)) as usize];
            let length = (top - ground).length() * (0.12 + 0.25 * rng.unit());
            let out_dir = (east * (rng.unit() - 0.5) + north * (rng.unit() - 0.5)).normalize_or(east);
            let to = start + (out_dir * 0.8 - up * (0.4 + 0.5 * rng.unit())).normalize_or(-up) * length;
            let branch = zigzag(&mut rng, start, to, 12, 0.05);
            let m = branch.len() as f32;
            crate::effects::ribbon(out, &branch, eye, up, core, 1.0, |_| width * 0.55, |i| 0.9 * (1.0 - i as f32 / m));
        }
    }
}

/// Dessus des colonnes autour du joueur, où s'arrêtent les gouttes : relu quand le joueur change
/// de colonne, et de temps en temps (blocs posés ou cassés)
pub(crate) struct ColumnTops {
    center: Option<(herocraft_common::PlanetFace, i32, i32)>,
    refresh_in: f32,
}

impl Default for ColumnTops {
    fn default() -> Self {
        Self { center: None, refresh_in: 0.0 }
    }
}

impl ColumnTops {
    /// Nouvelles colonnes s'il faut les relire, sinon `None`
    pub(crate) fn update(
        &mut self,
        dt: f32,
        collider: &VoxelCollider,
        generator: &PlanetWorldGenerator,
        feet: Vec3,
        base_radius: f32,
    ) -> Option<Vec<Column>> {
        self.refresh_in -= dt;
        let geometry = BlockGeometry::new(base_radius as f64);
        let at = geometry.block_at_point(feet.as_dvec3())?;
        let center = (at.face, at.x, at.z);
        if self.center == Some(center) && self.refresh_in > 0.0 {
            return None;
        }
        self.center = Some(center);
        self.refresh_in = 1.0;
        herocraft_common::prof_scope!("meteo::colonnes");
        let r = precipitation::RADIUS_BLOCKS;
        let face_blocks = herocraft_world::FACE_BLOCKS;
        let cells: Vec<(i32, i32)> = (-r..=r).flat_map(|dz| (-r..=r).map(move |dx| (at.x + dx, at.z + dz))).collect();
        let inside: Vec<(i32, i32)> =
            cells.iter().copied().filter(|&(x, z)| (0..face_blocks).contains(&x) && (0..face_blocks).contains(&z)).collect();
        let tops = collider.support_tops(generator, at.face, &inside);
        let mut tops = tops.into_iter();
        Some(
            cells
                .into_iter()
                .map(|(x, z)| {
                    let edge = !((0..face_blocks).contains(&x) && (0..face_blocks).contains(&z));
                    // Au-delà d'une arête du cube, la grille change de face : pas de pluie
                    if edge {
                        return Column { top_radius: f32::MAX, ..Default::default() };
                    }
                    let corner = |u: f64, v: f64| geometry.corner(at.face, x as f64 + u, 0.0, z as f64 + v);
                    let dir = corner(0.5, 0.5).normalize().as_vec3();
                    // Les côtés du bloc dans la grille : la neige au sol se pose d'équerre
                    let side_u = (corner(1.0, 0.5) - corner(0.0, 0.5)).normalize().as_vec3();
                    let side_v = (corner(0.5, 1.0) - corner(0.5, 0.0)).normalize().as_vec3();
                    let (top, water) = tops.next().unwrap_or((f32::MAX, false));
                    Column {
                        dir: dir.to_array(),
                        top_radius: top,
                        side_u: side_u.to_array(),
                        water: water as u8 as f32,
                        side_v: side_v.to_array(),
                        _pad: 0.0,
                    }
                })
                .collect(),
        )
    }
}

/// Temps qu'il fait sous chaque nuage, pour les montrer ou les cacher et les assombrir : quelques
/// nuages relus par image, le tampon envoyé quand ils ont tous été relus
pub(crate) struct CloudWeather {
    centers: Vec<Vec3>,
    ranks: Vec<f32>,
    values: Vec<[f32; 2]>,
    cursor: usize,
}

/// Nuages relus par image (environ 5 000 en tout sur les trois couches : un tour en moins d'une
/// seconde à 60 images par seconde)
const CLOUDS_PER_FRAME: usize = 100;

impl CloudWeather {
    pub(crate) fn new(centers: Vec<Vec3>, ranks: Vec<f32>) -> Self {
        let values = ranks.iter().map(|&rank| [crate::cloud_mesh::cloud_visibility(rank, 0.7), 0.0]).collect();
        Self { centers, ranks, values, cursor: 0 }
    }

    /// Valeurs par sommet (8 par nuage) : visibilité et noirceur
    pub(crate) fn vertex_values(&self) -> Vec<[f32; 2]> {
        self.values.iter().flat_map(|v| [*v; 8]).collect()
    }

    /// Relit quelques nuages ; `true` quand le tour est fini (le tampon est à renvoyer). `time` :
    /// temps du ciel, d'où la dérive du vent (cloud_shader.wgsl, `cloud_vertex`).
    pub(crate) fn advance(&mut self, model: &WeatherModel, time: f64) -> bool {
        if self.centers.is_empty() {
            return false;
        }
        let angle = (time * crate::cloud_mesh::CloudMeshGenerator::WIND_SPEED as f64) as f32;
        let (sin, cos) = angle.sin_cos();
        for _ in 0..CLOUDS_PER_FRAME.min(self.centers.len()) {
            let i = self.cursor;
            let c = self.centers[i];
            let drifted = Vec3::new(c.x * cos - c.z * sin, c.y, c.x * sin + c.z * cos);
            let sample = model.sample(drifted.as_dvec3(), 0.0, time);
            let dark = (sample.precipitation * 0.75 + sample.storm * 0.35 + (sample.cloud_cover - 0.7).max(0.0)).min(1.0);
            self.values[i] = [crate::cloud_mesh::cloud_visibility(self.ranks[i], sample.cloud_cover), dark];
            self.cursor = (self.cursor + 1) % self.centers.len();
            if self.cursor == 0 {
                return true;
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use herocraft_world::WeatherKind;
    use herocraft_world::weather::SEASON_SECONDS;

    #[test]
    fn seasons_colour_the_leaves_in_autumn_and_strip_them_in_winter() {
        let [na, nw, sa, sw] = season_uniform(SEASON_SECONDS * 2.5);
        assert!(na > 0.9 && nw < 0.1, "automne au nord");
        assert!(sa < 0.1 && sw < 0.1, "printemps au sud");
        let [na, nw, sa, _] = season_uniform(SEASON_SECONDS * 3.6);
        assert!(nw > 0.9 && na < 0.1 && sa < 0.1);
        let [na, nw, ..] = season_uniform(SEASON_SECONDS * 1.2);
        assert_eq!((na, nw), (0.0, 0.0), "l'été reste vert");
    }

    #[test]
    fn a_storm_brings_rain_lightning_and_thunder() {
        let mut weather = ClientWeather::new(5);
        weather.model.forced = Some(WeatherKind::Storm);
        let feet = Vec3::new(0.0, 0.0, 400.0);
        let (mut flashes, mut thunder, mut bolts) = (0, 0, 0);
        for _ in 0..(60 * 120) {
            weather.update(1.0 / 60.0, 1000.0, feet, 400.0, true);
            flashes += (weather.visual().flash > 0.5) as usize;
            thunder += weather.take_thunder().len();
            if let Some(bolt) = weather.bolt.filter(|b| b.age == 0.0) {
                bolts += 1;
                assert!((BOLT_NEAREST..=BOLT_FARTHEST).contains(&bolt.distance_blocks));
            }
        }
        assert!(bolts > 2, "{bolts} éclairs dessinés");
        let v = weather.visual();
        assert!(v.precipitation > 0.9 && v.storm > 0.9 && v.wetness > 0.9 && v.snow < 0.1);
        assert!(flashes > 0 && thunder > 2, "{flashes} éclairs, {thunder} coups de tonnerre");
        let lit = v.lighting(&LightingSettings::default());
        assert!(lit.sun_intensity < LightingSettings::default().sun_intensity * 0.5);

        // Le beau temps revient : l'averse cesse en douceur, le sol sèche lentement
        weather.model.forced = Some(WeatherKind::Clear);
        for _ in 0..(60 * 5) {
            weather.update(1.0 / 60.0, 1000.0, feet, 400.0, true);
        }
        assert!(weather.visual().precipitation > 0.1, "l'averse s'arrête net");
        for _ in 0..(60 * 60) {
            weather.update(1.0 / 60.0, 1000.0, feet, 400.0, true);
        }
        assert!(weather.visual().precipitation < 0.01 && weather.visual().wetness > 0.2);
        // Le soleil revient juste après l'averse : un arc-en-ciel, qui s'efface ensuite
        assert!(weather.visual().rainbow > 0.3, "pas d'arc-en-ciel : {}", weather.visual().rainbow);
        for _ in 0..(60 * 200) {
            weather.update(1.0 / 60.0, 1000.0, feet, 400.0, true);
        }
        assert!(weather.visual().rainbow < 0.01);
    }

    #[test]
    fn a_bolt_shows_even_at_a_low_frame_rate() {
        let mut weather = ClientWeather::new(9);
        weather.model.forced = Some(WeatherKind::Storm);
        let feet = Vec3::new(0.0, 0.0, 400.0);
        let mut seen = 0;
        for _ in 0..200 {
            weather.update(0.8, 1000.0, feet, 400.0, true);
            seen += weather.bolt.is_some() as usize;
        }
        assert!(seen > 0);
    }

    #[test]
    fn cloud_ranks_keep_the_usual_sky_and_fill_it_when_overcast() {
        let ranks: Vec<f32> = (0..100).map(|i| i as f32 / 100.0).collect();
        let shown = |cover: f32| ranks.iter().filter(|&&r| crate::cloud_mesh::cloud_visibility(r, cover) > 0.5).count();
        assert!((75..=85).contains(&shown(0.7)), "{}", shown(0.7));
        assert_eq!(shown(1.0), 100);
        assert!(shown(0.0) < 35);
    }
}
