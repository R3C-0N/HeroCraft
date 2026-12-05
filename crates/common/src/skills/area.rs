use glam::Vec3;

use super::types::{Area, Center};

// ------------------------------------------------------------------------------------------------
// Zones

/// Une zone posée dans le monde, au moment de la frappe. Les longueurs sont en unités du monde.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum PlacedArea {
    Circle {
        center: Vec3,
        radius: f32,
    },
    /// Secteur : sommet, direction (unitaire, dans le plan du sol), portée, demi-ouverture en radians
    Arc {
        apex: Vec3,
        forward: Vec3,
        range: f32,
        half_angle: f32,
    },
    /// Rectangle : départ, direction (unitaire, dans le plan du sol), longueur, demi-largeur
    Line {
        start: Vec3,
        forward: Vec3,
        length: f32,
        half_width: f32,
    },
    /// Le lanceur seul
    Caster,
}

/// Hauteur sous laquelle une zone attrape une cible au-dessus ou au-dessous du sol du lanceur, en
/// blocs
pub(crate) const AREA_HEIGHT_BLOCKS: f32 = 3.0;

impl Area {
    /// La zone posée aux pieds `feet` du lanceur, qui vise `aim` (direction quelconque) et
    /// `aimed` (point au sol, s'il en vise un). `block` : taille d'un bloc en unités du monde.
    pub fn place(&self, rank: u8, feet: Vec3, aim: Vec3, aimed: Option<Vec3>, block: f32) -> PlacedArea {
        self.place_scaled(rank, feet, aim, aimed, block, 1.0, 1.0)
    }

    /// Comme `place`, la zone agrandie de `size` (amplification) et sa portée allongée de `reach`
    /// (renforcement de portée)
    pub fn place_scaled(&self, rank: u8, feet: Vec3, aim: Vec3, aimed: Option<Vec3>, block: f32, size: f32, reach: f32) -> PlacedArea {
        let up = feet.normalize_or_zero();
        let flat = aim - up * aim.dot(up);
        let forward = if flat.length_squared() > 1e-8 { flat.normalize() } else { crate::tangent_frame(up).1 };
        match self {
            Area::Circle { radius, center, distance } => {
                let center = match (center, aimed) {
                    (Center::Aimed, Some(point)) => {
                        let range = distance.at(rank) * reach * block;
                        let offset = point - feet;
                        if offset.length() > range { feet + offset.normalize() * range } else { point }
                    }
                    (Center::Aimed, None) => feet + forward * distance.at(rank) * reach * block,
                    (Center::Caster, _) => feet,
                };
                PlacedArea::Circle { center, radius: radius.at(rank) * size * block }
            }
            Area::Arc { range, angle } => PlacedArea::Arc {
                apex: feet,
                forward,
                range: range.at(rank) * size * reach * block,
                half_angle: (angle.at(rank) * 0.5).to_radians(),
            },
            Area::Line { length, width } => PlacedArea::Line {
                start: feet,
                forward,
                length: length.at(rank) * size * reach * block,
                half_width: width.at(rank) * 0.5 * size * block,
            },
            Area::Caster => PlacedArea::Caster,
        }
    }

    /// Taille de la zone en blocs (rayon, portée, ou pour une ligne deux fois sa largeur : une
    /// ligne de 40 blocs ne fait pas un dôme de 40 blocs), à laquelle les effets visuels en
    /// `unit: area` se mesurent
    pub fn size_blocks(&self, rank: u8) -> f32 {
        match self {
            Area::Circle { radius, .. } => radius.at(rank),
            Area::Arc { range, .. } => range.at(rank),
            Area::Line { width, .. } => width.at(rank) * 2.0,
            Area::Caster => 1.0,
        }
    }
}

impl PlacedArea {
    /// La cible aux pieds `point` est dans la zone. `block` : taille d'un bloc.
    pub fn contains(&self, point: Vec3, block: f32) -> bool {
        let height = AREA_HEIGHT_BLOCKS * block;
        let split = |origin: Vec3| {
            let up = origin.normalize_or_zero();
            let d = point - origin;
            let vertical = d.dot(up);
            (d - up * vertical, vertical)
        };
        match *self {
            PlacedArea::Circle { center, radius } => {
                let (flat, vertical) = split(center);
                flat.length() <= radius && vertical.abs() <= height.max(radius * 0.5)
            }
            PlacedArea::Arc { apex, forward, range, half_angle } => {
                let (flat, vertical) = split(apex);
                let distance = flat.length();
                if distance > range || vertical.abs() > height {
                    return false;
                }
                // Tout contre le lanceur, elle est touchée quel que soit l'angle
                distance < 0.75 * block || flat.dot(forward) >= distance * half_angle.cos()
            }
            PlacedArea::Line { start, forward, length, half_width } => {
                let (flat, vertical) = split(start);
                let along = flat.dot(forward);
                (0.0..=length).contains(&along) && (flat - forward * along).length() <= half_width && vertical.abs() <= height
            }
            PlacedArea::Caster => false,
        }
    }

    /// Centre de la zone, où les visuels `area` se jouent
    pub fn center(&self, feet: Vec3) -> Vec3 {
        match *self {
            PlacedArea::Circle { center, .. } => center,
            PlacedArea::Arc { apex, forward, range, .. } => apex + forward * range * 0.5,
            PlacedArea::Line { start, forward, length, .. } => start + forward * length * 0.5,
            PlacedArea::Caster => feet,
        }
    }
}
