//! Effets visuels des compétences (`assets/effects/*.json`, décrits dans le README du dossier).
//!
//! Le processeur simule les couches de chaque effet en cours (formes et particules) et en tire
//! des quadrilatères ; le processeur graphique les dessine dans la cible HDR, avant le bloom, en
//! testant la profondeur sans l'écrire. Une couche qui luit (`glow` > 1) s'ajoute à la lumière
//! de la scène ; une couche mate (poussière, fumée) se pose dessus comme un voile.

use anyhow::Context;
use std::collections::HashMap;
use std::path::Path;
use std::time::Instant;

use glam::Vec3;
use serde::Deserialize;
use serde_json::Value;

use herocraft_common::skills::Anchor;

use crate::hero_model::HeroAnchors;
use crate::post;
use crate::skill_play::VisualCue;

/// Quadrilatères au plus par image
pub(crate) const MAX_QUADS: usize = 4000;
/// Côté des textures, ramenées toutes à cette taille dans le tableau de textures
const TEXTURE_SIZE: u32 = 256;
/// Niveaux de détail des textures : 256, 128, … 4 px
const TEXTURE_MIPS: u32 = 7;
/// Noms des textures, dans l'ordre des couches du tableau (`TEXTURES[i]` est la couche `i`)
const TEXTURES: [&str; 38] = [
    "soft.png",
    "spark.png",
    "flame.png",
    "smoke.png",
    "shard.png",
    "star.png",
    "rune.png",
    "crack.png",
    "scorch.png",
    "impactStar.png",
    "shockLines.png",
    "holySigil.png",
    "crossFlare.png",
    "lightRays.png",
    "hammer.png",
    "skull.png",
    "wisp.png",
    "necroSigil.png",
    "hand.png",
    "leaf.png",
    "clawMarks.png",
    "rootSigil.png",
    "feather.png",
    "crescent.png",
    "kunai.png",
    "muzzleFlash.png",
    "reticle.png",
    "wings.png",
    "halo.png",
    "sunburst.png",
    "shieldCrest.png",
    "arrow.png",
    "gear.png",
    "huntMark.png",
    "crossSlash.png",
    "crossedSwords.png",
    "laurel.png",
    "bloodSplat.png",
];
/// Aucune texture : tache ronde calculée par le shader
pub(crate) const NO_TEXTURE: u32 = 255;
/// Durée d'une couche sans durée ni boucle, en secondes
const DEFAULT_LAYER_SECONDS: f32 = 0.5;

// Formes, telles que le shader les lit (`kind`)
/// Secondes de trajet dont un sillage se souvient au plus
const TRAIL_MEMORY: f32 = 0.6;
pub(crate) const KIND_SPRITE: u32 = 0;
pub(crate) const KIND_RING: u32 = 1;
const KIND_ARC: u32 = 2;
pub(crate) const KIND_BEAM: u32 = 4;
const KIND_DISC: u32 = 5;
/// Fenêtre sur le néant (le cœur d'une Pierre du Néant posée) : un losange qui montre un ciel
/// noir étoilé, fixe dans le monde (`void_stones`)
pub(crate) const KIND_VOID: u32 = 6;
/// Effet « de studio » (`effects.wgsl`) : tache de bruit qui défile, rongée par un seuil, colorée
/// selon son intensité. axis_u.w : érosion (0 à 1), axis_v.w : échelle du bruit, extra.z : temps
/// de l'effet, extra.w : mode (`FX_*`)
pub(crate) const KIND_FX: u32 = 8;
pub(crate) const FX_MIST: f32 = 1.0;
pub(crate) const FX_GLOW: f32 = 2.0;
pub(crate) const FX_STAR: f32 = 3.0;
pub(crate) const FX_TRAIL: f32 = 4.0;
/// Facette d'une forme en volume (dôme, sphère, colonne, spirale, éclair, cube)
const KIND_SURFACE: u32 = 7;
/// Facette d'énergie : transparente de face, vive sur les bords
const SURFACE_ENERGY: f32 = 0.0;
/// Face pleine d'un cube, éclairée par le soleil
const SURFACE_SOLID: f32 = 1.0;
/// Ruban : vif au milieu de sa largeur
const SURFACE_RIBBON: f32 = 2.0;

// ------------------------------------------------------------------------------------------------
// Format

/// Un nombre ou une paire `[début, fin]`
#[derive(Debug, Clone, Copy, PartialEq)]
struct Pair(f32, f32);

impl Pair {
    fn at(self, s: f32) -> f32 {
        self.0 + (self.1 - self.0) * s.clamp(0.0, 1.0)
    }

    /// Tirage entre les deux bornes
    fn pick(self, r: f32) -> f32 {
        self.at(r)
    }
}

fn pair(v: Option<&Value>, default: f32) -> Pair {
    match v {
        Some(Value::Number(n)) => {
            let x = n.as_f64().unwrap_or(default as f64) as f32;
            Pair(x, x)
        }
        Some(Value::Array(a)) if a.len() == 2 => Pair(a[0].as_f64().unwrap_or(0.0) as f32, a[1].as_f64().unwrap_or(0.0) as f32),
        _ => Pair(default, default),
    }
}

/// Couleur linéaire et opacité
fn color(text: &str) -> [f32; 4] {
    let hex = text.trim_start_matches('#');
    let byte = |i: usize| u8::from_str_radix(hex.get(i..i + 2).unwrap_or("FF"), 16).unwrap_or(255) as f32 / 255.0;
    let linear = |c: f32| if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) };
    let alpha = if hex.len() >= 8 { byte(6) } else { 1.0 };
    [linear(byte(0)), linear(byte(2)), linear(byte(4)), alpha]
}

/// Couleur `#RRGGBB` en rouge, vert, bleu linéaires
pub(crate) fn linear_rgb(text: &str) -> [f32; 3] {
    let [r, g, b, _] = color(text);
    [r, g, b]
}

fn luminance(c: [f32; 3]) -> f32 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}

/// La couleur `c` passée dans la teinte `tint` : sa lumière est gardée, et sa part de blanc (le
/// cœur pâle d'une lueur) aussi, à moitié
pub(crate) fn recolor(c: [f32; 4], tint: [f32; 3]) -> [f32; 4] {
    let l = luminance([c[0], c[1], c[2]]);
    let max = c[0].max(c[1]).max(c[2]);
    let whiteness = if max > 1e-4 { c[0].min(c[1]).min(c[2]) / max } else { 0.0 };
    let gain = l / luminance(tint).max(1e-3);
    let mut out = [0.0; 4];
    for i in 0..3 {
        let tinted = tint[i] * gain;
        out[i] = tinted + (l - tinted) * whiteness * 0.5;
    }
    out[3] = c[3];
    out
}

/// Teinte des effets de la classe `class` (identifiant des compétences), lue dans
/// `assets/effects/palettes/classes.json` ; `None` pour une classe sans teinte (le Sorcier élémentaire, qui
/// prend celle de chaque élément)
pub(crate) fn class_tint(class: &str) -> Option<[f32; 3]> {
    static PALETTES: std::sync::OnceLock<HashMap<String, [f32; 3]>> = std::sync::OnceLock::new();
    let palettes = PALETTES.get_or_init(|| {
        let Some(path) = herocraft_common::paths::asset_path("assets/effects/palettes/classes.json") else { return HashMap::new() };
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        let map: HashMap<String, Value> = serde_json::from_str(&text).unwrap_or_else(|e| {
            log::warn!("{} : {e}", path.display());
            HashMap::new()
        });
        map.into_iter().filter_map(|(k, v)| v.as_str().filter(|s| s.starts_with('#')).map(|s| (k, linear_rgb(s)))).collect()
    });
    palettes.get(class).copied()
}

/// L'effet propre à la classe `class` qui remplace l'effet commun `effect`, lu dans
/// `assets/effects/palettes/vocabulary.json` ; `None` : la classe garde l'effet commun
pub(crate) fn class_vocabulary(class: &str, effect: &str) -> Option<String> {
    static VOCABULARY: std::sync::OnceLock<HashMap<String, HashMap<String, String>>> = std::sync::OnceLock::new();
    let vocabulary = VOCABULARY.get_or_init(|| {
        let Some(path) = herocraft_common::paths::asset_path("assets/effects/palettes/vocabulary.json") else { return HashMap::new() };
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        let map: HashMap<String, Value> = serde_json::from_str(&text).unwrap_or_else(|e| {
            log::warn!("{} : {e}", path.display());
            HashMap::new()
        });
        map.into_iter()
            .filter_map(|(class, words)| {
                let words: HashMap<String, String> =
                    words.as_object()?.iter().filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string()))).collect();
                Some((class, words))
            })
            .collect()
    });
    vocabulary.get(class)?.get(effect).cloned()
}

/// Une chaîne gardée pour toute la partie (les identifiants de classe, peu nombreux)
pub(crate) fn intern(text: &str) -> &'static str {
    static NAMES: std::sync::Mutex<Vec<&'static str>> = std::sync::Mutex::new(Vec::new());
    let mut names = NAMES.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(name) = names.iter().find(|n| **n == text) {
        return name;
    }
    let name: &'static str = Box::leak(text.to_string().into_boxed_str());
    names.push(name);
    name
}

fn colors(v: Option<&Value>) -> [[f32; 4]; 2] {
    match v.and_then(Value::as_array) {
        Some(a) if a.len() == 2 => [color(a[0].as_str().unwrap_or("#FFFFFF")), color(a[1].as_str().unwrap_or("#FFFFFF"))],
        _ => [[1.0; 4]; 2],
    }
}

fn mix4(a: [f32; 4], b: [f32; 4], s: f32) -> [f32; 4] {
    let s = s.clamp(0.0, 1.0);
    [0, 1, 2, 3].map(|i| a[i] + (b[i] - a[i]) * s)
}

fn texture_layer(v: Option<&Value>) -> u32 {
    v.and_then(Value::as_str).and_then(|name| TEXTURES.iter().position(|t| *t == name)).map_or(NO_TEXTURE, |i| i as u32)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shape {
    Ring,
    Disc,
    Arc,
    Streak,
    Dome,
    Column,
    Sprite,
    Trail,
    Sphere,
    Spiral,
    Lightning,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Origin {
    Point,
    Sphere,
    Ring,
    Disc,
    Cylinder,
    Line,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Direction {
    Up,
    Outward,
    Inward,
    Forward,
    Random,
    None,
}

#[derive(Debug, Clone)]
struct ShapeLayer {
    shape: Shape,
    radius: Pair,
    thickness: Pair,
    length: Pair,
    width: Pair,
    height: Pair,
    size: Pair,
    angle: f32,
    sweep: bool,
    spin: f32,
    pulse: f32,
    on_ground: bool,
    upright: bool,
    texture: u32,
    /// Sillage (`trail`) : secondes de trajet qu'il couvre derrière l'ancre
    life: f32,
    /// Spirale : tours de la base au sommet
    turns: f32,
    /// Spirale : nombre de rubans ; éclair : nombre de branches
    strands: u32,
    /// Colonne et spirale : rayon du sommet, en part du rayon de la base
    taper: f32,
    /// Éclair : tombe du ciel sur l'ancre (sinon, part de l'ancre vers l'avant)
    from_sky: bool,
    /// Éclair : nouveaux zigzags par seconde
    flicker: f32,
}

#[derive(Debug, Clone)]
struct ParticleLayer {
    count: u32,
    rate: f32,
    origin: Origin,
    origin_radius: f32,
    origin_height: f32,
    origin_length: f32,
    upright: bool,
    direction: Direction,
    spread: f32,
    speed: Pair,
    life: Pair,
    gravity: f32,
    drag: f32,
    size: Pair,
    spin: Pair,
    /// Angle de départ fixe, en degrés (une flèche qui tombe pointe en bas) ; sinon tiré au hasard
    angle: Option<f32>,
    orbit: f32,
    texture: u32,
    /// Des petits cubes pleins (débris de blocs) au lieu de taches
    cube: bool,
}

#[derive(Debug, Clone)]
enum LayerKind {
    Shape(ShapeLayer),
    Particles(ParticleLayer),
}

#[derive(Debug, Clone)]
struct Layer {
    kind: LayerKind,
    delay: f32,
    duration: Option<f32>,
    looping: bool,
    fade_in: f32,
    fade_out: f32,
    color: [[f32; 4]; 2],
    glow: f32,
    offset: Vec3,
}

/// Un effet : ses couches, et l'échelle de ses longueurs
#[derive(Debug, Clone)]
pub(crate) struct EffectDef {
    area_unit: bool,
    /// L'effet prend la teinte de la classe de la compétence (`class_tint`)
    class_tint: bool,
    layers: Vec<Layer>,
}

impl EffectDef {
    fn parse(json: &str) -> anyhow::Result<Self> {
        #[derive(Deserialize)]
        struct File {
            #[serde(default)]
            unit: Option<String>,
            #[serde(default)]
            class_tint: bool,
            layers: Vec<serde_json::Map<String, Value>>,
        }
        let file: File = serde_json::from_str(json)?;
        let mut layers = Vec::new();
        for l in file.layers {
            let num = |k: &str, d: f32| l.get(k).and_then(Value::as_f64).map_or(d, |v| v as f32);
            let flag = |k: &str| l.get(k).and_then(Value::as_bool).unwrap_or(false);
            let (kind, fields) = if let Some(Value::Object(p)) = l.get("particles") {
                let pn = |k: &str, d: f32| p.get(k).and_then(Value::as_f64).map_or(d, |v| v as f32);
                let origin = match p.get("origin").and_then(Value::as_str).unwrap_or("point") {
                    "sphere" => Origin::Sphere,
                    "ring" => Origin::Ring,
                    "disc" => Origin::Disc,
                    "cylinder" => Origin::Cylinder,
                    "line" => Origin::Line,
                    _ => Origin::Point,
                };
                let direction = match p.get("direction").and_then(Value::as_str).unwrap_or("random") {
                    "up" => Direction::Up,
                    "outward" => Direction::Outward,
                    "inward" => Direction::Inward,
                    "forward" => Direction::Forward,
                    "none" => Direction::None,
                    _ => Direction::Random,
                };
                let layer = ParticleLayer {
                    count: pn("count", 0.0) as u32,
                    rate: pn("rate", 0.0),
                    origin,
                    origin_radius: pn("origin_radius", 0.3),
                    origin_height: pn("origin_height", 1.8),
                    origin_length: pn("origin_length", 1.0),
                    upright: p.get("upright").and_then(Value::as_bool).unwrap_or(false),
                    direction,
                    spread: pn("spread", 180.0),
                    speed: pair(p.get("speed"), 1.0),
                    life: pair(p.get("life"), 0.6),
                    gravity: pn("gravity", 0.0),
                    drag: pn("drag", 0.0),
                    size: pair(p.get("size"), 0.1),
                    spin: pair(p.get("spin"), 0.0),
                    angle: p.get("angle").and_then(Value::as_f64).map(|v| (v as f32).to_radians()),
                    orbit: pn("orbit", 0.0),
                    texture: texture_layer(p.get("texture")),
                    cube: p.get("cube").and_then(Value::as_bool).unwrap_or(false),
                };
                (LayerKind::Particles(layer), p.clone())
            } else {
                let shape = match l.get("shape").and_then(Value::as_str).context("couche sans shape ni particles")? {
                    "ring" => Shape::Ring,
                    "disc" => Shape::Disc,
                    "arc" => Shape::Arc,
                    "streak" => Shape::Streak,
                    "dome" => Shape::Dome,
                    "column" => Shape::Column,
                    "sprite" => Shape::Sprite,
                    "trail" => Shape::Trail,
                    "sphere" => Shape::Sphere,
                    "spiral" => Shape::Spiral,
                    "lightning" => Shape::Lightning,
                    other => anyhow::bail!("forme inconnue {other}"),
                };
                let layer = ShapeLayer {
                    shape,
                    radius: pair(l.get("radius"), 1.0),
                    thickness: pair(l.get("thickness"), 0.2),
                    length: pair(l.get("length"), 1.0),
                    width: pair(l.get("width"), 0.2),
                    height: pair(l.get("height"), 3.0),
                    size: pair(l.get("size"), 0.5),
                    angle: num("angle", 90.0),
                    sweep: flag("sweep"),
                    spin: num("spin", 0.0),
                    pulse: num("pulse", 0.0),
                    on_ground: flag("on_ground"),
                    upright: flag("upright"),
                    texture: texture_layer(l.get("texture")),
                    life: num("life", 0.2),
                    turns: num("turns", 2.0),
                    strands: num("strands", if shape == Shape::Lightning { 2.0 } else { 1.0 }) as u32,
                    taper: num("taper", 1.0),
                    from_sky: flag("from_sky"),
                    flicker: num("flicker", 16.0),
                };
                (LayerKind::Shape(layer), l.clone())
            };
            let offset = fields.get("offset").and_then(Value::as_array).filter(|a| a.len() == 3).map_or(Vec3::ZERO, |a| {
                Vec3::new(a[0].as_f64().unwrap_or(0.0) as f32, a[1].as_f64().unwrap_or(0.0) as f32, a[2].as_f64().unwrap_or(0.0) as f32)
            });
            layers.push(Layer {
                kind,
                delay: num("delay", 0.0),
                duration: l.get("duration").and_then(Value::as_f64).map(|v| v as f32),
                looping: flag("loop"),
                fade_in: num("fade_in", 0.0),
                fade_out: num("fade_out", 0.0),
                color: colors(fields.get("color")),
                glow: fields.get("glow").and_then(Value::as_f64).map_or(1.0, |v| v as f32),
                offset,
            });
        }
        Ok(Self { area_unit: file.unit.as_deref() == Some("area"), class_tint: file.class_tint, layers })
    }

    /// Durée de l'effet joué seul (sans durée imposée)
    fn natural_seconds(&self) -> f32 {
        self.layers
            .iter()
            .map(|l| {
                let (body, tail) = match &l.kind {
                    // Une gerbe part d'un coup : seule la vie des particules compte
                    LayerKind::Particles(p) if p.rate <= 0.0 => (l.duration.unwrap_or(0.0), p.life.0.max(p.life.1)),
                    LayerKind::Particles(p) => (l.duration.unwrap_or(DEFAULT_LAYER_SECONDS), p.life.0.max(p.life.1)),
                    LayerKind::Shape(_) => (l.duration.unwrap_or(DEFAULT_LAYER_SECONDS), 0.0),
                };
                l.delay + body + tail
            })
            .fold(0.0, f32::max)
    }
}

/// Tous les effets, par nom
#[derive(Debug, Default)]
pub(crate) struct EffectLibrary {
    effects: HashMap<String, EffectDef>,
}

impl EffectLibrary {
    pub(crate) fn load_default() -> Self {
        let Some(dir) = herocraft_common::skills::asset_dir("assets/effects") else {
            log::warn!("Dossier assets/effects/ introuvable : pas d'effets visuels.");
            return Self::default();
        };
        let (library, errors) = Self::load_dir(&dir);
        for e in errors {
            log::warn!("{e}");
        }
        library
    }

    fn load_dir(dir: &Path) -> (Self, Vec<String>) {
        let mut effects = HashMap::new();
        let mut errors = Vec::new();
        for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.extension().is_none_or(|e| e != "json") {
                continue;
            }
            let name = path.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            match std::fs::read_to_string(&path).map_err(anyhow::Error::from).and_then(|t| EffectDef::parse(&t)) {
                Ok(def) => {
                    effects.insert(name, def);
                }
                Err(e) => errors.push(format!("effet {name} : {e}")),
            }
        }
        (Self { effects }, errors)
    }
}

// ------------------------------------------------------------------------------------------------
// Simulation

/// Où sont les ancres à cette image
pub(crate) struct AnchorWorld<'a> {
    /// Le héros local
    pub hero: HeroAnchors,
    /// Cap du héros local
    pub hero_forward: Vec3,
    /// Les autres joueurs : pieds et cap
    pub players: &'a dyn Fn(herocraft_common::PlayerId) -> Option<(Vec3, f32)>,
    /// Pieds des créatures
    pub creatures: &'a dyn Fn(herocraft_common::CreatureId) -> Option<Vec3>,
    /// Position des projectiles en vol
    pub projectiles: &'a dyn Fn(herocraft_common::ProjectileId) -> Option<Vec3>,
    pub eye: Vec3,
    pub block: f32,
}

#[derive(Debug, Clone)]
struct Particle {
    pos: Vec3,
    vel: Vec3,
    age: f32,
    life: f32,
    spin: f32,
    angle: f32,
    /// Angle d'orbite autour de l'origine, et rayon
    orbit: Option<(f32, f32)>,
}

#[derive(Debug)]
struct Running {
    def: EffectDef,
    cue: VisualCue,
    started: Instant,
    /// Durée totale
    seconds: f32,
    /// Particules de chaque couche, et particules à émettre en reste (émission continue)
    particles: Vec<Vec<Particle>>,
    emitted: Vec<bool>,
    carry: Vec<f32>,
    /// Dernière position de l'ancre
    last_anchor: Option<Vec3>,
    /// Positions récentes de l'ancre (instant, position), pour les sillages
    history: Vec<(f32, Vec3)>,
    seed: u32,
}

/// Un quadrilatère à dessiner, tel que le shader le lit
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct EffectQuad {
    /// Centre (xyz), forme (w, `KIND_*` en flottant)
    pub center: [f32; 4],
    /// Demi-axe u (xyz), paramètre 0 (w)
    pub axis_u: [f32; 4],
    /// Demi-axe v (xyz), paramètre 1 (w)
    pub axis_v: [f32; 4],
    /// Couleur linéaire, déjà multipliée par la lueur (rgb), opacité (a)
    pub color: [f32; 4],
    /// x : couche de texture (255 : aucune), y : part ajoutée à la lumière (1 : lueur, 0 : voile),
    /// z : rotation de la texture (radians), w : libre
    pub extra: [f32; 4],
}

/// Les effets en cours
#[derive(Debug)]
pub(crate) struct Effects {
    library: EffectLibrary,
    running: Vec<Running>,
    next_seed: u32,
    /// Lumières jetées par les effets à cette image
    lights: Vec<SpellLight>,
}

/// Lumière qu'un effet jette sur la scène
#[derive(Debug, Clone, Copy)]
struct SpellLight {
    pos: Vec3,
    color: [f32; 3],
    strength: f32,
    radius: f32,
}

/// Lumières des sorts envoyées au rendu au plus (`spell_lights` de common.wgsl)
const MAX_SPELL_LIGHTS: usize = 4;
/// Portée de la lumière d'un sort, en blocs (à l'échelle 1)
const SPELL_LIGHT_BLOCKS: f32 = 7.0;
/// Force d'une lumière de sort à pleine puissance
const SPELL_LIGHT_POWER: f32 = 1.3;
/// Somme des forces des lumières de sorts au-delà de laquelle elles baissent toutes ensemble
const SPELL_LIGHT_BUDGET: f32 = 1.5;

impl Default for Effects {
    fn default() -> Self {
        Self { library: EffectLibrary::load_default(), running: Vec::new(), next_seed: 1, lights: Vec::new() }
    }
}

impl Effects {
    /// Arrêt sur image : les effets en cours ne passent pas ces `dt` secondes
    /// Les lumières les plus fortes vues de `eye`, telles que l'uniforme de la caméra les lit :
    /// position et portée, puis couleur multipliée par la force
    pub(crate) fn light_uniform(&self, eye: Vec3) -> [[f32; 4]; 8] {
        let mut lights = self.lights.clone();
        let weight = |l: &SpellLight| l.strength / (1.0 + l.pos.distance(eye) / (l.radius * 4.0).max(1e-3));
        lights.sort_by(|a, b| weight(b).total_cmp(&weight(a)));
        let mut uniform = [[0.0; 4]; 8];
        // Plusieurs effets au même endroit (onde, sceau, éclat d'une métamorphose) ne s'ajoutent
        // pas sans fin : au-delà d'un budget, toutes les lumières baissent ensemble, sinon le sol
        // et les cibles virent à la couleur du sort
        let total: f32 = lights.iter().take(MAX_SPELL_LIGHTS).map(|l| l.strength).sum();
        let budget = if total > SPELL_LIGHT_BUDGET { SPELL_LIGHT_BUDGET / total } else { 1.0 };
        for (k, l) in lights.iter().take(MAX_SPELL_LIGHTS).enumerate() {
            let power = l.strength * SPELL_LIGHT_POWER * budget;
            uniform[k * 2] = [l.pos.x, l.pos.y, l.pos.z, l.radius];
            uniform[k * 2 + 1] = [l.color[0] * power, l.color[1] * power, l.color[2] * power, 0.0];
        }
        uniform
    }

    /// Oublie tous les effets en cours (banc d'essai : chaque tour repart d'une scène nette)
    pub(crate) fn clear(&mut self) {
        self.running.clear();
        self.lights.clear();
    }

    pub(crate) fn hold_still(&mut self, dt: f32) {
        let pause = std::time::Duration::from_secs_f32(dt.max(0.0));
        for run in &mut self.running {
            run.started += pause;
        }
    }

    /// Relit `assets/effects/` (banc d'essai des compétences) : les effets lancés ensuite prennent
    /// les fichiers modifiés. Renvoie les erreurs de lecture.
    pub(crate) fn reload(&mut self) -> Vec<String> {
        let Some(dir) = herocraft_common::skills::asset_dir("assets/effects") else {
            return vec!["dossier assets/effects/ introuvable".into()];
        };
        let (library, errors) = EffectLibrary::load_dir(&dir);
        self.library = library;
        errors
    }
}

fn hash(n: u32) -> f32 {
    let mut x = n.wrapping_mul(747_796_405).wrapping_add(2_891_336_453);
    x = ((x >> ((x >> 28) + 4)) ^ x).wrapping_mul(277_803_737);
    x = (x >> 22) ^ x;
    x as f32 / u32::MAX as f32
}

impl Effects {
    /// Commence les visuels annoncés
    pub(crate) fn start(&mut self, cues: Vec<VisualCue>) {
        for cue in cues {
            let Some(def) = self.library.effects.get(&cue.effect) else {
                log::debug!("Effet inconnu : {}", cue.effect);
                continue;
            };
            let seconds = cue.hold.map_or_else(|| def.natural_seconds(), |h| h.max(0.05));
            let n = def.layers.len();
            self.next_seed = self.next_seed.wrapping_add(7919);
            let started = Instant::now() + std::time::Duration::from_secs_f32(cue.delay.clamp(0.0, 30.0));
            self.running.push(Running {
                def: def.clone(),
                cue,
                started,
                seconds,
                particles: vec![Vec::new(); n],
                emitted: vec![false; n],
                carry: vec![0.0; n],
                last_anchor: None,
                history: Vec::new(),
                seed: self.next_seed,
            });
        }
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.running.is_empty()
    }

    /// Le projectile `id` s'est arrêté : les visuels qui le suivaient s'achèvent
    pub(crate) fn end_projectile(&mut self, id: herocraft_common::ProjectileId) {
        let now = Instant::now();
        for run in self.running.iter_mut().filter(|r| r.cue.projectile == Some(id)) {
            run.seconds = run.seconds.min(now.saturating_duration_since(run.started).as_secs_f32());
        }
    }

    /// Avance de `dt` secondes et écrit les quadrilatères de l'image dans `out`
    pub(crate) fn update(&mut self, dt: f32, world: &AnchorWorld, out: &mut Vec<EffectQuad>) {
        out.clear();
        self.lights.clear();
        let now = Instant::now();
        self.running.retain(|r| now.duration_since(r.started).as_secs_f32() < r.seconds + 2.0);
        for run in &mut self.running {
            // Pas encore commencé (`VisualCue::delay`)
            if now < run.started {
                continue;
            }
            let t = now.duration_since(run.started).as_secs_f32();
            let Some((anchor, forward)) = anchor_of(&run.cue, world, t) else { continue };
            let anchor = match anchor {
                Some(p) => {
                    run.last_anchor = Some(p);
                    p
                }
                None => match run.last_anchor {
                    Some(p) => p,
                    None => continue,
                },
            };
            let scale = world.block * if run.def.area_unit { run.cue.area_blocks.max(0.1) } else { 1.0 };
            run.history.push((t, anchor));
            run.history.retain(|h| h.0 >= t - TRAIL_MEMORY);
            if let Some((color, strength)) = simulate(run, t, dt, anchor, forward, scale, world, out) {
                let up = anchor.normalize_or_zero();
                let size = run.cue.style.scale * if run.def.area_unit { run.cue.area_blocks.clamp(1.0, 3.0) } else { 1.0 };
                self.lights.push(SpellLight {
                    pos: anchor + up * world.block * 1.2,
                    color,
                    strength,
                    radius: SPELL_LIGHT_BLOCKS * world.block * size,
                });
            }
            if out.len() >= MAX_QUADS {
                out.truncate(MAX_QUADS);
                break;
            }
        }
    }
}

/// L'ancre d'un visuel à cette image et la direction de la visée. `Some(None)` : l'ancre a
/// disparu (cible morte), l'effet reste où il était.
fn anchor_of(cue: &VisualCue, world: &AnchorWorld, t: f32) -> Option<(Option<Vec3>, Vec3)> {
    let (hero, forward) = match cue.caster {
        None => (world.hero, world.hero_forward),
        Some(id) => {
            let (feet, yaw) = (world.players)(id)?;
            let up = feet.normalize_or_zero();
            let (east, north) = herocraft_common::tangent_frame(up);
            (HeroAnchors::standing(feet, yaw, world.block), north * yaw.cos() + east * yaw.sin())
        }
    };
    let up = hero.feet.normalize_or_zero();
    let aim = cue.aim - up * cue.aim.dot(up);
    let forward = if aim.length_squared() > 1e-6 { aim.normalize() } else { forward };
    let point = match cue.anchor {
        Anchor::RightHand | Anchor::Weapon => Some(hero.right_hand),
        Anchor::LeftHand => Some(hero.left_hand),
        Anchor::Head => Some(hero.head),
        Anchor::Body => Some(hero.body),
        Anchor::Feet => Some(hero.feet),
        Anchor::Aimed | Anchor::Area => Some(match cue.travel {
            // Un projectile file vers son but
            Some((to, seconds)) => cue.point.lerp(to, (t / seconds.max(1e-3)).clamp(0.0, 1.0)),
            None => cue.point,
        }),
        Anchor::Target => cue.creature.and_then(|id| (world.creatures)(id)),
        // Le projectile en vol ; arrêté, l'effet reste où il était
        Anchor::Projectile => cue.projectile.and_then(|id| (world.projectiles)(id)).or(match cue.travel {
            Some((to, seconds)) if cue.projectile.is_none() => Some(cue.point.lerp(to, (t / seconds.max(1e-3)).clamp(0.0, 1.0))),
            _ if cue.projectile.is_none() => Some(cue.point),
            _ => None,
        }),
    };
    Some((point, forward))
}

/// Lumière qu'une couche qui luit jette autour d'elle : sa force (0 si elle ne luit pas assez)
fn layer_light(glow: f32, alpha: f32) -> f32 {
    ((glow - 1.5) / 3.0).clamp(0.0, 1.0) * alpha.clamp(0.0, 1.0)
}

/// Une image d'un effet : ses quadrilatères, et la lumière la plus forte qu'il jette (couleur, force)
fn simulate(
    run: &mut Running,
    t: f32,
    dt: f32,
    anchor: Vec3,
    forward: Vec3,
    scale: f32,
    world: &AnchorWorld,
    out: &mut Vec<EffectQuad>,
) -> Option<([f32; 3], f32)> {
    let mut light: Option<([f32; 3], f32)> = None;
    let mut shine = |c: [f32; 4], strength: f32| {
        if strength > light.map_or(0.0, |l| l.1) {
            light = Some(([c[0], c[1], c[2]], strength));
        }
    };
    let up = anchor.normalize_or_zero();
    let right = forward.cross(up).normalize_or_zero();
    let style = run.cue.style;
    let block = world.block * style.scale;
    let scale = scale * style.scale;
    // Teinte imposée par la compétence, sinon celle de la classe pour un effet qui la prend
    let tint = style.tint.or(style.class_tint.filter(|_| run.def.class_tint));
    let paint = |c: [f32; 4], glow: f32| {
        let c = tint.map_or(c, |t| recolor(c, t));
        let glow = glow * style.glow;
        [c[0] * glow, c[1] * glow, c[2] * glow, c[3]]
    };
    let total = run.seconds;
    for (i, layer) in run.def.layers.iter().enumerate() {
        let local = t - layer.delay;
        // Une couche en boucle dure tant que le visuel ; une couche datée, sa durée
        let span = if layer.looping { (total - layer.delay).max(0.05) } else { layer.duration.unwrap_or(DEFAULT_LAYER_SECONDS) };
        let origin = anchor + (right * -layer.offset.x + up * layer.offset.y + forward * layer.offset.z) * block;
        // Fondus d'une couche en boucle
        let fade = if layer.looping {
            let fin = if layer.fade_in > 0.0 { (local / layer.fade_in).clamp(0.0, 1.0) } else { 1.0 };
            let fout = if layer.fade_out > 0.0 { ((span - local) / layer.fade_out).clamp(0.0, 1.0) } else { 1.0 };
            fin * fout
        } else {
            1.0
        };
        let additive = if layer.glow > 1.0 { 1.0 } else { 0.0 };
        match &layer.kind {
            LayerKind::Shape(shape) => {
                if !(0.0..span).contains(&local) {
                    continue;
                }
                // Une forme en boucle garde sa valeur de début
                let s = if layer.looping { 0.0 } else { local / span };
                let mut c = mix4(layer.color[0], layer.color[1], s);
                if layer.looping {
                    c = layer.color[0];
                }
                let pulse = if shape.pulse > 0.0 { 0.85 + 0.15 * (local * shape.pulse * std::f32::consts::TAU).sin() } else { 1.0 };
                let painted = paint(c, layer.glow);
                let rgb = [painted[0], painted[1], painted[2], painted[3] * fade];
                shine(paint(c, 1.0), layer_light(layer.glow, c[3] * fade));
                // Le chemin d'un sillage : de l'ancre à là où elle était il y a `life` secondes
                let offset = origin - anchor;
                let path: Vec<Vec3> = if shape.shape == Shape::Trail {
                    std::iter::once(origin)
                        .chain(run.history.iter().rev().take_while(|h| h.0 >= t - shape.life).map(|h| h.1 + offset))
                        .collect()
                } else {
                    Vec::new()
                };
                let seed = run.seed.wrapping_add(i as u32 * 7919);
                let frame = Frame { origin, up, forward, right, eye: world.eye };
                push_shape(shape, s, local, &frame, &path, seed, scale * pulse, block, rgb, additive, out);
            }
            LayerKind::Particles(p) => {
                let parts = &mut run.particles[i];
                // Émission : d'un coup au début, ou en continu pendant la couche
                if local >= 0.0 && !run.emitted[i] && p.count > 0 {
                    run.emitted[i] = true;
                    for k in 0..p.count.min(400) {
                        parts.push(spawn(
                            p,
                            run.seed.wrapping_add((i as u32) << 16).wrapping_add(k),
                            origin,
                            up,
                            forward,
                            right,
                            scale,
                            block,
                        ));
                    }
                }
                if p.rate > 0.0 && (0.0..span).contains(&local) {
                    run.carry[i] += p.rate * dt * fade.max(0.2);
                    while run.carry[i] >= 1.0 && parts.len() < 600 {
                        run.carry[i] -= 1.0;
                        let k = run
                            .seed
                            .wrapping_add((i as u32) << 16)
                            .wrapping_add((local * 1000.0) as u32)
                            .wrapping_add(parts.len() as u32 * 31);
                        parts.push(spawn(p, k, origin, up, forward, right, scale, block));
                    }
                }
                for q in parts.iter_mut() {
                    q.age += dt;
                    if let Some((angle, radius)) = q.orbit.as_mut() {
                        *angle += p.orbit.to_radians() * dt;
                        q.pos = origin + (right * angle.cos() + forward * angle.sin()) * *radius + up * (q.pos - origin).dot(up);
                    } else {
                        q.vel -= up * p.gravity * block * dt;
                        q.vel *= (-p.drag * dt).exp();
                        q.pos += q.vel * dt;
                    }
                    q.angle += q.spin.to_radians() * dt;
                }
                parts.retain(|q| q.age < q.life);
                if !parts.is_empty() {
                    let c = paint(layer.color[0], 1.0);
                    shine(c, layer_light(layer.glow, c[3] * fade) * (parts.len() as f32 / 25.0).min(1.0));
                }
                for q in parts.iter() {
                    if out.len() >= MAX_QUADS {
                        return light;
                    }
                    let s = q.age / q.life.max(1e-3);
                    let c = paint(mix4(layer.color[0], layer.color[1], s), layer.glow);
                    let size = p.size.at(s) * block * 0.5;
                    if p.cube {
                        push_cube(q.pos, q.angle, size, right, up, forward, world.eye, [c[0], c[1], c[2], c[3] * fade], out);
                        continue;
                    }
                    let (u, v) = billboard(q.pos, world.eye, up, size);
                    out.push(EffectQuad {
                        center: [q.pos.x, q.pos.y, q.pos.z, KIND_SPRITE as f32],
                        axis_u: [u.x, u.y, u.z, 0.0],
                        axis_v: [v.x, v.y, v.z, 0.0],
                        color: [c[0], c[1], c[2], c[3] * fade],
                        extra: [p.texture as f32, additive, q.angle, 0.0],
                    });
                }
            }
        }
    }
    light
}

fn spawn(p: &ParticleLayer, seed: u32, origin: Vec3, up: Vec3, forward: Vec3, right: Vec3, scale: f32, block: f32) -> Particle {
    let r = |k: u32| hash(seed.wrapping_mul(13).wrapping_add(k));
    let theta = r(1) * std::f32::consts::TAU;
    let radius = p.origin_radius * scale;
    // Plan de l'origine : au sol, ou debout face à la visée
    let (pa, pb) = if p.upright { (right, up) } else { (right, forward) };
    let ring_dir = pa * theta.cos() + pb * theta.sin();
    let start = match p.origin {
        Origin::Point => origin,
        Origin::Sphere => {
            let z = r(2) * 2.0 - 1.0;
            let s = (1.0 - z * z).max(0.0).sqrt();
            origin + (right * (s * theta.cos()) + forward * (s * theta.sin()) + up * z) * radius * r(3).cbrt()
        }
        Origin::Ring => origin + ring_dir * radius,
        Origin::Disc => origin + ring_dir * radius * r(2).sqrt(),
        Origin::Cylinder => origin + ring_dir * radius + up * r(2) * p.origin_height * block,
        Origin::Line => origin + forward * (r(2) - 0.5) * p.origin_length * block,
    };
    let outward = (start - origin).normalize_or(up);
    let base = match p.direction {
        Direction::Up => up,
        Direction::Outward => outward,
        Direction::Inward => -outward,
        Direction::Forward => forward,
        Direction::Random | Direction::None => {
            let z = r(4) * 2.0 - 1.0;
            let s = (1.0 - z * z).max(0.0).sqrt();
            right * (s * (r(5) * std::f32::consts::TAU).cos()) + forward * (s * (r(5) * std::f32::consts::TAU).sin()) + up * z
        }
    };
    // Ouverture du cône autour de la direction
    let spread = p.spread.to_radians() * 0.5 * r(6);
    let side = base.any_orthonormal_vector();
    let side = glam::Quat::from_axis_angle(base, r(7) * std::f32::consts::TAU) * side;
    let dir = if p.direction == Direction::Random { base } else { (base * spread.cos() + side * spread.sin()).normalize_or(base) };
    let speed = if p.direction == Direction::None { 0.0 } else { p.speed.pick(r(8)) * block };
    let orbit = (p.orbit != 0.0).then(|| (theta, (start - origin).dot(pa).hypot((start - origin).dot(pb)).max(0.3 * block)));
    Particle {
        pos: start,
        vel: dir * speed,
        age: 0.0,
        life: p.life.pick(r(9)).max(0.05),
        spin: p.spin.pick(r(10)),
        // Un angle fixe se compte depuis l'image telle que dessinée (le quad la montre à l'envers à 0)
        angle: p.angle.map_or(r(11) * std::f32::consts::TAU, |a| a + std::f32::consts::PI),
        orbit,
    }
}

/// Demi-axes d'un carré face à l'œil
fn billboard(center: Vec3, eye: Vec3, up: Vec3, half: f32) -> (Vec3, Vec3) {
    let view = (eye - center).normalize_or(up);
    let u = up.cross(view).normalize_or(view.any_orthonormal_vector());
    let v = view.cross(u).normalize_or(up);
    (u * half, v * half)
}

/// Repère d'une forme : son origine, le haut, la visée, la droite, et l'œil
struct Frame {
    origin: Vec3,
    up: Vec3,
    forward: Vec3,
    right: Vec3,
    eye: Vec3,
}

/// Une facette de surface, du quadrilatère `c00 c10 c11 c01` (un parallélogramme approché)
fn facet(c00: Vec3, c10: Vec3, c01: Vec3, c11: Vec3, rgb: [f32; 4], additive: f32, mode: f32, phase: f32, phase_span: f32) -> EffectQuad {
    let center = (c00 + c10 + c01 + c11) * 0.25;
    let u = (c10 + c11 - c00 - c01) * 0.25;
    let v = (c01 + c11 - c00 - c10) * 0.25;
    EffectQuad {
        center: [center.x, center.y, center.z, KIND_SURFACE as f32],
        axis_u: [u.x, u.y, u.z, mode],
        axis_v: [v.x, v.y, v.z, phase],
        color: rgb,
        extra: [NO_TEXTURE as f32, additive, phase_span, 0.0],
    }
}

/// Une surface en volume découpée en `nu` × `nv` facettes d'énergie : `at(a, b)` donne le point
/// de la surface (a, b de 0 à 1), `phase(b)` la phase des bandes qui défilent
fn surface(
    out: &mut Vec<EffectQuad>,
    nu: usize,
    nv: usize,
    at: impl Fn(f32, f32) -> Vec3,
    phase: impl Fn(f32) -> f32,
    rgb: [f32; 4],
    additive: f32,
) {
    for j in 0..nv {
        let (b0, b1) = (j as f32 / nv as f32, (j + 1) as f32 / nv as f32);
        let (p0, p1) = (phase(b0), phase(b1));
        for i in 0..nu {
            if out.len() >= MAX_QUADS {
                return;
            }
            let (a0, a1) = (i as f32 / nu as f32, (i + 1) as f32 / nu as f32);
            out.push(facet(
                at(a0, b0),
                at(a1, b0),
                at(a0, b1),
                at(a1, b1),
                rgb,
                additive,
                SURFACE_ENERGY,
                (p0 + p1) * 0.5,
                (p1 - p0) * 0.5,
            ));
        }
    }
}

/// Un ruban le long d'un chemin, tourné vers l'œil : `width(k)` et `alpha(k)` pour le segment k
pub(crate) fn ribbon(
    out: &mut Vec<EffectQuad>,
    path: &[Vec3],
    eye: Vec3,
    up: Vec3,
    rgb: [f32; 4],
    additive: f32,
    width: impl Fn(usize) -> f32,
    alpha: impl Fn(usize) -> f32,
) {
    for (k, pair) in path.windows(2).enumerate() {
        if out.len() >= MAX_QUADS {
            return;
        }
        let (a, b) = (pair[0], pair[1]);
        let along = b - a;
        let length = along.length();
        if length < 1e-5 {
            continue;
        }
        let center = (a + b) * 0.5;
        let dir = along / length;
        let across = dir.cross((eye - center).normalize_or(up)).normalize_or(up.cross(dir).normalize_or(up));
        // Un peu plus long que le segment : pas de jour entre deux segments
        let u = across * width(k) * 0.5;
        let v = dir * (length * 0.5 + width(k) * 0.15);
        out.push(EffectQuad {
            center: [center.x, center.y, center.z, KIND_SURFACE as f32],
            axis_u: [u.x, u.y, u.z, SURFACE_RIBBON],
            axis_v: [v.x, v.y, v.z, 0.0],
            color: [rgb[0], rgb[1], rgb[2], rgb[3] * alpha(k)],
            extra: [NO_TEXTURE as f32, additive, 0.0, 0.0],
        });
    }
}

/// Un cube plein (débris de bloc) : ses faces tournées vers l'œil
#[allow(clippy::too_many_arguments)]
fn push_cube(
    center: Vec3,
    angle: f32,
    half: f32,
    right: Vec3,
    up: Vec3,
    forward: Vec3,
    eye: Vec3,
    rgb: [f32; 4],
    out: &mut Vec<EffectQuad>,
) {
    let turn = glam::Quat::from_axis_angle(up, angle) * glam::Quat::from_axis_angle(right, angle * 0.7);
    let axes = [turn * right, turn * up, turn * forward];
    for k in 0..3 {
        for sign in [1.0f32, -1.0] {
            let n = axes[k] * sign;
            let face = center + n * half;
            if n.dot(eye - face) <= 0.0 || out.len() >= MAX_QUADS {
                continue;
            }
            let u = axes[(k + 1) % 3] * half;
            let mut v = axes[(k + 2) % 3] * half;
            // La normale (u × v) sort du cube
            if u.cross(v).dot(n) < 0.0 {
                v = -v;
            }
            out.push(EffectQuad {
                center: [face.x, face.y, face.z, KIND_SURFACE as f32],
                axis_u: [u.x, u.y, u.z, SURFACE_SOLID],
                axis_v: [v.x, v.y, v.z, 0.0],
                color: [rgb[0], rgb[1], rgb[2], rgb[3]],
                extra: [NO_TEXTURE as f32, 0.0, 0.0, 0.0],
            });
        }
    }
}

/// Un éclair qui zigzague de `from` à `to`, et ses branches ; les zigzags changent `flicker` fois
/// par seconde
#[allow(clippy::too_many_arguments)]
fn lightning(
    out: &mut Vec<EffectQuad>,
    from: Vec3,
    to: Vec3,
    branches: u32,
    seed: u32,
    width: f32,
    eye: Vec3,
    up: Vec3,
    rgb: [f32; 4],
    additive: f32,
) {
    let r = |k: u32| hash(seed.wrapping_mul(2654435761).wrapping_add(k));
    let bolt = |from: Vec3, to: Vec3, segments: u32, key: u32| -> Vec<Vec3> {
        let along = to - from;
        let length = along.length();
        let dir = along.normalize_or(up);
        let a = dir.any_orthonormal_vector();
        let b = dir.cross(a);
        (0..=segments)
            .map(|i| {
                let t = i as f32 / segments as f32;
                // Les bouts restent en place, le milieu s'écarte le plus
                let swing = (t * std::f32::consts::PI).sin() * length * 0.12;
                let (x, y) = (r(key + i * 2) * 2.0 - 1.0, r(key + i * 2 + 1) * 2.0 - 1.0);
                from + along * t + (a * x + b * y) * swing
            })
            .collect()
    };
    let main = bolt(from, to, 10, 0);
    let n = main.len();
    // Halo large et pâle, puis le trait vif
    ribbon(out, &main, eye, up, [rgb[0], rgb[1], rgb[2], rgb[3] * 0.3], additive, |_| width * 4.0, |_| 1.0);
    ribbon(out, &main, eye, up, rgb, additive, |_| width, |_| 1.0);
    for k in 0..branches {
        let start = main[2 + (r(100 + k) * (n - 4) as f32) as usize];
        let length = (to - from).length() * (0.25 + 0.2 * r(110 + k));
        let dir = ((to - from).normalize_or(up) + (Vec3::new(r(120 + k), r(130 + k), r(140 + k)) * 2.0 - 1.0) * 0.9).normalize_or(up);
        let branch = bolt(start, start + dir * length, 5, 200 + k * 20);
        let m = branch.len();
        ribbon(out, &branch, eye, up, rgb, additive, |_| width * 0.55, |i| 1.0 - i as f32 / m as f32);
    }
}

#[allow(clippy::too_many_arguments)]
fn push_shape(
    shape: &ShapeLayer,
    s: f32,
    local: f32,
    frame: &Frame,
    path: &[Vec3],
    seed: u32,
    scale: f32,
    block: f32,
    rgb: [f32; 4],
    additive: f32,
    out: &mut Vec<EffectQuad>,
) {
    let Frame { origin, up, forward, right, eye } = *frame;
    let quad = |center: Vec3, u: Vec3, v: Vec3, kind: u32, p0: f32, p1: f32, texture: u32, rotation: f32| EffectQuad {
        center: [center.x, center.y, center.z, kind as f32],
        axis_u: [u.x, u.y, u.z, p0],
        axis_v: [v.x, v.y, v.z, p1],
        color: rgb,
        extra: [texture as f32, additive, rotation, 0.0],
    };
    // Plan d'une forme plate : au sol, debout face à la visée, ou à plat devant le héros
    let (pa, pb, lift) = if shape.on_ground {
        (right, forward, up * 0.06 * block)
    } else if shape.upright {
        (right, up, Vec3::ZERO)
    } else {
        (right, forward, Vec3::ZERO)
    };
    let spin = shape.spin.to_radians() * local;
    // Direction autour du haut, à l'angle `a` (en tours)
    let around = |a: f32| {
        let theta = a * std::f32::consts::TAU + spin;
        right * theta.cos() + forward * theta.sin()
    };
    match shape.shape {
        Shape::Ring | Shape::Disc => {
            let radius = shape.radius.at(s) * scale;
            let thickness = (shape.thickness.at(s) * scale).min(radius);
            let inner = if radius > 0.0 { 1.0 - thickness / radius } else { 0.0 };
            let (kind, p0) = if shape.shape == Shape::Ring { (KIND_RING, inner) } else { (KIND_DISC, 0.0) };
            out.push(quad(origin + lift, pa * radius, pb * radius, kind, p0, 0.0, shape.texture, spin));
        }
        Shape::Arc => {
            let radius = shape.radius.at(s) * scale;
            let thickness = (shape.thickness.at(s) * scale).min(radius);
            let inner = 1.0 - thickness / radius.max(1e-4);
            let half = shape.angle.to_radians() * 0.5;
            // Le coup se dessine de droite à gauche ; sans `sweep`, l'arc entier dès le début
            let progress = if shape.sweep { (s * 2.5).min(1.0) } else { 1.0 };
            let center = origin + up * 0.1 * block;
            out.push(quad(center, pa * radius, pb * radius, KIND_ARC, inner, half * (2.0 * progress - 1.0) + 1e-3, NO_TEXTURE, half));
        }
        Shape::Streak => {
            let length = shape.length.at(s) * scale;
            let width = shape.width.at(s) * scale;
            let center = origin + forward * length * 0.5;
            let across = forward.cross((eye - center).normalize_or(up)).normalize_or(right);
            out.push(quad(center, across * width * 0.5, forward * length * 0.5, KIND_BEAM, 0.0, 0.0, NO_TEXTURE, 0.0));
        }
        // Un fût en volume, droit ou évasé (`taper`), parcouru de bandes qui montent
        Shape::Column => {
            let radius = shape.radius.at(s) * scale;
            let height = shape.height.at(s) * scale;
            let at = |a: f32, b: f32| origin + around(a) * radius * (1.0 + (shape.taper - 1.0) * b) + up * height * b;
            surface(out, 30, 6, at, |b| b * 9.0 - local * 7.0, rgb, additive);
        }
        // Une demi-sphère posée sur l'ancre : une bulle, vive sur son contour
        Shape::Dome => {
            let radius = shape.radius.at(s) * scale;
            let at = |a: f32, b: f32| {
                let phi = b * std::f32::consts::FRAC_PI_2;
                origin + around(a) * radius * phi.cos() + up * radius * phi.sin()
            };
            surface(out, 28, 8, at, |b| b * 7.0 - local * 3.0, rgb, additive);
        }
        // Une sphère entière autour de l'ancre
        Shape::Sphere => {
            let radius = shape.radius.at(s) * scale;
            let at = |a: f32, b: f32| {
                let phi = (b - 0.5) * std::f32::consts::PI;
                origin + around(a) * radius * phi.cos() + up * radius * phi.sin()
            };
            surface(out, 28, 14, at, |b| b * 6.0 - local * 4.0, rgb, additive);
        }
        // Des rubans qui montent en hélice autour de l'ancre ; avec `sweep`, ils se déroulent
        Shape::Spiral => {
            let radius = shape.radius.at(s) * scale;
            let height = shape.height.at(s) * scale;
            let width = shape.width.at(s) * scale;
            let reveal = if shape.sweep { (s * 2.0).min(1.0) } else { 1.0 };
            let strands = shape.strands.max(1);
            let steps = (24.0 * shape.turns.max(0.5)).clamp(12.0, 64.0) as usize;
            for k in 0..strands {
                let start = k as f32 / strands as f32;
                let path: Vec<Vec3> = (0..=steps)
                    .map(|i| i as f32 / steps as f32 * reveal)
                    .map(|b| origin + around(start + b * shape.turns) * radius * (1.0 + (shape.taper - 1.0) * b) + up * height * b)
                    .collect();
                // Plus vif vers sa tête
                ribbon(out, &path, eye, up, rgb, additive, |_| width, |i| 0.3 + 0.7 * i as f32 / steps as f32);
            }
        }
        // Un éclair, du ciel jusqu'à l'ancre, ou de l'ancre vers l'avant
        Shape::Lightning => {
            let width = shape.width.at(s) * scale;
            let (from, to) = if shape.from_sky {
                (origin + up * shape.height.at(s) * scale, origin)
            } else {
                (origin, origin + forward * shape.length.at(s) * scale)
            };
            let flash = (local * shape.flicker.max(1.0)) as u32;
            lightning(out, from, to, shape.strands, seed.wrapping_add(flash.wrapping_mul(977)), width, eye, up, rgb, additive);
        }
        Shape::Sprite => {
            let half = shape.size.at(s) * scale * 0.5;
            let (u, v) = billboard(origin, eye, up, half);
            out.push(quad(origin, u, v, KIND_SPRITE, 0.0, 0.0, shape.texture, spin));
        }
        // Un sillage : un ruban le long du chemin récent de l'ancre, qui s'amincit et s'efface
        Shape::Trail => {
            let width = shape.width.at(0.0) * scale;
            let n = path.len().max(2) as f32;
            ribbon(out, path, eye, up, rgb, additive, |k| width * (1.0 - k as f32 / n), |k| 1.0 - k as f32 / n);
        }
    }
}

// ------------------------------------------------------------------------------------------------
// Rendu

pub(crate) struct EffectRenderer {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::PipelineLayout,
    bind_group: wgpu::BindGroup,
    quads: wgpu::Buffer,
    count: u32,
}

fn create_pipeline(device: &wgpu::Device, layout: &wgpu::PipelineLayout, target: post::SceneTarget) -> wgpu::RenderPipeline {
    let shader = crate::shaders::create_shader_module(device, "Effects Shader", include_str!("effects.wgsl"), "effects.wgsl");
    // Couleur prémultipliée : une couche qui luit n'occulte rien (alpha 0), un voile occulte
    let blend = wgpu::BlendState {
        color: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::One,
            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
            operation: wgpu::BlendOperation::Add,
        },
        alpha: wgpu::BlendComponent {
            src_factor: wgpu::BlendFactor::Zero,
            dst_factor: wgpu::BlendFactor::One,
            operation: wgpu::BlendOperation::Add,
        },
    };
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("Effects Pipeline"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_effect"),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: std::mem::size_of::<EffectQuad>() as wgpu::BufferAddress,
                step_mode: wgpu::VertexStepMode::Instance,
                attributes: &wgpu::vertex_attr_array![0 => Float32x4, 1 => Float32x4, 2 => Float32x4, 3 => Float32x4, 4 => Float32x4],
            })],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs_effect"),
            targets: &[Some(wgpu::ColorTargetState { format: target.format, blend: Some(blend), write_mask: wgpu::ColorWrites::COLOR })],
            compilation_options: Default::default(),
        }),
        primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleList, cull_mode: None, ..Default::default() },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth32Float,
            depth_write_enabled: Some(false),
            depth_compare: Some(wgpu::CompareFunction::LessEqual),
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        }),
        multisample: wgpu::MultisampleState { count: target.sample_count, mask: !0, alpha_to_coverage_enabled: false },
        multiview_mask: None,
        cache: crate::shaders::pipeline_cache(),
    })
}

/// Les textures de `assets/effects/textures/`, ramenées à `TEXTURE_SIZE` et rangées en couches.
/// Une texture absente reste une couche blanche.
fn load_textures() -> Vec<u8> {
    let side = TEXTURE_SIZE as usize;
    let mut pixels = vec![255u8; side * side * 4 * TEXTURES.len()];
    let dir = herocraft_common::skills::asset_dir("assets/effects/textures");
    for (layer, name) in TEXTURES.iter().enumerate() {
        let Some(path) = dir.as_ref().map(|d| d.join(name)) else { continue };
        let Some((w, h, rgba)) = read_png(&path) else {
            log::warn!("Texture d'effet illisible : {}", path.display());
            continue;
        };
        let base = layer * side * side * 4;
        pixels[base..base + side * side * 4].copy_from_slice(&resample(w, h, &rgba, side));
    }
    pixels
}

/// Une image ramenée à `side` px de côté, en interpolation bilinéaire (pas d'escalier quand une
/// petite texture est agrandie)
fn resample(w: usize, h: usize, rgba: &[u8], side: usize) -> Vec<u8> {
    if w == side && h == side {
        return rgba.to_vec();
    }
    let mut out = vec![0u8; side * side * 4];
    for y in 0..side {
        let fy = ((y as f32 + 0.5) * h as f32 / side as f32 - 0.5).clamp(0.0, (h - 1) as f32);
        let (y0, ty) = (fy as usize, fy.fract());
        let y1 = (y0 + 1).min(h - 1);
        for x in 0..side {
            let fx = ((x as f32 + 0.5) * w as f32 / side as f32 - 0.5).clamp(0.0, (w - 1) as f32);
            let (x0, tx) = (fx as usize, fx.fract());
            let x1 = (x0 + 1).min(w - 1);
            for c in 0..4 {
                let at = |xx: usize, yy: usize| rgba[(yy * w + xx) * 4 + c] as f32;
                let top = at(x0, y0) + (at(x1, y0) - at(x0, y0)) * tx;
                let bottom = at(x0, y1) + (at(x1, y1) - at(x0, y1)) * tx;
                out[(y * side + x) * 4 + c] = (top + (bottom - top) * ty).round() as u8;
            }
        }
    }
    out
}

/// Niveau de détail suivant : chaque pixel est la moyenne de quatre (couleurs pondérées par leur
/// opacité, pour qu'un bord transparent ne noircisse pas le dessin)
fn half_size(side: usize, layers: usize, pixels: &[u8]) -> Vec<u8> {
    let half = side / 2;
    let mut out = vec![0u8; half * half * 4 * layers];
    for layer in 0..layers {
        let src = &pixels[layer * side * side * 4..];
        let dst = layer * half * half * 4;
        for y in 0..half {
            for x in 0..half {
                let mut sum = [0.0f32; 4];
                for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    let i = ((2 * y + dy) * side + 2 * x + dx) * 4;
                    let a = src[i + 3] as f32;
                    for c in 0..3 {
                        sum[c] += src[i + c] as f32 * a;
                    }
                    sum[3] += a;
                }
                let o = dst + (y * half + x) * 4;
                for c in 0..3 {
                    out[o + c] = if sum[3] > 0.0 { (sum[c] / sum[3]).round() as u8 } else { 255 };
                }
                out[o + 3] = (sum[3] / 4.0).round() as u8;
            }
        }
    }
    out
}

pub(crate) fn read_png(path: &Path) -> Option<(usize, usize, Vec<u8>)> {
    let mut decoder = png::Decoder::new(std::fs::File::open(path).ok()?);
    decoder.set_transformations(png::Transformations::EXPAND);
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).ok()?;
    let (w, h) = (info.width as usize, info.height as usize);
    let rgba = match info.color_type {
        png::ColorType::Rgba => buf[..w * h * 4].to_vec(),
        png::ColorType::Rgb => buf[..w * h * 3].chunks(3).flat_map(|c| [c[0], c[1], c[2], 255]).collect(),
        png::ColorType::GrayscaleAlpha => buf[..w * h * 2].chunks(2).flat_map(|c| [c[0], c[0], c[0], c[1]]).collect(),
        png::ColorType::Grayscale => buf[..w * h].iter().flat_map(|&g| [g, g, g, 255]).collect(),
        png::ColorType::Indexed => return None,
    };
    Some((w, h, rgba))
}

impl EffectRenderer {
    pub(crate) fn new(device: &wgpu::Device, queue: &wgpu::Queue, scene_layout: &wgpu::BindGroupLayout, target: post::SceneTarget) -> Self {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Effects Textures"),
            size: wgpu::Extent3d { width: TEXTURE_SIZE, height: TEXTURE_SIZE, depth_or_array_layers: TEXTURES.len() as u32 },
            mip_level_count: TEXTURE_MIPS,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        // Tous les niveaux de détail : vu de biais ou de loin, un cercle de runes reste net, sans
        // scintiller
        let mut level = load_textures();
        let mut side = TEXTURE_SIZE;
        for mip in 0..TEXTURE_MIPS {
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &texture,
                    mip_level: mip,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &level,
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(side * 4), rows_per_image: Some(side) },
                wgpu::Extent3d { width: side, height: side, depth_or_array_layers: TEXTURES.len() as u32 },
            );
            if mip + 1 < TEXTURE_MIPS {
                level = half_size(side as usize, TEXTURES.len(), &level);
                side /= 2;
            }
        }
        let view = texture
            .create_view(&wgpu::TextureViewDescriptor { dimension: Some(wgpu::TextureViewDimension::D2Array), ..Default::default() });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("Effects Sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            // Les cercles au sol, vus de biais, restent fins sans se brouiller
            anisotropy_clamp: 8,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });
        let texture_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Effects Bind Group Layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2Array,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Effects Bind Group"),
            layout: &texture_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&sampler) },
            ],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Effects Pipeline Layout"),
            bind_group_layouts: &[Some(scene_layout), Some(&texture_layout)],
            immediate_size: 0,
        });
        let quads = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Effects Quads"),
            size: (MAX_QUADS * std::mem::size_of::<EffectQuad>()) as wgpu::BufferAddress,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self { pipeline: create_pipeline(device, &layout, target), layout, bind_group, quads, count: 0 }
    }

    pub(crate) fn set_target(&mut self, device: &wgpu::Device, target: post::SceneTarget) {
        self.pipeline = create_pipeline(device, &self.layout, target);
    }

    pub(crate) fn update(&mut self, queue: &wgpu::Queue, quads: &[EffectQuad]) {
        let quads = &quads[..quads.len().min(MAX_QUADS)];
        self.count = quads.len() as u32;
        if !quads.is_empty() {
            queue.write_buffer(&self.quads, 0, bytemuck::cast_slice(quads));
        }
    }

    /// À appeler dans la passe 3D, après les objets opaques
    pub(crate) fn draw(&self, pass: &mut wgpu::RenderPass<'_>, scene_bind_group: &wgpu::BindGroup) {
        if self.count == 0 {
            return;
        }
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, scene_bind_group, &[]);
        pass.set_bind_group(1, &self.bind_group, &[]);
        pass.set_vertex_buffer(0, self.quads.slice(..));
        pass.draw(0..6, 0..self.count);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use herocraft_common::{CreatureId, PlayerId, ProjectileId};

    #[test]
    fn every_effect_parses() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/effects");
        let (library, errors) = EffectLibrary::load_dir(&dir);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(library.effects.len(), 191);
        let ring = &library.effects["shockRing"];
        assert!(ring.area_unit);
        assert!((ring.natural_seconds() - 1.1).abs() < 1e-4, "{}", ring.natural_seconds());
    }

    #[test]
    fn the_class_vocabulary_names_existing_effects() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/effects");
        let (library, _) = EffectLibrary::load_dir(&dir);
        let text = std::fs::read_to_string(dir.join("palettes/vocabulary.json")).expect("vocabulaire");
        let vocabulary: HashMap<String, Value> = serde_json::from_str(&text).expect("vocabulaire lisible");
        for (class, words) in vocabulary.iter().filter(|(k, _)| !k.starts_with('_')) {
            for (common, own) in words.as_object().expect("une table par classe") {
                assert!(library.effects.contains_key(common), "{class} : {common} n'existe pas");
                assert!(library.effects.contains_key(own.as_str().unwrap_or("")), "{class} : {own} n'existe pas");
            }
        }
        assert_eq!(class_vocabulary("warPriest", "impactSpark").as_deref(), Some("holyImpact"));
        assert_eq!(class_vocabulary("berserker", "impactSpark").as_deref(), Some("rageImpact"));
        assert_eq!(class_vocabulary("elementalist", "impactSpark"), None);
    }

    #[test]
    fn a_running_effect_draws_quads_then_stops() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/effects");
        let (library, _) = EffectLibrary::load_dir(&dir);
        let mut effects = Effects { library, running: Vec::new(), next_seed: 1, lights: Vec::new() };
        let feet = Vec3::new(0.0, 1000.0, 0.0);
        let cue = VisualCue {
            effect: "shockRing".into(),
            anchor: Anchor::Feet,
            caster: None,
            point: feet,
            creature: None,
            aim: Vec3::NEG_Z,
            hold: None,
            area_blocks: 3.0,
            travel: None,
            delay: 0.0,
            projectile: None,
            style: Default::default(),
        };
        effects.start(vec![cue]);
        let no_player = |_: PlayerId| None;
        let no_creature = |_: CreatureId| None;
        let no_projectile = |_: ProjectileId| None;
        let world = AnchorWorld {
            hero: HeroAnchors::standing(feet, 0.0, 1.0),
            hero_forward: Vec3::NEG_Z,
            players: &no_player,
            creatures: &no_creature,
            projectiles: &no_projectile,
            eye: feet + Vec3::new(0.0, 3.0, 6.0),
            block: 1.0,
        };
        let mut out = Vec::new();
        effects.update(0.016, &world, &mut out);
        assert_eq!(out.len(), 1, "l'anneau seul avant les étincelles");
        assert_eq!(out[0].center[3] as u32, KIND_RING);
        // L'anneau luit : il éclaire la scène autour de lui
        let lights = effects.light_uniform(world.eye);
        assert!(lights[0][3] > 0.0 && lights[1][0] > 0.0, "une lumière : {lights:?}");
        assert_eq!(lights[2][3], 0.0, "une seule");
        // L'anneau s'étend vers le rayon de la zone (3 blocs)
        let radius = Vec3::from_slice(&out[0].axis_u[..3]).length();
        assert!(radius < 1.0, "{radius}");
        effects.running[0].started -= std::time::Duration::from_millis(350);
        effects.update(0.016, &world, &mut out);
        assert!(out.len() > 30, "les étincelles partent : {}", out.len());
        effects.running[0].started -= std::time::Duration::from_secs(5);
        effects.update(0.016, &world, &mut out);
        assert!(effects.is_empty());
    }

    #[test]
    fn a_trail_follows_its_projectile_and_ends_with_it() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/effects");
        let (library, _) = EffectLibrary::load_dir(&dir);
        let mut effects = Effects { library, running: Vec::new(), next_seed: 1, lights: Vec::new() };
        let feet = Vec3::new(0.0, 1000.0, 0.0);
        let cue = VisualCue {
            effect: "arrowTrail".into(),
            anchor: Anchor::Projectile,
            caster: None,
            point: feet,
            creature: None,
            aim: Vec3::NEG_Z,
            hold: Some(8.0),
            area_blocks: 1.0,
            travel: None,
            delay: 0.0,
            projectile: Some(ProjectileId(3)),
            style: Default::default(),
        };
        effects.start(vec![cue]);
        let no_player = |_: PlayerId| None;
        let no_creature = |_: CreatureId| None;
        let mut out = Vec::new();
        // La flèche avance de 2 blocs entre deux images : le ruban va de l'ancienne position à la nouvelle
        for (k, z) in [0.0f32, -2.0].into_iter().enumerate() {
            let at = move |id: ProjectileId| (id == ProjectileId(3)).then_some(feet + Vec3::new(0.0, 1.4, z));
            let world = AnchorWorld {
                hero: HeroAnchors::standing(feet, 0.0, 1.0),
                hero_forward: Vec3::NEG_Z,
                players: &no_player,
                creatures: &no_creature,
                projectiles: &at,
                eye: feet + Vec3::new(3.0, 3.0, 0.0),
                block: 1.0,
            };
            effects.running[0].started -= std::time::Duration::from_millis(50 * k as u64);
            effects.update(0.05, &world, &mut out);
        }
        assert_eq!(out.len(), 1, "un ruban");
        assert_eq!(out[0].center[3] as u32, KIND_SURFACE);
        let half = Vec3::from_slice(&out[0].axis_v[..3]).length();
        assert!((half - 1.0).abs() < 0.1, "le ruban couvre les 2 blocs parcourus : {half}");
        // Le projectile s'arrête : le visuel s'achève
        effects.end_projectile(ProjectileId(3));
        effects.running[0].started -= std::time::Duration::from_secs(3);
        let gone = |_: ProjectileId| None;
        let world = AnchorWorld {
            hero: HeroAnchors::standing(feet, 0.0, 1.0),
            hero_forward: Vec3::NEG_Z,
            players: &no_player,
            creatures: &no_creature,
            projectiles: &gone,
            eye: feet,
            block: 1.0,
        };
        effects.update(0.05, &world, &mut out);
        assert!(effects.is_empty());
    }

    #[test]
    fn a_tint_keeps_the_light_and_takes_the_hue() {
        let gold = color("#FFE9A8");
        let red = linear_rgb("#FF3B2F");
        let out = recolor(gold, red);
        let l = |c: [f32; 4]| luminance([c[0], c[1], c[2]]);
        assert!((l(out) - l(gold)).abs() < 0.05 * l(gold), "{out:?}");
        assert!(out[0] > out[1] && out[0] > out[2], "rouge : {out:?}");
        // Les classes de la roue, sauf le Sorcier élémentaire, ont une teinte
        assert!(class_tint("berserker").is_some());
        assert!(class_tint("elementalist").is_none());
    }
}
