//! Villes, villages et ruines posés par le générateur de terrain.
//!
//! Chaque face du cube est découpée en cases de `CELL` × `CELL` blocs, regroupées en régions de
//! `REGION_CELLS` × `REGION_CELLS` cases (2 048 blocs de côté). Chaque région accueille au plus une
//! ville ou un village, dans une case tirée au sort près de son centre : deux établissements voisins
//! sont ainsi à 1 300 à 2 800 blocs l'un de l'autre, 4 à 9 minutes de marche. Les autres cases
//! reçoivent parfois des ruines. La graine du monde décide de tout, une fois pour toutes ; le
//! générateur cherche ensuite dans la case un site qui s'y prête (terre ferme, relief assez plat,
//! biome) et y dessine le plan : rues, maisons, puits, champs, remparts, colonnes effondrées… Un plan ne sort
//! jamais de sa case, ni donc de sa face : il n'y a jamais de structure à cheval sur une arête du cube.
//!
//! Le plan est calculé à la première lecture d'un bloc de la case, puis gardé. Il ne dépend que de la
//! graine : le client, le serveur et chaque joueur en ligne voient exactement le même village.
//!
//! Un plan se lit colonne par colonne : `Settlement::block` donne le bloc qu'il impose en (x, y, z),
//! le sol naturel de la colonne étant connu (`ground`, l'altitude du premier bloc d'air au-dessus
//! du relief). Les bâtiments ont un plancher plat : sous lui, des fondations comblent la pente ; au-
//! dessus, le relief est dégagé. Les rues, les champs et les remparts suivent le terrain.

pub(in crate::structures) use herocraft_common::BlockId;
use herocraft_common::PlanetFace;

use crate::culture::Culture;
use crate::generator::{BiomeType, PlanetWorldGenerator, SEA_LEVEL_BLOCKS};
use crate::temples::Epoch;

/// Côté d'une case de structures, en blocs : le plus grand plan (une ville) y tient
pub const CELL: i32 = 128;
/// Cases par arête de face
pub const CELLS_PER_FACE: i32 = crate::edits::FACE_BLOCKS / CELL;
/// Cases par côté d'une région, qui accueille au plus une ville ou un village (2 048 blocs : à
/// 5,2 blocs par seconde, de 4 à 9 minutes de marche d'un établissement au suivant)
pub(crate) const REGION_CELLS: i32 = 16;
/// Les villes et villages s'installent à au moins tant de cases du bord de leur région : deux
/// établissements de régions voisines restent à `2 × REGION_MARGIN` cases l'un de l'autre au moins
const REGION_MARGIN: i32 = 5;
/// Régions par arête de face (la dernière est rognée si la face n'en contient pas un nombre entier)
pub const REGIONS_PER_FACE: i32 = (CELLS_PER_FACE + REGION_CELLS - 1) / REGION_CELLS;
/// Côté d'une région, en blocs
pub const REGION_BLOCKS: i32 = REGION_CELLS * CELL;
/// Cases essayées par région pour sa ville ou son village (la première peut tomber en mer)
const REGION_CANDIDATES: usize = 4;
/// Chance qu'une case hors des sites de villes et villages reçoive des ruines (environ trois
/// par région)
const RUINS_CHANCE: f64 = 0.014;

mod blocks;
mod buildings;
mod geometry;
mod map;
mod memory_city;
mod planner;
#[cfg(test)]
mod tests;

pub use blocks::block;
pub use buildings::{House, Masonry, Piece, Style, Temple, Use};
pub use geometry::{Rect, Side};
pub use map::{Capital, Settlement, SettlementKind, StructureMap};
pub use memory_city::{MemoryCity, Ring};
pub use planner::{TownSize, preview_town};

pub(crate) use geometry::{hash2, mix, unit};
pub(crate) use map::face_index;

pub(in crate::structures) use blocks::b;
pub(in crate::structures) use buildings::*;
pub(in crate::structures) use geometry::Dice;
pub(in crate::structures) use planner::*;
