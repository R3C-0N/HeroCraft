//! Collisions du joueur avec les blocs : le sol sous les pieds, les murs et les plafonds sont lus
//! bloc par bloc dans le terrain (générateur + modifications), là où le maillage voxel les dessine.

use std::cell::RefCell;
use std::sync::Arc;

use glam::{DVec3, Vec3};
use herocraft_common::{BlockId, PlanetFace};
use herocraft_world::{BlockGeometry, BlockPos, PlanetWorldGenerator, TerrainEdits, TerrainQuery, WORLD_HEIGHT};

/// Au-delà, le cache de colonnes est vidé (le joueur ne touche qu'une poignée de colonnes par image)
const MAX_CACHED_COLUMNS: usize = 8192;

pub(crate) struct VoxelCollider {
    edits: Arc<TerrainEdits>,
    geometry: BlockGeometry,
    /// Colonnes du générateur déjà échantillonnées : le bruit coûte cher, le joueur reste sur place
    columns: RefCell<herocraft_world::edits::QueryCache>,
}

impl VoxelCollider {
    pub(crate) fn new(edits: Arc<TerrainEdits>, base_radius: f32) -> Self {
        Self { edits, geometry: BlockGeometry::new(base_radius as f64), columns: RefCell::new(Default::default()) }
    }

    /// Hauteur d'un bloc en unités du monde
    pub(crate) fn block_height(&self) -> f32 {
        self.geometry.block_height as f32
    }

    fn with_query<R>(&self, generator: &PlanetWorldGenerator, f: impl FnOnce(&mut TerrainQuery) -> R) -> R {
        let columns = std::mem::take(&mut *self.columns.borrow_mut());
        let mut query = TerrainQuery::with_columns(generator, &self.edits, columns);
        let result = f(&mut query);
        let mut columns = query.into_columns();
        if columns.len() > MAX_CACHED_COLUMNS {
            columns.clear();
        }
        *self.columns.borrow_mut() = columns;
        result
    }

    fn radius_of_altitude(&self, y: i32) -> f32 {
        (self.geometry.base_radius + y as f64 * self.geometry.block_height) as f32
    }

    /// Rayon du sol sous le point `p` : dessus du plus haut bloc porteur de sa colonne qui ne dépasse
    /// pas les pieds de plus de `step` blocs (une marche franchissable). Une dalle, un escalier
    /// portent au dessus de leur pavé sous le point ; là où leurs pavés laissent un vide, le sol est
    /// plus bas.
    pub(crate) fn ground_radius(&self, generator: &PlanetWorldGenerator, p: Vec3, step: f32) -> f32 {
        let Some((pos, local)) = self.geometry.locate(p.as_dvec3()) else {
            return self.geometry.base_radius as f32;
        };
        let altitude = (p.length() as f64 - self.geometry.base_radius) / self.geometry.block_height;
        let limit = altitude + step as f64;
        let top = self.with_query(generator, |q| {
            let mut from_y = limit.floor() as i32;
            loop {
                let top = q.support_top(pos.face, pos.x, pos.z, from_y);
                if top <= 0 {
                    return 0.0;
                }
                let y = top - 1;
                let block = q.block(BlockPos { y, ..pos });
                // Une échelle ne porte pas : on s'y tient en grimpant (`climbable_at`), pas debout dessus
                let height = match block.shape() {
                    _ if block.is_climbable() => None,
                    Some(_) if block.is_fence() => {
                        let links = fence_links_at(q, BlockPos { y, ..pos });
                        herocraft_common::boxes_top_at(
                            &herocraft_common::fence_collision_boxes(links),
                            local[0],
                            local[2],
                            limit - y as f64,
                        )
                    }
                    Some(shape) => shape.top_at(block.shape_variant(), local[0], local[2], limit - y as f64),
                    None => Some(1.0),
                };
                match height {
                    Some(h) if y as f64 + h <= limit + 1e-9 => return y as f64 + h,
                    _ => from_y = y - 1,
                }
            }
        });
        (self.geometry.base_radius + top * self.geometry.block_height) as f32
    }

    /// Éblouissement par les lumières alentour (torches, lanternes, feux…), de 0 à 1 : la plus
    /// forte des lumières à moins de `radius` blocs, qui perd un niveau par bloc comme la lumière
    /// des blocs. 0 si `eye` ne voit pas le ciel au-dessus de lui (sous un toit, pas d'étoiles à
    /// pâlir).
    pub(crate) fn sky_glare(&self, generator: &PlanetWorldGenerator, eye: Vec3, radius: i32) -> f32 {
        let Some(at) = self.geometry.block_at_point(eye.as_dvec3()) else { return 0.0 };
        self.with_query(generator, |q| {
            if q.support_top(at.face, at.x, at.z, WORLD_HEIGHT - 1) > at.y + 1 {
                return 0.0;
            }
            let mut best = 0.0_f32;
            for dy in -radius / 2..=radius / 2 {
                for dz in -radius..=radius {
                    for dx in -radius..=radius {
                        let pos = BlockPos::new(at.face, at.x + dx, at.y + dy, at.z + dz);
                        if !pos.is_valid() {
                            continue;
                        }
                        let light = q.block(pos).light();
                        if light == 0 {
                            continue;
                        }
                        let distance = ((dx * dx + dy * dy + dz * dz) as f32).sqrt();
                        best = best.max((light as f32 - distance) / 15.0);
                    }
                }
            }
            best.clamp(0.0, 1.0)
        })
    }

    /// Rayon du dessus de la colonne entière sous une direction (plus haut bloc porteur du monde)
    pub(crate) fn column_top_radius(&self, generator: &PlanetWorldGenerator, dir: Vec3) -> f32 {
        let Some(pos) = self.geometry.block_at_point(dir.normalize().as_dvec3() * self.geometry.base_radius) else {
            return self.geometry.base_radius as f32;
        };
        let top = self.with_query(generator, |q| q.support_top(pos.face, pos.x, pos.z, WORLD_HEIGHT - 1));
        self.radius_of_altitude(top)
    }

    /// Rayon du dessus du plus haut bloc porteur de chaque colonne `(x, z)` de la face `face`
    /// (là où s'arrête la pluie), et si ce dessus est de l'eau, en une seule lecture du terrain
    pub(crate) fn support_tops(&self, generator: &PlanetWorldGenerator, face: PlanetFace, columns: &[(i32, i32)]) -> Vec<(f32, bool)> {
        let tops: Vec<(i32, bool)> = self.with_query(generator, |q| {
            columns
                .iter()
                .map(|&(x, z)| {
                    let top = q.support_top(face, x, z, WORLD_HEIGHT - 1);
                    let below = BlockPos::new(face, x, top - 1, z);
                    (top, below.is_valid() && q.block(below).is_liquid())
                })
                .collect()
        });
        tops.into_iter().map(|(y, water)| (self.radius_of_altitude(y), water)).collect()
    }

    /// Rayon du sol pour un point libre (caméra) : s'il est dans un bloc porteur, le dessus de la pile
    /// de blocs qui le contient, sinon le dessus du premier bloc porteur en dessous.
    pub(crate) fn point_ground_radius(&self, generator: &PlanetWorldGenerator, p: Vec3) -> f32 {
        let Some(pos) = self.geometry.block_at_point(p.as_dvec3()) else {
            return self.geometry.base_radius as f32;
        };
        let top = self.with_query(generator, |q| {
            let mut y = pos.y.max(0);
            while y < WORLD_HEIGHT && q.support_top(pos.face, pos.x, pos.z, y) == y + 1 {
                y += 1;
            }
            q.support_top(pos.face, pos.x, pos.z, y)
        });
        self.radius_of_altitude(top)
    }

    /// Bloc qui contient le point `p` (l'air hors de la grille)
    pub(crate) fn block_at(&self, generator: &PlanetWorldGenerator, p: Vec3) -> BlockId {
        match self.geometry.block_at_point(p.as_dvec3()) {
            Some(pos) if pos.is_valid() => self.with_query(generator, |q| q.block(pos)),
            _ => BlockId::AIR,
        }
    }

    /// Premier bloc qui se grimpe (échelle) contenant l'un des points : le centre de sa plaque, dans
    /// l'espace monde (le joueur grimpe en la poussant)
    pub(crate) fn climbable_at(&self, generator: &PlanetWorldGenerator, points: &[Vec3]) -> Option<Vec3> {
        self.with_query(generator, |q| {
            points.iter().find_map(|p| {
                let pos = self.geometry.block_at_point(p.as_dvec3()).filter(|pos| pos.is_valid())?;
                let block = q.block(pos);
                if !block.is_climbable() {
                    return None;
                }
                let (cx, cz) = match block.shape() {
                    Some(shape) => {
                        let b = shape.bounds(block.shape_variant());
                        ((b[0] + b[3]) as f64 / 32.0, (b[2] + b[5]) as f64 / 32.0)
                    }
                    None => (0.5, 0.5),
                };
                Some(self.geometry.corner(pos.face, pos.x as f64 + cx, pos.y as f64 + 0.5, pos.z as f64 + cz).as_vec3())
            })
        })
    }

    /// Un des points est dans la matière d'un bloc qui arrête le corps (ni air, ni eau ; les
    /// pavés seuls d'une dalle ou d'un escalier)
    pub(crate) fn any_solid(&self, generator: &PlanetWorldGenerator, points: &[Vec3]) -> bool {
        self.with_query(generator, |q| {
            points.iter().any(|p| {
                self.geometry.locate(DVec3::new(p.x as f64, p.y as f64, p.z as f64)).is_some_and(|(pos, local)| {
                    let block = if pos.is_valid() { q.block(pos) } else { BlockId::AIR };
                    if block.is_fence() {
                        return herocraft_common::boxes_contain(&herocraft_common::fence_collision_boxes(fence_links_at(q, pos)), local);
                    }
                    block.is_solid() && block.contains(local)
                })
            })
        })
    }
}

/// Liaisons de la barrière en `pos` avec ses voisines de la même face (`herocraft_common::fence_links`)
fn fence_links_at(q: &mut TerrainQuery, pos: BlockPos) -> u8 {
    let neighbors = herocraft_common::FENCE_SIDES.map(|dir| {
        let d = herocraft_common::FACE_DIRS[dir];
        let n = BlockPos { x: pos.x + d.0, z: pos.z + d.2, ..pos };
        (dir, if n.is_valid() { q.block(n) } else { BlockId::AIR })
    });
    herocraft_common::fence_links(|dir| neighbors.iter().find(|(d, _)| *d == dir).map_or(BlockId::AIR, |(_, b)| *b))
}
