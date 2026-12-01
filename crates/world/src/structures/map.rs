use std::ops::Range;
use std::sync::OnceLock;

use super::buildings::*;
use super::geometry::*;
use super::planner::*;
use super::*;

// ---------------------------------------------------------------------------
// Établissements
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SettlementKind {
    /// Ville fortifiée : rues pavées en damier, maisons de briques, fontaine, remparts et tours
    Town,
    /// Village : puits, chemins de gravier, maisons, champs et lampadaires
    Village,
    /// Ruines : maisons effondrées, temple à colonnes brisées ou vieille tour
    Ruins,
}

impl SettlementKind {
    pub fn name(&self) -> &'static str {
        match self {
            SettlementKind::Town => "ville",
            SettlementKind::Village => "village",
            SettlementKind::Ruins => "ruines",
        }
    }

    /// Demi-côté du site
    pub(in crate::structures) fn radius(&self) -> i32 {
        match self {
            SettlementKind::Town => 46,
            SettlementKind::Village => 32,
            SettlementKind::Ruins => 14,
        }
    }

    /// Écart d'altitude admis sur le site
    pub(in crate::structures) fn max_relief(&self) -> i32 {
        match self {
            SettlementKind::Town => 16,
            SettlementKind::Village => 14,
            SettlementKind::Ruins => 22,
        }
    }

    pub(in crate::structures) fn accepts(&self, biome: BiomeType) -> bool {
        match biome {
            BiomeType::DeepOcean | BiomeType::Ocean | BiomeType::Sea | BiomeType::SnowPeaks => false,
            BiomeType::Mountains => *self == SettlementKind::Ruins,
            BiomeType::Beach => *self != SettlementKind::Town,
            _ => true,
        }
    }
}

/// Une ville, un village ou des ruines : son plan complet
#[derive(Debug, Clone)]
pub struct Settlement {
    pub kind: SettlementKind,
    pub face: PlanetFace,
    /// Colonne du centre
    pub center: (i32, i32),
    /// Biome du centre, qui a choisi les matériaux
    pub biome: BiomeType,
    /// Culture de la ville ou du village (`None` : ruines), qui a choisi son style et son peuple
    pub culture: Option<Culture>,
    /// Toutes les colonnes que le plan peut changer
    pub bounds: Rect,
    /// Plus haut bloc (exclu) que le plan pose
    pub top: i32,
    pub pieces: Vec<Piece>,
    /// Bouts des rues où un chemin vers un autre établissement peut s'attacher : la colonne juste
    /// au-delà du bout de la rue (ou de la porte de ville) et le côté vers lequel elle part
    pub exits: Vec<((i32, i32), Side)>,
    /// Taille d'une ville (`None` : village ou ruines)
    pub size: Option<TownSize>,
    /// Pièces rangées par carreaux de colonnes, construit à la première lecture (une capitale en
    /// compte des milliers)
    pub(in crate::structures) index: OnceLock<PieceIndex>,
}

/// Côté d'un carreau de l'index des pièces d'un établissement
pub(in crate::structures) const INDEX_TILE: i32 = 16;

/// Les pièces d'un établissement rangées par carreaux de `INDEX_TILE` colonnes, dans leur ordre
#[derive(Debug, Clone, Default)]
pub(in crate::structures) struct PieceIndex {
    pub(in crate::structures) x0: i32,
    pub(in crate::structures) z0: i32,
    pub(in crate::structures) w: i32,
    pub(in crate::structures) d: i32,
    pub(in crate::structures) tiles: Vec<Vec<u32>>,
}

impl PieceIndex {
    pub(in crate::structures) fn build(bounds: &Rect, pieces: &[Piece]) -> PieceIndex {
        let (x0, z0) = (bounds.x0.div_euclid(INDEX_TILE), bounds.z0.div_euclid(INDEX_TILE));
        let (w, d) = ((bounds.x1 - 1).div_euclid(INDEX_TILE) - x0 + 1, (bounds.z1 - 1).div_euclid(INDEX_TILE) - z0 + 1);
        let mut tiles = vec![Vec::new(); (w.max(0) * d.max(0)) as usize];
        for (i, piece) in pieces.iter().enumerate() {
            let r = piece.rect();
            for tz in r.z0.div_euclid(INDEX_TILE).max(z0)..=(r.z1 - 1).div_euclid(INDEX_TILE).min(z0 + d - 1) {
                for tx in r.x0.div_euclid(INDEX_TILE).max(x0)..=(r.x1 - 1).div_euclid(INDEX_TILE).min(x0 + w - 1) {
                    tiles[((tz - z0) * w + tx - x0) as usize].push(i as u32);
                }
            }
        }
        PieceIndex { x0, z0, w, d, tiles }
    }

    pub(in crate::structures) fn tile(&self, x: i32, z: i32) -> &[u32] {
        let (tx, tz) = (x.div_euclid(INDEX_TILE) - self.x0, z.div_euclid(INDEX_TILE) - self.z0);
        if tx < 0 || tz < 0 || tx >= self.w || tz >= self.d {
            return &[];
        }
        &self.tiles[(tz * self.w + tx) as usize]
    }
}

impl Settlement {
    pub(in crate::structures) fn index(&self) -> &PieceIndex {
        self.index.get_or_init(|| PieceIndex::build(&self.bounds, &self.pieces))
    }

    /// Ne garde que les pièces que `keep` retient (l'index est refait)
    pub fn retain_pieces(&mut self, keep: impl FnMut(&Piece) -> bool) {
        self.pieces.retain(keep);
        self.index = OnceLock::new();
    }

    /// Pièces qui couvrent la colonne (x, z)
    pub(in crate::structures) fn pieces_at(&self, x: i32, z: i32) -> impl Iterator<Item = &Piece> {
        self.index().tile(x, z).iter().map(|&i| &self.pieces[i as usize]).filter(move |p| p.rect().contains(x, z))
    }

    /// Bloc imposé par le plan en (x, y, z), `ground` étant l'altitude du premier bloc d'air
    /// au-dessus du relief naturel de la colonne. `None` : le terrain naturel reste.
    pub fn block(&self, x: i32, y: i32, z: i32, ground: i32) -> Option<BlockId> {
        self.block_in(Epoch::Present, x, y, z, ground)
    }

    /// `block` à l'époque `epoch` : dans le passé, les temples sont intacts (voir `temples`), le
    /// reste du plan est celui du présent
    pub(crate) fn block_in(&self, epoch: Epoch, x: i32, y: i32, z: i32, ground: i32) -> Option<BlockId> {
        if !self.bounds.contains(x, z) {
            return None;
        }
        self.pieces_at(x, z).find_map(|p| {
            if !p.span(ground).contains(&y) {
                return None;
            }
            match (p, epoch) {
                (Piece::Temple(t), Epoch::Past(holder)) => t.past_block(holder, x, y, z, ground),
                _ => p.block(x, y, z, ground),
            }
        })
    }

    /// Blocs qui éclairent (torches, lampadaires, fontaines) posés par le plan dans les colonnes
    /// `area` : position et bloc. `ground(x, z)` donne l'altitude du premier bloc d'air au-dessus
    /// du relief naturel de la colonne (le pied d'un lampadaire). Seuls ceux que le plan pose
    /// vraiment à cet endroit sont gardés.
    pub fn lights(&self, area: Rect, ground: impl Fn(i32, i32) -> i32) -> Vec<(i32, i32, i32, BlockId)> {
        self.lights_in(Epoch::Present, area, ground)
    }

    /// `lights` à l'époque `epoch`
    pub(crate) fn lights_in(&self, epoch: Epoch, area: Rect, ground: impl Fn(i32, i32) -> i32) -> Vec<(i32, i32, i32, BlockId)> {
        let mut found = Vec::new();
        if !self.bounds.intersects(&area) {
            return found;
        }
        for piece in self.pieces.iter().filter(|p| p.rect().intersects(&area)) {
            let mut spots: Vec<(i32, i32, i32)> = Vec::new();
            match piece {
                Piece::Lamp { x, z, .. } => spots.push((*x, ground(*x, *z) + LAMP_LIGHT, *z)),
                Piece::Fountain { rect, floor } => {
                    let (cx, cz) = rect.center();
                    spots.push((cx, floor + 2, cz));
                }
                Piece::House(house) => spots.extend(house.torches().map(|(x, level, z)| (x, house.floor + level, z))),
                Piece::Ossuary { rect, floor } => {
                    let (cx, cz) = rect.center();
                    spots.push((cx, floor + 5, cz));
                }
                Piece::Obelisk { rect, floor } => {
                    let (cx, cz) = rect.center();
                    spots.push((cx, floor + OBELISK_HEIGHT + 1, cz));
                }
                Piece::Sanctuary { rect, floor } => {
                    let (cx, cz) = rect.center();
                    spots.push((cx, *floor, cz));
                }
                Piece::Temple(t) if matches!(epoch, Epoch::Past(_)) => spots.extend(t.past_light_spots()),
                _ => continue,
            }
            for (x, y, z) in spots {
                if !area.contains(x, z) {
                    continue;
                }
                if let Some(block) = self.block_in(epoch, x, y, z, ground(x, z))
                    && block.light() > 0
                {
                    found.push((x, y, z, block));
                }
            }
        }
        found
    }

    /// Altitudes que le plan peut changer dans la colonne (x, z) (vide s'il n'y touche pas)
    pub fn span(&self, x: i32, z: i32, ground: i32) -> Range<i32> {
        if !self.bounds.contains(x, z) {
            return 0..0;
        }
        self.pieces_at(x, z).map(|p| p.span(ground)).reduce(|a, b| a.start.min(b.start)..a.end.max(b.end)).unwrap_or(0..0)
    }

    /// La colonne est sous une pièce du plan, ou à moins de `margin` colonnes d'une pièce (là où
    /// rien d'autre, un arbre par exemple, ne devrait pousser)
    pub fn occupies(&self, x: i32, z: i32, margin: i32) -> bool {
        if !self.bounds.expand(margin).contains(x, z) {
            return false;
        }
        let index = self.index();
        let near = Rect::around(x, z, margin);
        for tz in near.z0.div_euclid(INDEX_TILE)..=(near.z1 - 1).div_euclid(INDEX_TILE) {
            for tx in near.x0.div_euclid(INDEX_TILE)..=(near.x1 - 1).div_euclid(INDEX_TILE) {
                if index
                    .tile(tx * INDEX_TILE, tz * INDEX_TILE)
                    .iter()
                    .any(|&i| self.pieces[i as usize].rect().expand(margin).contains(x, z))
                {
                    return true;
                }
            }
        }
        false
    }

    /// Culture du `n`-ième habitant : celle de la ville le plus souvent (`culture::NATIVE_SHARE`),
    /// parfois une autre. Ne dépend que de l'établissement et de `n`. Des ruines n'ont pas
    /// d'habitants : on y prend des Humains.
    pub(crate) fn resident_culture(&self, n: u64) -> Culture {
        let home = self.culture.unwrap_or(Culture::Humains);
        let seed = mix(n ^ ((face_index(self.face) as u64) << 56) ^ 0x4AB1_7A47);
        let h = hash2(seed, self.center.0, self.center.1);
        home.resident(unit(h), unit(mix(h ^ 0x07E5)))
    }
}

pub(in crate::structures) type MemoryCells = Vec<OnceLock<Option<Box<MemoryCity>>>>;

/// Les établissements d'une planète, case par case, dessinés à la première lecture
#[derive(Debug)]
pub struct StructureMap {
    pub(in crate::structures) cells: Vec<OnceLock<Option<Box<Settlement>>>>,
    /// Les régions réservées au village de chaque race (`plan_pins`)
    pub(in crate::structures) pins: OnceLock<Vec<Pin>>,
    /// Case de la ville ou du village de chaque région (s'il y en a un)
    pub(in crate::structures) hosts: Vec<OnceLock<Option<(i32, i32)>>>,
    /// La région de la capitale de la planète (`plan_capital`)
    pub(in crate::structures) capital: OnceLock<Option<Capital>>,
    /// Les villes-souvenirs des temples, case par case, pour chaque peuple qui peut les tenir dans
    /// la vision (dessinées à la première lecture dans le passé)
    pub(in crate::structures) memories: Vec<OnceLock<MemoryCells>>,
}

/// La capitale de la planète : la seule, posée dans la case `cell` de sa région
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Capital {
    pub face: PlanetFace,
    pub region: (i32, i32),
    pub cell: (i32, i32),
}

impl Default for StructureMap {
    fn default() -> Self {
        Self::new()
    }
}

impl StructureMap {
    pub fn new() -> Self {
        Self {
            cells: (0..6 * CELLS_PER_FACE * CELLS_PER_FACE).map(|_| OnceLock::new()).collect(),
            pins: OnceLock::new(),
            hosts: (0..6 * REGIONS_PER_FACE * REGIONS_PER_FACE).map(|_| OnceLock::new()).collect(),
            capital: OnceLock::new(),
            memories: Culture::ALL.iter().map(|_| OnceLock::new()).collect(),
        }
    }

    /// La capitale de la planète, choisie à la première lecture
    pub fn capital(&self, generator: &PlanetWorldGenerator) -> Option<Capital> {
        *self.capital.get_or_init(|| plan_capital(generator))
    }

    /// Les régions réservées au village de chaque race, calculées à la première lecture
    pub(crate) fn pins(&self, generator: &PlanetWorldGenerator) -> &[Pin] {
        self.pins.get_or_init(|| plan_pins(generator))
    }

    pub(in crate::structures) fn cell_index(face: PlanetFace, cx: i32, cz: i32) -> Option<usize> {
        if !(0..CELLS_PER_FACE).contains(&cx) || !(0..CELLS_PER_FACE).contains(&cz) {
            return None;
        }
        Some((face_index(face) * CELLS_PER_FACE * CELLS_PER_FACE + cz * CELLS_PER_FACE + cx) as usize)
    }

    /// L'établissement de la case (cx, cz) d'une face, s'il y en a un
    pub fn cell(&self, generator: &PlanetWorldGenerator, face: PlanetFace, cx: i32, cz: i32) -> Option<&Settlement> {
        let index = Self::cell_index(face, cx, cz)?;
        self.cells[index].get_or_init(|| plan_cell(generator, face, cx, cz).map(Box::new)).as_deref()
    }

    /// L'établissement dont le plan couvre la colonne (x, z) d'une face, s'il y en a un
    pub fn at(&self, generator: &PlanetWorldGenerator, face: PlanetFace, x: i32, z: i32) -> Option<&Settlement> {
        let (cx, cz) = (x.div_euclid(CELL), z.div_euclid(CELL));
        if let Some(settlement) = self.cell(generator, face, cx, cz)
            && settlement.bounds.contains(x, z)
        {
            return Some(settlement);
        }
        // Une ville déborde de sa case, jamais de sa région
        let town = self.region_settlement(generator, face, cx.div_euclid(REGION_CELLS), cz.div_euclid(REGION_CELLS))?;
        (town.kind == SettlementKind::Town && town.bounds.contains(x, z)).then_some(town)
    }

    /// Les établissements dont le plan touche le rectangle de colonnes `area` d'une face
    pub fn touching(&self, generator: &PlanetWorldGenerator, face: PlanetFace, area: Rect) -> Vec<&Settlement> {
        let mut found = Vec::new();
        for cz in area.z0.div_euclid(CELL)..=(area.z1 - 1).div_euclid(CELL) {
            for cx in area.x0.div_euclid(CELL)..=(area.x1 - 1).div_euclid(CELL) {
                if let Some(s) = self.cell(generator, face, cx, cz)
                    && s.bounds.intersects(&area)
                {
                    found.push(s);
                }
            }
        }
        // Les villes des régions touchées, qui débordent de leur case
        let region = |v: i32| v.div_euclid(CELL).div_euclid(REGION_CELLS);
        for rz in region(area.z0)..=region(area.z1 - 1) {
            for rx in region(area.x0)..=region(area.x1 - 1) {
                if let Some(town) = self.region_settlement(generator, face, rx, rz)
                    && town.kind == SettlementKind::Town
                    && town.bounds.intersects(&area)
                    && !found.iter().any(|s| std::ptr::eq(*s, town))
                {
                    found.push(town);
                }
            }
        }
        found
    }
}

impl StructureMap {
    /// La ville-souvenir du temple de la case (cx, cz) d'une face, tenue dans la vision par le
    /// peuple `holder`, s'il y a un temple dans la case
    pub fn memory_city(
        &self,
        generator: &PlanetWorldGenerator,
        face: PlanetFace,
        cx: i32,
        cz: i32,
        holder: Culture,
    ) -> Option<&MemoryCity> {
        let index = Self::cell_index(face, cx, cz)?;
        let k = Culture::ALL.iter().position(|&c| c == holder)?;
        let cells = self.memories[k].get_or_init(|| (0..self.cells.len()).map(|_| OnceLock::new()).collect());
        cells[index]
            .get_or_init(|| {
                let ruins = self.cell(generator, face, cx, cz).filter(|s| s.kind == SettlementKind::Ruins)?;
                let temple = ruins.pieces.iter().find_map(|p| match p {
                    Piece::Temple(t) => Some(*t),
                    _ => None,
                })?;
                memory_city::plan_memory_city(generator, face, temple, ruins.biome, holder).map(Box::new)
            })
            .as_deref()
    }

    /// La ville-souvenir tenue par `holder` qui prend la colonne (x, z) d'une face. Une ville ne
    /// déborde que sur les cases voisines de celle de son temple.
    pub(crate) fn memory_at(
        &self,
        generator: &PlanetWorldGenerator,
        face: PlanetFace,
        x: i32,
        z: i32,
        holder: Culture,
    ) -> Option<&MemoryCity> {
        let (cx, cz) = (x.div_euclid(CELL), z.div_euclid(CELL));
        for dz in -1..=1 {
            for dx in -1..=1 {
                if let Some(city) = self.memory_city(generator, face, cx + dx, cz + dz, holder)
                    && city.covers(x, z)
                {
                    return Some(city);
                }
            }
        }
        None
    }

    /// Les villes-souvenirs tenues par `holder` dont le plan touche le rectangle `area` d'une face
    pub(crate) fn memories_touching(
        &self,
        generator: &PlanetWorldGenerator,
        face: PlanetFace,
        area: Rect,
        holder: Culture,
    ) -> Vec<&MemoryCity> {
        let mut found = Vec::new();
        for cz in area.z0.div_euclid(CELL) - 1..=(area.z1 - 1).div_euclid(CELL) + 1 {
            for cx in area.x0.div_euclid(CELL) - 1..=(area.x1 - 1).div_euclid(CELL) + 1 {
                if let Some(city) = self.memory_city(generator, face, cx, cz, holder)
                    && city.settlement.bounds.intersects(&area)
                {
                    found.push(city);
                }
            }
        }
        found
    }

    /// La ville ou le village de la région (rx, rz) d'une face (régions de `REGION_CELLS` cases de
    /// côté), s'il y en a un
    pub fn region_settlement(&self, generator: &PlanetWorldGenerator, face: PlanetFace, rx: i32, rz: i32) -> Option<&Settlement> {
        if !(0..REGIONS_PER_FACE).contains(&rx) || !(0..REGIONS_PER_FACE).contains(&rz) {
            return None;
        }
        let index = (face_index(face) * REGIONS_PER_FACE * REGIONS_PER_FACE + rz * REGIONS_PER_FACE + rx) as usize;
        let host = self.hosts[index].get_or_init(|| {
            region_candidates(generator, face, rx, rz).into_iter().find(|&(cx, cz)| self.cell(generator, face, cx, cz).is_some())
        });
        host.and_then(|(cx, cz)| self.cell(generator, face, cx, cz))
    }
}

pub(crate) fn face_index(face: PlanetFace) -> i32 {
    PlanetFace::ALL.iter().position(|f| *f == face).unwrap_or(0) as i32
}
