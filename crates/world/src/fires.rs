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

use herocraft_common::{BlockId, FireState};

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
#[derive(Debug)]
pub struct Fires {
    fires: HashMap<BlockPos, Fire>,
    seed: u64,
}

impl Default for Fires {
    fn default() -> Self {
        Self::new()
    }
}

impl Fires {
    pub fn new() -> Self {
        Self { fires: HashMap::new(), seed: 0x9e37_79b9_7f4a_7c15 }
    }

    pub fn len(&self) -> usize {
        self.fires.len()
    }

    pub fn is_empty(&self) -> bool {
        self.fires.is_empty()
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
        let block = edits.block(generator, target);
        if block.burn().is_some() {
            return self.start(target, block);
        }
        if block.is_air() || block.is_liquid() {
            return false;
        }
        let above = BlockPos { y: target.y + 1, ..target };
        let over = edits.block(generator, above);
        if !above.is_valid() || self.fires.contains_key(&above) {
            return false;
        }
        if over.burn().is_some() {
            return self.start(above, over);
        }
        if !over.is_air() {
            return false;
        }
        self.fires.insert(above, Fire { age: 0.0, life: GROUND_FIRE_SECONDS, ground: true, block: over });
        true
    }

    /// Un combustible prend feu
    fn start(&mut self, pos: BlockPos, block: BlockId) -> bool {
        if self.fires.contains_key(&pos) || self.fires.len() >= MAX_FIRES {
            return false;
        }
        let Some(burn) = block.burn() else { return false };
        // Un peu de hasard dans la durée : les flammes d'un même champ ne s'éteignent pas ensemble
        let life = burn.seconds * (0.8 + 0.4 * self.random());
        self.fires.insert(pos, Fire { age: 0.0, life, ground: false, block });
        true
    }

    /// Fait brûler les feux pendant `dt` secondes : ils gagnent leurs voisins, et ceux qui ont tout
    /// consumé s'éteignent. Renvoie les blocs consumés et ce qu'ils deviennent.
    pub fn tick(&mut self, dt: f32, generator: &PlanetWorldGenerator, edits: &TerrainEdits) -> Vec<(BlockPos, BlockId)> {
        if self.fires.is_empty() || dt <= 0.0 {
            return Vec::new();
        }
        let mut changes = Vec::new();
        let mut out = Vec::new();
        let mut catches = Vec::new();
        let positions: Vec<BlockPos> = self.fires.keys().copied().collect();
        for pos in positions {
            let Some(mut fire) = self.fires.get(&pos).copied() else { continue };
            // Le bloc a été cassé ou remplacé : le feu s'éteint
            if edits.block(generator, pos) != fire.block {
                out.push(pos);
                continue;
            }
            fire.age += dt;
            if fire.age >= fire.life {
                out.push(pos);
                if !fire.ground {
                    changes.push((pos, fire.block.burnt()));
                }
                continue;
            }
            self.fires.insert(pos, fire);
            // Un feu qui décline ne gagne plus rien
            if fire.age > fire.life * (1.0 - DECLINE_SHARE) {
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
                        let block = edits.block(generator, next);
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
        for pos in out {
            self.fires.remove(&pos);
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
        let fire = |age| Fire { age, life: 10.0, ground: true, block: BlockId::AIR };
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
}
