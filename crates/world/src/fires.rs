//! Feux : les blocs qui brûlent, et comment les flammes gagnent leurs voisins.
//!
//! Un briquet allume le bloc visé s'il brûle (fiche du bloc, champ `burn`), sinon un petit feu au
//! sol, sur le bloc, qui s'éteint seul s'il ne trouve rien à brûler. Chaque feu dure le temps de
//! combustion de son bloc ; pendant ce temps, il peut gagner chacun des 26 blocs qui l'entourent
//! s'il brûle aussi, plus volontiers vers le haut que vers le bas. Un bloc consumé devient ce que
//! dit sa fiche (l'herbe des cendres, un tronc de l'air) : `Fires::tick` renvoie ces blocs, que
//! la partie solo ou le serveur applique et diffuse comme n'importe quel bloc.
//!
//! L'herbe rase propage peu (chaque feu d'herbe allume en moyenne moins d'un voisin d'herbe) : un
//! feu de prairie s'éteint de lui-même, sauf s'il trouve des herbes hautes, des fleurs ou une
//! forêt. Les feux ne sont pas enregistrés : une partie reprise repart sans flammes.

use std::collections::HashMap;
use std::sync::Arc;

use herocraft_common::{BlockId, FireState, PlanetChunkCoord};
use herocraft_voxel_engine::ChunkData;

use crate::edits::{BlockPos, TerrainEdits};
use crate::generator::PlanetWorldGenerator;

/// Feux en même temps au plus : au-delà, les flammes ne gagnent plus de nouveaux blocs
pub const MAX_FIRES: usize = 3000;
/// Durée d'un feu allumé sur un bloc qui ne brûle pas (pierre, terre…), en secondes
const GROUND_FIRE_SECONDS: f32 = 8.0;
/// Secondes pour qu'un feu prenne toute sa taille
const GROWTH_SECONDS: f32 = 1.2;
/// Part de sa durée pendant laquelle un feu décline, à la fin
const DECLINE_SHARE: f32 = 0.3;
/// Chance par seconde qu'un feu gagne un voisin collé par une face, selon ce qu'est ce voisin
const SPREAD_PLANT: f32 = 0.6;
const SPREAD_LEAVES: f32 = 0.35;
const SPREAD_WOOD: f32 = 0.12;
/// L'herbe rase : peu, pour qu'un feu de prairie s'éteigne de lui-même
const SPREAD_GRASS: f32 = 0.012;
/// Facteur pour un voisin collé par une arête ou un coin (plus loin)
const DIAGONAL_FACTOR: f32 = 0.45;
/// Facteur pour un voisin au-dessus (les flammes montent) et en dessous
const UP_FACTOR: f32 = 1.8;
const DOWN_FACTOR: f32 = 0.4;
/// Les feux sont revus par tranches : chacun regarde ses voisins (et vérifie que son bloc est
/// toujours là) une image sur `SLOTS`, avec le temps passé depuis sa dernière visite
const SLOTS: u32 = 8;
/// Chunks générés gardés pour lire les blocs vite ; au-delà, on repart de zéro
const MAX_CACHED_CHUNKS: usize = 512;

/// Un feu en cours
#[derive(Debug, Clone, Copy, PartialEq)]
struct Fire {
    /// Secondes depuis qu'il a pris
    age: f32,
    /// Secondes qu'il dure en tout
    life: f32,
    /// Feu au sol : il brûle dans l'air au-dessus d'un bloc qui ne brûle pas, et ne change aucun bloc
    ground: bool,
    /// Le bloc qui brûle (pour s'éteindre s'il est cassé ou remplacé entre-temps)
    block: BlockId,
    /// Secondes pas encore passées à regarder les voisins (le feu attend sa tranche)
    pending: f32,
}

impl Fire {
    /// Taille des flammes, de 0 à 1 : elles grandissent, puis déclinent à la fin
    fn level(&self) -> f32 {
        let growth = (self.age / GROWTH_SECONDS).min(1.0);
        let decline = ((self.life - self.age) / (self.life * DECLINE_SHARE).max(0.5)).clamp(0.0, 1.0);
        growth * decline
    }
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

impl Fires {
    pub fn new() -> Self {
        Self { fires: HashMap::new(), seed: 0x9e37_79b9_7f4a_7c15, slot: 0, generated: HashMap::new() }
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

    /// Tirage pseudo-aléatoire de 0 à 1 (xorshift)
    fn random(&mut self) -> f32 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;
        (self.seed >> 40) as f32 / (1u64 << 24) as f32
    }

    /// Met le feu au bloc visé : à lui s'il brûle, sinon au sol juste au-dessus (s'il y a de la
    /// place). Rend vrai si un feu a pris.
    pub fn ignite(&mut self, generator: &PlanetWorldGenerator, edits: &TerrainEdits, target: BlockPos) -> bool {
        let block = self.block(generator, edits, target);
        if block.burn().is_some() {
            return self.start(target, block);
        }
        if block.is_air() || block.is_liquid() {
            return false;
        }
        let above = BlockPos { y: target.y + 1, ..target };
        let over = self.block(generator, edits, above);
        if !above.is_valid() || self.fires.contains_key(&above) {
            return false;
        }
        if over.burn().is_some() {
            return self.start(above, over);
        }
        if !over.is_air() {
            return false;
        }
        self.fires.insert(above, Fire { age: 0.0, life: GROUND_FIRE_SECONDS, ground: true, block: over, pending: 0.0 });
        true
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
                let (pos, fire) = if block.burn().is_some() {
                    (BlockPos { x, y: top, z, ..center }, Fire { age: 0.0, life: 0.0, ground: false, block, pending: 0.0 })
                } else {
                    (
                        BlockPos { x, y: top + 1, z, ..center },
                        Fire { age: 0.0, life: GROUND_FIRE_SECONDS, ground: true, block: BlockId::AIR, pending: 0.0 },
                    )
                };
                if !pos.is_valid() || self.fires.contains_key(&pos) {
                    continue;
                }
                let life = match fire.block.burn() {
                    Some(burn) if !fire.ground => burn.seconds * (0.8 + 0.4 * self.random()),
                    _ => fire.life,
                };
                self.fires.insert(pos, Fire { life, ..fire });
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
    fn start(&mut self, pos: BlockPos, block: BlockId) -> bool {
        if self.fires.contains_key(&pos) || self.fires.len() >= MAX_FIRES {
            return false;
        }
        let Some(burn) = block.burn() else { return false };
        // Un peu de hasard dans la durée : les flammes d'un même champ ne s'éteignent pas ensemble
        let life = burn.seconds * (0.8 + 0.4 * self.random());
        self.fires.insert(pos, Fire { age: 0.0, life, ground: false, block, pending: 0.0 });
        true
    }

    /// Fait brûler les feux pendant `dt` secondes : ils gagnent leurs voisins, et ceux qui ont tout
    /// consumé s'éteignent. Renvoie les blocs consumés et ce qu'ils deviennent.
    pub fn tick(&mut self, dt: f32, generator: &PlanetWorldGenerator, edits: &TerrainEdits) -> Vec<(BlockPos, BlockId)> {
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
                if !fire.ground {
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
        let mut catches = Vec::new();
        for (pos, fire) in visits {
            // Le bloc a été cassé ou remplacé : le feu s'éteint
            if self.block(generator, edits, pos) != fire.block {
                self.fires.remove(&pos);
                continue;
            }
            // Un feu qui décline ne gagne plus rien
            if fire.age > fire.life * (1.0 - DECLINE_SHARE) {
                continue;
            }
            let dt = fire.pending;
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
                        let mut chance = rate * if touching == 1 { 1.0 } else { DIAGONAL_FACTOR };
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
            self.start(pos, block);
        }
        changes
    }

    /// Les feux à dessiner
    pub fn states(&self) -> Vec<FireState> {
        self.fires
            .iter()
            .map(|(pos, fire)| FireState {
                block: (*pos).into(),
                level: (fire.level() * 255.0).round() as u8,
                lift: if fire.ground || !fire.block.is_solid() {
                    0
                } else if fire.block.burn().is_some_and(|b| b.becomes.is_some()) {
                    16
                } else {
                    8
                },
            })
            .collect()
    }
}

/// Tranche d'un feu, tirée de sa position
fn slot_of(pos: BlockPos) -> u32 {
    (pos.x.wrapping_mul(73_856_093) ^ pos.y.wrapping_mul(19_349_663) ^ pos.z.wrapping_mul(83_492_791)) as u32 % SLOTS
}

/// Chance par seconde de gagner ce bloc, s'il brûle
fn spread_rate(block: BlockId) -> Option<f32> {
    let burn = block.burn()?;
    let sheet = herocraft_common::blocks().get(block.kind())?;
    Some(if !block.is_solid() {
        SPREAD_PLANT
    } else if sheet.category == "Arbres" && !block.hides_face(0) {
        SPREAD_LEAVES
    } else if burn.becomes.is_some() {
        SPREAD_GRASS
    } else {
        SPREAD_WOOD
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn level_grows_then_declines() {
        let fire = |age| Fire { age, life: 10.0, ground: true, block: BlockId::AIR, pending: 0.0 };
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
            for (pos, block) in fires.tick(1.0 / 60.0, &generator, &edits) {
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
