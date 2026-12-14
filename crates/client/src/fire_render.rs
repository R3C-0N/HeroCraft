//! Flammes des feux : le feu de Doom (PlayStation) porté en 3D.
//!
//! Quelques variantes de feu sont simulées en permanence dans une grille de cellules d'un
//! seizième de bloc, la taille d'un texel (32 × 32 × 48) : chaque cellule reprend la chaleur de
//! celle du dessous, décalée par un bruit lisse qui monte avec les flammes, mêlée à ses voisines,
//! puis refroidie (plus vite loin de l'axe, et l'air aspiré ramène les flammes vers le milieu).
//! La source ne bouge pas : sa chaleur varie sur place, d'une braise à l'autre, ce qui fait naître
//! les langues de flamme à des endroits différents. La dérive et le hasard croissent avec la
//! hauteur : le pied reste en place, les pointes vacillent. La valeur affichée est une moyenne
//! glissante de la valeur simulée.
//!
//! Contre une paroi, les blocs en feu empilés font une seule flamme, qui part du plus bas et grandit
//! avec chaque bloc au-dessus. Sous un plafond, le feu de Doom tourne à plat : une nappe fine qui
//! s'étale du milieu vers les bords, plus épaisse là où elle est plus chaude.
//!
//! Pour rester léger : la simulation ne parcourt, couche par couche, que la boîte qui entoure la
//! chaleur de la couche du dessous, et coupe toute chaleur sous le seuil visible ; le bruit est
//! tiré sur une grille quatre fois plus lâche. Chaque variante est maillée en ne gardant que les
//! faces qui donnent sur l'extérieur, en sommets de 8 octets, et en trois finesses : au texel
//! près pour les feux proches, au huitième puis au quart de bloc plus loin. Les feux hors du
//! champ de vision ne sont pas envoyés. Chaque feu du monde en est
//! une copie instanciée (variante et quart de tour tirés de sa position), posée dans le repère
//! de son bloc, grandie ou rapetissée selon sa taille. Le GPU fait une requête par variante et
//! par finesse, quel que soit le nombre de feux.
//!
//! Les feux éclairent aussi les alentours : regroupés par paquets de quelques blocs, les plus
//! forts près de l'œil prennent les places libres des lumières des sorts (`spell_lights`).

use std::ops::Range;

use glam::{DVec3, Mat4, Vec3, Vec4};
use herocraft_common::{FIRE_INSIDE, FireState};

/// Numéro donné aux flammes qui sortent du bloc lui-même, à côté des six faces
const FIRE_INSIDE_FACE: usize = 6;
use herocraft_world::{BlockGeometry, BlockPos};

use crate::post;

/// Variantes simulées : au sol (les flammes montent d'un carré), puis contre une paroi (elles
/// partent de toute sa hauteur et la lèchent en montant), puis sous un plafond (une nappe)
const FLOOR_VARIANTS: usize = 4;
const WALL_VARIANTS: usize = 2;
const CEILING_VARIANT: usize = FLOOR_VARIANTS + WALL_VARIANTS;
const VARIANTS: usize = CEILING_VARIANT + 1;
/// Épaisseur la plus forte d'une nappe de plafond, en cellules
const CEILING_THICKNESS: usize = 4;
/// Rayon de la source d'une nappe de plafond, en cellules
const CEILING_SOURCE: f32 = 5.0;
/// Refroidissement moyen par pas vers le bord d'une nappe de plafond
const CEILING_COOLING: f32 = 3.6;
/// Hauteur gagnée par une flamme de paroi pour chaque bloc en feu au-dessus du premier
const WALL_STACK_GROWTH: f32 = 0.5;
/// Paroi d'une variante murale : le plan x = `WALL_X` (côté x < `WALL_X` : la matière du bloc)
const WALL_X: usize = 8;
/// Épaisseur de la source contre la paroi, en cellules, et sa hauteur (le bloc)
const WALL_SOURCE: usize = 2;
const WALL_HEIGHT: usize = 16;
/// Force de la source d'une paroi, par rapport à la chaleur la plus forte
const WALL_HEAT: f32 = 0.9;
/// Côtés de la grille, en cellules (x, z) et hauteur
const W: usize = 32;
const D: usize = 32;
const H: usize = 48;
const CELLS: usize = W * D * H;
/// Cellules par bloc : une par texel
const CELLS_PER_BLOCK: f64 = 16.0;
/// Le combustible : le carré du milieu, d'un bloc de côté
const SOURCE: Range<usize> = 8..24;
/// Fréquence du bruit qui fait varier la chaleur de la source, par cellule et par pas
const SOURCE_NOISE: f32 = 0.18;
const SOURCE_NOISE_SPEED: f32 = 0.12;
/// Chaleur de la source la plus faible, par rapport à la plus forte
const SOURCE_LOW: f32 = 0.55;
/// Hauteur, en cellules, où la dérive et le hasard atteignent leur pleine force (sous elle, le
/// pied du feu reste en place)
const CALM_FOOT: f32 = 12.0;
/// Pas de la grille du bruit, en cellules
const NOISE_STEP: usize = 4;
const NW: usize = W / NOISE_STEP + 1;
const ND: usize = D / NOISE_STEP + 1;
const NH: usize = H / NOISE_STEP + 1;
/// Chaleur au plus fort (37 couleurs, comme le feu de Doom)
const MAX_HEAT: f32 = 36.0;
/// Pas de simulation par seconde
const SIM_HZ: f32 = 15.0;
/// Finesses des maillages : côté d'un cube (en cellules), faces au plus par variante, et distance
/// (en blocs) jusqu'où un feu est dessiné avec
const LODS: [(usize, usize, f64); 3] = [(1, 16_000, 14.0), (2, 6_000, 36.0), (4, 2_000, DRAW_DISTANCE_BLOCKS)];
const LOD_COUNT: usize = LODS.len();
/// Maillages : un par finesse et par variante (`lod * VARIANTS + variante`)
const MESHES: usize = LOD_COUNT * VARIANTS;
/// Faces au plus dans un maillage (le plus fin)
const MAX_FACES: usize = LODS[0].1;
/// Feux dessinés au plus
const MAX_INSTANCES: usize = 16_384;
/// Au-delà, en blocs, un feu n'est pas dessiné
const DRAW_DISTANCE_BLOCKS: f64 = 192.0;
/// Rayon d'un feu autour du milieu de ses flammes, en blocs, pour savoir s'il est dans le champ
const CULL_RADIUS_BLOCKS: f32 = 2.0;
/// Côté, en blocs, des paquets de feux qui font une seule lumière
const LIGHT_CLUSTER_BLOCKS: f64 = 6.0;
/// Portée de la lumière d'un feu seul, et en plus par feu du paquet (racine), en blocs
const LIGHT_BLOCKS: f32 = 7.0;
const LIGHT_BLOCKS_PER_FIRE: f32 = 1.5;
/// Couleur de la lumière des flammes, et sa force pour un feu seul
const LIGHT_COLOR: [f32; 3] = [1.0, 0.55, 0.22];
const LIGHT_POWER: f32 = 0.9;

// Réglages, repris du banc d'essai de l'artefact « Feu Doom en 3D », ramenés au seizième de bloc
/// Seuil d'affichage : une cellule plus froide ne se voit pas (et la simulation la coupe)
const THRESHOLD: f32 = 12.0;
/// Refroidissement moyen par cellule montée
const COOLING: f32 = 0.3;
/// Refroidissement en plus loin de l'axe
const EDGE_COOLING: f32 = 0.35;
/// Part de la moyenne des voisins du dessous
const DIFFUSION: f32 = 0.12;
/// Part de l'ancienne valeur dans la valeur affichée
const SMOOTHING: f32 = 0.5;
/// Part du bruit lisse (le reste : du hasard pur) dans le décalage
const COHERENCE: f32 = 0.85;
/// Fréquence du bruit, par cellule
const NOISE_SCALE: f32 = 0.11;
/// Aspiration vers l'axe
const PULL: f32 = 0.35;

/// Sommet : coin de cube en cellules depuis le pied du feu (et numéro de la face, pour l'ombre),
/// couleur et chaleur de la cellule
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct FireVertex {
    local: [u8; 4],
    color: [u8; 4],
}

/// Un feu à dessiner : son pied (et sa taille en `w`), et une cellule le long de chaque axe
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct FireInstance {
    origin: [f32; 4],
    axis_x: [f32; 4],
    axis_y: [f32; 4],
    axis_z: [f32; 4],
}

/// Forme d'une variante
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Floor,
    Wall,
    Ceiling,
}

/// Une variante simulée
struct Variant {
    heat: Vec<f32>,
    shown: Vec<f32>,
    /// Décalages tirés du bruit à ce pas, sur la grille lâche
    drift: Vec<[i8; 2]>,
    /// Boîte (x0, x1, z0, z1) de la chaleur de chaque couche, au pas précédent
    boxes: Vec<[usize; 4]>,
    top: usize,
    step: u32,
    /// Décalage dans le bruit : chaque variante a ses propres flammes
    offset: f32,
    seed: u32,
    kind: Kind,
}

impl Variant {
    fn new(k: usize) -> Self {
        let kind = if k >= CEILING_VARIANT {
            Kind::Ceiling
        } else if k >= FLOOR_VARIANTS {
            Kind::Wall
        } else {
            Kind::Floor
        };
        let mut v = Self {
            heat: vec![0.0; CELLS],
            shown: vec![0.0; CELLS],
            drift: vec![[0, 0]; NW * ND * NH],
            boxes: vec![[0, W - 1, 0, D - 1]; H],
            top: H - 1,
            step: k as u32 * 53,
            offset: k as f32 * 11.3,
            seed: 0x2545_f491 ^ (k as u32 + 1).wrapping_mul(0x9e37_79b9),
            kind,
        };
        // Un feu déjà formé dès la première image
        for _ in 0..60 {
            v.simulate();
        }
        v
    }

    fn wall(&self) -> bool {
        self.kind == Kind::Wall
    }

    /// Chaleur de la source dans la cellule (0 hors d'elle) : au sol, le carré du milieu ; au mur,
    /// une fine couche contre la paroi, sur toute la hauteur du bloc. Sa forme ne change pas, seule
    /// sa chaleur varie sur place.
    fn source_heat(&self, x: usize, y: usize, z: usize) -> f32 {
        let inside = if self.wall() {
            (WALL_X..WALL_X + WALL_SOURCE).contains(&x) && y < WALL_HEIGHT && SOURCE.contains(&z)
        } else {
            y == 0 && SOURCE.contains(&x) && SOURCE.contains(&z)
        };
        if !inside {
            return 0.0;
        }
        let (u, v) = if self.wall() { (y as f32, z as f32) } else { (x as f32, z as f32) };
        let n = noise(u * SOURCE_NOISE + self.offset, self.step as f32 * SOURCE_NOISE_SPEED, v * SOURCE_NOISE);
        let full = if self.wall() { MAX_HEAT * WALL_HEAT } else { MAX_HEAT };
        full * (SOURCE_LOW + (1.0 - SOURCE_LOW) * n)
    }

    fn random(&mut self) -> f32 {
        xorshift(&mut self.seed)
    }

    fn simulate(&mut self) {
        if self.kind == Kind::Ceiling {
            self.simulate_ceiling();
            return;
        }
        self.step += 1;
        let cut = THRESHOLD * 0.75;
        let wall = self.wall();
        // L'axe vers lequel l'air ramène les flammes : le milieu, ou contre la paroi
        let cx = if wall { (WALL_X + WALL_SOURCE) as f32 } else { (W as f32 - 1.0) / 2.0 };
        let cz = (D as f32 - 1.0) / 2.0;
        let radius = W as f32 * 0.25;
        let first_x = if wall { WALL_X } else { 0 };
        for z in 0..D {
            for x in 0..W {
                self.heat[z * W + x] = self.source_heat(x, 0, z);
            }
        }
        // Seules les couches jusqu'au sommet précédent, plus une, peuvent être chaudes
        let y1 = (self.top + 1).max(if wall { WALL_HEIGHT + 1 } else { 0 }).min(H - 1);
        // Le décalage de chaque point de la grille lâche : bruit lisse qui monte, et aspiration
        let rise = self.step as f32 * 0.35;
        for gy in 0..=(y1 / NOISE_STEP + 1).min(NH - 1) {
            for gz in 0..ND {
                for gx in 0..NW {
                    let (x, y, z) = ((gx * NOISE_STEP) as f32, (gy * NOISE_STEP) as f32, (gz * NOISE_STEP) as f32);
                    let (nx, ny, nz) = (x * NOISE_SCALE + self.offset, (y - rise) * NOISE_SCALE, z * NOISE_SCALE);
                    let (px, pz) = ((x - cx) / radius, (z - cz) / radius);
                    // Le pied reste en place : la dérive grandit avec la hauteur
                    let calm = ((y + 2.0) / CALM_FOOT).min(1.0);
                    let dx = COHERENCE * (noise(nx, ny, nz) * 2.0 - 1.0) * 1.4 * calm - px * PULL;
                    let dz = COHERENCE * (noise(nx + 31.7, ny, nz + 17.3) * 2.0 - 1.0) * 1.4 * calm - pz * PULL;
                    // Gardé en dixièmes de cellule : le hasard pur s'ajoute avant d'arrondir
                    self.drift[(gy * ND + gz) * NW + gx] = [(dx * 10.0) as i8, (dz * 10.0) as i8];
                }
            }
        }
        let jitter = (1.0 - COHERENCE) * 2.6;
        let mut top = 0;
        // Du haut vers le bas : la couche du dessous n'a pas encore été changée
        for y in (1..=y1).rev() {
            let (below, here) = ((y - 1) * W * D, y * W * D);
            self.heat[here..here + W * D].fill(0.0);
            let [bx0, bx1, bz0, bz1] = self.boxes[y - 1];
            let fresh = y == 1;
            if !fresh && bx1 < bx0 && !(wall && y < WALL_HEIGHT) {
                self.boxes[y] = [W, 0, D, 0];
                continue;
            }
            // Seules les colonnes près de la chaleur du dessous peuvent en recevoir
            let (xa, xb, za, zb) = if fresh {
                (first_x, W - 1, 0, D - 1)
            } else {
                (bx0.saturating_sub(3).max(first_x), (bx1 + 3).min(W - 1), bz0.saturating_sub(3), (bz1 + 3).min(D - 1))
            };
            let mut b = [W, 0, D, 0];
            let gy = y / NOISE_STEP;
            let jitter = jitter * (y as f32 / CALM_FOOT).min(1.0);
            for z in za..=zb {
                let gz = z / NOISE_STEP;
                for x in xa..=xb {
                    let [ddx, ddz] = self.drift[(gy * ND + gz) * NW + x / NOISE_STEP];
                    let (r1, r2) = (self.random(), self.random());
                    let dx = (ddx as f32 / 10.0 + (r1 - 0.5) * jitter).round() as i32;
                    let dz = (ddz as f32 / 10.0 + (r2 - 0.5) * jitter).round() as i32;
                    let (sx, sz) = (x as i32 - dx, z as i32 - dz);
                    if !(0..W as i32).contains(&sx) || !(0..D as i32).contains(&sz) {
                        continue;
                    }
                    let (sx, sz) = (sx as usize, sz as usize);
                    let s = below + sz * W + sx;
                    let mut p = self.heat[s];
                    let (mut sum, mut n) = (p, 1.0);
                    if sx > 0 {
                        sum += self.heat[s - 1];
                        n += 1.0;
                    }
                    if sx + 1 < W {
                        sum += self.heat[s + 1];
                        n += 1.0;
                    }
                    if sz > 0 {
                        sum += self.heat[s - W];
                        n += 1.0;
                    }
                    if sz + 1 < D {
                        sum += self.heat[s + W];
                        n += 1.0;
                    }
                    p += (sum / n - p) * DIFFUSION;
                    if p < cut {
                        continue;
                    }
                    let (px, pz) = ((x as f32 - cx) / radius, (z as f32 - cz) / radius);
                    // Contre la paroi, la flamme ne s'en éloigne guère
                    let px = if wall { px * 1.6 } else { px };
                    let v = p - COOLING * (0.4 + 1.2 * self.random()) - (px * px + pz * pz) * EDGE_COOLING * 0.6;
                    if v >= cut {
                        self.heat[here + z * W + x] = v;
                        b = [b[0].min(x), b[1].max(x), b[2].min(z), b[3].max(z)];
                    }
                }
            }
            // Contre une paroi, la source chauffe toute la hauteur du bloc
            if wall && y < WALL_HEIGHT {
                for z in SOURCE {
                    for x in WALL_X..WALL_X + WALL_SOURCE {
                        let source = self.source_heat(x, y, z);
                        let cell = &mut self.heat[here + z * W + x];
                        *cell = cell.max(source);
                        b = [b[0].min(x), b[1].max(x), b[2].min(z), b[3].max(z)];
                    }
                }
            }
            self.boxes[y] = b;
            if b[1] >= b[0] && top == 0 {
                top = y;
            }
        }
        self.top = top.max(1);
        let limit = ((y1 + 2).min(H)) * W * D;
        for (shown, heat) in self.shown[..limit].iter_mut().zip(&self.heat[..limit]) {
            let v = *shown * SMOOTHING + heat * (1.0 - SMOOTHING);
            *shown = if v < 0.5 { 0.0 } else { v };
        }
        // Ce qui reste affiché au-dessus s'efface aussi
        for shown in self.shown[limit..].iter_mut().filter(|s| **s > 0.0) {
            *shown *= SMOOTHING;
            if *shown < 0.5 {
                *shown = 0.0;
            }
        }
    }

    /// Nappe de plafond : le feu de Doom à plat, dans la couche 0. La chaleur part du milieu, et
    /// chaque cellule la prend à sa voisine plus proche du milieu, décalée sur le côté par un bruit
    /// qui défile vers le bord.
    fn simulate_ceiling(&mut self) {
        self.step += 1;
        let cut = THRESHOLD * 0.75;
        let c = (W as f32 - 1.0) / 2.0;
        let t = self.step as f32;
        let (current, next) = self.heat.split_at_mut(W * D);
        for z in 0..D {
            for x in 0..W {
                let (dx, dz) = (x as f32 - c, z as f32 - c);
                let r = (dx * dx + dz * dz).sqrt();
                let i = z * W + x;
                if r < CEILING_SOURCE {
                    next[i] = MAX_HEAT * (0.94 + 0.06 * noise(t * 0.08, 3.1, self.offset));
                    continue;
                }
                let (ux, uz) = (dx / r, dz / r);
                let angle = dz.atan2(dx);
                let (r1, r2) = (xorshift(&mut self.seed), xorshift(&mut self.seed));
                let side = (noise(angle * 2.5 + 9.0 + self.offset, r * 0.15 - t * 0.15, 4.2) * 2.0 - 1.0) * 1.5 * COHERENCE
                    + (r1 - 0.5) * (1.0 - COHERENCE) * 2.0;
                let sx = (x as f32 - ux * 1.3 - uz * side).round() as i32;
                let sz = (z as f32 - uz * 1.3 + ux * side).round() as i32;
                let p =
                    if (0..W as i32).contains(&sx) && (0..D as i32).contains(&sz) { current[sz as usize * W + sx as usize] } else { 0.0 };
                let v = p - CEILING_COOLING * (0.4 + 1.2 * r2);
                next[i] = if v > cut { v } else { 0.0 };
            }
        }
        current.copy_from_slice(&next[..W * D]);
        for (shown, heat) in self.shown[..W * D].iter_mut().zip(&self.heat[..W * D]) {
            let v = *shown * SMOOTHING + heat * (1.0 - SMOOTHING);
            *shown = if v < 0.5 { 0.0 } else { v };
        }
    }

    /// Les maillages d'une nappe de plafond : chaque cellule chaude devient une colonne qui pend
    /// sous le plafond (le haut de la grille, à `CEILING_THICKNESS` cellules du pied), d'autant
    /// plus épaisse qu'elle est chaude
    fn mesh_ceiling(&self, out: &mut [Vec<FireVertex>], palette: &[[f32; 3]; 37]) {
        let column = |x: i32, z: i32| -> f32 {
            if (0..W as i32).contains(&x) && (0..D as i32).contains(&z) { self.shown[z as usize * W + x as usize] } else { 0.0 }
        };
        let thickness =
            |v: f32| -> f32 { 1.0 + (CEILING_THICKNESS as f32 - 1.0) * ((v - THRESHOLD) / (MAX_HEAT - THRESHOLD)).clamp(0.0, 1.0) };
        let t = CEILING_THICKNESS as i32;
        for (mesh, &(size, max_faces, _)) in out.iter_mut().zip(&LODS) {
            let n = size as i32;
            // Chaleur moyenne des cellules visibles d'un gros cube
            let heat = |x: i32, z: i32| -> f32 {
                let (mut sum, mut count) = (0.0, 0);
                for dz in 0..n {
                    for dx in 0..n {
                        let h = column(x * n + dx, z * n + dz);
                        if h >= THRESHOLD {
                            sum += h;
                            count += 1;
                        }
                    }
                }
                if count * 2 >= size * size { sum / count as f32 } else { 0.0 }
            };
            if size == 1 {
                // La couche 0 de la grille fine est celle de la source : les couches 1 à t pendent
                build_mesh(
                    mesh,
                    max_faces,
                    (W, CEILING_THICKNESS + 1, D),
                    1,
                    |x, y, z| {
                        let v = heat(x, z);
                        if v >= THRESHOLD && (y as f32) > t as f32 - thickness(v) { v } else { 0.0 }
                    },
                    palette,
                );
            } else {
                let layers = (t / n).max(1);
                build_mesh(
                    mesh,
                    max_faces,
                    (W / size, layers as usize, D / size),
                    size as u8,
                    |x, y, z| {
                        let v = heat(x, z);
                        if v >= THRESHOLD && (y + 1) as f32 * n as f32 > t as f32 - thickness(v) { v } else { 0.0 }
                    },
                    palette,
                );
            }
        }
    }

    /// Les maillages de la variante, un par finesse : au texel (une cellule par cube), puis en
    /// cubes de plus en plus gros
    fn mesh(&self, out: &mut [Vec<FireVertex>]) {
        let palette = palette();
        if self.kind == Kind::Ceiling {
            self.mesh_ceiling(out, &palette);
            return;
        }
        let at = |x: i32, y: i32, z: i32| -> f32 {
            if (0..W as i32).contains(&x) && (0..D as i32).contains(&z) && (1..H as i32).contains(&y) {
                self.shown[(y as usize * D + z as usize) * W + x as usize]
            } else {
                0.0
            }
        };
        for (mesh, &(size, max_faces, _)) in out.iter_mut().zip(&LODS) {
            if size == 1 {
                build_mesh(mesh, max_faces, (W, H, D), 1, at, &palette);
                continue;
            }
            // Chaque gros cube prend la chaleur moyenne de ses cellules visibles, s'il en a assez
            let n = size as i32;
            let heat = |x: i32, y: i32, z: i32| -> f32 {
                let (mut sum, mut count) = (0.0, 0);
                for dy in 0..n {
                    for dz in 0..n {
                        for dx in 0..n {
                            let h = at(x * n + dx, y * n + dy + 1, z * n + dz);
                            if h >= THRESHOLD {
                                sum += h;
                                count += 1;
                            }
                        }
                    }
                }
                if count * 3 >= size * size * size { sum / count as f32 } else { 0.0 }
            };
            build_mesh(mesh, max_faces, (W / size, H / size, D / size), size as u8, heat, &palette);
        }
    }
}

/// Faces des cubes visibles d'une grille qui donnent sur l'extérieur. `heat(x, y, z)` : chaleur
/// d'un cube (la couche 1 est celle du pied pour la grille fine, la couche 0 pour la lointaine).
/// Les coins sont en cellules fines (`scale` cellules par cube).
fn build_mesh(
    out: &mut Vec<FireVertex>,
    max_faces: usize,
    (w, h, d): (usize, usize, usize),
    scale: u8,
    heat: impl Fn(i32, i32, i32) -> f32,
    palette: &[[f32; 3]; 37],
) {
    out.clear();
    let first = if scale == 1 { 1 } else { 0 };
    let visible = |x: i32, y: i32, z: i32| heat(x, y, z) >= THRESHOLD;
    for y in first..h as i32 {
        for z in 0..d as i32 {
            for x in 0..w as i32 {
                let v = heat(x, y, z);
                if v < THRESHOLD {
                    continue;
                }
                let mut rgb = palette[(v.round() as usize).min(MAX_HEAT as usize)];
                // Au ras du combustible, la flamme la plus chaude vire au bleu
                let foot = (y - first) as f32 * scale as f32;
                if foot < 6.0 && v > 26.0 {
                    let b = (1.0 - foot / 6.0) * 0.55 * (v - 26.0) / 10.0;
                    for (c, blue) in rgb.iter_mut().zip([0.45, 0.65, 1.0]) {
                        *c += (blue - *c) * b;
                    }
                }
                let warmth = ((v - THRESHOLD) / (MAX_HEAT - THRESHOLD)).clamp(0.0, 1.0);
                let color = [rgb[0], rgb[1], rgb[2], warmth].map(|c| (c * 255.0 + 0.5) as u8);
                let base = [x as u8 * scale, (y - first) as u8 * scale, z as u8 * scale];
                for (f, face) in FACES.iter().enumerate() {
                    if visible(x + face.dir[0], y + face.dir[1], z + face.dir[2]) {
                        continue;
                    }
                    if out.len() / 4 >= max_faces {
                        return;
                    }
                    for corner in face.corners {
                        out.push(FireVertex {
                            local: [base[0] + corner[0] * scale, base[1] + corner[1] * scale, base[2] + corner[2] * scale, f as u8],
                            color,
                        });
                    }
                }
            }
        }
    }
}

/// Une face de cube : le voisin qu'elle regarde et ses coins (sens direct vu de dehors). L'ombre
/// de chaque face est dans `fire.wgsl`, dans le même ordre.
struct Face {
    dir: [i32; 3],
    corners: [[u8; 3]; 4],
}

const FACES: [Face; 6] = [
    Face { dir: [1, 0, 0], corners: [[1, 0, 0], [1, 1, 0], [1, 1, 1], [1, 0, 1]] },
    Face { dir: [-1, 0, 0], corners: [[0, 0, 0], [0, 0, 1], [0, 1, 1], [0, 1, 0]] },
    Face { dir: [0, 1, 0], corners: [[0, 1, 0], [0, 1, 1], [1, 1, 1], [1, 1, 0]] },
    Face { dir: [0, -1, 0], corners: [[0, 0, 0], [1, 0, 0], [1, 0, 1], [0, 0, 1]] },
    Face { dir: [0, 0, 1], corners: [[0, 0, 1], [1, 0, 1], [1, 1, 1], [0, 1, 1]] },
    Face { dir: [0, 0, -1], corners: [[0, 0, 0], [0, 1, 0], [1, 1, 0], [1, 0, 0]] },
];

/// Remaille la variante `k` dans toutes les finesses
fn mesh_variant(meshes: &mut [Vec<FireVertex>], dirty: &mut [bool], variant: &Variant, k: usize) {
    let mut own: Vec<Vec<FireVertex>> = (0..LOD_COUNT).map(|lod| std::mem::take(&mut meshes[lod * VARIANTS + k])).collect();
    variant.mesh(&mut own);
    for (lod, mesh) in own.into_iter().enumerate() {
        meshes[lod * VARIANTS + k] = mesh;
        dirty[lod * VARIANTS + k] = true;
    }
}

/// Plans du champ de vision (gauche, droite, bas, haut, proche) : un point `p` est du bon côté
/// d'un plan `n` si `n.xyz · p + n.w >= 0`
fn frustum_planes(view_proj: Mat4) -> [Vec4; 5] {
    let (r0, r1, r3) = (view_proj.row(0), view_proj.row(1), view_proj.row(3));
    let r2 = view_proj.row(2);
    [r3 + r0, r3 - r0, r3 + r1, r3 - r1, r2].map(|p| p / p.truncate().length().max(1e-12))
}

/// Du noir au blanc par le rouge, l'orange et le jaune : la couleur de chaque chaleur
fn palette() -> [[f32; 3]; 37] {
    const STOPS: [(f32, [f32; 3]); 6] = [
        (0.0, [0.0, 0.0, 0.0]),
        (6.0, [60.0, 8.0, 4.0]),
        (14.0, [170.0, 30.0, 8.0]),
        (22.0, [240.0, 100.0, 16.0]),
        (30.0, [255.0, 200.0, 60.0]),
        (36.0, [255.0, 250.0, 230.0]),
    ];
    std::array::from_fn(|i| {
        let i = i as f32;
        let a = STOPS.iter().rposition(|s| s.0 <= i).unwrap_or(0).min(STOPS.len() - 2);
        let ((s0, c0), (s1, c1)) = (STOPS[a], STOPS[a + 1]);
        let t = ((i - s0) / (s1 - s0)).clamp(0.0, 1.0);
        std::array::from_fn(|k| (c0[k] + (c1[k] - c0[k]) * t) / 255.0)
    })
}

/// Hasard de 0 à 1 (xorshift 32 bits)
fn xorshift(seed: &mut u32) -> f32 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 17;
    *seed ^= *seed << 5;
    *seed as f32 / 4_294_967_296.0
}

/// Bruit de valeur 3D lisse, de 0 à 1
fn noise(x: f32, y: f32, z: f32) -> f32 {
    fn hash(i: i32, j: i32, k: i32) -> f32 {
        let mut h = i.wrapping_mul(374_761_393).wrapping_add(j.wrapping_mul(668_265_263)).wrapping_add(k.wrapping_mul(1_442_695_041));
        h = (h ^ ((h as u32) >> 13) as i32).wrapping_mul(1_274_126_177);
        ((h ^ ((h as u32) >> 16) as i32) as u32) as f32 / 4_294_967_295.0
    }
    let (xi, yi, zi) = (x.floor() as i32, y.floor() as i32, z.floor() as i32);
    let s = |t: f32| t * t * (3.0 - 2.0 * t);
    let (u, v, w) = (s(x - xi as f32), s(y - yi as f32), s(z - zi as f32));
    let l = |a: f32, b: f32, t: f32| a + (b - a) * t;
    l(
        l(l(hash(xi, yi, zi), hash(xi + 1, yi, zi), u), l(hash(xi, yi + 1, zi), hash(xi + 1, yi + 1, zi), u), v),
        l(l(hash(xi, yi, zi + 1), hash(xi + 1, yi, zi + 1), u), l(hash(xi, yi + 1, zi + 1), hash(xi + 1, yi + 1, zi + 1), u), v),
        w,
    )
}

/// Case de regroupement des lumières : face du cube et coordonnées de la case
type LightCell = (u8, i64, i64, i64);

/// Ce que le CPU prépare pour dessiner les feux : les maillages des variantes, les copies et les
/// lumières
pub(crate) struct FireVisual {
    variants: Vec<Variant>,
    /// Maillages des variantes, par finesse puis par variante
    meshes: Vec<Vec<FireVertex>>,
    /// Maillages pas encore envoyés au GPU : ils partent quand ils servent
    dirty: Vec<bool>,
    /// Prochaine variante à avancer : une par pas, pour étaler le calcul sur les images
    next: usize,
    instances: Vec<FireInstance>,
    /// Copies de chaque maillage dans `instances`
    ranges: Vec<Range<u32>>,
    /// Lumières des feux les plus forts près de l'œil : position et portée, couleur et force
    lights: Vec<[[f32; 4]; 2]>,
    clock: f32,
    time: f32,
}

impl FireVisual {
    pub(crate) fn new() -> Self {
        let variants: Vec<Variant> = (0..VARIANTS).map(Variant::new).collect();
        let mut visual = Self {
            variants: Vec::new(),
            meshes: vec![Vec::new(); MESHES],
            dirty: vec![true; MESHES],
            next: 0,
            instances: Vec::new(),
            ranges: vec![0..0; MESHES],
            lights: Vec::new(),
            clock: 0.0,
            time: 0.0,
        };
        for (k, v) in variants.iter().enumerate() {
            mesh_variant(&mut visual.meshes, &mut visual.dirty, v, k);
        }
        visual.variants = variants;
        visual
    }

    /// Feux dessinés à cette image, par finesse (du plus fin au plus grossier)
    pub(crate) fn drawn(&self) -> [usize; LOD_COUNT] {
        std::array::from_fn(|lod| self.ranges[lod * VARIANTS..(lod + 1) * VARIANTS].iter().map(|r| r.len()).sum())
    }

    /// Triangles envoyés au GPU à cette image
    pub(crate) fn triangles(&self) -> usize {
        self.ranges.iter().zip(&self.meshes).map(|(r, m)| r.len() * m.len() / 2).sum()
    }

    /// Avance les flammes, place une copie par feu proche de l'œil et dans le champ de
    /// `view_proj` (s'il est donné), et en tire les lumières. Sans feu, rien ne tourne.
    pub(crate) fn update(&mut self, dt: f32, fires: &[FireState], geometry: &BlockGeometry, eye: Vec3, view_proj: Option<Mat4>) {
        herocraft_common::prof_scope!("feux::flammes");
        self.instances.clear();
        self.lights.clear();
        self.ranges.iter_mut().for_each(|r| *r = 0..0);
        if fires.is_empty() {
            return;
        }
        self.time += dt;
        self.clock += dt;
        // Chaque variante avance à SIM_HZ, mais une seule par pas : le coût d'une image reste
        // celui d'une variante
        let step = 1.0 / (SIM_HZ * VARIANTS as f32);
        if self.clock >= step {
            self.clock = (self.clock - step).min(step);
            let k = self.next;
            self.next = (k + 1) % VARIANTS;
            self.variants[k].simulate();
            mesh_variant(&mut self.meshes, &mut self.dirty, &self.variants[k], k);
        }
        let planes = view_proj.map(frustum_planes);
        let eye = eye.as_dvec3();
        let block = geometry.block_height;
        let mut grouped: Vec<Vec<FireInstance>> = vec![Vec::new(); MESHES];
        // Par case de LIGHT_CLUSTER_BLOCKS : somme des positions, des niveaux et nombre de feux
        let mut clusters: std::collections::HashMap<LightCell, (DVec3, f32, u32)> = std::collections::HashMap::new();
        let mut count = 0;
        // Faces de paroi en feu : les blocs empilés d'une même paroi font une seule flamme
        let wall_key = |pos: BlockPos, y: i32, face: usize| (pos.face as u8, pos.x, y, pos.z, face as u8);
        let walls: std::collections::HashSet<(u8, i32, i32, i32, u8)> = fires
            .iter()
            .filter(|f| f.level > 0)
            .flat_map(|f| {
                let pos = BlockPos::from(f.block);
                [0, 1, 4, 5].into_iter().filter(move |&d| f.faces & (1 << d) != 0).map(move |d| wall_key(pos, pos.y, d))
            })
            .collect();
        for fire in fires.iter().filter(|f| f.level > 0 && f.faces != 0) {
            let pos = BlockPos::from(fire.block);
            // Repère du bloc : un coin et ses trois arêtes (la courbure de la planète ne se voit pas
            // à l'échelle d'un bloc)
            let (x, y, z) = (pos.x as f64, pos.y as f64, pos.z as f64);
            let c = geometry.corner(pos.face, x, y, z);
            let ex = geometry.corner(pos.face, x + 1.0, y, z) - c;
            let ey = geometry.corner(pos.face, x, y + 1.0, z) - c;
            let ez = geometry.corner(pos.face, x, y, z + 1.0) - c;
            let at = |u: f64, v: f64, w: f64| c + ex * u + ey * v + ez * w;
            let center = at(0.5, 0.5, 0.5);
            let distance = center.distance(eye) / block;
            if distance > DRAW_DISTANCE_BLOCKS || count >= MAX_INSTANCES {
                continue;
            }
            let level = fire.level as f32 / 255.0;
            let size = fire.size as f32 / 16.0;
            // Lumière (avant le tri du champ de vision : un feu derrière soi éclaire quand même) :
            // les feux voisins font une seule lumière, au milieu de leurs flammes
            let k = LIGHT_CLUSTER_BLOCKS;
            let key =
                (pos.face as u8, (pos.x as f64 / k).floor() as i64, (pos.y as f64 / k).floor() as i64, (pos.z as f64 / k).floor() as i64);
            let entry = clusters.entry(key).or_insert((DVec3::ZERO, 0.0, 0));
            let glow = level * (0.4 + 0.6 * size);
            entry.0 += at(0.5, 1.0, 0.5) * glow as f64;
            entry.1 += glow;
            entry.2 += 1;

            // Hors du champ de vision : pas dessiné
            let middle = at(0.5, 1.0, 0.5).as_vec3();
            let radius = CULL_RADIUS_BLOCKS * block as f32;
            if planes.as_ref().is_some_and(|planes| planes.iter().any(|p| p.truncate().dot(middle) + p.w < -radius)) {
                continue;
            }
            let cell = |v: DVec3| (v / CELLS_PER_BLOCK).as_vec3();
            let (cx, cy, cz) = (cell(ex), cell(ey), cell(ez));
            // Variante et quart de tour tirés de la position : un feu garde ses flammes
            let h = (pos.x.wrapping_mul(73_856_093) ^ pos.y.wrapping_mul(19_349_663) ^ pos.z.wrapping_mul(83_492_791)) as u32;
            let lod = LODS.iter().position(|l| distance <= l.2).unwrap_or(LOD_COUNT - 1);
            for face in [FIRE_INSIDE_FACE, 2, 3, 0, 1, 4, 5] {
                let bit = if face == FIRE_INSIDE_FACE { FIRE_INSIDE } else { 1 << face };
                if fire.faces & bit == 0 || count >= MAX_INSTANCES {
                    continue;
                }
                // Contre une paroi : seul le plus bas bloc d'une pile en feu porte la flamme, et
                // chaque bloc en feu au-dessus la rend plus haute
                let mut size = size;
                if matches!(face, 0 | 1 | 4 | 5) {
                    if walls.contains(&wall_key(pos, pos.y - 1, face)) {
                        continue;
                    }
                    let stack = (1..).take_while(|&n| walls.contains(&wall_key(pos, pos.y + n, face))).count();
                    size *= 1.0 + WALL_STACK_GROWTH * stack as f32;
                }
                let h = h.wrapping_add(face as u32 * 0x9e37);
                // Pied de la grille dans le bloc, axe qui sort de la paroi (x de la grille) et axe
                // le long d'elle (z)
                let (foot, ax, az, wall) = match face {
                    0 => (at(1.0, 0.0, 0.5), cx, cz, true),
                    1 => (at(0.0, 0.0, 0.5), -cx, cz, true),
                    4 => (at(0.5, 0.0, 1.0), cz, cx, true),
                    5 => (at(0.5, 0.0, 0.0), -cz, cx, true),
                    // Sous le plafond : la nappe pend sous la face du dessous, tournée au hasard
                    3 => {
                        let (ax, az) = match (h >> 8) % 4 {
                            0 => (cx, cz),
                            1 => (cz, -cx),
                            2 => (-cx, -cz),
                            _ => (-cz, cx),
                        };
                        let height = (0.25 + 0.75 * level) * size;
                        (at(0.5, 0.0, 0.5) - (cy * CEILING_THICKNESS as f32 * height).as_dvec3(), ax, az, false)
                    }
                    // Au sol : dessus du bloc, ou son pied pour ce qui brûle de l'intérieur
                    _ => {
                        let (ax, az) = match (h >> 8) % 4 {
                            0 => (cx, cz),
                            1 => (cz, -cx),
                            2 => (-cx, -cz),
                            _ => (-cz, cx),
                        };
                        (at(0.5, if face == 2 { 1.0 } else { 0.0 }, 0.5), ax, az, false)
                    }
                };
                let (variant, back) = if wall {
                    // La source (la couche la plus chaude, presque blanche) reste dans la matière du
                    // bloc : seules les flammes qui en sortent se voient
                    (FLOOR_VARIANTS + h as usize % WALL_VARIANTS, (WALL_X + WALL_SOURCE) as f32)
                } else if face == 3 {
                    (CEILING_VARIANT, W as f32 / 2.0)
                } else {
                    (h as usize % FLOOR_VARIANTS, W as f32 / 2.0)
                };
                // Le maillage part du coin de la grille : on recule jusqu'à lui
                let o = foot.as_vec3() - ax * back - az * (D as f32 / 2.0);
                grouped[lod * VARIANTS + variant].push(FireInstance {
                    origin: [o.x, o.y, o.z, level],
                    axis_x: ax.extend(size).to_array(),
                    axis_y: cy.extend(0.0).to_array(),
                    axis_z: az.extend(if wall { 1.0 } else { 0.0 }).to_array(),
                });
                count += 1;
            }
        }
        for (k, group) in grouped.into_iter().enumerate() {
            let start = self.instances.len() as u32;
            self.instances.extend(group);
            self.ranges[k] = start..self.instances.len() as u32;
        }
        // Les paquets les plus forts vus de l'œil, qui vacillent un peu chacun à son rythme
        let mut lights: Vec<(f64, [[f32; 4]; 2])> = clusters
            .into_values()
            .filter(|(_, sum, _)| *sum > 0.05)
            .map(|(weighted, sum, n)| {
                let center = weighted / sum as f64;
                let radius = (LIGHT_BLOCKS + LIGHT_BLOCKS_PER_FIRE * (n as f32).sqrt()) * block as f32;
                let phase = (center.x * 0.37 + center.z * 0.21) as f32;
                let flicker = 0.85 + 0.1 * (self.time * 9.0 + phase).sin() + 0.05 * (self.time * 23.0 + phase * 2.0).sin();
                let power = LIGHT_POWER * sum.sqrt().min(2.0) * flicker;
                let weight = power as f64 / (1.0 + center.distance(eye) / (radius as f64 * 2.0));
                let c = center.as_vec3();
                (weight, [[c.x, c.y, c.z, radius], [LIGHT_COLOR[0] * power, LIGHT_COLOR[1] * power, LIGHT_COLOR[2] * power, 0.0]])
            })
            .collect();
        lights.sort_by(|a, b| b.0.total_cmp(&a.0));
        self.lights = lights.into_iter().take(4).map(|(_, l)| l).collect();
    }

    /// Ajoute les lumières des feux aux places libres des lumières des sorts
    pub(crate) fn add_lights(&self, uniform: &mut [[f32; 4]; 8]) {
        let mut fires = self.lights.iter();
        for slot in 0..4 {
            if uniform[slot * 2][3] > 0.0 {
                continue;
            }
            let Some(light) = fires.next() else { break };
            uniform[slot * 2] = light[0];
            uniform[slot * 2 + 1] = light[1];
        }
    }
}

/// Le dessin des feux
pub(crate) struct FireRenderer {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::PipelineLayout,
    /// Maillages fins puis lointains des variantes
    vertices: Vec<wgpu::Buffer>,
    faces: Vec<u32>,
    indices: wgpu::Buffer,
    instances: wgpu::Buffer,
    ranges: Vec<Range<u32>>,
}

fn create_pipeline(device: &wgpu::Device, layout: &wgpu::PipelineLayout, target: post::SceneTarget) -> wgpu::RenderPipeline {
    let shader = crate::shaders::create_shader_module(device, "Fire Shader", include_str!("fire.wgsl"), "fire.wgsl");
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("Fire Pipeline"),
        layout: Some(layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_fire"),
            buffers: &[
                Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<FireVertex>() as wgpu::BufferAddress,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &wgpu::vertex_attr_array![0 => Uint8x4, 1 => Unorm8x4],
                }),
                Some(wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<FireInstance>() as wgpu::BufferAddress,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &wgpu::vertex_attr_array![2 => Float32x4, 3 => Float32x4, 4 => Float32x4, 5 => Float32x4],
                }),
            ],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs_fire"),
            targets: &[Some(wgpu::ColorTargetState { format: target.format, blend: None, write_mask: wgpu::ColorWrites::COLOR })],
            compilation_options: Default::default(),
        }),
        // Le repère d'un bloc de la planète peut être indirect : les deux côtés sont dessinés
        primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleList, cull_mode: None, ..Default::default() },
        depth_stencil: Some(wgpu::DepthStencilState {
            format: wgpu::TextureFormat::Depth32Float,
            depth_write_enabled: Some(true),
            depth_compare: Some(wgpu::CompareFunction::LessEqual),
            stencil: wgpu::StencilState::default(),
            bias: wgpu::DepthBiasState::default(),
        }),
        multisample: wgpu::MultisampleState { count: target.sample_count, mask: !0, alpha_to_coverage_enabled: false },
        multiview_mask: None,
        cache: crate::shaders::pipeline_cache(),
    })
}

impl FireRenderer {
    pub(crate) fn new(device: &wgpu::Device, scene_layout: &wgpu::BindGroupLayout, target: post::SceneTarget) -> Self {
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Fire Pipeline Layout"),
            bind_group_layouts: &[Some(scene_layout)],
            immediate_size: 0,
        });
        let vertices = (0..MESHES)
            .map(|k| {
                let faces = LODS[k / VARIANTS].1;
                device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("Fire Vertices"),
                    size: (faces * 4 * std::mem::size_of::<FireVertex>()) as wgpu::BufferAddress,
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                })
            })
            .collect();
        // Deux triangles par face, les mêmes pour toutes les variantes
        let quads: Vec<u32> = (0..MAX_FACES as u32).flat_map(|q| [0, 1, 2, 0, 2, 3].map(|i| q * 4 + i)).collect();
        let indices = wgpu::util::DeviceExt::create_buffer_init(
            device,
            &wgpu::util::BufferInitDescriptor {
                label: Some("Fire Indices"),
                contents: bytemuck::cast_slice(&quads),
                usage: wgpu::BufferUsages::INDEX,
            },
        );
        let instances = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Fire Instances"),
            size: (MAX_INSTANCES * std::mem::size_of::<FireInstance>()) as wgpu::BufferAddress,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            pipeline: create_pipeline(device, &layout, target),
            layout,
            vertices,
            faces: vec![0; MESHES],
            indices,
            instances,
            ranges: vec![0..0; MESHES],
        }
    }

    pub(crate) fn set_target(&mut self, device: &wgpu::Device, target: post::SceneTarget) {
        self.pipeline = create_pipeline(device, &self.layout, target);
    }

    pub(crate) fn update(&mut self, queue: &wgpu::Queue, visual: &mut FireVisual) {
        self.ranges.clear();
        self.ranges.extend(visual.ranges.iter().cloned());
        if visual.instances.is_empty() {
            return;
        }
        queue.write_buffer(&self.instances, 0, bytemuck::cast_slice(&visual.instances));
        // Seuls les maillages changés qui servent à cette image partent vers le GPU ; les autres
        // attendent d'en avoir besoin
        for (k, mesh) in visual.meshes.iter().enumerate() {
            if !visual.dirty[k] || self.ranges[k].is_empty() {
                continue;
            }
            self.faces[k] = (mesh.len() / 4) as u32;
            if !mesh.is_empty() {
                queue.write_buffer(&self.vertices[k], 0, bytemuck::cast_slice(mesh));
            }
            visual.dirty[k] = false;
        }
    }

    /// À appeler dans la passe 3D, avec les objets opaques
    pub(crate) fn draw(&self, pass: &mut wgpu::RenderPass<'_>, scene_bind_group: &wgpu::BindGroup) {
        if self.ranges.iter().all(|r| r.is_empty()) {
            return;
        }
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, scene_bind_group, &[]);
        pass.set_vertex_buffer(1, self.instances.slice(..));
        pass.set_index_buffer(self.indices.slice(..), wgpu::IndexFormat::Uint32);
        for ((buffer, faces), range) in self.vertices.iter().zip(&self.faces).zip(&self.ranges) {
            if range.is_empty() || *faces == 0 {
                continue;
            }
            pass.set_vertex_buffer(0, buffer.slice(..));
            pass.draw_indexed(0..faces * 6, 0, range.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Hauteur des flammes : un bloc de large, environ deux blocs de haut
    #[test]
    fn flames_rise_about_two_blocks() {
        let mut tops = Vec::new();
        for k in 0..FLOOR_VARIANTS {
            let mut v = Variant::new(k);
            for _ in 0..150 {
                v.simulate();
                let top = (1..H).rev().find(|&y| (0..W * D).any(|i| v.shown[y * W * D + i] >= THRESHOLD)).unwrap_or(0);
                tops.push(top);
            }
        }
        let mean = tops.iter().sum::<usize>() as f32 / tops.len() as f32;
        println!("sommet moyen des flammes : {mean:.1} cellules");
        assert!((20.0..=44.0).contains(&mean), "{mean}");
    }

    #[test]
    fn meshes_fit_and_coarse_is_lighter() {
        let mut meshes = vec![Vec::new(); LOD_COUNT];
        for k in 0..VARIANTS {
            let v = Variant::new(k);
            v.mesh(&mut meshes);
            let faces: Vec<usize> = meshes.iter().map(|m| m.len() / 4).collect();
            println!("variante {k} : faces par finesse {faces:?}");
            for (lod, &n) in faces.iter().enumerate() {
                assert!(n > 0 && n < LODS[lod].1, "{lod} : {n}");
                if lod > 0 {
                    assert!(n * 2 < faces[lod - 1]);
                }
            }
        }
    }

    /// Coût d'un pas de simulation et de maillage des variantes (à lancer en release)
    #[test]
    fn simulation_cost() {
        let mut variants: Vec<Variant> = (0..VARIANTS).map(Variant::new).collect();
        let mut meshes = vec![Vec::new(); LOD_COUNT];
        let start = std::time::Instant::now();
        for _ in 0..30 {
            for v in &mut variants {
                v.simulate();
                v.mesh(&mut meshes);
            }
        }
        let ms = start.elapsed().as_secs_f64() * 1000.0 / 30.0;
        println!("un pas des {VARIANTS} variantes : {ms:.2} ms, soit {:.2} ms par image (une variante par pas)", ms / VARIANTS as f64);
    }

    /// Un champ de feu de 60 blocs de rayon (`/debug feu 60`), vu du milieu : coût de la mise en
    /// place des copies, et ce que le GPU reçoit avec et sans tri du champ de vision
    #[test]
    fn big_field_cost() {
        use herocraft_common::PlanetFace;
        let geometry = BlockGeometry::new(20_000.0);
        let (cx, cy, cz) = (herocraft_world::FACE_BLOCKS / 2, 200, herocraft_world::FACE_BLOCKS / 2);
        let mut fires = Vec::new();
        for dz in -60..=60 {
            for dx in -60..=60 {
                if dx * dx + dz * dz <= 3600 {
                    let pos = BlockPos::new(PlanetFace::PosZ, cx + dx, cy, cz + dz);
                    fires.push(FireState { block: pos.into(), level: 255, faces: 1 << 2, size: 16 });
                }
            }
        }
        let foot = geometry.corner(PlanetFace::PosZ, cx as f64, cy as f64 + 1.0, cz as f64);
        let up = foot.normalize().as_vec3();
        let eye = foot.as_vec3() + up * 1.6 * geometry.block_height as f32;
        let ahead = up.any_orthonormal_vector();
        let view_proj = Mat4::perspective_rh(70f32.to_radians(), 16.0 / 9.0, 0.01, 1e5) * Mat4::look_at_rh(eye, eye + ahead, up);
        let mut visual = FireVisual::new();
        for (name, cull) in [("sans tri", None), ("avec tri", Some(view_proj))] {
            visual.update(0.0, &fires, &geometry, eye, cull);
            let start = std::time::Instant::now();
            for _ in 0..20 {
                visual.update(1.0 / 60.0, &fires, &geometry, eye, cull);
            }
            let ms = start.elapsed().as_secs_f64() * 1000.0 / 20.0;
            println!(
                "{} feux, {name} : {ms:.2} ms par image, feux dessinés par finesse {:?}, {:.1} M triangles",
                fires.len(),
                visual.drawn(),
                visual.triangles() as f64 / 1e6
            );
        }
        assert!(visual.drawn().iter().sum::<usize>() < fires.len() / 2);
    }

    /// Contre une paroi : rien dans la matière du bloc, des flammes sur toute sa hauteur, et qui
    /// montent au-dessus
    #[test]
    fn wall_flames_lick_the_wall() {
        for k in FLOOR_VARIANTS..CEILING_VARIANT {
            let mut v = Variant::new(k);
            let mut tops = Vec::new();
            for _ in 0..60 {
                v.simulate();
                let lit =
                    |y: usize, x: std::ops::Range<usize>| x.into_iter().any(|x| (0..D).any(|z| v.shown[(y * D + z) * W + x] >= THRESHOLD));
                assert!((1..H).all(|y| !lit(y, 0..WALL_X)), "flammes dans le mur");
                assert!(lit(8, WALL_X..WALL_X + 4), "pas de flamme au milieu de la paroi");
                tops.push((1..H).rev().find(|&y| lit(y, WALL_X..W)).unwrap_or(0));
            }
            let mean = tops.iter().sum::<usize>() as f32 / tops.len() as f32;
            println!("variante murale {k} : sommet moyen {mean:.1} cellules");
            assert!(mean > WALL_HEIGHT as f32 + 4.0, "{mean}");
        }
    }

    /// Sous un plafond : une nappe qui s'étale autour du milieu sans atteindre le bord de la
    /// grille, et qui ne pend pas plus bas que son épaisseur
    #[test]
    fn ceiling_flames_spread_flat() {
        let mut v = Variant::new(CEILING_VARIANT);
        let c = (W as f32 - 1.0) / 2.0;
        let mut reach = Vec::new();
        for _ in 0..60 {
            v.simulate();
            let far =
                (0..W * D).filter(|&i| v.shown[i] >= THRESHOLD).map(|i| ((i % W) as f32 - c).hypot((i / W) as f32 - c)).fold(0.0, f32::max);
            reach.push(far);
        }
        let mean = reach.iter().sum::<f32>() / reach.len() as f32;
        println!("rayon moyen de la nappe : {mean:.1} cellules");
        assert!((CEILING_SOURCE + 3.0..c).contains(&mean), "{mean}");
        let mut meshes = vec![Vec::new(); LOD_COUNT];
        v.mesh(&mut meshes);
        assert!(meshes[0].iter().all(|vertex| (vertex.local[1] as usize) <= CEILING_THICKNESS));
    }

    /// Le pied d'un feu au sol ne bouge pas : la première couche au-dessus de la source reste
    /// sur le carré du combustible
    #[test]
    fn floor_foot_stays_put() {
        let mut v = Variant::new(0);
        for _ in 0..60 {
            v.simulate();
            for i in 0..W * D {
                if v.shown[W * D + i] >= THRESHOLD {
                    let (x, z) = (i % W, i / W);
                    assert!((SOURCE.start - 1..SOURCE.end + 1).contains(&x) && (SOURCE.start - 1..SOURCE.end + 1).contains(&z), "{x} {z}");
                }
            }
        }
    }

    #[test]
    fn fire_lights_fill_only_free_slots() {
        let mut visual = FireVisual::new();
        visual.lights = vec![[[1.0, 2.0, 3.0, 4.0], [0.5, 0.2, 0.1, 0.0]]; 3];
        let mut uniform = [[0.0; 4]; 8];
        uniform[0] = [9.0, 9.0, 9.0, 5.0];
        visual.add_lights(&mut uniform);
        assert_eq!(uniform[0], [9.0, 9.0, 9.0, 5.0]);
        assert_eq!(uniform[2], [1.0, 2.0, 3.0, 4.0]);
        assert_eq!(uniform[6], [1.0, 2.0, 3.0, 4.0]);
    }
}
