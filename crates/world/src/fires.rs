//! Feux : les blocs qui brûlent, et comment les flammes gagnent leurs voisins.
//!
//! Un briquet allume le bloc visé s'il brûle (fiche du bloc, champ `burn`), sinon un petit feu
//! posé dans la case d'air contre la face visée, collé à elle (au sol, contre un mur), qui
//! s'éteint seul s'il ne trouve rien à brûler. Chaque feu dure le temps de combustion de son
//! bloc. Ses flammes sortent des faces du bloc qui donnent sur l'air : du dessus, elles montent ;
//! d'un côté, elles partent de toute la paroi et la lèchent en montant. Une plante ou un feuillage
//! brûle de l'intérieur.
//!
//! Un feu prend d'abord : pendant un temps qui dépend du combustible (l'herbe vite, le bois
//! lentement), il ne gagne rien, puis de plus en plus. Il peut alors gagner chacun des 26 blocs
//! qui l'entourent s'ils brûlent, plus volontiers vers le haut que vers le bas. La sécheresse
//! règle tout : un climat sec (savane, désert) prend vite et propage fort, un climat humide
//! (jungle, marais) peine ; la pluie freine les feux et les éteint plus tôt, l'été attise, l'hiver
//! calme. Un bloc consumé devient ce que dit sa fiche (l'herbe des cendres, un tronc de l'air) :
//! `Fires::tick` renvoie ces blocs, que la partie solo ou le serveur applique et diffuse comme
//! n'importe quel bloc.
//!
//! Les feux sont enregistrés dans `feux.json`, dans la sauvegarde du monde : une partie reprise
//! repart avec ses feux là où ils en étaient.

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use herocraft_common::{BlockAddress, BlockId, FIRE_FACE_DIRS, FIRE_INSIDE, FireState, PlanetChunkCoord};
use herocraft_voxel_engine::ChunkData;
use serde::{Deserialize, Serialize};

use crate::edits::{BlockPos, FACE_BLOCKS, TerrainEdits};
use crate::generator::{PlanetWorldGenerator, SEA_LEVEL_BLOCKS, moisture_at};
use crate::weather::{Season, WeatherModel};

/// Fichier des feux, dans le dossier de sauvegarde du monde
pub const FIRES_FILE: &str = "feux.json";
/// Feux en même temps au plus : au-delà, les flammes ne gagnent plus de nouveaux blocs
pub const MAX_FIRES: usize = 3000;
/// Durée d'un feu posé sur un bloc qui ne brûle pas (pierre, terre…), en secondes
const GROUND_FIRE_SECONDS: f32 = 8.0;
/// Secondes pour qu'un feu prenne toute sa taille
const GROWTH_SECONDS: f32 = 1.2;
/// Part de sa durée pendant laquelle un feu décline, à la fin
const DECLINE_SHARE: f32 = 0.3;
/// Facteur pour un voisin collé par une arête ou un coin (plus loin)
const DIAGONAL_FACTOR: f32 = 0.45;
/// Facteur pour un voisin au-dessus (les flammes montent) et en dessous
const UP_FACTOR: f32 = 1.8;
const DOWN_FACTOR: f32 = 0.4;
/// Sécheresse d'un climat de désert et d'un climat de jungle (facteur de la propagation)
const DRYNESS_DESERT: f32 = 1.8;
const DRYNESS_JUNGLE: f32 = 0.4;
/// Sous une averse, la propagation tombe à cette part, et un feu se consume d'autant plus vite
const RAIN_SPREAD: f32 = 0.1;
const RAIN_BURN: f32 = 1.5;
/// L'été attise, l'hiver calme (aux latitudes tempérées)
const SUMMER_FACTOR: f32 = 1.25;
const WINTER_FACTOR: f32 = 0.7;
/// Côté, en blocs, d'une parcelle où le temps est le même pour tous les feux
const WEATHER_PATCH_BLOCKS: i32 = 32;
/// Les feux sont revus par tranches : chacun regarde ses voisins (et vérifie que son bloc est
/// toujours là) une image sur `SLOTS`, avec le temps passé depuis sa dernière visite
const SLOTS: u32 = 8;
/// Chunks générés gardés pour lire les blocs vite ; au-delà, on repart de zéro
const MAX_CACHED_CHUNKS: usize = 512;

/// Ce qui brûle, et comment
#[derive(Debug, Clone, Copy, PartialEq)]
struct Fuel {
    /// Chance par seconde qu'un feu gagne ce bloc, s'il est collé par une face
    spread: f32,
    /// Secondes pendant lesquelles un feu de ce bloc prend, sans rien gagner (par temps moyen)
    catch_seconds: f32,
    /// Hauteur des flammes, en seizièmes de la plus haute
    size: u8,
    /// Les flammes sortent du bloc lui-même (plante, feuillage), pas de ses faces
    inside: bool,
}

/// Plantes : prennent et propagent vite, flammes moyennes
const PLANT: Fuel = Fuel { spread: 0.6, catch_seconds: 1.0, size: 10, inside: true };
/// Feuillage : propage bien, haut
const LEAVES: Fuel = Fuel { spread: 0.35, catch_seconds: 3.0, size: 16, inside: true };
/// Herbe rase : brûle bas ; un feu de prairie s'éteint de lui-même par temps moyen, court dans
/// un climat sec et meurt vite dans un climat humide
const GRASS: Fuel = Fuel { spread: 0.03, catch_seconds: 2.0, size: 6, inside: false };
/// Bois : prend lentement, brûle longtemps et haut
const WOOD: Fuel = Fuel { spread: 0.12, catch_seconds: 10.0, size: 16, inside: false };
/// Feu posé sur ce qui ne brûle pas
const GROUND: Fuel = Fuel { spread: 0.0, catch_seconds: 2.0, size: 8, inside: false };

/// Le combustible d'un bloc, s'il brûle
fn fuel(block: BlockId) -> Option<Fuel> {
    let burn = block.burn()?;
    let sheet = herocraft_common::blocks().get(block.kind())?;
    Some(if !block.is_solid() {
        PLANT
    } else if sheet.category == "Arbres" && !block.hides_face(0) {
        LEAVES
    } else if burn.becomes.is_some() {
        GRASS
    } else {
        WOOD
    })
}

/// Chance par seconde de gagner ce bloc, s'il brûle
fn spread_rate(block: BlockId) -> Option<f32> {
    fuel(block).map(|f| f.spread)
}

/// Un feu en cours
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
struct Fire {
    /// Secondes depuis qu'il a pris
    age: f32,
    /// Secondes qu'il dure en tout
    life: f32,
    /// Feu posé dans l'air contre un bloc qui ne brûle pas : direction (dans `FIRE_FACE_DIRS`)
    /// de ce bloc. Il ne change aucun bloc.
    #[serde(default)]
    ground: Option<u8>,
    /// Le bloc qui brûle (pour s'éteindre s'il est cassé ou remplacé entre-temps)
    block: BlockId,
    /// Faces qui portent des flammes (`FireState::faces`)
    #[serde(default)]
    faces: u8,
    /// Sécheresse du climat où il brûle (1 : moyen)
    #[serde(default = "one")]
    dry: f32,
    /// Secondes pas encore passées à regarder les voisins (le feu attend sa tranche)
    #[serde(skip)]
    pending: f32,
}

fn one() -> f32 {
    1.0
}

impl Fire {
    /// Taille des flammes, de 0 à 1 : elles grandissent, puis déclinent à la fin
    fn level(&self) -> f32 {
        let growth = (self.age / GROWTH_SECONDS).min(1.0);
        let decline = ((self.life - self.age) / (self.life * DECLINE_SHARE).max(0.5)).clamp(0.0, 1.0);
        growth * decline
    }

    fn fuel(&self) -> Fuel {
        if self.ground.is_some() { GROUND } else { fuel(self.block).unwrap_or(GROUND) }
    }

    /// Part de sa force de propagation : nulle tant qu'il prend, puis elle monte en autant de
    /// temps, et retombe quand il décline
    fn spreading(&self) -> f32 {
        if self.age > self.life * (1.0 - DECLINE_SHARE) {
            return 0.0;
        }
        let catch = self.fuel().catch_seconds / self.dry.max(0.1);
        ((self.age - catch) / catch).clamp(0.0, 1.0)
    }
}

/// Un feu tel qu'enregistré
#[derive(Serialize, Deserialize)]
struct SavedFire {
    at: BlockAddress,
    #[serde(flatten)]
    fire: Fire,
}

#[derive(Serialize, Deserialize, Default)]
struct FiresSave {
    fires: Vec<SavedFire>,
}

/// Les feux en cours
pub struct Fires {
    fires: HashMap<BlockPos, Fire>,
    seed: u64,
    /// Tranche des feux revus à cette image
    slot: u32,
    /// Chunks tels que générés, pour ceux que le joueur n'a pas modifiés : lire un bloc dans le
    /// générateur coûte une colonne entière, et un feu lit ses 26 voisins
    generated: HashMap<PlanetChunkCoord, Arc<ChunkData>>,
    save_path: Option<PathBuf>,
}

impl std::fmt::Debug for Fires {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Fires").field("fires", &self.fires.len()).field("generated", &self.generated.len()).finish()
    }
}

impl Default for Fires {
    fn default() -> Self {
        Self::new()
    }
}

/// Le bloc voisin dans la direction `d` de `FIRE_FACE_DIRS`
fn step(pos: BlockPos, d: usize) -> BlockPos {
    let (dx, dy, dz) = FIRE_FACE_DIRS[d];
    BlockPos { x: pos.x + dx, y: pos.y + dy, z: pos.z + dz, ..pos }
}

/// La direction opposée
fn opposite(d: usize) -> usize {
    d ^ 1
}

impl Fires {
    pub fn new() -> Self {
        Self { fires: HashMap::new(), seed: 0x9e37_79b9_7f4a_7c15, slot: 0, generated: HashMap::new(), save_path: None }
    }

    /// Feux enregistrés dans le dossier de sauvegarde `dir`, repris s'il y en a
    pub fn with_save_dir(dir: impl AsRef<Path>) -> Self {
        let path = dir.as_ref().join(FIRES_FILE);
        let mut fires = Self::new();
        match std::fs::read_to_string(&path) {
            Ok(text) => match serde_json::from_str::<FiresSave>(&text) {
                Ok(save) => {
                    fires.fires = save.fires.into_iter().map(|f| (BlockPos::from(f.at), f.fire)).collect();
                    fires.save_path = Some(path);
                }
                // Fichier illisible : on ne l'écrase pas
                Err(e) => log::warn!("Feux de {} illisibles ({e}) : ils ne seront pas enregistrés.", path.display()),
            },
            Err(_) => fires.save_path = Some(path),
        }
        fires
    }

    pub fn save(&self) -> io::Result<()> {
        let Some(path) = &self.save_path else { return Ok(()) };
        if self.fires.is_empty() && !path.exists() {
            return Ok(());
        }
        let mut fires: Vec<SavedFire> = self.fires.iter().map(|(&pos, &fire)| SavedFire { at: pos.into(), fire }).collect();
        fires.sort_by_key(|f| (f.at.face as u8, f.at.x, f.at.z, f.at.y));
        let text = serde_json::to_string(&FiresSave { fires }).map_err(io::Error::other)?;
        herocraft_common::fs_util::atomic_write(path, text)
    }

    pub fn len(&self) -> usize {
        self.fires.len()
    }

    pub fn is_empty(&self) -> bool {
        self.fires.is_empty()
    }

    /// Le bloc à `pos` : celui du joueur si son chunk est modifié, sinon celui du chunk généré
    /// (gardé)
    fn block(&mut self, generator: &PlanetWorldGenerator, edits: &TerrainEdits, pos: BlockPos) -> BlockId {
        if !pos.is_valid() {
            return BlockId::AIR;
        }
        let coord = pos.chunk_coord();
        let (x, y, z) = pos.local();
        if let Some(chunk) = edits.chunk(&coord) {
            return chunk.get_voxel(x, y, z);
        }
        if self.generated.len() >= MAX_CACHED_CHUNKS && !self.generated.contains_key(&coord) {
            self.generated.clear();
        }
        self.generated.entry(coord).or_insert_with(|| Arc::new(generator.generate_chunk(&coord))).get_voxel(x, y, z)
    }

    /// Rien au-dessus du bloc, sur `OPEN_SKY_BLOCKS` blocs : la pluie l'atteint
    fn open_sky(&mut self, generator: &PlanetWorldGenerator, edits: &TerrainEdits, pos: BlockPos) -> bool {
        (1..=OPEN_SKY_BLOCKS).all(|dy| {
            let above = self.block(generator, edits, BlockPos { y: pos.y + dy, ..pos });
            above.is_air() || above.is_plant()
        })
    }

    /// La foudre tombe sur la colonne (`face`, `x`, `z`) : le plus haut bloc qu'elle frappe prend
    /// feu s'il brûle (un arbre, de l'herbe), sinon un petit feu y brûle un instant. Rend le bloc
    /// frappé.
    pub fn lightning_strike(
        &mut self,
        generator: &PlanetWorldGenerator,
        edits: &TerrainEdits,
        face: herocraft_common::PlanetFace,
        x: i32,
        z: i32,
    ) -> Option<BlockPos> {
        let top = crate::edits::TerrainQuery::new(generator, edits).support_top(face, x, z, crate::edits::WORLD_HEIGHT - 1);
        let hit = BlockPos { face, x, y: top - 1, z };
        if !hit.is_valid() {
            return None;
        }
        // Une plante au-dessus du sol (herbe haute, fleur) brûle d'abord
        let over = BlockPos { y: top, ..hit };
        let target = if self.block(generator, edits, over).burn().is_some() { over } else { hit };
        self.ignite(generator, edits, target, Some(BlockPos { y: target.y + 1, ..target }));
        Some(target)
    }

    /// Tirage pseudo-aléatoire de 0 à 1 (xorshift)
    fn random(&mut self) -> f32 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;
        (self.seed >> 40) as f32 / (1u64 << 24) as f32
    }

    /// Met le feu au bloc visé : à lui s'il brûle ; sinon dans `before`, la case d'air contre la
    /// face visée (ou au-dessus du bloc), collé à cette face. Rend vrai si un feu a pris.
    pub fn ignite(&mut self, generator: &PlanetWorldGenerator, edits: &TerrainEdits, target: BlockPos, before: Option<BlockPos>) -> bool {
        let block = self.block(generator, edits, target);
        if block.burn().is_some() {
            return self.start(generator, edits, target, block);
        }
        if block.is_air() || block.is_liquid() {
            return false;
        }
        let cell = before.filter(|b| b.face == target.face).unwrap_or(BlockPos { y: target.y + 1, ..target });
        let Some(support) = (0..6).find(|&d| step(cell, d) == target) else { return false };
        let over = self.block(generator, edits, cell);
        if !cell.is_valid() || self.fires.contains_key(&cell) {
            return false;
        }
        if over.burn().is_some() {
            return self.start(generator, edits, cell, over);
        }
        if !over.is_air() {
            return false;
        }
        let dry = self.dryness(generator, cell);
        let fire = Fire { age: 0.0, life: GROUND_FIRE_SECONDS, ground: Some(support as u8), block: over, faces: 0, dry, pending: 0.0 };
        self.fires.insert(cell, fire);
        true
    }

    /// Sécheresse du climat en `pos` : celle de l'humidité qui choisit les biomes
    fn dryness(&self, generator: &PlanetWorldGenerator, pos: BlockPos) -> f32 {
        let moisture = moisture_at(generator.planet.seed, direction(pos)) as f32;
        DRYNESS_DESERT + (DRYNESS_JUNGLE - DRYNESS_DESERT) * moisture
    }

    /// Faces d'un bloc combustible qui portent des flammes : celles qui donnent sur ce qui n'est
    /// pas plein (sauf le dessous), ou tout le bloc pour une plante ou un feuillage
    fn flaming_faces(&mut self, generator: &PlanetWorldGenerator, edits: &TerrainEdits, pos: BlockPos, block: BlockId) -> u8 {
        if fuel(block).is_some_and(|f| f.inside) {
            return FIRE_INSIDE;
        }
        let mut faces = 0;
        for d in [0, 1, 2, 4, 5] {
            if !self.block(generator, edits, step(pos, d)).is_solid() {
                faces |= 1 << d;
            }
        }
        faces
    }

    /// Essais (`/debug feu`) : met le feu à la surface de chaque colonne à moins de `radius` blocs
    /// de `center`, sur sa face, sans la limite `MAX_FIRES`. Le bloc le plus haut de la colonne
    /// brûle s'il le peut, sinon un feu au sol prend juste au-dessus. Rend le nombre de feux.
    pub fn ignite_area(&mut self, generator: &PlanetWorldGenerator, edits: &TerrainEdits, center: BlockPos, radius: i32) -> usize {
        let mut lit = 0;
        for dz in -radius..=radius {
            for dx in -radius..=radius {
                if dx * dx + dz * dz > radius * radius {
                    continue;
                }
                let (x, z) = (center.x + dx, center.z + dz);
                if !(BlockPos { x, z, ..center }).is_valid() {
                    continue;
                }
                // On descend depuis le haut des arbres jusqu'au premier bloc
                let ground = generator.sample_block_column(center.face, x, z).elevation.floor() as i32;
                let mut block_at = |y: i32| self.block(generator, edits, BlockPos { x, y, z, ..center });
                let Some((top, block)) = (ground - 4..ground + 24).rev().map(|y| (y, block_at(y))).find(|(_, b)| !b.is_air()) else {
                    continue;
                };
                if block.is_liquid() {
                    continue;
                }
                let top = BlockPos { x, y: top, z, ..center };
                let (pos, fire) = if let Some(burn) = block.burn() {
                    let faces = self.flaming_faces(generator, edits, top, block);
                    let life = burn.seconds * (0.8 + 0.4 * self.random());
                    (top, Fire { age: 0.0, life, ground: None, block, faces, dry: 1.0, pending: 0.0 })
                } else {
                    let ground = Fire {
                        age: 0.0,
                        life: GROUND_FIRE_SECONDS,
                        ground: Some(3),
                        block: BlockId::AIR,
                        faces: 0,
                        dry: 1.0,
                        pending: 0.0,
                    };
                    (BlockPos { y: top.y + 1, ..top }, ground)
                };
                if !pos.is_valid() || self.fires.contains_key(&pos) {
                    continue;
                }
                let dry = self.dryness(generator, pos);
                self.fires.insert(pos, Fire { dry, ..fire });
                lit += 1;
            }
        }
        lit
    }

    /// Éteint tous les feux d'un coup
    pub fn clear(&mut self) {
        self.fires.clear();
        self.generated.clear();
    }

    /// Un combustible prend feu
    fn start(&mut self, generator: &PlanetWorldGenerator, edits: &TerrainEdits, pos: BlockPos, block: BlockId) -> bool {
        if self.fires.contains_key(&pos) || self.fires.len() >= MAX_FIRES {
            return false;
        }
        let Some(burn) = block.burn() else { return false };
        // Un peu de hasard dans la durée : les flammes d'un même champ ne s'éteignent pas ensemble
        let life = burn.seconds * (0.8 + 0.4 * self.random());
        let faces = self.flaming_faces(generator, edits, pos, block);
        let dry = self.dryness(generator, pos);
        self.fires.insert(pos, Fire { age: 0.0, life, ground: None, block, faces, dry, pending: 0.0 });
        true
    }

    /// Fait brûler les feux pendant `dt` secondes, sous le temps qu'il fait (`weather` : modèle et
    /// temps du ciel ; sans lui, un temps moyen) : ils gagnent leurs voisins, et ceux qui ont tout
    /// consumé s'éteignent. Renvoie les blocs consumés et ce qu'ils deviennent.
    pub fn tick(
        &mut self,
        dt: f32,
        generator: &PlanetWorldGenerator,
        edits: &TerrainEdits,
        weather: Option<(&WeatherModel, f64)>,
    ) -> Vec<(BlockPos, BlockId)> {
        if self.fires.is_empty() {
            self.generated.clear();
            return Vec::new();
        }
        if dt <= 0.0 {
            return Vec::new();
        }
        self.slot = (self.slot + 1) % SLOTS;
        let slot = self.slot;
        let mut changes = Vec::new();
        let mut out = Vec::new();
        // Tous les feux vieillissent ; seuls ceux de la tranche regardent leur bloc et leurs voisins
        let mut visits = Vec::new();
        for (pos, fire) in &mut self.fires {
            fire.age += dt;
            fire.pending += dt;
            if fire.age >= fire.life {
                out.push(*pos);
                if fire.ground.is_none() {
                    changes.push((*pos, fire.block.burnt()));
                }
            } else if slot_of(*pos) == slot {
                visits.push((*pos, *fire));
                fire.pending = 0.0;
            }
        }
        for pos in &out {
            self.fires.remove(pos);
        }
        // Le temps qu'il fait, par parcelle : la pluie freine et consume, la saison attise ou calme
        let mut patches: HashMap<(u8, i32, i32, i32), WeatherFactors> = HashMap::new();
        let mut catches = Vec::new();
        for (pos, fire) in visits {
            // Le bloc a été cassé ou remplacé (ou celui qui portait un feu posé) : le feu s'éteint
            let gone = match fire.ground {
                Some(d) => {
                    let support = self.block(generator, edits, step(pos, d as usize));
                    !self.block(generator, edits, pos).is_air() || !support.is_solid()
                }
                None => self.block(generator, edits, pos) != fire.block,
            };
            if gone {
                self.fires.remove(&pos);
                continue;
            }
            let (spread_factor, burn_factor, rain) = match weather {
                Some((model, time)) => {
                    let s = WEATHER_PATCH_BLOCKS;
                    let key = (pos.face as u8, pos.x.div_euclid(s), pos.z.div_euclid(s), pos.y.div_euclid(s));
                    *patches.entry(key).or_insert_with(|| weather_factors(model, time, pos))
                }
                None => (1.0, 1.0, 0.0),
            };
            let dt = fire.pending;
            // Une bonne averse éteint les feux à ciel ouvert ; sous un toit, ils brûlent encore
            if rain > RAIN_DOUSE_MIN && self.random() < rain * RAIN_DOUSE * dt && self.open_sky(generator, edits, pos) {
                self.fires.remove(&pos);
                continue;
            }
            if let Some(f) = self.fires.get_mut(&pos) {
                // Sous la pluie, le feu se consume plus vite
                f.age += dt * (burn_factor - 1.0);
            }
            // Les faces en flammes changent quand un voisin brûle ou tombe
            if fire.ground.is_none() {
                let faces = self.flaming_faces(generator, edits, pos, fire.block);
                if let Some(f) = self.fires.get_mut(&pos) {
                    f.faces = faces;
                }
            }
            let strength = fire.spreading() * fire.dry * spread_factor;
            if strength <= 0.0 {
                continue;
            }
            for dy in -1..=1 {
                for dz in -1..=1 {
                    for dx in -1..=1 {
                        if dx == 0 && dy == 0 && dz == 0 {
                            continue;
                        }
                        let next = BlockPos { x: pos.x + dx, y: pos.y + dy, z: pos.z + dz, ..pos };
                        if !next.is_valid() || self.fires.contains_key(&next) {
                            continue;
                        }
                        let block = self.block(generator, edits, next);
                        let Some(rate) = spread_rate(block) else { continue };
                        let touching = dx.abs() + dy.abs() + dz.abs();
                        let mut chance = rate * strength * if touching == 1 { 1.0 } else { DIAGONAL_FACTOR };
                        chance *= match dy {
                            1 => UP_FACTOR,
                            -1 => DOWN_FACTOR,
                            _ => 1.0,
                        };
                        if self.random() < chance * dt {
                            catches.push((next, block));
                        }
                    }
                }
            }
        }
        for (pos, block) in catches {
            self.start(generator, edits, pos, block);
        }
        changes
    }

    /// Les feux à dessiner
    pub fn states(&self) -> Vec<FireState> {
        self.fires
            .iter()
            .map(|(&pos, fire)| {
                let level = (fire.level() * 255.0).round() as u8;
                match fire.ground {
                    // Feu posé : les flammes sortent de la face du bloc qui le porte
                    Some(d) => {
                        FireState { block: step(pos, d as usize).into(), level, faces: 1 << opposite(d as usize), size: GROUND.size }
                    }
                    None => FireState { block: pos.into(), level, faces: fire.faces, size: fire.fuel().size },
                }
            })
            .collect()
    }
}

/// Direction du centre de la planète vers la colonne de `pos`
fn direction(pos: BlockPos) -> glam::DVec3 {
    let span = 2.0 / FACE_BLOCKS as f64;
    pos.face.uv_to_sphere_direction(-1.0 + (pos.x as f64 + 0.5) * span, -1.0 + (pos.z as f64 + 0.5) * span)
}

/// Ce que le temps qu'il fait en `pos` change aux feux : facteur de la propagation, et de la vitesse
/// à laquelle ils se consument
/// Effet du temps sur un feu : propagation, combustion, pluie qui le frappe
type WeatherFactors = (f32, f32, f32);

fn weather_factors(model: &WeatherModel, time: f64, pos: BlockPos) -> WeatherFactors {
    let w = model.sample(direction(pos), pos.y as f64 - SEA_LEVEL_BLOCKS, time);
    let season = match w.season {
        Season::Summer => 1.0 + (SUMMER_FACTOR - 1.0) * w.season_strength,
        Season::Winter => 1.0 + (WINTER_FACTOR - 1.0) * w.season_strength,
        _ => 1.0,
    };
    let wet = if w.snow { w.precipitation * 0.5 } else { w.precipitation };
    let spread = season * (1.0 + (RAIN_SPREAD - 1.0) * wet.clamp(0.0, 1.0));
    let burn = 1.0 + (RAIN_BURN - 1.0) * wet.clamp(0.0, 1.0);
    (spread, burn, if w.snow { 0.0 } else { w.precipitation })
}

/// Pluie (force de 0 à 1) à partir de laquelle elle éteint les feux à ciel ouvert
const RAIN_DOUSE_MIN: f32 = 0.3;
/// Chance par seconde, à pleine averse, qu'un feu à ciel ouvert s'éteigne
const RAIN_DOUSE: f32 = 0.12;
/// Hauteur libre au-dessus d'un feu pour que la pluie l'atteigne, en blocs
const OPEN_SKY_BLOCKS: i32 = 12;

/// Tranche d'un feu, tirée de sa position
fn slot_of(pos: BlockPos) -> u32 {
    (pos.x.wrapping_mul(73_856_093) ^ pos.y.wrapping_mul(19_349_663) ^ pos.z.wrapping_mul(83_492_791)) as u32 % SLOTS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn level_grows_then_declines() {
        let fire = |age| Fire { age, life: 10.0, ground: Some(3), block: BlockId::AIR, faces: 0, dry: 1.0, pending: 0.0 };
        assert_eq!(fire(0.0).level(), 0.0);
        assert!((fire(5.0).level() - 1.0).abs() < 1e-6);
        assert!(fire(9.0).level() < 0.5);
        assert_eq!(fire(10.0).level(), 0.0);
    }

    #[test]
    fn grass_spreads_less_than_plants_and_leaves() {
        let blocks = herocraft_common::blocks();
        let rate = |id: &str| spread_rate(blocks.find(id).unwrap()).unwrap();
        assert!(rate("grass") < rate("tallGrass1"));
        assert!(rate("grass") < rate("greenLeaf"));
        assert!(rate("oakTrunk") < rate("greenLeaf"));
        assert!(spread_rate(blocks.find("stone").unwrap()).is_none());
    }

    /// Un feu prend avant de gagner ses voisins : plus longtemps pour le bois que pour l'herbe,
    /// et moins longtemps par temps sec
    #[test]
    fn fire_catches_before_spreading() {
        let blocks = herocraft_common::blocks();
        let fire = |id: &str, age: f32, dry: f32| Fire {
            age,
            life: 100.0,
            ground: None,
            block: blocks.find(id).unwrap(),
            faces: 0,
            dry,
            pending: 0.0,
        };
        assert_eq!(fire("grass", 1.0, 1.0).spreading(), 0.0);
        assert!(fire("grass", 3.0, 1.0).spreading() > 0.0);
        assert_eq!(fire("oakTrunk", 3.0, 1.0).spreading(), 0.0);
        assert_eq!(fire("grass", 4.0, 1.0).spreading(), 1.0);
        // Savane sèche : l'herbe prend deux fois plus vite
        assert!(fire("grass", 1.5, 1.8).spreading() > 0.0);
        // Un feu qui décline ne gagne plus rien
        assert_eq!(fire("grass", 90.0, 1.0).spreading(), 0.0);
    }

    fn generator() -> PlanetWorldGenerator {
        PlanetWorldGenerator::new(crate::cubed_sphere::PlanetDescriptor { seed: 2026, ..Default::default() })
    }

    /// Un briquet sur la paroi d'un bloc qui ne brûle pas : le feu se pose dans l'air contre elle,
    /// et ses flammes sortent de cette face
    #[test]
    fn ground_fire_clings_to_the_struck_face() {
        use herocraft_common::PlanetFace;
        let generator = generator();
        let edits = TerrainEdits::new(None);
        let stone = herocraft_common::blocks().find("stone").unwrap();
        let wall = BlockPos::new(PlanetFace::PosZ, 1000, 300, 1000);
        edits.set_block(&generator, wall, stone);
        let before = BlockPos { x: wall.x + 1, ..wall };
        edits.set_block(&generator, before, BlockId::AIR);
        let mut fires = Fires::new();
        assert!(fires.ignite(&generator, &edits, wall, Some(before)));
        let states = fires.states();
        assert_eq!(states.len(), 1);
        assert_eq!(BlockPos::from(states[0].block), wall);
        assert_eq!(states[0].faces, 1 << 0);
        // Le mur cassé, le feu tombe
        edits.set_block(&generator, wall, BlockId::AIR);
        for _ in 0..SLOTS * 2 {
            fires.tick(0.01, &generator, &edits, None);
        }
        assert!(fires.is_empty());
    }

    #[test]
    fn fires_survive_a_save() {
        let dir = std::env::temp_dir().join(format!("herocraft_feux_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let generator = generator();
        let edits = TerrainEdits::new(None);
        let mut fires = Fires::with_save_dir(&dir);
        let plank = herocraft_common::blocks().find("plank").unwrap();
        let pos = BlockPos::new(herocraft_common::PlanetFace::PosZ, 1200, 300, 1200);
        edits.set_block(&generator, pos, plank);
        assert!(fires.ignite(&generator, &edits, pos, None));
        fires.tick(1.0, &generator, &edits, None);
        fires.save().unwrap();
        let again = Fires::with_save_dir(&dir);
        assert_eq!(again.len(), 1);
        assert_eq!(again.states()[0].faces, fires.states()[0].faces);
        assert!((again.fires[&pos].age - 1.0).abs() < 1e-4);
        std::fs::remove_dir_all(&dir).ok();
    }

    /// La foudre met le feu au plus haut bloc de la colonne ; la pluie éteint un feu à ciel ouvert,
    /// pas celui qui brûle sous un toit
    #[test]
    fn lightning_lights_fires_and_rain_puts_out_those_in_the_open() {
        use herocraft_common::PlanetFace;
        let generator = generator();
        let edits = TerrainEdits::new(None);
        let plank = herocraft_common::blocks().find("plank").unwrap();
        let stone = herocraft_common::blocks().find("stone").unwrap();
        // Une planche tout en haut du monde : c'est elle que frappe la foudre
        let top = BlockPos::new(PlanetFace::PosZ, 900, crate::edits::WORLD_HEIGHT - 20, 900);
        edits.set_block(&generator, top, plank);
        let mut fires = Fires::new();
        assert_eq!(fires.lightning_strike(&generator, &edits, top.face, top.x, top.z), Some(top));
        assert!(fires.fires.contains_key(&top));

        // Sous l'averse, la planche à découvert s'éteint bien avant d'être consumée ; sous un toit de
        // pierre, la pluie ne l'atteint pas
        let life = fires.fires[&top].life;
        let sheltered = BlockPos { x: top.x + 40, ..top };
        edits.set_block(&generator, BlockPos { y: sheltered.y + 3, ..sheltered }, stone);
        assert!(fires.open_sky(&generator, &edits, top));
        assert!(!fires.open_sky(&generator, &edits, sheltered));
        let mut model = WeatherModel::new(3);
        model.forced = Some(crate::WeatherKind::Storm);
        let mut elapsed = 0.0;
        while fires.fires.contains_key(&top) && elapsed < life {
            fires.tick(0.05, &generator, &edits, Some((&model, 1000.0)));
            elapsed += 0.05;
        }
        assert!(elapsed < life * 0.5, "la pluie n'éteint pas le feu à découvert ({elapsed} s sur {life} s)");
    }

    #[test]
    fn burnt_grass_becomes_ash_and_leaves_vanish() {
        let blocks = herocraft_common::blocks();
        assert_eq!(blocks.find("grass").unwrap().burnt(), blocks.find("ash").unwrap());
        assert!(blocks.find("greenLeaf").unwrap().burnt().is_air());
    }

    /// Coût d'un grand feu (`/debug feu 60`) : allumage, puis un pas de simulation par image.
    /// `cargo test --release -p herocraft_world fires::tests::big_fire_cost -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn big_fire_cost() {
        use crate::cubed_sphere::PlanetDescriptor;
        use crate::edits::FACE_BLOCKS;
        use herocraft_common::PlanetFace;
        let generator = PlanetWorldGenerator::new(PlanetDescriptor { seed: 2026, ..Default::default() });
        let edits = TerrainEdits::new(None);
        // Une colonne de terre ferme près du milieu d'une face
        let center = (0..200)
            .map(|k| BlockPos::new(PlanetFace::PosZ, FACE_BLOCKS / 2 + k * 37, 0, FACE_BLOCKS / 2 + k * 11))
            .find_map(|p| {
                let column = generator.sample_block_column(p.face, p.x, p.z);
                let y = column.elevation.floor() as i32;
                let top = generator.column_block(&column, p.face, p.x, y, p.z);
                (top.burn().is_some()).then_some(BlockPos { y, ..p })
            })
            .expect("terre ferme");
        let mut fires = Fires::new();
        let start = std::time::Instant::now();
        let lit = fires.ignite_area(&generator, &edits, center, 60);
        println!("allumage : {lit} feux en {:.0} ms", start.elapsed().as_secs_f64() * 1000.0);
        let start = std::time::Instant::now();
        let mut changes = 0;
        for _ in 0..60 {
            for (pos, block) in fires.tick(1.0 / 60.0, &generator, &edits, None) {
                edits.set_block(&generator, pos, block);
                changes += 1;
            }
        }
        println!(
            "un pas de simulation : {:.2} ms ({} feux, {changes} blocs changés)",
            start.elapsed().as_secs_f64() * 1000.0 / 60.0,
            fires.len()
        );
        let start = std::time::Instant::now();
        let states = fires.states();
        println!("états à dessiner : {:.2} ms", start.elapsed().as_secs_f64() * 1000.0);
        assert!(lit > 5000 && !states.is_empty());
    }
}
