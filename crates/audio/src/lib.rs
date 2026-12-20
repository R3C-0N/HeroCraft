//! Son du jeu : bruitages du joueur et des blocs, ambiance (vent, oiseaux le jour, grillons la nuit).
//! Les sons sont synthétisés au lancement (`synth`) et mixés par rodio. Sans carte son (serveur,
//! WSL sans PulseAudio…), le jeu tourne normalement en silence.

pub mod events;
pub mod probe;
pub mod synth;

use std::num::NonZero;
use std::path::{Path, PathBuf};

use log::{info, warn};
use rodio::buffer::SamplesBuffer;
use rodio::{DeviceSinkBuilder, MixerDeviceSink, Player, Source};
use serde::{Deserialize, Serialize};

use events::{PlayerSound, PlayerSoundTracker, PlayerState};
use synth::{Material, Noise, SAMPLE_RATE};

pub const AUDIO_FILE: &str = "config/audio.json";

/// Variantes synthétisées par son : tirées au hasard, jamais deux fois de suite la même
const VARIANTS: usize = 4;
/// Durée de la boucle de vent
const WIND_LOOP_SECONDS: f32 = 12.0;
/// Durée de la boucle du murmure de l'éclat, en secondes
const WHISPER_LOOP_SECONDS: f32 = 9.0;
/// Durée de la boucle du feu de camp du menu
const CAMPFIRE_LOOP_SECONDS: f32 = 10.0;
/// Durée de la boucle de pluie
const RAIN_LOOP_SECONDS: f32 = 8.0;
/// Au-delà, un bloc changé par un autre joueur ne s'entend plus (en blocs)
const REMOTE_HEARING_BLOCKS: f32 = 32.0;

/// Volumes réglés dans Options > Son, enregistrés dans `config/audio.json`
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct AudioSettings {
    /// Volume général [0, 1]
    pub master: f32,
    /// Bruitages : pas, saut, blocs [0, 1]
    pub effects: f32,
    /// Ambiance : vent, oiseaux, grillons [0, 1]
    pub ambience: f32,
    pub muted: bool,
    #[serde(skip)]
    path: Option<PathBuf>,
}

impl Default for AudioSettings {
    fn default() -> Self {
        Self { master: 0.8, effects: 0.8, ambience: 0.6, muted: false, path: None }
    }
}

impl AudioSettings {
    /// Charge les volumes depuis `path`, ou les valeurs par défaut si le fichier est absent ou illisible.
    /// Les sauvegardes suivantes écrivent dans `path`.
    pub fn load_or_default(path: impl AsRef<Path>) -> Self {
        let path = path.as_ref();
        let mut settings = match std::fs::read_to_string(path) {
            Ok(text) => serde_json::from_str::<AudioSettings>(&text).unwrap_or_else(|e| {
                warn!("Réglages du son illisibles dans {} ({}), volumes par défaut.", path.display(), e);
                AudioSettings::default()
            }),
            Err(_) => AudioSettings::default(),
        };
        for v in [&mut settings.master, &mut settings.effects, &mut settings.ambience] {
            *v = if v.is_finite() { v.clamp(0.0, 1.0) } else { 1.0 };
        }
        settings.path = Some(path.to_path_buf());
        settings
    }

    pub fn save(&self) {
        let Some(path) = &self.path else { return };
        let result = (|| -> std::io::Result<()> {
            let text = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
            herocraft_common::fs_util::atomic_write(path, text)
        })();
        if let Err(e) = result {
            warn!("Impossible d'enregistrer les réglages du son dans {} : {}", path.display(), e);
        }
    }

    /// Remet les volumes par défaut (le fichier d'enregistrement reste le même)
    pub fn reset(&mut self) {
        *self = Self { path: self.path.take(), ..Self::default() };
    }

    /// Gain final des bruitages. L'oreille perçoit le volume de façon logarithmique : la courbe au
    /// carré rend le curseur régulier.
    pub(crate) fn effects_gain(&self) -> f32 {
        if self.muted { 0.0 } else { (self.master * self.effects).powi(2) }
    }

    pub(crate) fn ambience_gain(&self) -> f32 {
        if self.muted { 0.0 } else { (self.master * self.ambience).powi(2) }
    }
}

/// Ce que l'ambiance doit savoir du joueur à chaque image
#[derive(Debug, Clone, Copy)]
pub struct AmbienceInput {
    /// Vue au sol ou à la 3e personne (pas la vue satellite)
    pub ground_view: bool,
    /// Menu de pause ouvert
    pub paused: bool,
    /// Hauteur au-dessus du relief, en blocs
    pub height_blocks: f32,
    /// Un plafond au-dessus de la tête (grotte, abri) : vent étouffé, pas d'animaux
    pub covered: bool,
    /// Le Soleil est levé au-dessus du joueur
    pub is_day: bool,
    /// Pluie qui tombe autour du joueur, de 0 à 1 (la neige ne s'entend pas)
    pub rain: f32,
    /// Vent de la météo, de 0 (calme) à 1 (tempête)
    pub wind: f32,
    /// Mauvais temps qui fait taire les bêtes (orage, ou qui approche, blizzard, tempête de sable),
    /// de 0 à 1
    pub hush: f32,
}

/// Sons synthétisés, par matière pour ceux des pas et des blocs
struct SoundBank {
    steps: Vec<Vec<SamplesBuffer>>,
    breaks: Vec<Vec<SamplesBuffer>>,
    places: Vec<Vec<SamplesBuffer>>,
    jumps: Vec<SamplesBuffer>,
    landings: Vec<SamplesBuffer>,
    hurts: Vec<SamplesBuffer>,
    bites: Vec<SamplesBuffer>,
    birds: Vec<SamplesBuffer>,
    crickets: Vec<SamplesBuffer>,
    thunders: Vec<SamplesBuffer>,
    swings: Vec<SamplesBuffer>,
    impacts: Vec<SamplesBuffer>,
    charges: Vec<SamplesBuffer>,
    void_chimes: Vec<SamplesBuffer>,
    void_tiles: Vec<SamplesBuffer>,
    void_selects: Vec<SamplesBuffer>,
    void_rifts: Vec<SamplesBuffer>,
    owls: Vec<SamplesBuffer>,
    rumbles: Vec<SamplesBuffer>,
}

/// Un échantillon NaN ou infini contamine tout le mixage : la carte son se tait tant qu'il dure.
/// Ceux qu'un calcul de synthèse laisserait passer sont remplacés par du silence.
fn buffer(mut samples: Vec<f32>) -> SamplesBuffer {
    let mut broken = 0;
    for s in samples.iter_mut().filter(|s| !s.is_finite()) {
        *s = 0.0;
        broken += 1;
    }
    if broken > 0 {
        warn!("{broken} échantillons invalides remplacés par du silence dans un son synthétisé.");
    }
    SamplesBuffer::new(NonZero::<u16>::MIN, NonZero::new(SAMPLE_RATE).expect("fréquence non nulle"), samples)
}

fn variants(make: impl Fn(u32) -> Vec<f32>) -> Vec<SamplesBuffer> {
    (0..VARIANTS as u32).map(|seed| buffer(make(seed))).collect()
}

impl SoundBank {
    fn synthesize() -> Self {
        herocraft_common::prof_scope!("audio::synthese");
        let per_material = |make: fn(Material, u32) -> Vec<f32>| -> Vec<Vec<SamplesBuffer>> {
            Material::ALL.iter().map(|&m| variants(|seed| make(m, seed))).collect()
        };
        Self {
            steps: per_material(synth::footstep),
            breaks: per_material(synth::block_break),
            places: per_material(synth::block_place),
            jumps: variants(synth::jump_whoosh),
            landings: variants(synth::landing_thud),
            hurts: variants(synth::hurt_grunt),
            bites: variants(synth::eat_crunch),
            birds: (0..8).map(|seed| buffer(synth::bird_song(seed))).collect(),
            crickets: variants(synth::cricket_chirps),
            thunders: variants(synth::thunder),
            swings: variants(synth::skill_swing),
            impacts: variants(synth::skill_impact),
            charges: variants(synth::skill_charge),
            void_chimes: variants(synth::void_chime),
            void_tiles: variants(synth::void_tile),
            void_selects: variants(synth::void_select),
            void_rifts: variants(synth::void_rift),
            owls: variants(synth::owl_hoot),
            rumbles: variants(synth::void_rumble),
        }
    }
}

fn material_index(material: Material) -> usize {
    Material::ALL.iter().position(|&m| m == material).unwrap_or(0)
}

/// Sortie audio ouverte : la carte son, la boucle de vent et les sons préparés
struct Output {
    device: MixerDeviceSink,
    wind: Player,
    rain: Player,
    /// Murmure de l'éclat du tutoriel de la vision, muet ailleurs
    whisper: Player,
    /// Feu de camp du menu, muet ailleurs
    campfire: Player,
    bank: SoundBank,
}

pub struct Audio {
    output: Option<Output>,
    rng: Noise,
    last_variant: usize,
    tracker: PlayerSoundTracker,
    /// Niveau du vent lissé (avant le volume de l'ambiance)
    wind_level: f32,
    /// Niveau de la pluie lissé
    rain_level: f32,
    /// Secondes avant le prochain chant d'oiseau ou de grillon
    critter_in: f32,
}

impl Audio {
    /// Ouvre la carte son par défaut et prépare les sons. En cas d'échec, le jeu reste muet.
    /// Pas de `Default` : ouvrir la carte son n'est pas une valeur par défaut anodine.
    #[allow(clippy::new_without_default)]
    pub fn new() -> Self {
        let output = match DeviceSinkBuilder::open_default_sink() {
            Ok(mut device) => {
                device.log_on_drop(false);
                let started = std::time::Instant::now();
                let bank = SoundBank::synthesize();
                let wind = Player::connect_new(device.mixer());
                wind.set_volume(0.0);
                wind.append(probe::Probed::new(buffer(synth::wind_loop(WIND_LOOP_SECONDS, 1)).repeat_infinite()));
                let rain = Player::connect_new(device.mixer());
                rain.set_volume(0.0);
                rain.append(probe::Probed::new(buffer(synth::rain_loop(RAIN_LOOP_SECONDS, 1)).repeat_infinite()));
                let whisper = Player::connect_new(device.mixer());
                whisper.set_volume(0.0);
                whisper.append(probe::Probed::new(buffer(synth::whisper_loop(WHISPER_LOOP_SECONDS, 1)).repeat_infinite()));
                let campfire = Player::connect_new(device.mixer());
                campfire.set_volume(0.0);
                campfire.append(probe::Probed::new(buffer(synth::campfire_loop(CAMPFIRE_LOOP_SECONDS, 1)).repeat_infinite()));
                info!("Son prêt ({} ms de synthèse).", started.elapsed().as_millis());
                Some(Output { device, wind, rain, whisper, campfire, bank })
            }
            Err(e) => {
                warn!("Aucune sortie audio ({}) : le jeu continue sans le son.", e);
                None
            }
        };
        Self {
            output,
            rng: Noise::new(0xA0D1),
            last_variant: usize::MAX,
            tracker: PlayerSoundTracker::default(),
            wind_level: 0.0,
            rain_level: 0.0,
            critter_in: 4.0,
        }
    }

    /// Tire une variante, différente de la précédente quand il y en a plusieurs
    fn pick<'a>(&mut self, sounds: &'a [SamplesBuffer]) -> Option<&'a SamplesBuffer> {
        if sounds.is_empty() {
            return None;
        }
        let mut i = (self.rng.unit() * sounds.len() as f32) as usize % sounds.len();
        if sounds.len() > 1 && i == self.last_variant {
            i = (i + 1) % sounds.len();
        }
        self.last_variant = i;
        sounds.get(i)
    }

    /// Joue un son de la banque, avec une petite variation de hauteur
    fn play(&mut self, choose: impl Fn(&SoundBank) -> &[SamplesBuffer], gain: f32, pitch_spread: f32) {
        if gain <= 1e-4 {
            return;
        }
        let Some(output) = self.output.take() else { return };
        let pitch = 1.0 + pitch_spread * self.rng.next();
        if let Some(sound) = self.pick(choose(&output.bank)) {
            output.device.mixer().add(probe::Probed::new(sound.clone().speed(pitch).amplify(gain)));
        }
        self.output = Some(output);
    }

    /// Le joueur n'est plus suivi (vue satellite, menu, téléportation) : pas de faux pas au retour
    pub fn reset_player(&mut self) {
        self.tracker.reset();
    }

    /// Pas, saut et réception déduits du mouvement du joueur à cette image
    pub fn update_player(&mut self, state: PlayerState, surface: Material, settings: &AudioSettings) {
        let gain = settings.effects_gain();
        let m = material_index(surface);
        match self.tracker.update(state, surface) {
            Some(PlayerSound::Step(_)) => {
                let quiet = if state.sprinting { 0.55 } else { 0.4 };
                self.play(|b| &b.steps[m], gain * quiet, 0.08);
            }
            Some(PlayerSound::Jump(_)) => {
                self.play(|b| &b.steps[m], gain * 0.45, 0.05);
                self.play(|b| &b.jumps, gain * 0.25, 0.1);
            }
            Some(PlayerSound::Land(_, strength)) => {
                self.play(|b| &b.steps[m], gain * (0.4 + 0.3 * strength), 0.05);
                self.play(|b| &b.landings, gain * 0.7 * strength, 0.08);
            }
            None => {}
        }
    }

    /// Bloc cassé, à `distance_blocks` du joueur (0 pour les siens)
    pub fn block_broken(&mut self, material: Material, distance_blocks: f32, settings: &AudioSettings) {
        let m = material_index(material);
        self.play(|b| &b.breaks[m], settings.effects_gain() * 0.7 * attenuation(distance_blocks), 0.1);
    }

    /// Le joueur se blesse, avec une force de 0 à 1
    pub fn player_hurt(&mut self, strength: f32, settings: &AudioSettings) {
        let gain = settings.effects_gain();
        self.play(|b| &b.hurts, gain * (0.45 + 0.35 * strength), 0.06);
        self.play(|b| &b.landings, gain * 0.6 * strength, 0.08);
    }

    /// Le joueur mange : quelques bouchées croquées
    pub fn eat(&mut self, settings: &AudioSettings) {
        self.play(|b| &b.bites, settings.effects_gain() * 0.6, 0.08);
    }

    /// Coup porté au bloc que le joueur est en train de casser
    pub fn block_hit(&mut self, material: Material, settings: &AudioSettings) {
        let m = material_index(material);
        self.play(|b| &b.places[m], settings.effects_gain() * 0.3, 0.12);
    }

    /// Bloc posé, à `distance_blocks` du joueur (0 pour les siens)
    pub fn block_placed(&mut self, material: Material, distance_blocks: f32, settings: &AudioSettings) {
        let m = material_index(material);
        self.play(|b| &b.places[m], settings.effects_gain() * 0.6 * attenuation(distance_blocks), 0.06);
    }

    /// Coup de tonnerre d'un éclair, de force 0 à 1 (lointain : faible)
    pub fn thunder(&mut self, loudness: f32, settings: &AudioSettings) {
        self.play(|b| &b.thunders, settings.ambience_gain() * 0.9 * loudness.clamp(0.0, 1.0), 0.12);
    }

    /// Une compétence part : l'air siffle, plus fort pour un coup lourd (`weight` de 0 à 1)
    pub fn skill_swing(&mut self, weight: f32, settings: &AudioSettings) {
        self.play(|b| &b.swings, settings.effects_gain() * (0.35 + 0.4 * weight.clamp(0.0, 1.0)), 0.12);
    }

    /// Un coup porte : claquement et boum grave, de force `weight` (0 à 1)
    pub fn skill_impact(&mut self, weight: f32, settings: &AudioSettings) {
        let w = weight.clamp(0.0, 1.0);
        self.play(|b| &b.impacts, settings.effects_gain() * (0.3 + 0.7 * w), 0.08 - 0.05 * w);
    }

    /// Une ultime se prépare : souffle aspiré et note qui monte, puis un silence
    pub fn skill_charge(&mut self, settings: &AudioSettings) {
        self.play(|b| &b.charges, settings.effects_gain() * 0.8, 0.03);
    }

    pub fn void_chime(&mut self, settings: &AudioSettings) {
        self.play(|b| &b.void_chimes, settings.effects_gain() * 0.6, 0.04);
    }

    pub fn void_tile(&mut self, settings: &AudioSettings) {
        self.play(|b| &b.void_tiles, settings.effects_gain() * 0.42, 0.08);
    }

    pub fn void_select(&mut self, settings: &AudioSettings) {
        self.play(|b| &b.void_selects, settings.effects_gain() * 0.72, 0.03);
    }

    pub fn void_rift(&mut self, settings: &AudioSettings) {
        self.play(|b| &b.void_rifts, settings.effects_gain() * 0.85, 0.02);
    }

    /// Volume du murmure de l'éclat, de 0 (muet) à 1 (tout près)
    pub fn set_whisper(&mut self, level: f32, settings: &AudioSettings) {
        if let Some(output) = &self.output {
            output.whisper.set_volume(probe::volume(level.clamp(0.0, 1.0) * settings.effects_gain() * 0.9));
        }
    }

    /// Volume du feu de camp du menu, de 0 (muet, hors du menu) à 1
    pub fn set_campfire(&mut self, level: f32, settings: &AudioSettings) {
        if let Some(output) = &self.output {
            output.campfire.set_volume(level.clamp(0.0, 1.0) * settings.ambience_gain() * 0.6);
        }
    }

    /// Hulotte au loin, dans les bois du menu
    pub fn owl(&mut self, settings: &AudioSettings) {
        self.play(|b| &b.owls, settings.ambience_gain() * 0.35, 0.05);
    }

    /// Grillons de la nuit, hors de la partie (menu)
    pub fn crickets(&mut self, settings: &AudioSettings) {
        let loudness = 0.4 + 0.6 * self.rng.unit();
        self.play(|b| &b.crickets, settings.ambience_gain() * 0.2 * loudness, 0.05);
    }

    /// Grondement sourd quand la Pierre du Néant du héros pulse (menu)
    pub fn void_rumble(&mut self, settings: &AudioSettings) {
        self.play(|b| &b.rumbles, settings.effects_gain() * 0.7, 0.03);
    }

    /// Son d'essai joué en réglant les volumes
    pub fn preview(&mut self, settings: &AudioSettings) {
        self.block_placed(Material::Stone, 0.0, settings);
    }

    /// Vent qui forcit avec l'altitude, oiseaux le jour et grillons la nuit, près du sol
    pub fn update_ambience(&mut self, dt: f32, input: AmbienceInput, settings: &AudioSettings) {
        if self.output.is_none() {
            return;
        }
        let mut target = if input.ground_view { 0.3 + 0.7 * (input.height_blocks / 40.0).clamp(0.0, 1.0) } else { 0.12 };
        // Le vent forcit avec le mauvais temps
        if input.ground_view {
            target = (target + 0.9 * (input.wind - 0.2).max(0.0)).min(1.4);
        }
        if input.covered {
            target *= 0.3;
        }
        if input.paused {
            target *= 0.5;
        }
        self.wind_level += (target - self.wind_level) * (1.0 - (-1.5 * dt).exp());
        let gain = settings.ambience_gain();
        // Pluie : étouffée sous un toit, coupée en orbite
        let mut rain_target = if input.ground_view { input.rain } else { 0.0 };
        if input.covered {
            rain_target *= 0.35;
        }
        if input.paused {
            rain_target *= 0.5;
        }
        self.rain_level += (rain_target - self.rain_level) * (1.0 - (-dt).exp());
        if let Some(output) = &self.output {
            output.wind.set_volume(probe::volume(self.wind_level * gain * 0.5));
            output.rain.set_volume(probe::volume(self.rain_level * gain * 0.55));
        }

        // Ni oiseaux ni grillons sous l'averse, ni quand l'orage gronde ou que la tempête souffle
        let near_ground =
            input.ground_view && !input.paused && !input.covered && input.height_blocks < 12.0 && input.rain < 0.3 && input.hush < 0.25;
        if !near_ground {
            return;
        }
        self.critter_in -= dt;
        if self.critter_in > 0.0 {
            return;
        }
        let loudness = 0.4 + 0.6 * self.rng.unit();
        if input.is_day {
            self.play(|b| &b.birds, gain * 0.3 * loudness, 0.12);
            self.critter_in = 5.0 + 9.0 * self.rng.unit();
        } else {
            self.play(|b| &b.crickets, gain * 0.25 * loudness, 0.05);
            self.critter_in = 2.5 + 5.0 * self.rng.unit();
        }
    }
}

/// Atténuation avec la distance : pleine à côté du joueur, nulle au-delà de la portée d'écoute
fn attenuation(distance_blocks: f32) -> f32 {
    if distance_blocks >= REMOTE_HEARING_BLOCKS {
        return 0.0;
    }
    let fade = 1.0 - distance_blocks / REMOTE_HEARING_BLOCKS;
    fade * fade / (1.0 + distance_blocks / 6.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_settings_gains() {
        let mut s = AudioSettings::default();
        assert!(s.effects_gain() > 0.0 && s.effects_gain() <= 1.0);
        s.master = 0.0;
        assert_eq!(s.effects_gain(), 0.0);
        s.master = 1.0;
        s.effects = 1.0;
        assert_eq!(s.effects_gain(), 1.0);
        s.muted = true;
        assert_eq!(s.effects_gain(), 0.0);
        assert_eq!(s.ambience_gain(), 0.0);
    }

    #[test]
    fn test_settings_round_trip_and_repair() {
        let dir = std::env::temp_dir().join(format!("herocraft_audio_{}", std::process::id()));
        let path = dir.join("audio.json");
        let mut s = AudioSettings::load_or_default(&path);
        assert_eq!(s.master, AudioSettings::default().master);
        s.master = 0.3;
        s.muted = true;
        s.save();
        let loaded = AudioSettings::load_or_default(&path);
        assert_eq!(loaded.master, 0.3);
        assert!(loaded.muted);

        // Fichier édité à la main : valeurs hors bornes ramenées, champs manquants par défaut
        std::fs::write(&path, r#"{ "master": 7.0 }"#).unwrap();
        let repaired = AudioSettings::load_or_default(&path);
        assert_eq!(repaired.master, 1.0);
        assert_eq!(repaired.ambience, AudioSettings::default().ambience);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn test_attenuation_fades_with_distance() {
        assert_eq!(attenuation(0.0), 1.0);
        assert!(attenuation(4.0) < attenuation(1.0));
        assert_eq!(attenuation(REMOTE_HEARING_BLOCKS), 0.0);
    }

    /// Sans carte son (intégration continue) le jeu reste muet ; avec, les sons partent sans erreur
    #[test]
    fn test_audio_never_blocks_the_game() {
        let mut audio = Audio::new();
        let muted = AudioSettings { muted: true, ..AudioSettings::default() };
        audio.block_broken(Material::Stone, 0.0, &muted);
        audio.preview(&muted);
        let input = AmbienceInput {
            ground_view: true,
            paused: false,
            height_blocks: 0.0,
            covered: false,
            is_day: true,
            rain: 0.0,
            wind: 0.0,
            hush: 0.0,
        };
        audio.update_ambience(0.016, input, &muted);
    }

    /// Joue chaque son sur la sortie audio, pour les écouter :
    /// `cargo test -p herocraft_audio ecouter_les_sons -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn ecouter_les_sons() {
        let mut audio = Audio::new();
        let settings = AudioSettings { master: 1.0, effects: 1.0, ambience: 1.0, ..AudioSettings::default() };
        let pause = |s: f32| std::thread::sleep(std::time::Duration::from_secs_f32(s));
        for m in Material::ALL {
            println!("{m:?} : pas, bloc cassé, bloc posé");
            for _ in 0..4 {
                let m = material_index(m);
                audio.play(|b| &b.steps[m], 0.6, 0.08);
                pause(0.4);
            }
            audio.block_broken(m, 0.0, &settings);
            pause(0.6);
            audio.block_placed(m, 0.0, &settings);
            pause(0.6);
        }
        println!("Saut, réception, oiseau, grillons");
        audio.play(|b| &b.jumps, 0.5, 0.0);
        pause(0.6);
        audio.play(|b| &b.landings, 0.8, 0.0);
        pause(0.6);
        audio.play(|b| &b.birds, 0.5, 0.0);
        pause(1.5);
        audio.play(|b| &b.crickets, 0.5, 0.0);
        pause(1.5);
        println!("Vent");
        let input = AmbienceInput {
            ground_view: true,
            paused: false,
            height_blocks: 40.0,
            covered: false,
            is_day: true,
            rain: 0.0,
            wind: 0.0,
            hush: 0.0,
        };
        for _ in 0..300 {
            audio.update_ambience(0.016, AmbienceInput { is_day: false, ..input }, &settings);
            pause(0.016);
        }
    }

    /// Écrit chaque son en WAV dans `target/sons/` :
    /// `cargo test -p herocraft_audio exporter_les_sons -- --ignored`
    #[test]
    #[ignore]
    fn exporter_les_sons() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/sons");
        std::fs::create_dir_all(&dir).unwrap();
        let write = |name: &str, samples: Vec<f32>| {
            let mut bytes = Vec::with_capacity(44 + samples.len() * 2);
            let data_len = (samples.len() * 2) as u32;
            bytes.extend_from_slice(b"RIFF");
            bytes.extend_from_slice(&(36 + data_len).to_le_bytes());
            bytes.extend_from_slice(b"WAVEfmt ");
            bytes.extend_from_slice(&16u32.to_le_bytes());
            bytes.extend_from_slice(&1u16.to_le_bytes()); // PCM
            bytes.extend_from_slice(&1u16.to_le_bytes()); // mono
            bytes.extend_from_slice(&SAMPLE_RATE.to_le_bytes());
            bytes.extend_from_slice(&(SAMPLE_RATE * 2).to_le_bytes());
            bytes.extend_from_slice(&2u16.to_le_bytes());
            bytes.extend_from_slice(&16u16.to_le_bytes());
            bytes.extend_from_slice(b"data");
            bytes.extend_from_slice(&data_len.to_le_bytes());
            for s in samples {
                bytes.extend_from_slice(&((s.clamp(-1.0, 1.0) * i16::MAX as f32) as i16).to_le_bytes());
            }
            std::fs::write(dir.join(format!("{name}.wav")), bytes).unwrap();
        };
        for m in Material::ALL {
            let name = format!("{m:?}").to_lowercase();
            write(&format!("pas_{name}"), synth::footstep(m, 0));
            write(&format!("casse_{name}"), synth::block_break(m, 0));
            write(&format!("pose_{name}"), synth::block_place(m, 0));
        }
        write("saut", synth::jump_whoosh(0));
        write("reception", synth::landing_thud(0));
        write("oiseau", synth::bird_song(0));
        write("grillons", synth::cricket_chirps(0));
        write("vent", synth::wind_loop(WIND_LOOP_SECONDS, 1));
        write("murmure", synth::whisper_loop(WHISPER_LOOP_SECONDS, 1));
        write("pluie", synth::rain_loop(RAIN_LOOP_SECONDS, 1));
        write("tonnerre", synth::thunder(0));
        println!("Sons écrits dans {}", dir.display());
    }

    /// Un seul NaN dans un son, même joué à volume nul (le murmure tourne en permanence), coupe
    /// toute la sortie audio le temps qu'il dure
    #[test]
    fn test_every_sound_is_finite() {
        let mut sounds: Vec<(String, Vec<f32>)> = Vec::new();
        for m in Material::ALL {
            for seed in 0..VARIANTS as u32 {
                sounds.push((format!("pas {m:?}"), synth::footstep(m, seed)));
                sounds.push((format!("casse {m:?}"), synth::block_break(m, seed)));
                sounds.push((format!("pose {m:?}"), synth::block_place(m, seed)));
            }
        }
        type Maker = fn(u32) -> Vec<f32>;
        let makers: [(&str, Maker); 14] = [
            ("saut", synth::jump_whoosh),
            ("réception", synth::landing_thud),
            ("blessure", synth::hurt_grunt),
            ("bouchée", synth::eat_crunch),
            ("oiseau", synth::bird_song),
            ("grillons", synth::cricket_chirps),
            ("tonnerre", synth::thunder),
            ("élan", synth::skill_swing),
            ("impact", synth::skill_impact),
            ("charge", synth::skill_charge),
            ("tintement", synth::void_chime),
            ("dalle", synth::void_tile),
            ("statue", synth::void_select),
            ("brèche", synth::void_rift),
        ];
        for (name, make) in makers {
            for seed in 0..8 {
                sounds.push((name.to_string(), make(seed)));
            }
        }
        for seed in 0..4 {
            sounds.push(("vent".into(), synth::wind_loop(WIND_LOOP_SECONDS, seed)));
            sounds.push(("pluie".into(), synth::rain_loop(RAIN_LOOP_SECONDS, seed)));
            sounds.push(("murmure".into(), synth::whisper_loop(WHISPER_LOOP_SECONDS, seed)));
        }
        for (name, samples) in sounds {
            let broken = samples.iter().filter(|s| !s.is_finite()).count();
            assert_eq!(broken, 0, "{name} : {broken} échantillons NaN ou infinis");
        }
    }

    #[test]
    fn test_reset_keeps_the_save_path() {
        let mut s = AudioSettings::load_or_default("config_test/audio.json");
        s.master = 0.1;
        s.reset();
        assert_eq!(s.master, AudioSettings::default().master);
        assert!(s.path.is_some());
    }
}
