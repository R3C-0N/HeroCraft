//! Recherche du biome ou de la structure le plus proche sur la planète (`/find`, `/tp`).

use std::f64::consts::{PI, TAU};

use glam::DVec3;
use herocraft_common::PlanetFace;

use crate::cubed_sphere::unit_sphere_to_lat_lon;
use crate::edits::{BlockGeometry, BlockPos, FACE_BLOCKS};
use crate::generator::{BiomeType, PlanetWorldGenerator};
use crate::structures::{CELL, CELLS_PER_FACE, REGION_CELLS, REGIONS_PER_FACE, SettlementKind};
use crate::temples::TempleSite;

/// Types de structures recherchables par commande (`/find structure`, `/tp structure`)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StructureKind {
    Temple,
    Capital,
    Town,
    Village,
    Ruins,
}

impl StructureKind {
    pub const ALL: [StructureKind; 5] =
        [StructureKind::Temple, StructureKind::Capital, StructureKind::Town, StructureKind::Village, StructureKind::Ruins];

    pub fn command_name(self) -> &'static str {
        match self {
            StructureKind::Temple => "temple",
            StructureKind::Capital => "capital",
            StructureKind::Town => "town",
            StructureKind::Village => "village",
            StructureKind::Ruins => "ruins",
        }
    }

    pub fn parse(input: &str) -> Option<StructureKind> {
        match input.trim().to_lowercase().as_str() {
            "temple" | "temples" => Some(StructureKind::Temple),
            "capital" | "capitale" => Some(StructureKind::Capital),
            "town" | "ville" | "city" => Some(StructureKind::Town),
            "village" | "villages" => Some(StructureKind::Village),
            "ruins" | "ruin" | "ruines" | "ruine" => Some(StructureKind::Ruins),
            _ => None,
        }
    }
}

/// Coordonnées géographiques et distance en surface d'un point trouvé sur la planète
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LocatedPoint {
    pub dir: DVec3,
    pub lat_deg: f32,
    pub lon_deg: f32,
    pub distance_blocks: f32,
}

fn dir_to_located(origin: DVec3, target: DVec3, base_radius: f64) -> LocatedPoint {
    let target = target.normalize();
    let (lat, lon) = unit_sphere_to_lat_lon(target);
    let block_height = BlockGeometry::new(base_radius).block_height;
    let distance_blocks = (origin.angle_between(target) * base_radius / block_height) as f32;
    LocatedPoint { dir: target, lat_deg: lat.to_degrees() as f32, lon_deg: lon.to_degrees() as f32, distance_blocks }
}

fn column_dir(face: PlanetFace, x: i32, z: i32) -> DVec3 {
    let span = 2.0 / FACE_BLOCKS as f64;
    let u = -1.0 + (x as f64 + 0.5) * span;
    let v = -1.0 + (z as f64 + 0.5) * span;
    face.uv_to_sphere_direction(u, v)
}

impl PlanetWorldGenerator {
    /// Point le plus proche portant le biome `biome`, cherché en anneaux autour de `origin`
    pub fn find_nearest_biome(&self, origin: DVec3, biome: BiomeType) -> Option<LocatedPoint> {
        let origin = origin.normalize_or(DVec3::Y);
        let (lat0, _) = unit_sphere_to_lat_lon(origin);
        if self.sample_elevation_and_biome(origin, lat0).1 == biome {
            return Some(dir_to_located(origin, origin, self.base_radius()));
        }

        let axis = if origin.y.abs() < 0.9 { DVec3::Y } else { DVec3::X };
        let east = axis.cross(origin).normalize();
        let north = origin.cross(east).normalize();

        let mut theta = 0.005_f64;
        while theta <= PI {
            let step = if theta < 0.08 {
                0.005
            } else if theta < 0.35 {
                0.015
            } else {
                0.03
            };
            let samples = (TAU * theta.sin() / step).ceil().clamp(12.0, 256.0) as usize;
            let (sin_t, cos_t) = theta.sin_cos();
            let mut best: Option<(f64, DVec3)> = None;
            for i in 0..samples {
                let phi = TAU * (i as f64) / (samples as f64);
                let dir = (origin * cos_t + (east * phi.cos() + north * phi.sin()) * sin_t).normalize();
                let (lat, _) = unit_sphere_to_lat_lon(dir);
                if self.sample_elevation_and_biome(dir, lat).1 == biome {
                    let dot = origin.dot(dir);
                    if best.is_none_or(|(b, _)| dot > b) {
                        best = Some((dot, dir));
                    }
                }
            }
            if let Some((_, dir)) = best {
                return Some(dir_to_located(origin, dir, self.base_radius()));
            }
            theta += step;
        }
        None
    }

    /// Structure de type `kind` la plus proche de `origin` sur la planète
    pub fn find_nearest_structure(&self, origin: DVec3, kind: StructureKind) -> Option<LocatedPoint> {
        let origin = origin.normalize_or(DVec3::Y);
        let base_radius = self.base_radius();
        let geometry = BlockGeometry::new(base_radius);
        let here = geometry.block_at_point(origin * base_radius);

        let target = match kind {
            StructureKind::Capital => {
                let cap = self.structures.capital(self)?;
                let settlement = self.structures.cell(self, cap.face, cap.cell.0, cap.cell.1)?;
                Some(column_dir(cap.face, settlement.center.0, settlement.center.1))
            }
            StructureKind::Town | StructureKind::Village => {
                let wanted = if kind == StructureKind::Town { SettlementKind::Town } else { SettlementKind::Village };
                self.find_nearest_region_settlement(origin, here, wanted)
            }
            StructureKind::Temple => self.find_nearest_cell_feature(origin, here, |face, cx, cz| {
                self.structures.cell(self, face, cx, cz).and_then(TempleSite::of).map(|site| {
                    let p = site.approach();
                    (p.x, p.z)
                })
            }),
            StructureKind::Ruins => self.find_nearest_cell_feature(origin, here, |face, cx, cz| {
                self.structures.cell(self, face, cx, cz).filter(|s| s.kind == SettlementKind::Ruins).map(|s| s.center)
            }),
        }?;

        Some(dir_to_located(origin, target, base_radius))
    }

    fn find_nearest_region_settlement(&self, origin: DVec3, here: Option<BlockPos>, wanted: SettlementKind) -> Option<DVec3> {
        let mut best: Option<(f64, DVec3)> = None;
        let consider = |best: &mut Option<(f64, DVec3)>, face: PlanetFace, (x, z): (i32, i32)| {
            let dir = column_dir(face, x, z);
            let dot = origin.dot(dir);
            if best.is_none_or(|(b, _)| dot > b) {
                *best = Some((dot, dir));
            }
        };

        if let Some(pos) = here {
            let (rx0, rz0) = (pos.x.div_euclid(CELL).div_euclid(REGION_CELLS), pos.z.div_euclid(CELL).div_euclid(REGION_CELLS));
            for ring in 0..=REGIONS_PER_FACE {
                let before = best.is_some();
                for dz in -ring..=ring {
                    for dx in -ring..=ring {
                        if dx.abs() != ring && dz.abs() != ring {
                            continue;
                        }
                        if let Some(s) = self.structures.region_settlement(self, pos.face, rx0 + dx, rz0 + dz)
                            && s.kind == wanted
                        {
                            consider(&mut best, pos.face, s.center);
                        }
                    }
                }
                // Une fois qu'un anneau a donné un site, seul le suivant peut encore avoir plus proche dans les coins
                if before {
                    break;
                }
            }
            if best.is_some() {
                return best.map(|(_, d)| d);
            }
        }

        for face in PlanetFace::ALL {
            for rz in 0..REGIONS_PER_FACE {
                for rx in 0..REGIONS_PER_FACE {
                    if let Some(s) = self.structures.region_settlement(self, face, rx, rz)
                        && s.kind == wanted
                    {
                        consider(&mut best, face, s.center);
                    }
                }
            }
        }
        best.map(|(_, d)| d)
    }

    fn find_nearest_cell_feature(
        &self,
        origin: DVec3,
        here: Option<BlockPos>,
        probe: impl Fn(PlanetFace, i32, i32) -> Option<(i32, i32)>,
    ) -> Option<DVec3> {
        let search_face = |face: PlanetFace, cx0: i32, cz0: i32, x: i32, z: i32, max_rings: i32| -> Option<DVec3> {
            let mut best: Option<(i64, DVec3)> = None;
            for ring in 0..=max_rings {
                if let Some((d2, _)) = best {
                    let near = ((ring - 1).max(0) * CELL) as i64;
                    if near * near > d2 {
                        break;
                    }
                }
                for dz in -ring..=ring {
                    for dx in -ring..=ring {
                        if dx.abs() != ring && dz.abs() != ring {
                            continue;
                        }
                        let (nx, nz) = (cx0 + dx, cz0 + dz);
                        if !(0..CELLS_PER_FACE).contains(&nx) || !(0..CELLS_PER_FACE).contains(&nz) {
                            continue;
                        }
                        let Some((tx, tz)) = probe(face, nx, nz) else { continue };
                        let d2 = ((tx - x) as i64).pow(2) + ((tz - z) as i64).pow(2);
                        if best.is_none_or(|(b, _)| d2 < b) {
                            best = Some((d2, column_dir(face, tx, tz)));
                        }
                    }
                }
            }
            best.map(|(_, d)| d)
        };

        if let Some(pos) = here
            && let Some(dir) = search_face(pos.face, pos.x.div_euclid(CELL), pos.z.div_euclid(CELL), pos.x, pos.z, 64)
        {
            return Some(dir);
        }

        let mut best: Option<(f64, DVec3)> = None;
        let mid_cell = CELLS_PER_FACE / 2;
        let mid_block = mid_cell * CELL;
        let max_rings = CELLS_PER_FACE / 2 + 1;
        for face in PlanetFace::ALL {
            if let Some(dir) = search_face(face, mid_cell, mid_cell, mid_block, mid_block, max_rings) {
                let dot = origin.dot(dir);
                if best.is_none_or(|(b, _)| dot > b) {
                    best = Some((dot, dir));
                }
            }
        }
        best.map(|(_, d)| d)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cubed_sphere::PlanetDescriptor;

    #[test]
    fn biome_parse_and_command_name_roundtrip() {
        for biome in BiomeType::ALL {
            let name = biome.command_name();
            assert_eq!(BiomeType::parse(name), Some(biome));
            assert_eq!(BiomeType::parse(&format!("{biome:?}")), Some(biome));
        }
        assert_eq!(BiomeType::parse("forêt"), Some(BiomeType::Forest));
        assert_eq!(BiomeType::parse("montagnes"), Some(BiomeType::Mountains));
        assert_eq!(BiomeType::parse("inexistant"), None);
    }

    #[test]
    fn structure_kind_parse_and_command_name_roundtrip() {
        for kind in StructureKind::ALL {
            assert_eq!(StructureKind::parse(kind.command_name()), Some(kind));
        }
        assert_eq!(StructureKind::parse("capitale"), Some(StructureKind::Capital));
        assert_eq!(StructureKind::parse("ville"), Some(StructureKind::Town));
        assert_eq!(StructureKind::parse("ruine"), Some(StructureKind::Ruins));
        assert_eq!(StructureKind::parse("donjon"), None);
    }

    #[test]
    fn find_nearest_biome_and_structures_on_planet() {
        let generator = PlanetWorldGenerator::new(PlanetDescriptor { seed: 2026, ..Default::default() });
        let origin = DVec3::new(0.4, 0.3, 0.85).normalize();

        for biome in [BiomeType::Plains, BiomeType::Ocean] {
            let found = generator.find_nearest_biome(origin, biome).unwrap_or_else(|| panic!("biome {biome:?} introuvable"));
            assert!(found.lat_deg.is_finite() && (-90.0..=90.0).contains(&found.lat_deg));
            assert!(found.lon_deg.is_finite() && (-180.0..=180.0).contains(&found.lon_deg));
            assert!(found.distance_blocks >= 0.0);
        }

        for kind in StructureKind::ALL {
            let found = generator.find_nearest_structure(origin, kind).unwrap_or_else(|| panic!("structure {kind:?} introuvable"));
            assert!(found.lat_deg.is_finite() && (-90.0..=90.0).contains(&found.lat_deg));
            assert!(found.lon_deg.is_finite() && (-180.0..=180.0).contains(&found.lon_deg));
            assert!(found.distance_blocks >= 0.0);
        }
    }
}
