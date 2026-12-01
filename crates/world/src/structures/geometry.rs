// ---------------------------------------------------------------------------
// Hasard déterministe
// ---------------------------------------------------------------------------

pub(crate) fn mix(mut x: u64) -> u64 {
    x ^= x >> 30;
    x = x.wrapping_mul(0xbf58476d1ce4e5b9);
    x ^= x >> 27;
    x = x.wrapping_mul(0x94d049bb133111eb);
    x ^= x >> 31;
    x
}

/// Empreinte d'une position (x, z) pour la graine `seed`
pub(crate) fn hash2(seed: u64, x: i32, z: i32) -> u64 {
    mix(seed ^ (x as u32 as u64).wrapping_mul(0x9E3779B97F4A7C15) ^ (z as u32 as u64).wrapping_mul(0xC2B2AE3D27D4EB4F))
}

/// Nombre dans [0, 1) tiré d'une empreinte
pub(crate) fn unit(h: u64) -> f64 {
    (h >> 11) as f64 / (1u64 << 53) as f64
}

/// Petit tirage pas à pas pour dessiner un plan
pub(in crate::structures) struct Dice(pub(in crate::structures) u64);

impl Dice {
    pub(in crate::structures) fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E3779B97F4A7C15);
        mix(self.0)
    }
    pub(in crate::structures) fn chance(&mut self, p: f64) -> bool {
        unit(self.next()) < p
    }
    /// Entier dans [lo, hi) (hi > lo)
    pub(in crate::structures) fn range(&mut self, lo: i32, hi: i32) -> i32 {
        lo + (self.next() % (hi - lo).max(1) as u64) as i32
    }
    pub(in crate::structures) fn pick<T: Copy>(&mut self, items: &[T]) -> T {
        items[(self.next() % items.len() as u64) as usize]
    }
}

// ---------------------------------------------------------------------------
// Géométrie du plan
// ---------------------------------------------------------------------------

/// Rectangle de colonnes (x0..x1, z0..z1), bornes hautes exclues
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rect {
    pub x0: i32,
    pub z0: i32,
    pub x1: i32,
    pub z1: i32,
}

impl Rect {
    pub fn new(x0: i32, z0: i32, x1: i32, z1: i32) -> Self {
        Self { x0, z0, x1, z1 }
    }

    /// Rectangle de `w` × `d` colonnes à partir de (x, z)
    pub fn sized(x: i32, z: i32, w: i32, d: i32) -> Self {
        Self::new(x, z, x + w, z + d)
    }

    /// Carré de côté 2r + 1 centré en (x, z)
    pub fn around(x: i32, z: i32, r: i32) -> Self {
        Self::new(x - r, z - r, x + r + 1, z + r + 1)
    }

    #[inline]
    pub fn contains(&self, x: i32, z: i32) -> bool {
        x >= self.x0 && x < self.x1 && z >= self.z0 && z < self.z1
    }

    pub fn intersects(&self, other: &Rect) -> bool {
        self.x0 < other.x1 && other.x0 < self.x1 && self.z0 < other.z1 && other.z0 < self.z1
    }

    pub fn expand(&self, by: i32) -> Rect {
        Rect::new(self.x0 - by, self.z0 - by, self.x1 + by, self.z1 + by)
    }

    pub fn union(&self, other: &Rect) -> Rect {
        Rect::new(self.x0.min(other.x0), self.z0.min(other.z0), self.x1.max(other.x1), self.z1.max(other.z1))
    }

    pub fn width(&self) -> i32 {
        self.x1 - self.x0
    }

    pub fn depth(&self) -> i32 {
        self.z1 - self.z0
    }

    pub fn center(&self) -> (i32, i32) {
        ((self.x0 + self.x1 - 1) / 2, (self.z0 + self.z1 - 1) / 2)
    }

    /// La colonne est sur le pourtour
    #[inline]
    pub(crate) fn on_edge(&self, x: i32, z: i32) -> bool {
        x == self.x0 || x == self.x1 - 1 || z == self.z0 || z == self.z1 - 1
    }

    /// La colonne est un coin
    #[inline]
    pub(crate) fn on_corner(&self, x: i32, z: i32) -> bool {
        (x == self.x0 || x == self.x1 - 1) && (z == self.z0 || z == self.z1 - 1)
    }
}

/// Côté d'un bâtiment, dans la grille d'une face : nord vers -Z, sud vers +Z, ouest vers -X, est vers +X
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    North,
    South,
    West,
    East,
}

impl Side {
    pub const ALL: [Side; 4] = [Side::North, Side::South, Side::West, Side::East];

    pub fn delta(self) -> (i32, i32) {
        match self {
            Side::North => (0, -1),
            Side::South => (0, 1),
            Side::West => (-1, 0),
            Side::East => (1, 0),
        }
    }

    pub(in crate::structures) fn opposite(self) -> Side {
        match self {
            Side::North => Side::South,
            Side::South => Side::North,
            Side::West => Side::East,
            Side::East => Side::West,
        }
    }
}
