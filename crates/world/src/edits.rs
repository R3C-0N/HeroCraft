//! Modifications du terrain par le joueur (blocs détruits ou posés).
//!
//! Le terrain est entièrement procédural : un chunk qu'aucun joueur n'a touché n'existe que dans le
//! générateur, et le maillage le recalcule à la demande. Un chunk modifié est copié une fois depuis le
//! générateur, puis ses blocs sont changés en place : il remplace alors le générateur partout où le
//! client lit le terrain (maillage, visée), et il est enregistré dans la sauvegarde du monde.

use std::collections::{BTreeSet, HashMap, HashSet};

use rustc_hash::FxHashMap;
use std::io;
use std::sync::{Arc, PoisonError, RwLock, RwLockReadGuard, RwLockWriteGuard};

use glam::DVec3;
use herocraft_common::{BlockAddress, BlockId, PlanetChunkCoord, PlanetFace};
use herocraft_voxel_engine::{CHUNK_SIZE, ChunkData, ChunkStorage};

use crate::caves::carvable_range;
use crate::generator::{ColumnSample, PlanetWorldGenerator};
use crate::vegetation::{Tree, VEGETATION_SPAN};

/// Chunks par arête de face du cube : LE réglage de la taille de la planète. Une face fait
/// `FACE_CHUNKS × 32` blocs de côté (256 : 8 192 blocs, ~26 min de marche d'une arête à l'autre).
/// Tout le reste en découle : rayon (`DEFAULT_PLANET_SCALE`), niveaux du QuadTree, cases de
/// structures, zones de créatures. Doit être une puissance de deux (le QuadTree divise par 2).
pub const FACE_CHUNKS: i32 = 256;
/// Blocs par arête de face du cube
pub const FACE_BLOCKS: i32 = FACE_CHUNKS * CHUNK_SIZE as i32;
/// Couches de chunks en altitude (celles que le maillage sait afficher)
pub const ALTITUDE_LAYERS: i32 = 17;
/// Hauteur du monde en blocs : aucun bloc n'est posé au-delà
pub const WORLD_HEIGHT: i32 = ALTITUDE_LAYERS * CHUNK_SIZE as i32;

/// Position d'un bloc sur la planète : face du cube, colonne (x le long de u, z le long de v,
/// de 0 à `FACE_BLOCKS`) et altitude y en blocs depuis le fond du monde
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct BlockPos {
    pub face: PlanetFace,
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

impl BlockPos {
    pub fn new(face: PlanetFace, x: i32, y: i32, z: i32) -> Self {
        Self { face, x, y, z }
    }

    /// Le bloc est sur la face et entre le fond et le plafond du monde
    pub fn is_valid(&self) -> bool {
        (0..FACE_BLOCKS).contains(&self.x) && (0..FACE_BLOCKS).contains(&self.z) && (0..WORLD_HEIGHT).contains(&self.y)
    }

    pub fn chunk_coord(&self) -> PlanetChunkCoord {
        let size = CHUNK_SIZE as i32;
        PlanetChunkCoord::new(self.face, self.x.div_euclid(size), self.z.div_euclid(size), self.y.div_euclid(size))
    }

    /// Coordonnées dans le chunk, dans l'ordre de `ChunkData::get_voxel` (x, y, z)
    pub fn local(&self) -> (u8, u8, u8) {
        let size = CHUNK_SIZE as i32;
        (self.x.rem_euclid(size) as u8, self.y.rem_euclid(size) as u8, self.z.rem_euclid(size) as u8)
    }
}

impl From<BlockPos> for BlockAddress {
    fn from(pos: BlockPos) -> Self {
        BlockAddress { face: pos.face, x: pos.x, y: pos.y, z: pos.z }
    }
}

impl From<BlockAddress> for BlockPos {
    fn from(addr: BlockAddress) -> Self {
        BlockPos::new(addr.face, addr.x, addr.y, addr.z)
    }
}

#[derive(Default)]
struct EditsInner {
    chunks: FxHashMap<PlanetChunkCoord, Arc<ChunkData>>,
    /// Couches modifiées de chaque colonne de chunks (face, x, y) : le maillage d'une colonne les lit
    layers: FxHashMap<(PlanetFace, i32, i32), BTreeSet<i32>>,
    /// Chunks modifiés depuis le dernier enregistrement
    dirty: HashSet<PlanetChunkCoord>,
}

/// Les chunks modifiés d'une planète, partagés entre le fil principal (qui modifie) et les fils de
/// maillage (qui lisent). Un chunk est un `Arc` : un maillage en cours garde la version qu'il a lue,
/// une modification en fait une copie sans attendre qu'il ait fini.
pub struct TerrainEdits {
    inner: RwLock<EditsInner>,
    storage: Option<ChunkStorage>,
}

impl TerrainEdits {
    /// Reprend les chunks modifiés enregistrés dans la sauvegarde
    pub fn new(storage: Option<ChunkStorage>) -> Self {
        let mut inner = EditsInner::default();
        if let Some(storage) = &storage {
            match storage.list_chunks() {
                Ok(coords) => {
                    for coord in coords {
                        match storage.load_chunk(&coord) {
                            Ok(Some(chunk)) => {
                                inner.layers.entry((coord.face, coord.x, coord.y)).or_default().insert(coord.altitude_layer);
                                inner.chunks.insert(coord, Arc::new(chunk));
                            }
                            Ok(None) => {}
                            Err(e) => log::warn!("Chunk modifié illisible {:?} : {}", coord, e),
                        }
                    }
                }
                Err(e) => log::warn!("Liste des chunks modifiés illisible : {}", e),
            }
            if !inner.chunks.is_empty() {
                log::info!("{} chunks modifiés repris de la sauvegarde.", inner.chunks.len());
            }
        }
        Self { inner: RwLock::new(inner), storage }
    }

    /// Chunks modifiés reçus d'ailleurs (le serveur, en multijoueur), sans sauvegarde locale
    pub fn from_chunks(chunks: impl IntoIterator<Item = (PlanetChunkCoord, ChunkData)>) -> Self {
        let mut inner = EditsInner::default();
        for (coord, chunk) in chunks {
            inner.layers.entry((coord.face, coord.x, coord.y)).or_default().insert(coord.altitude_layer);
            inner.chunks.insert(coord, Arc::new(chunk));
        }
        Self { inner: RwLock::new(inner), storage: None }
    }

    fn read_inner(&self) -> RwLockReadGuard<'_, EditsInner> {
        self.inner.read().unwrap_or_else(PoisonError::into_inner)
    }

    fn write_inner(&self) -> RwLockWriteGuard<'_, EditsInner> {
        self.inner.write().unwrap_or_else(PoisonError::into_inner)
    }

    /// Tous les chunks modifiés (pour les envoyer à un joueur qui se connecte)
    pub fn snapshot(&self) -> Vec<(PlanetChunkCoord, Arc<ChunkData>)> {
        let inner = self.read_inner();
        inner.chunks.iter().map(|(coord, chunk)| (*coord, chunk.clone())).collect()
    }

    /// Nombre de chunks modifiés
    pub fn len(&self) -> usize {
        self.read_inner().chunks.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Le chunk modifié à cette coordonnée, s'il y en a un
    pub fn chunk(&self, coord: &PlanetChunkCoord) -> Option<Arc<ChunkData>> {
        self.read_inner().chunks.get(coord).cloned()
    }

    /// Couches modifiées d'une colonne de chunks, de bas en haut
    pub fn edited_layers(&self, face: PlanetFace, chunk_x: i32, chunk_y: i32) -> Vec<i32> {
        self.read_inner().layers.get(&(face, chunk_x, chunk_y)).map(|layers| layers.iter().copied().collect()).unwrap_or_default()
    }

    /// Le bloc à cette position : celui du joueur s'il l'a modifié, sinon celui du générateur
    pub fn block(&self, generator: &PlanetWorldGenerator, pos: BlockPos) -> BlockId {
        if let Some(chunk) = self.chunk(&pos.chunk_coord()) {
            let (x, y, z) = pos.local();
            return chunk.get_voxel(x, y, z);
        }
        generator.block_at(pos.face, pos.x, pos.y, pos.z)
    }

    /// Remplace un bloc. Renvoie `false` sans rien changer si la position est hors du monde ou si le
    /// bloc y est déjà.
    pub fn set_block(&self, generator: &PlanetWorldGenerator, pos: BlockPos, block: BlockId) -> bool {
        self.set_block_with(pos, block, |coord| generator.generate_chunk(coord))
    }

    /// Comme `set_block`, le chunk d'origine étant fourni par `generate` s'il n'est pas encore
    /// modifié (le client le tire des colonnes qu'il a déjà échantillonnées pour le maillage)
    pub fn set_block_with<G>(&self, pos: BlockPos, block: BlockId, generate: G) -> bool
    where
        G: FnOnce(&PlanetChunkCoord) -> ChunkData,
    {
        if !pos.is_valid() {
            return false;
        }
        let coord = pos.chunk_coord();
        let (x, y, z) = pos.local();
        // Le chunk est généré hors du verrou : les fils de maillage continuent de lire pendant ce temps
        let generated = if self.chunk(&coord).is_none() { Some(generate(&coord)) } else { None };

        let mut inner = self.write_inner();
        let chunk = match (inner.chunks.get_mut(&coord), generated) {
            (Some(chunk), _) => chunk,
            (None, Some(chunk)) => inner.chunks.entry(coord).or_insert(Arc::new(chunk)),
            // Seul le fil principal modifie : un chunk présent à la lecture l'est encore ici
            (None, None) => return false,
        };
        if chunk.get_voxel(x, y, z) == block {
            // Un chunk tout juste copié du générateur sans changement n'est pas gardé
            if !inner.layers.get(&(coord.face, coord.x, coord.y)).is_some_and(|l| l.contains(&coord.altitude_layer)) {
                inner.chunks.remove(&coord);
            }
            return false;
        }
        Arc::make_mut(chunk).set_voxel(x, y, z, block);
        inner.layers.entry((coord.face, coord.x, coord.y)).or_default().insert(coord.altitude_layer);
        inner.dirty.insert(coord);
        true
    }

    /// Enregistre les chunks modifiés depuis le dernier appel. Renvoie leur nombre.
    pub fn flush(&self) -> io::Result<usize> {
        let Some(storage) = &self.storage else {
            return Ok(0);
        };
        let pending: Vec<(PlanetChunkCoord, Arc<ChunkData>)> = {
            let mut inner = self.write_inner();
            let dirty: Vec<PlanetChunkCoord> = inner.dirty.drain().collect();
            dirty.into_iter().filter_map(|c| inner.chunks.get(&c).map(|chunk| (c, chunk.clone()))).collect()
        };
        for (coord, chunk) in &pending {
            if let Err(e) = storage.save_chunk(coord, chunk) {
                // Rien n'est perdu : le chunk sera retenté au prochain enregistrement
                self.write_inner().dirty.insert(*coord);
                return Err(e);
            }
        }
        Ok(pending.len())
    }
}

/// Lecture du terrain bloc par bloc, pour la visée : les colonnes du générateur déjà échantillonnées
/// sont gardées, un rayon traversant une dizaine de blocs n'en échantillonne qu'une poignée.
pub struct TerrainQuery<'a> {
    generator: &'a PlanetWorldGenerator,
    edits: &'a TerrainEdits,
    columns: FxHashMap<(PlanetFace, i32, i32), ColumnSample>,
    /// Arbres des cases déjà regardées (`TREE_CELL` blocs de côté)
    trees: FxHashMap<(PlanetFace, i32, i32), Option<Tree>>,
    /// Blocs du générateur déjà lus (grottes et arbres compris, hors modifications)
    blocks: FxHashMap<BlockPos, BlockId>,
    /// Hauteurs où une construction change chaque colonne déjà regardée
    spans: FxHashMap<(PlanetFace, i32, i32), std::ops::Range<i32>>,
    /// Blocs du sol déjà testés : creusés par une grotte ou non
    caves: FxHashMap<BlockPos, bool>,
}

/// Au-delà, le cache des blocs générés repart de zéro (un bloc y tient en ~24 octets)
const MAX_CACHED_BLOCKS: usize = 1 << 18;

/// Ce que `TerrainQuery` a déjà lu du générateur, gardé d'une image à l'autre : colonnes et arbres
/// ne dépendent que de la graine, jamais des modifications du terrain. Hachage FxHash : les clés
/// sont des entiers, le SipHash de la bibliothèque standard y coûtait plusieurs fois plus cher.
#[derive(Default)]
pub struct QueryCache {
    columns: FxHashMap<(PlanetFace, i32, i32), ColumnSample>,
    trees: FxHashMap<(PlanetFace, i32, i32), Option<Tree>>,
    blocks: FxHashMap<BlockPos, BlockId>,
    spans: FxHashMap<(PlanetFace, i32, i32), std::ops::Range<i32>>,
    caves: FxHashMap<BlockPos, bool>,
}

impl QueryCache {
    /// Nombre de colonnes gardées
    pub fn len(&self) -> usize {
        self.columns.len()
    }

    pub fn is_empty(&self) -> bool {
        self.columns.is_empty()
    }

    pub fn clear(&mut self) {
        self.columns.clear();
        self.trees.clear();
        self.blocks.clear();
        self.spans.clear();
        self.caves.clear();
    }
}

impl<'a> TerrainQuery<'a> {
    pub fn new(generator: &'a PlanetWorldGenerator, edits: &'a TerrainEdits) -> Self {
        Self {
            generator,
            edits,
            columns: FxHashMap::default(),
            trees: FxHashMap::default(),
            blocks: FxHashMap::default(),
            spans: FxHashMap::default(),
            caves: FxHashMap::default(),
        }
    }

    /// Reprend des colonnes et des arbres déjà échantillonnés (cache gardé d'une image à l'autre)
    pub fn with_columns(generator: &'a PlanetWorldGenerator, edits: &'a TerrainEdits, cache: QueryCache) -> Self {
        let QueryCache { columns, trees, mut blocks, mut spans, mut caves } = cache;
        if blocks.len() > MAX_CACHED_BLOCKS {
            blocks.clear();
        }
        if caves.len() > MAX_CACHED_BLOCKS {
            caves.clear();
        }
        if spans.len() > MAX_CACHED_BLOCKS / 8 {
            spans.clear();
        }
        Self { generator, edits, columns, trees, blocks, spans, caves }
    }

    pub fn into_columns(self) -> QueryCache {
        QueryCache { columns: self.columns, trees: self.trees, blocks: self.blocks, spans: self.spans, caves: self.caves }
    }

    /// `structure_span` du générateur, gardé par colonne
    fn structure_span(&mut self, column: &ColumnSample, face: PlanetFace, x: i32, z: i32) -> std::ops::Range<i32> {
        let generator = self.generator;
        self.spans.entry((face, x, z)).or_insert_with(|| generator.structure_span(column, face, x, z)).clone()
    }

    /// `is_cave` du générateur, gardé par bloc
    fn is_cave(&mut self, column: &ColumnSample, face: PlanetFace, x: i32, y: i32, z: i32) -> bool {
        let generator = self.generator;
        *self.caves.entry(BlockPos::new(face, x, y, z)).or_insert_with(|| generator.is_cave(column, face, x, y, z))
    }

    fn column(&mut self, face: PlanetFace, x: i32, z: i32) -> &ColumnSample {
        let generator = self.generator;
        self.columns.entry((face, x, z)).or_insert_with(|| generator.sample_block_column(face, x, z))
    }

    /// Échantillon du générateur pour la colonne (x, z) : relief, biome
    pub fn column_sample(&mut self, face: PlanetFace, x: i32, z: i32) -> ColumnSample {
        *self.column(face, x, z)
    }

    pub fn block(&mut self, pos: BlockPos) -> BlockId {
        if let Some(chunk) = self.edits.chunk(&pos.chunk_coord()) {
            let (x, y, z) = pos.local();
            return chunk.get_voxel(x, y, z);
        }
        if let Some(&block) = self.blocks.get(&pos) {
            return block;
        }
        let block = self.generated_block(pos);
        self.blocks.insert(pos, block);
        block
    }

    /// Bloc posé par le générateur (relief, grottes, végétation), sans les modifications
    fn generated_block(&mut self, pos: BlockPos) -> BlockId {
        let generator = self.generator;
        let column = *self.column(pos.face, pos.x, pos.z);
        let block = generator.column_block_without_vegetation(&column, pos.face, pos.x, pos.y, pos.z);
        if !block.is_air() || (pos.y as f64) < column.elevation.floor() {
            return block;
        }
        let (face, trees) = (pos.face, &mut self.trees);
        generator.vegetation_block(&column, face, pos.x, pos.y, pos.z, |cx, cz| {
            *trees.entry((face, cx, cz)).or_insert_with(|| generator.tree_in_cell(face, cx, cz))
        })
    }

    /// Altitude juste au-dessus du plus haut bloc d'arbre de la colonne (x, z), 0 sans arbre
    fn tree_top(&mut self, face: PlanetFace, x: i32, z: i32) -> i32 {
        let (generator, trees) = (self.generator, &mut self.trees);
        generator.column_tree_top(x, z, &mut |cx, cz| *trees.entry((face, cx, cz)).or_insert_with(|| generator.tree_in_cell(face, cx, cz)))
    }

    /// Bloc d'arbre porteur (tronc, feuillage, cactus) en (x, y, z), hors modifications
    fn tree_supports(&mut self, face: PlanetFace, x: i32, y: i32, z: i32) -> bool {
        let (generator, trees) = (self.generator, &mut self.trees);
        generator
            .column_tree_block(x, y, z, &mut |cx, cz| *trees.entry((face, cx, cz)).or_insert_with(|| generator.tree_in_cell(face, cx, cz)))
            .is_some_and(|b| b.is_solid())
    }

    /// Altitude (en blocs) du dessus du plus haut bloc porteur de la colonne (x, z) parmi les blocs
    /// d'altitude ≤ `from_y`. Tout bloc solide porte, l'eau aussi : on marche sur la mer. Les
    /// herbes, les fleurs et la torche, qu'on traverse, ne portent pas.
    /// Les couches jamais modifiées sont sautées d'un coup, la recherche ne descend bloc par bloc
    /// que dans les chunks modifiés et à travers les grottes.
    pub fn support_top(&mut self, face: PlanetFace, x: i32, z: i32, from_y: i32) -> i32 {
        let column = *self.column(face, x, z);
        let ground_top = column.elevation.floor() as i32;
        let natural_top = ground_top.max(crate::generator::SEA_LEVEL_BLOCKS.ceil() as i32);
        let caves = carvable_range(&column);
        // Altitudes où une ville, un village ou des ruines changent la colonne : lues bloc par bloc
        let built = self.structure_span(&column, face, x, z);
        // Arbres de la colonne : leurs blocs portent aussi (mais pas les herbes et les fleurs)
        let tree_top = if column.elevation.floor() >= crate::generator::SEA_LEVEL_BLOCKS {
            self.tree_top(face, x, z).min(ground_top + VEGETATION_SPAN)
        } else {
            0
        };
        let mut y = from_y.min(WORLD_HEIGHT - 1);
        while y >= 0 {
            let pos = BlockPos::new(face, x, y, z);
            if let Some(chunk) = self.edits.chunk(&pos.chunk_coord()) {
                let (lx, ly, lz) = pos.local();
                if bears(chunk.get_voxel(lx, ly, lz)) {
                    return y + 1;
                }
                y -= 1;
            } else if built.contains(&y) {
                if bears(self.generator.column_block(&column, face, x, y, z)) {
                    return y + 1;
                }
                y -= 1;
            } else if y < natural_top {
                // Sol naturel : porteur, sauf là où une grotte l'a creusé
                if y < ground_top && caves.contains(&y) && self.is_cave(&column, face, x, y, z) {
                    y -= 1;
                } else {
                    return y + 1;
                }
            } else if y < tree_top {
                // Dans la hauteur d'un arbre : bloc par bloc
                if self.tree_supports(face, x, y, z) {
                    return y + 1;
                }
                y -= 1;
            } else {
                // Couche intacte et vide au-dessus du relief : passage au plus haut bloc utile en dessous
                let layer_base = y.div_euclid(CHUNK_SIZE as i32) * CHUNK_SIZE as i32;
                let next = (natural_top.max(tree_top) - 1).max(layer_base - 1);
                // Sans sauter par-dessus le haut d'une construction
                y = if !built.is_empty() && built.end - 1 > next && built.end - 1 < y { built.end - 1 } else { next };
            }
        }
        // Sous l'altitude 0, tout est roche
        0
    }
}

/// Le bloc porte ce qui se tient dessus (`TerrainQuery::support_top`) : solide, ou liquide
pub fn bears(block: BlockId) -> bool {
    block.is_solid() || block.is_liquid()
}

/// Géométrie des blocs sur la sphère : un bloc (x, y, z) d'une face occupe les directions de la
/// face entre u = -1 + x·pas et u + pas (de même en v avec z), entre les rayons R + y·h et R + (y+1)·h,
/// h étant la largeur d'un bloc au centre de la face. C'est exactement le volume que dessine le
/// maillage voxel.
#[derive(Debug, Clone, Copy)]
pub struct BlockGeometry {
    pub base_radius: f64,
    pub block_height: f64,
}

impl BlockGeometry {
    pub fn new(base_radius: f64) -> Self {
        let voxel_span_uv = 2.0 / FACE_BLOCKS as f64;
        Self { base_radius, block_height: base_radius * std::f64::consts::FRAC_PI_4 * voxel_span_uv }
    }

    /// Coin (x, y, z) de la grille d'une face, en coordonnées continues de blocs
    pub fn corner(&self, face: PlanetFace, x: f64, y: f64, z: f64) -> DVec3 {
        let voxel_span_uv = 2.0 / FACE_BLOCKS as f64;
        let dir = face.uv_to_sphere_direction(-1.0 + x * voxel_span_uv, -1.0 + z * voxel_span_uv);
        dir * (self.base_radius + y * self.block_height)
    }

    /// Les 8 coins d'un bloc : bit 0 = x + 1, bit 1 = y + 1, bit 2 = z + 1
    pub fn block_corners(&self, pos: BlockPos) -> [DVec3; 8] {
        std::array::from_fn(|i| {
            let (dx, dy, dz) = ((i & 1) as f64, ((i >> 1) & 1) as f64, ((i >> 2) & 1) as f64);
            self.corner(pos.face, pos.x as f64 + dx, pos.y as f64 + dy, pos.z as f64 + dz)
        })
    }

    /// Le bloc qui contient un point de l'espace (`None` au centre de la planète)
    pub fn block_at_point(&self, p: DVec3) -> Option<BlockPos> {
        self.locate(p).map(|(pos, _)| pos)
    }

    /// Le bloc qui contient un point, et la place du point dans le bloc (de 0 à 1 en x, y, z)
    pub fn locate(&self, p: DVec3) -> Option<(BlockPos, [f64; 3])> {
        let r = p.length();
        if r < 1e-9 {
            return None;
        }
        let (face, u, v) = PlanetFace::sphere_direction_to_face_uv(p / r);
        let to_grid = |t: f64| ((t + 1.0) * 0.5 * FACE_BLOCKS as f64).clamp(0.0, FACE_BLOCKS as f64 - 1e-9);
        let (gx, gz) = (to_grid(u), to_grid(v));
        let gy = (r - self.base_radius) / self.block_height;
        let pos = BlockPos::new(face, gx.floor() as i32, gy.floor() as i32, gz.floor() as i32);
        Some((pos, [gx.fract(), gy - gy.floor(), gz.fract()]))
    }
}

/// Bloc touché par un rayon
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RayHit {
    /// Le bloc solide touché
    pub block: BlockPos,
    /// Le bloc vide juste avant, contre la face touchée : là où un bloc posé irait
    pub before: Option<BlockPos>,
    /// Distance de l'origine au point d'entrée dans le bloc
    pub distance: f64,
}

/// Lance un rayon depuis `origin` dans la direction `dir` (unitaire) et renvoie le premier bloc
/// visé à moins de `max_distance` : `target` donne le bloc d'une place s'il peut l'être, et le rayon
/// le touche en entrant dans sa matière (les pavés d'une dalle, d'un escalier).
///
/// Les blocs sont courbes (leurs faces latérales sont des plans passant par le centre de la
/// planète, leurs dessus des calottes) : pas de traversée de grille exacte possible, le rayon est
/// donc avancé par pas d'un dixième de bloc, puis le point d'entrée est affiné par dichotomie.
pub fn raycast_blocks<F>(geometry: &BlockGeometry, origin: DVec3, dir: DVec3, max_distance: f64, mut target: F) -> Option<RayHit>
where
    F: FnMut(BlockPos) -> Option<BlockId>,
{
    let step = geometry.block_height * 0.1;
    let mut block_cache: HashMap<BlockPos, Option<BlockId>> = HashMap::new();
    let mut solid_at = |t: f64| -> Option<(BlockPos, bool)> {
        let (pos, local) = geometry.locate(origin + dir * t)?;
        let block = *block_cache.entry(pos).or_insert_with(|| if pos.is_valid() { target(pos) } else { None });
        Some((pos, block.is_some_and(|b| b.contains(local))))
    };

    // Départ dans un bloc solide (caméra dans la roche) : il est visé tel quel
    if let Some((start, true)) = solid_at(0.0) {
        return Some(RayHit { block: start, before: None, distance: 0.0 });
    }

    let mut previous_t = 0.0;
    let mut t = step;
    while t <= max_distance + step {
        let t_clamped = t.min(max_distance);
        if let Some((_, true)) = solid_at(t_clamped) {
            // Entrée entre previous_t (vide) et t (solide) : dichotomie jusqu'au millième de bloc
            let (mut lo, mut hi) = (previous_t, t_clamped);
            while hi - lo > geometry.block_height * 1e-3 {
                let mid = 0.5 * (lo + hi);
                match solid_at(mid) {
                    Some((_, true)) => hi = mid,
                    _ => lo = mid,
                }
            }
            let (block, _) = solid_at(hi)?;
            // La place libre devant : la case traversée juste avant celle du bloc (dans une forme,
            // le rayon a pu entrer dans la case par sa partie vide)
            let mut back = lo;
            while back > 0.0 && solid_at(back).is_some_and(|(pos, _)| pos == block) {
                back -= geometry.block_height * 0.05;
            }
            let before = solid_at(back.max(0.0)).filter(|(_, solid)| !solid).map(|(pos, _)| pos).filter(|pos| *pos != block);
            return Some(RayHit { block, before, distance: hi });
        }
        if t_clamped >= max_distance {
            break;
        }
        previous_t = t_clamped;
        t += step;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cubed_sphere::PlanetDescriptor;

    fn generator() -> PlanetWorldGenerator {
        PlanetWorldGenerator::new(PlanetDescriptor { seed: 2026, ..Default::default() })
    }

    #[test]
    fn block_at_matches_generated_chunk() {
        let generator = generator();
        let coord = PlanetChunkCoord::new(PlanetFace::PosZ, 13, 17, 3);
        let chunk = generator.generate_chunk(&coord);
        for &(x, y, z) in &[(0u8, 0u8, 0u8), (5, 4, 9), (31, 31, 31), (16, 12, 3), (2, 20, 30)] {
            let pos = BlockPos::new(coord.face, coord.x * 32 + x as i32, coord.altitude_layer * 32 + y as i32, coord.y * 32 + z as i32);
            assert_eq!(pos.chunk_coord(), coord);
            assert_eq!(pos.local(), (x, y, z));
            assert_eq!(generator.block_at(pos.face, pos.x, pos.y, pos.z), chunk.get_voxel(x, y, z), "{:?}", pos);
        }
    }

    #[test]
    fn set_block_copies_the_chunk_then_changes_one_block() {
        let generator = generator();
        let edits = TerrainEdits::new(None);
        let pos = BlockPos::new(PlanetFace::PosX, 500, 140, 600);
        let neighbour = BlockPos::new(PlanetFace::PosX, 501, 140, 600);
        let before = edits.block(&generator, neighbour);

        assert!(edits.set_block(&generator, pos, BlockId::STONE) || generator.block_at(pos.face, pos.x, pos.y, pos.z) == BlockId::STONE);
        assert_eq!(edits.block(&generator, pos), BlockId::STONE);
        assert_eq!(edits.block(&generator, neighbour), before, "le reste du chunk est celui du générateur");
        assert!(!edits.set_block(&generator, pos, BlockId::STONE), "rien ne change, rien n'est signalé");
        assert!(edits.set_block(&generator, pos, BlockId::AIR));
        assert_eq!(edits.edited_layers(PlanetFace::PosX, 15, 18), vec![4]);
        assert!(!edits.set_block(&generator, BlockPos::new(PlanetFace::PosX, 0, WORLD_HEIGHT, 0), BlockId::STONE));
    }

    #[test]
    fn edits_survive_a_save_and_reload() {
        let dir = std::env::temp_dir().join("herocraft_test_terrain_edits");
        let _ = std::fs::remove_dir_all(&dir);
        let generator = generator();
        let pos = BlockPos::new(PlanetFace::NegY, 100, 300, 900);
        {
            let edits = TerrainEdits::new(Some(ChunkStorage::new(&dir).unwrap()));
            edits.set_block(&generator, pos, BlockId::STONE);
            assert_eq!(edits.flush().unwrap(), 1);
            assert_eq!(edits.flush().unwrap(), 0);
        }
        let edits = TerrainEdits::new(Some(ChunkStorage::new(&dir).unwrap()));
        assert_eq!(edits.len(), 1);
        assert_eq!(edits.block(&generator, pos), BlockId::STONE);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn support_top_matches_a_block_by_block_scan() {
        let generator = generator();
        let edits = TerrainEdits::new(None);
        let (face, x, z) = (PlanetFace::PosZ, 430, 610);
        let naive = |edits: &TerrainEdits, from_y: i32| {
            (0..=from_y.min(WORLD_HEIGHT - 1))
                .rev()
                .find(|&y| bears(edits.block(&generator, BlockPos::new(face, x, y, z))))
                .map_or(0, |y| y + 1)
        };
        let surface = TerrainQuery::new(&generator, &edits).support_top(face, x, z, WORLD_HEIGHT - 1);
        // Un trou de 3 blocs, un bloc flottant au-dessus et un autre en couche haute
        for dy in 1..=3 {
            edits.set_block(&generator, BlockPos::new(face, x, surface - dy, z), BlockId::AIR);
        }
        edits.set_block(&generator, BlockPos::new(face, x, surface + 4, z), BlockId::STONE);
        edits.set_block(&generator, BlockPos::new(face, x, 400, z), BlockId::STONE);
        let mut query = TerrainQuery::new(&generator, &edits);
        for from_y in [WORLD_HEIGHT - 1, 399, surface + 10, surface + 4, surface + 3, surface, surface - 2, surface - 4, 20, 0, -3] {
            assert_eq!(query.support_top(face, x, z, from_y), naive(&edits, from_y), "depuis {}", from_y);
        }
    }

    /// Une colonne de la face -Z (graine 42) avec une grotte sous la surface : (x, z, altitude d'un bloc creusé)
    fn column_with_cave(generator: &PlanetWorldGenerator) -> (i32, i32, i32) {
        let face = PlanetFace::NegZ;
        let center = FACE_BLOCKS / 2;
        for z in (center - 1500..center + 1500).step_by(7) {
            for x in (center - 1500..center + 1500).step_by(7) {
                let column = generator.sample_block_column(face, x, z);
                let top = column.elevation.floor() as i32;
                if let Some(y) = (top - 40..top - 6).find(|&y| generator.is_cave(&column, face, x, y, z)) {
                    return (x, z, y);
                }
            }
        }
        panic!("aucune grotte trouvée");
    }

    #[test]
    fn caves_are_the_same_in_chunks_and_single_blocks() {
        let generator = PlanetWorldGenerator::new(PlanetDescriptor::default());
        let (x, z, y) = column_with_cave(&generator);
        let pos = BlockPos::new(PlanetFace::NegZ, x, y, z);
        let coord = pos.chunk_coord();
        let chunk = generator.generate_chunk(&coord);
        assert!(chunk.get_voxel(pos.local().0, pos.local().1, pos.local().2).is_air());
        let mut cave_blocks = 0;
        for lz in 0..32u8 {
            for lx in 0..32u8 {
                let column = generator.sample_block_column(coord.face, coord.x * 32 + lx as i32, coord.y * 32 + lz as i32);
                for ly in 0..32u8 {
                    let (bx, by, bz) = (coord.x * 32 + lx as i32, coord.altitude_layer * 32 + ly as i32, coord.y * 32 + lz as i32);
                    let block = generator.column_block(&column, coord.face, bx, by, bz);
                    assert_eq!(block, chunk.get_voxel(lx, ly, lz), "({bx}, {by}, {bz})");
                    cave_blocks += (block.is_air() && (by as f64) < column.elevation.floor()) as usize;
                }
            }
        }
        assert!(cave_blocks > 10, "le chunk doit être traversé par une grotte ({cave_blocks} blocs)");
    }

    #[test]
    fn support_top_goes_down_into_caves() {
        let generator = PlanetWorldGenerator::new(PlanetDescriptor::default());
        let edits = TerrainEdits::new(None);
        let face = PlanetFace::NegZ;
        let (x, z, cave_y) = column_with_cave(&generator);
        let naive = |from_y: i32| {
            (0..=from_y.min(WORLD_HEIGHT - 1))
                .rev()
                .find(|&y| bears(edits.block(&generator, BlockPos::new(face, x, y, z))))
                .map_or(0, |y| y + 1)
        };
        let mut query = TerrainQuery::new(&generator, &edits);
        // Debout dans la grotte : le sol est son plancher, pas la surface au-dessus
        let floor = query.support_top(face, x, z, cave_y);
        assert!(floor <= cave_y, "sol {} au-dessus du bloc creusé {}", floor, cave_y);
        for from_y in (0..WORLD_HEIGHT).step_by(7).chain(cave_y - 3..cave_y + 3) {
            assert_eq!(query.support_top(face, x, z, from_y), naive(from_y), "depuis {}", from_y);
        }
    }

    #[test]
    fn block_at_point_inverts_corners() {
        let geometry = BlockGeometry::new(50.0);
        for face in PlanetFace::ALL {
            for &(x, y, z) in &[(0, 0, 0), (511, 120, 7), (1023, 300, 1023), (40, 99, 800)] {
                let pos = BlockPos::new(face, x, y, z);
                let corners = geometry.block_corners(pos);
                let centre = corners.iter().fold(DVec3::ZERO, |a, c| a + *c) / 8.0;
                assert_eq!(geometry.block_at_point(centre), Some(pos));
            }
        }
    }

    #[test]
    fn raycast_hits_the_first_solid_block_and_the_face_before_it() {
        let geometry = BlockGeometry::new(50.0);
        let face = PlanetFace::PosY;
        // Sol plat à y < 100 ; le rayon part de trois blocs au-dessus et vise droit vers le bas
        let column = BlockPos::new(face, 300, 0, 400);
        let corners = geometry.block_corners(BlockPos { y: 103, ..column });
        let origin = corners.iter().fold(DVec3::ZERO, |a, c| a + *c) / 8.0;
        let hit =
            raycast_blocks(&geometry, origin, -origin.normalize(), 10.0 * geometry.block_height, |p| (p.y < 100).then_some(BlockId::STONE))
                .unwrap();
        assert_eq!(hit.block, BlockPos { y: 99, ..column });
        assert_eq!(hit.before, Some(BlockPos { y: 100, ..column }));
        assert!((hit.distance - 3.5 * geometry.block_height).abs() < 0.01 * geometry.block_height);

        // Trop loin : rien
        assert!(
            raycast_blocks(&geometry, origin, -origin.normalize(), 2.0 * geometry.block_height, |p| (p.y < 100).then_some(BlockId::STONE))
                .is_none()
        );

        // Un mur à x = 305 : visé de côté, le bloc d'avant est son voisin en x
        let side = geometry.corner(face, 302.5, 100.5, 400.5);
        let target = geometry.corner(face, 310.5, 100.5, 400.5);
        let hit = raycast_blocks(&geometry, side, (target - side).normalize(), 10.0 * geometry.block_height, |p| {
            (p.x >= 305).then_some(BlockId::STONE)
        })
        .unwrap();
        assert_eq!(hit.block, BlockPos::new(face, 305, 100, 400));
        assert_eq!(hit.before, Some(BlockPos::new(face, 304, 100, 400)));
    }
}
