//! Modèles 3D des outils, des armes et des armures (`assets/items/modeles`, voir son README) :
//! des pavés dont chaque face est une grille de texels colorés, accrochés aux os du pantin
//! (`head`, `body`, `armL`, `armR`, `legL`, `legR`, et `hand` pour l'objet tenu).
//!
//! Le pantin des modèles a les proportions d'un humain (32 texels de haut) et sa main droite côté
//! +x ; la figure du héros a sa droite côté −x et ses proportions d'espèce. Chaque point passe
//! donc en miroir, puis suit la tête, le torse, le bras ou la jambe qui le porte à l'échelle de
//! l'espèce, et se courbe avec le membre à ses articulations. L'objet tenu dans le poing garde
//! ses proportions rigides pour ne pas s'aplatir selon la carrure. Les rectangles voisins de même
//! couleur sur une face sont fusionnés en 2D.
//!
//! Le modèle d'un objet porte le nom de sa fiche avec une majuscule (`steelSword` →
//! `SteelSword`) ; les arcs et arbalètes de la fiche (`steelBow`, `steelCrossbow`) prennent
//! l'arc court et l'arbalète de poing du même matériau.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

use glam::{Mat3, Quat, Vec3, vec3};
use herocraft_common::hero::Appearance;
use herocraft_common::items::{ItemId, items};
use serde::Deserialize;

use crate::creatures::CreatureFrame;
use crate::hero_model::{Bone, Cover, Figure, FigurePose, proportions};
use crate::planet_mesh::PlanetVertex;

/// Sous-dossiers des modèles
const CATEGORIES: [&str; 3] = ["weapons", "tools", "armor"];
/// Pavés de poignet d'une armure de torse, masqués quand un gantelet est tenu
const WRIST: [&str; 9] =
    ["gantelet", "sous_gant", "bracelet", "manchette", "rune_poignet", "lien_poignet", "mitaine", "gant_", "revers_gant"];
/// De combien le bras droit se lève vers l'avant quand il tient un objet
pub(crate) const HOLD_RAISE: f32 = 20.0 * std::f32::consts::PI / 180.0;
/// De combien le bras droit se lève à la première personne, hors des gestes, pour montrer l'objet
/// tenu en bas à droite de la vue
pub(crate) const FIRST_PERSON_RAISE: f32 = 60.0 * std::f32::consts::PI / 180.0;
/// De combien le bras droit se lève à la première personne avec un bouclier, pour ne pas boucher la vue
pub(crate) const FIRST_PERSON_SHIELD_RAISE: f32 = 35.0 * std::f32::consts::PI / 180.0;
/// Le poing du pantin (où passe la poignée), dans son repère
const FIST: Vec3 = vec3(14.0, 13.0, 2.6);
/// Hauteur du pantin au-dessus de laquelle une pièce du torse couvre la poitrine (un plastron, le
/// col d'un casque) et pas seulement la taille (des jambières)
const CHEST: f32 = 18.0;

#[derive(Deserialize)]
struct ModelFile {
    #[serde(default)]
    upright: u8,
    palette: HashMap<char, String>,
    cubes: Vec<CubeFile>,
}

#[derive(Deserialize)]
struct CubeFile {
    #[serde(default)]
    name: String,
    bone: String,
    from: [f32; 3],
    to: [f32; 3],
    faces: HashMap<String, Vec<String>>,
}

/// Os du pantin des modèles
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mount {
    Head,
    Body,
    ArmR,
    ArmL,
    LegR,
    LegL,
    /// L'objet tenu, dans le poing (ou au bout du bras gauche pour l'arc et le bouclier)
    Hand,
}

impl Mount {
    fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "head" => Mount::Head,
            "body" => Mount::Body,
            "armR" => Mount::ArmR,
            "armL" => Mount::ArmL,
            "legR" => Mount::LegR,
            "legL" => Mount::LegL,
            "hand" => Mount::Hand,
            _ => return None,
        })
    }

    fn bone(self) -> Bone {
        match self {
            Mount::Head => Bone::Head,
            Mount::Body => Bone::Torso,
            Mount::ArmR => Bone::RightArm,
            Mount::ArmL => Bone::LeftArm,
            Mount::LegR => Bone::RightLeg,
            Mount::LegL => Bone::LeftLeg,
            Mount::Hand => Bone::RightHand,
        }
    }
}

/// Un quadrilatère d'une couleur, coins vus de dehors, dans le repère du pantin passé en miroir
/// (centré sur l'axe du corps, sa droite vers −x, face vers +z)
#[derive(Clone, Copy, Debug)]
struct ColorQuad {
    corners: [Vec3; 4],
    color: [f32; 3],
}

/// Les quadrilatères d'un même os
#[derive(Debug)]
struct Part {
    mount: Mount,
    /// Pavé de poignet d'une armure de torse
    wrist: bool,
    quads: Vec<ColorQuad>,
}

/// Un quadrilatère prêt pour le rendu au sol, normalisé autour de l'origine dans `[-0.5, 0.5]^3`
#[derive(Clone, Copy, Debug)]
pub(crate) struct DropQuad {
    pub corners: [Vec3; 4],
    pub normal: Vec3,
    pub color: [f32; 3],
}

/// Maillage d'un modèle 3D normalisé pour tourner au sol
#[derive(Debug)]
pub(crate) struct DropModel {
    pub quads: Vec<DropQuad>,
    /// Échelle relative à `ITEM_SIZE` selon l'élancement du modèle
    pub scale: f32,
}

/// Le modèle 3D d'un objet
#[derive(Debug)]
pub(crate) struct ItemModel {
    parts: Vec<Part>,
    /// Bouclier : reste droit, il ne suit que le déplacement du poing
    upright: bool,
    /// Gantelet : masque les poignets de l'armure de torse
    gauntlet: bool,
    /// Arc : passe en main gauche quand le geste bande la corde (main gauche + avant-bras droit)
    bow: bool,
    /// Au moins une pièce portée sur la main ou le bras droit (faux pour les carquois en `body`)
    in_hand: bool,
    /// Abscisse centrale en `hand` (repère miroir), pour recentrer un bouclier passé à gauche
    shield_center_x: f32,
    /// Ce que la pièce recouvre du corps
    cover: Cover,
    /// Version normalisée au sol, calculée au premier besoin
    drop: OnceLock<DropModel>,
}

impl ItemModel {
    /// Vrai si l'objet se porte réellement dans la main ou sur l'avant-bras droit (un carquois
    /// porté sur le torse n'a rien en main)
    pub(crate) fn in_hand(&self) -> bool {
        self.in_hand
    }

    /// Vrai pour un bouclier
    pub(crate) fn is_upright(&self) -> bool {
        self.upright
    }

    /// Maillage centré et normalisé de ce modèle pour l'objet tombé au sol
    pub(crate) fn drop_model(&self) -> &DropModel {
        self.drop.get_or_init(|| {
            // Les armes/outils pointant vers +Z se dressent de 35° pour bien montrer leur silhouette
            let tilt = if self.parts.iter().any(|p| p.mount == Mount::Hand) && !self.upright {
                Quat::from_rotation_x(-35_f32.to_radians())
            } else {
                Quat::IDENTITY
            };
            let total: usize = self.parts.iter().map(|p| p.quads.len()).sum();
            let mut rotated = Vec::with_capacity(total);
            let mut lo = Vec3::splat(f32::INFINITY);
            let mut hi = Vec3::splat(f32::NEG_INFINITY);
            for part in &self.parts {
                for q in &part.quads {
                    let c = q.corners.map(|p| tilt * p);
                    for p in c {
                        lo = lo.min(p);
                        hi = hi.max(p);
                    }
                    rotated.push((c, q.color));
                }
            }
            if rotated.is_empty() {
                return DropModel { quads: Vec::new(), scale: 1.0 };
            }
            let center = (lo + hi) * 0.5;
            let ext = hi - lo;
            let span = ext.max_element().max(1e-4);
            let inv = 1.0 / span;
            let min_other = ext.min_element().max(span * 0.12);
            let aspect = (span / min_other).clamp(1.0, 4.0);
            let scale = 1.45 + (aspect - 1.0) * (0.5 / 3.0);
            let quads = rotated
                .into_iter()
                .map(|(c, color)| {
                    let corners = c.map(|p| (p - center) * inv);
                    let normal = (corners[1] - corners[0]).cross(corners[3] - corners[0]).normalize_or_zero();
                    DropQuad { corners, normal, color }
                })
                .collect();
            DropModel { quads, scale }
        })
    }
}

/// Couleur `#rrggbb` en composantes de 0 à 1
fn color(hex: &str) -> Option<[f32; 3]> {
    let hex = hex.strip_prefix('#')?;
    let v = u32::from_str_radix(hex, 16).ok().filter(|_| hex.len() == 6)?;
    Some([(v >> 16) as f32 / 255.0, ((v >> 8) & 255) as f32 / 255.0, (v & 255) as f32 / 255.0])
}

/// Du repère du pantin vers son miroir centré
fn mirror(p: Vec3) -> Vec3 {
    vec3(8.0 - p.x, p.y, p.z - 2.0)
}

/// Un rectangle `a0, a1, b0, b1` d'une face
type Rect = (f32, f32, f32, f32);
/// Les centres et couleurs des texels peints d'un pavé
type Painted = Vec<(Vec3, [f32; 3])>;

/// Les six faces d'un pavé
const FACES: [&str; 6] = ["up", "down", "south", "north", "east", "west"];

fn face_index(face: &str) -> Option<usize> {
    FACES.iter().position(|&f| f == face)
}
/// Décalage hors de la face pour savoir si un pavé voisin la couvre
const OUTSIDE: f32 = 0.01;
/// Tolérance de chevauchement entre bords sur une face
const EPS: f32 = 1e-4;

/// Une face d'un pavé : coin d'origine, axes des colonnes et des rangs, leurs longueurs, normale
/// (repère du pantin, avant le miroir)
#[derive(Clone, Copy)]
struct FaceFrame {
    o: Vec3,
    u: Vec3,
    v: Vec3,
    lu: f32,
    lv: f32,
    n: Vec3,
}

impl FaceFrame {
    fn new(face: &str, f: Vec3, t: Vec3) -> Option<Self> {
        let (o, u, v, lu, lv, n) = match face {
            "up" => (vec3(f.x, t.y, f.z), Vec3::X, Vec3::Z, t.x - f.x, t.z - f.z, Vec3::Y),
            "down" => (vec3(f.x, f.y, t.z), Vec3::X, Vec3::NEG_Z, t.x - f.x, t.z - f.z, Vec3::NEG_Y),
            "south" => (vec3(f.x, t.y, t.z), Vec3::X, Vec3::NEG_Y, t.x - f.x, t.y - f.y, Vec3::Z),
            "north" => (vec3(t.x, t.y, f.z), Vec3::NEG_X, Vec3::NEG_Y, t.x - f.x, t.y - f.y, Vec3::NEG_Z),
            "east" => (vec3(t.x, t.y, t.z), Vec3::NEG_Z, Vec3::NEG_Y, t.z - f.z, t.y - f.y, Vec3::X),
            "west" => (vec3(f.x, t.y, f.z), Vec3::Z, Vec3::NEG_Y, t.z - f.z, t.y - f.y, Vec3::NEG_X),
            _ => return None,
        };
        Some(Self { o, u, v, lu, lv, n })
    }

    fn at(&self, a: f32, b: f32) -> Vec3 {
        self.o + self.u * a + self.v * b
    }

    /// Le quadrilatère `a0..a1` × `b0..b1` de la face, passé en miroir et vu de dehors
    fn quad(&self, (a0, a1, b0, b1): Rect, color: [f32; 3]) -> ColorQuad {
        let at = |a, b| mirror(self.at(a, b));
        let normal = self.n * vec3(-1.0, 1.0, 1.0);
        let mut corners = [at(a0, b1), at(a1, b1), at(a1, b0), at(a0, b0)];
        // Le miroir retourne le sens de parcours : on le remet vu de dehors
        if (corners[1] - corners[0]).cross(corners[3] - corners[0]).dot(normal) < 0.0 {
            corners.swap(1, 3);
        }
        ColorQuad { corners, color }
    }
}

/// Dimensions d'une grille de texels peinte sur une face
struct Texels<'a> {
    rows: &'a [String],
    w: usize,
    cu: f32,
    cv: f32,
}

impl<'a> Texels<'a> {
    fn new(rows: &'a [String], frame: &FaceFrame) -> Option<Self> {
        let w = rows.first().map(|r| r.chars().count()).filter(|&w| w > 0)?;
        Some(Self { rows, w, cu: frame.lu / w as f32, cv: frame.lv / rows.len() as f32 })
    }

    fn has_transparent(&self) -> bool {
        self.rows.iter().any(|r| r.chars().take(self.w).any(|ch| ch == '.'))
    }
}

/// Bords triés et sans doublon d'un segment `0..len`
fn cuts(len: f32, mut edges: Vec<f32>) -> Vec<f32> {
    edges.push(0.0);
    edges.push(len);
    edges.retain(|e| (0.0..=len).contains(e));
    edges.sort_by(f32::total_cmp);
    edges.dedup_by(|a, b| (*a - *b).abs() < EPS);
    edges
}

/// Fusion gloutonne 2D des rectangles contigus de même couleur dans une grille `nb × na`
fn greedy_merge_2d(na: usize, nb: usize, grid: &[Option<[f32; 3]>], ea: &[f32], eb: &[f32]) -> Vec<(Rect, [f32; 3])> {
    let mut out = Vec::new();
    let mut visited = vec![false; na * nb];
    for r in 0..nb {
        for c in 0..na {
            let idx = r * na + c;
            if visited[idx] {
                continue;
            }
            let Some(rgb) = grid[idx] else { continue };
            let mut c2 = c + 1;
            while c2 < na && !visited[r * na + c2] && grid[r * na + c2] == Some(rgb) {
                c2 += 1;
            }
            let mut r2 = r + 1;
            while r2 < nb && (c..c2).all(|cc| !visited[r2 * na + cc] && grid[r2 * na + cc] == Some(rgb)) {
                r2 += 1;
            }
            for rr in r..r2 {
                visited[rr * na + c..rr * na + c2].fill(true);
            }
            out.push(((ea[c], ea[c2], eb[r], eb[r2]), rgb));
        }
    }
    out
}

/// Collecte les centres et couleurs des texels peints d'un pavé (calcul paresseux en cas de trou)
fn collect_cube_painted(cube: &CubeFile, palette: &HashMap<char, [f32; 3]>) -> Painted {
    let (f, t) = (Vec3::from(cube.from), Vec3::from(cube.to));
    let mut painted = Vec::new();
    for face in FACES {
        let Some(rows) = cube.faces.get(face) else { continue };
        let Some(frame) = FaceFrame::new(face, f, t) else { continue };
        let Some(grid) = Texels::new(rows, &frame) else { continue };
        for (r, row) in rows.iter().enumerate() {
            let bm = (r as f32 + 0.5) * grid.cv;
            for (c, ch) in row.chars().take(grid.w).enumerate() {
                if ch != '.'
                    && let Some(&rgb) = palette.get(&ch)
                {
                    painted.push((frame.at((c as f32 + 0.5) * grid.cu, bm), rgb));
                }
            }
        }
    }
    painted
}

/// Projette sur `frame` les pavés `bounds` qui coupent son plan extérieur (`o + n * OUTSIDE`)
fn project_touching(frame: &FaceFrame, bounds: impl Iterator<Item = (Vec3, Vec3)>) -> Vec<Rect> {
    let axis = frame.n.abs();
    let d_plane = (frame.o + frame.n * OUTSIDE).dot(axis);
    let mut out = Vec::new();
    for (of, ot) in bounds {
        let lo = of.dot(axis);
        let hi = ot.dot(axis);
        if !(lo < d_plane && d_plane < hi) {
            continue;
        }
        let (ua, ub) = ((of - frame.o).dot(frame.u), (ot - frame.o).dot(frame.u));
        let (a0, a1) = if ua <= ub { (ua, ub) } else { (ub, ua) };
        let (va, vb) = ((of - frame.o).dot(frame.v), (ot - frame.o).dot(frame.v));
        let (b0, b1) = if va <= vb { (va, vb) } else { (vb, va) };
        if a1 > EPS && a0 < frame.lu - EPS && b1 > EPS && b0 < frame.lv - EPS {
            out.push((a0, a1, b0, b1));
        }
    }
    out
}

/// Les morceaux d'une face qui laissent voir à travers le modèle le long d'une jonction :
/// - si la face est absente, tout morceau qui n'est pas sous un pavé voisin du même os ;
/// - si la face est définie, uniquement les texels `.` chevauchés à l'extérieur par un autre pavé
///   du modèle (voisin plus étroit ou membre mobile voisin comme le bras contre le torse). Les
///   ouvertures voulues (fenêtres de visage des casques, découpes, gemmes encastrées à fleur)
///   restent transparentes.
fn uncovered(
    frame: &FaceFrame,
    texels: Option<&Texels>,
    same_part: &[(Vec3, Vec3)],
    all_others: &[(Vec3, Vec3)],
    drawn_on_face: &[(f32, Rect)],
    nearest: &mut dyn FnMut(Vec3) -> Option<[f32; 3]>,
) -> Vec<(Rect, [f32; 3])> {
    const COVER_TOL: f32 = EPS * 0.25;
    let plane_d = frame.o.dot(frame.n);
    let ou = frame.o.dot(frame.u);
    let ov = frame.o.dot(frame.v);
    let mut covered = project_touching(frame, same_part.iter().copied());
    for &(d, (gu0, gu1, gv0, gv1)) in drawn_on_face {
        if (d - plane_d).abs() < EPS {
            let (a0, a1, b0, b1) = (gu0 - ou, gu1 - ou, gv0 - ov, gv1 - ov);
            if a1 > EPS && a0 < frame.lu - EPS && b1 > EPS && b0 < frame.lv - EPS {
                covered.push((a0, a1, b0, b1));
            }
        }
    }

    // Sur une face définie, seuls les `.` qui touchent un autre pavé (même os ou membre mobile
    // voisin) révèlent une fente quand ce voisin bouge ou est plus étroit
    let eligible: Option<Vec<bool>> = if let Some(t) = texels {
        let touching_all = project_touching(frame, all_others.iter().copied());
        if touching_all.is_empty() {
            return Vec::new();
        }
        let h = t.rows.len();
        let mut mask = vec![false; t.w * h];
        let mut any_eligible = false;
        for (r, row) in t.rows.iter().enumerate() {
            let tb0 = r as f32 * t.cv;
            let tb1 = (r + 1) as f32 * t.cv;
            for (c, ch) in row.chars().take(t.w).enumerate() {
                if ch != '.' {
                    continue;
                }
                let ta0 = c as f32 * t.cu;
                let ta1 = (c + 1) as f32 * t.cu;
                if touching_all.iter().any(|&(a0, a1, b0, b1)| a1 > ta0 + EPS && a0 < ta1 - EPS && b1 > tb0 + EPS && b0 < tb1 - EPS) {
                    mask[r * t.w + c] = true;
                    any_eligible = true;
                }
            }
        }
        if !any_eligible {
            return Vec::new();
        }
        Some(mask)
    } else {
        None
    };

    let mut ea = Vec::new();
    let mut eb = Vec::new();
    if let Some(t) = texels {
        ea.extend((1..t.w).map(|i| i as f32 * t.cu));
        eb.extend((1..t.rows.len()).map(|i| i as f32 * t.cv));
    }
    for &(a0, a1, b0, b1) in &covered {
        ea.extend([a0, a1]);
        eb.extend([b0, b1]);
    }
    let (ea, eb) = (cuts(frame.lu, ea), cuts(frame.lv, eb));
    let na = ea.len().saturating_sub(1);
    let nb = eb.len().saturating_sub(1);
    if na == 0 || nb == 0 {
        return Vec::new();
    }
    let mut grid = vec![None; na * nb];
    let mut any_hole = false;
    for r in 0..nb {
        let bm = (eb[r] + eb[r + 1]) * 0.5;
        for c in 0..na {
            let am = (ea[c] + ea[c + 1]) * 0.5;
            if covered
                .iter()
                .any(|&(a0, a1, b0, b1)| a0 - COVER_TOL < am && am < a1 + COVER_TOL && b0 - COVER_TOL < bm && bm < b1 + COVER_TOL)
            {
                continue;
            }
            if let (Some(t), Some(mask)) = (texels, eligible.as_ref()) {
                let col = ((am / t.cu) as usize).min(t.w - 1);
                let row = ((bm / t.cv) as usize).min(t.rows.len() - 1);
                if !mask[row * t.w + col] {
                    continue;
                }
            }
            if let Some(rgb) = nearest(frame.at(am, bm)) {
                grid[r * na + c] = Some(rgb);
                any_hole = true;
            }
        }
    }
    if !any_hole {
        return Vec::new();
    }
    greedy_merge_2d(na, nb, &grid, &ea, &eb)
}

impl ItemModel {
    fn parse(text: &str, gauntlet: bool, bow: bool) -> anyhow::Result<Self> {
        let file: ModelFile = serde_json::from_str(text)?;
        let palette: HashMap<char, [f32; 3]> = file.palette.iter().filter_map(|(k, v)| Some((*k, color(v)?))).collect();
        let mut parts: Vec<Part> = Vec::new();
        let mut drawn_faces: Vec<[Vec<(f32, Rect)>; 6]> = Vec::new();
        let mut cube_parts = Vec::with_capacity(file.cubes.len());
        let mut cube_bounds = Vec::with_capacity(file.cubes.len());
        for cube in &file.cubes {
            let mount = Mount::parse(&cube.bone).ok_or_else(|| anyhow::anyhow!("os inconnu : {}", cube.bone))?;
            let wrist = mount == Mount::ArmR && WRIST.iter().any(|w| cube.name.starts_with(w));
            let index = match parts.iter().position(|p| p.mount == mount && p.wrist == wrist) {
                Some(index) => index,
                None => {
                    parts.push(Part { mount, wrist, quads: Vec::new() });
                    drawn_faces.push(std::array::from_fn(|_| Vec::new()));
                    parts.len() - 1
                }
            };
            let part = &mut parts[index];
            let (f, t) = (Vec3::from(cube.from), Vec3::from(cube.to));
            for (face, rows) in &cube.faces {
                let face_idx = face_index(face).ok_or_else(|| anyhow::anyhow!("face inconnue : {face}"))?;
                let frame = FaceFrame::new(face, f, t).ok_or_else(|| anyhow::anyhow!("face inconnue : {face}"))?;
                let Some(grid) = Texels::new(rows, &frame) else { continue };
                let (plane_d, ou, ov) = (frame.o.dot(frame.n), frame.o.dot(frame.u), frame.o.dot(frame.v));
                let h = rows.len();
                let w = grid.w;
                let mut cells = Vec::with_capacity(w * h);
                for row in rows {
                    let mut filled = 0;
                    for ch in row.chars().take(w) {
                        let rgb = if ch == '.' {
                            None
                        } else {
                            Some(*palette.get(&ch).ok_or_else(|| anyhow::anyhow!("couleur « {ch} » absente de la palette"))?)
                        };
                        cells.push(rgb);
                        filled += 1;
                    }
                    cells.resize(cells.len() + (w - filled), None);
                }
                let mut visited = vec![false; w * h];
                for r in 0..h {
                    for c in 0..w {
                        let idx = r * w + c;
                        if visited[idx] {
                            continue;
                        }
                        let Some(rgb) = cells[idx] else { continue };
                        let mut c2 = c + 1;
                        while c2 < w && !visited[r * w + c2] && cells[r * w + c2] == Some(rgb) {
                            c2 += 1;
                        }
                        let mut r2 = r + 1;
                        while r2 < h && (c..c2).all(|cc| !visited[r2 * w + cc] && cells[r2 * w + cc] == Some(rgb)) {
                            r2 += 1;
                        }
                        for rr in r..r2 {
                            visited[rr * w + c..rr * w + c2].fill(true);
                        }
                        let rect = (c as f32 * grid.cu, c2 as f32 * grid.cu, r as f32 * grid.cv, r2 as f32 * grid.cv);
                        part.quads.push(frame.quad(rect, rgb));
                        drawn_faces[index][face_idx].push((plane_d, (ou + rect.0, ou + rect.1, ov + rect.2, ov + rect.3)));
                    }
                }
            }
            cube_parts.push(index);
            cube_bounds.push((f, t));
        }

        // Les fentes aux jonctions : d'abord les faces absentes, puis les `.` chevauchés par un voisin
        let closest = |painted: &[(Vec3, [f32; 3])], p: Vec3| {
            painted.iter().min_by(|a, b| a.0.distance_squared(p).total_cmp(&b.0.distance_squared(p))).map(|t| t.1)
        };
        let mut cube_painted_caches: Vec<Option<Painted>> = vec![None; file.cubes.len()];
        let mut part_painted_cache: Vec<Option<Painted>> = vec![None; parts.len()];
        for fill_missing in [true, false] {
            for (i, (&index, &bounds)) in cube_parts.iter().zip(&cube_bounds).enumerate() {
                let cube = &file.cubes[i];
                let mut same_part: Option<Vec<(Vec3, Vec3)>> = None;
                let mut all_others: Option<Vec<(Vec3, Vec3)>> = None;
                for (face_idx, &face) in FACES.iter().enumerate() {
                    let frame = FaceFrame::new(face, bounds.0, bounds.1).expect("une des six faces");
                    if frame.lu <= 0.0 || frame.lv <= 0.0 {
                        continue;
                    }
                    let texels = cube.faces.get(face).and_then(|rows| Texels::new(rows, &frame));
                    if texels.is_none() != fill_missing {
                        continue;
                    }
                    if let Some(ref t) = texels
                        && !t.has_transparent()
                    {
                        continue;
                    }
                    let same_part = same_part.get_or_insert_with(|| {
                        cube_parts
                            .iter()
                            .zip(&cube_bounds)
                            .enumerate()
                            .filter(|&(j, (&p, _))| j != i && p == index)
                            .map(|(_, (_, &b))| b)
                            .collect()
                    });
                    let others: &[(Vec3, Vec3)] = if fill_missing {
                        &[]
                    } else {
                        all_others.get_or_insert_with(|| cube_bounds.iter().enumerate().filter(|&(j, _)| j != i).map(|(_, &b)| b).collect())
                    };
                    let mut nearest = |p: Vec3| {
                        let cube_painted = cube_painted_caches[i].get_or_insert_with(|| collect_cube_painted(cube, &palette));
                        if !cube_painted.is_empty() {
                            closest(cube_painted, p)
                        } else {
                            let part_painted = part_painted_cache[index].get_or_insert_with(|| {
                                file.cubes
                                    .iter()
                                    .enumerate()
                                    .filter(|&(j, _)| cube_parts[j] == index)
                                    .flat_map(|(_, c)| collect_cube_painted(c, &palette))
                                    .collect()
                            });
                            closest(part_painted, p)
                        }
                    };
                    let (plane_d, ou, ov) = (frame.o.dot(frame.n), frame.o.dot(frame.u), frame.o.dot(frame.v));
                    for (rect, rgb) in uncovered(&frame, texels.as_ref(), same_part, others, &drawn_faces[index][face_idx], &mut nearest) {
                        parts[index].quads.push(frame.quad(rect, rgb));
                        drawn_faces[index][face_idx].push((plane_d, (ou + rect.0, ou + rect.1, ov + rect.2, ov + rect.3)));
                    }
                }
            }
        }

        let in_hand = parts.iter().any(|p| matches!(p.mount, Mount::Hand | Mount::ArmR));
        let (mut hand_lo, mut hand_hi) = (f32::INFINITY, f32::NEG_INFINITY);
        for part in parts.iter().filter(|p| p.mount == Mount::Hand) {
            for q in &part.quads {
                for c in q.corners {
                    hand_lo = hand_lo.min(c.x);
                    hand_hi = hand_hi.max(c.x);
                }
            }
        }
        let shield_center_x = if hand_lo <= hand_hi { (hand_lo + hand_hi) * 0.5 } else { mirror(FIST).x };
        let cover = Cover {
            head: parts.iter().any(|p| p.mount == Mount::Head),
            chest: parts.iter().filter(|p| p.mount == Mount::Body).flat_map(|p| &p.quads).flat_map(|q| q.corners).any(|c| c.y > CHEST),
        };
        Ok(Self { parts, upright: file.upright != 0, gauntlet, bow, in_hand, shield_center_x, cover, drop: OnceLock::new() })
    }

    #[cfg(test)]
    fn quad_count(&self) -> usize {
        self.parts.iter().map(|p| p.quads.len()).sum()
    }
}

fn models_dir() -> PathBuf {
    items().asset_path("modeles")
}

/// Noms de fichier possibles du modèle de l'objet d'identifiant `id`
fn model_names(id: &str) -> Vec<String> {
    let mut chars = id.chars();
    let Some(first) = chars.next() else { return Vec::new() };
    let pascal: String = first.to_uppercase().chain(chars).collect();
    let mut names = vec![pascal.clone()];
    if let Some(material) = pascal.strip_suffix("Crossbow").filter(|m| !m.ends_with("Hand")) {
        names.push(format!("{material}HandCrossbow"));
    } else if let Some(material) = pascal.strip_suffix("Bow").filter(|m| !m.ends_with("Short")) {
        names.push(format!("{material}ShortBow"));
    }
    names
}

fn load(id: &str) -> Option<ItemModel> {
    let dir = models_dir();
    for name in model_names(id) {
        for category in CATEGORIES {
            let path = dir.join(category).join(format!("{name}.json"));
            let Ok(text) = std::fs::read_to_string(&path) else { continue };
            return match ItemModel::parse(&text, name.ends_with("Gauntlet"), name.ends_with("Bow")) {
                Ok(model) => Some(model),
                Err(e) => {
                    log::warn!("Modèle {} ignoré : {e}", path.display());
                    None
                }
            };
        }
    }
    None
}

/// Le modèle 3D de l'objet `item`, lu une fois puis gardé ; `None` pour un bloc ou un objet sans
/// modèle
pub(crate) fn model(item: ItemId) -> Option<Arc<ItemModel>> {
    if item.block().is_some() {
        return None;
    }
    static CACHE: OnceLock<Mutex<HashMap<ItemId, Option<Arc<ItemModel>>>>> = OnceLock::new();
    let mut cache = CACHE.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    cache
        .entry(item)
        .or_insert_with(|| {
            let sheet = items().get(item)?;
            load(&sheet.id).map(Arc::new)
        })
        .clone()
}

/// Ce que montre le héros : les pièces d'armure portées et l'objet tenu en main droite
#[derive(Default)]
pub(crate) struct Outfit {
    pub worn: Vec<Arc<ItemModel>>,
    pub held: Option<Arc<ItemModel>>,
}

impl Outfit {
    /// Les modèles des pièces `worn` et de l'objet `held`
    pub(crate) fn new(worn: impl IntoIterator<Item = ItemId>, held: Option<ItemId>) -> Self {
        Self { worn: worn.into_iter().filter_map(model).collect(), held: held.and_then(model) }
    }

    /// Ce que couvrent les pièces portées
    pub(crate) fn cover(&self) -> Cover {
        self.worn.iter().fold(Cover::default(), |c, m| Cover { head: c.head || m.cover.head, chest: c.chest || m.cover.chest })
    }

    pub(crate) fn is_empty(&self) -> bool {
        self.worn.is_empty() && self.held.is_none()
    }

    /// Vrai si l'objet tenu se porte réellement dans la main ou le bras droit (faux pour un carquois)
    pub(crate) fn holds_in_hand(&self) -> bool {
        self.held.as_ref().is_some_and(|m| m.in_hand())
    }

    /// Angle de tenue du bras droit à la première personne (plus bas pour un bouclier)
    pub(crate) fn first_person_raise(&self) -> f32 {
        if self.held.as_ref().is_some_and(|m| m.is_upright()) { FIRST_PERSON_SHIELD_RAISE } else { FIRST_PERSON_RAISE }
    }

    /// Lève le bras droit qui tient un objet en main, si le geste du moment ne le pose pas déjà
    pub(crate) fn raise_holding_arm(&self, pose: &mut FigurePose) {
        if self.holds_in_hand() && pose.bone(Bone::RightArm).rotation == Quat::IDENTITY {
            pose.raise_right_arm(HOLD_RAISE);
        }
    }

    #[cfg(test)]
    fn quad_count(&self) -> usize {
        self.worn.iter().chain(&self.held).map(|m| m.quad_count()).sum()
    }
}

/// Où le pantin d'un os passe sur la figure de l'apparence `cfg`, au repos
struct Fit {
    head: f32,
    torso: f32,
    arms: f32,
    legs: f32,
    arm_x: f32,
    hips: f32,
    shoulders: f32,
}

impl Fit {
    fn new(cfg: &Appearance) -> Self {
        let (head, torso, arms, legs) = proportions(cfg);
        let hips = 12.0 * legs;
        Self { head, torso, arms, legs, arm_x: 4.0 * torso + 2.0 * arms, hips, shoulders: hips + 12.0 }
    }

    /// Échelle et décalage linéaires de `mount` sur la figure au repos (`fit_scale * p + fit_offset`)
    fn mount_transform(&self, mount: Mount) -> (Vec3, Vec3) {
        match mount {
            Mount::Head => (Vec3::splat(self.head), vec3(0.0, self.shoulders - 24.0 * self.head, 0.0)),
            Mount::Body => (vec3(self.torso, 1.0, self.torso), vec3(0.0, self.hips - 12.0, 0.0)),
            Mount::ArmR | Mount::Hand => (vec3(self.arms, 1.0, self.arms), vec3(-self.arm_x + 6.0 * self.arms, self.hips - 12.0, 0.0)),
            Mount::ArmL => (vec3(self.arms, 1.0, self.arms), vec3(self.arm_x - 6.0 * self.arms, self.hips - 12.0, 0.0)),
            Mount::LegR | Mount::LegL => (vec3(1.0, self.legs, 1.0), Vec3::ZERO),
        }
    }

    /// Centre du poing droit sur la figure au repos
    fn right_fist(&self) -> Vec3 {
        let (s, o) = self.mount_transform(Mount::ArmR);
        s * mirror(FIST) + o
    }

    /// Centre du poing gauche sur la figure au repos (symétrique du droit)
    fn left_fist(&self) -> Vec3 {
        let m = mirror(FIST);
        vec3(self.arm_x, self.hips + m.y - 12.0, m.z * self.arms)
    }
}

/// Ce que `push_outfit` dessine des modèles
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Shown {
    /// Tout : le héros vu de dehors
    All,
    /// Ce que portent les bras et la main : les bras du geste, à la première personne
    Arms,
    /// Le corps vu à la première personne : tout sauf la tête (casque), et sans les bras ni l'objet
    /// tenu quand `arms` est faux (ceux du geste les montrent alors)
    Body { arms: bool },
}

impl Shown {
    fn keeps(self, mount: Mount) -> bool {
        let arm = matches!(mount, Mount::ArmR | Mount::ArmL | Mount::Hand);
        match self {
            Shown::All => true,
            Shown::Arms => arm,
            Shown::Body { arms } => mount != Mount::Head && (arms || !arm),
        }
    }
}

/// Les quadrilatères des modèles de `outfit` sur la figure `figure` posée en `pose`, dans le repère
/// de la figure posée (élargie, soulevée) : `quad` reçoit les coins vus de dehors et la couleur
/// de chacun ; `shown` choisit les pièces dessinées
pub(crate) fn outfit_quads(
    cfg: &Appearance,
    figure: &Figure,
    pose: &FigurePose,
    outfit: &Outfit,
    shown: Shown,
    mut quad: impl FnMut([Vec3; 4], [f32; 3]),
) {
    let fit = Fit::new(cfg);
    let width = cfg.width_scale();
    let scale = vec3(width, 1.0, width);
    let lift = vec3(0.0, figure.hover, 0.0);
    let (frames, locals) = figure.bone_frames_and_locals(pose);
    let hide_wrist = outfit.held.as_ref().is_some_and(|m| m.gauntlet);
    let mirror_fist = mirror(FIST);
    let right_arm_raised = pose.arm_raise(Bone::RightArm);
    let left_arm_raised = pose.arm_raise(Bone::LeftArm);
    let bow_shot = pose.bone(Bone::LeftArm).rotation != Quat::IDENTITY && pose.bone(Bone::RightForearm).rotation != Quat::IDENTITY;

    for model in outfit.worn.iter().chain(&outfit.held) {
        for part in &model.parts {
            if part.wrist && hide_wrist {
                continue;
            }
            if !shown.keeps(part.mount) {
                continue;
            }
            if part.mount == Mount::Hand {
                let upright = model.upright;
                // L'arc va en main gauche pendant `bowShot`, le bouclier quand `guard` lève le bras gauche
                let left_hand = (model.bow && bow_shot) || (upright && left_arm_raised > right_arm_raised + 0.35);
                let hand_bone = if left_hand { Bone::LeftHand } else { Bone::RightHand };
                let fist_rest = if left_hand { fit.left_fist() } else { fit.right_fist() };
                let fist_final = frames[hand_bone.index()].apply(fist_rest) * scale + lift;
                let mirror_shift =
                    if left_hand && upright { vec3(2.0 * (mirror_fist.x - model.shield_center_x), 0.0, 0.0) } else { Vec3::ZERO };
                let anchor = mirror_fist - mirror_shift;
                let rot = if upright { Mat3::IDENTITY } else { Mat3::from_quat(frames[hand_bone.index()].rotation) };
                let offset = fist_final - rot * anchor;
                for q in &part.quads {
                    quad(q.corners.map(|p| rot * p + offset), q.color);
                }
                continue;
            }

            let bone = part.mount.bone();
            let joints = figure.joints_of(bone);
            let bone_frame = frames[bone.index()];
            let (fit_scale, fit_offset) = fit.mount_transform(part.mount);
            let rigid = joints.iter().all(|j| locals[j.bone.index()] == (Quat::IDENTITY, Vec3::ZERO));
            if rigid {
                let part_mat = Mat3::from_diagonal(scale) * Mat3::from_quat(bone_frame.rotation) * Mat3::from_diagonal(fit_scale);
                let part_offset = (bone_frame.rotation * fit_offset + bone_frame.translation) * scale + lift;
                for q in &part.quads {
                    quad(q.corners.map(|p| part_mat * p + part_offset), q.color);
                }
            } else {
                for q in &part.quads {
                    let corners = q.corners.map(|p| {
                        let rest = fit_scale * p + fit_offset;
                        figure.bent(bone_frame, &locals, joints, rest) * scale + lift
                    });
                    quad(corners, q.color);
                }
            }
        }
    }
}

/// Ajoute les modèles de `outfit` au maillage des créatures, sur la figure `figure` posée en `pose`.
/// `place` mène un point de la figure posée (élargie, soulevée) dans le monde ; `shown` choisit
/// les pièces dessinées.
#[allow(clippy::too_many_arguments)]
pub(crate) fn push_outfit(
    frame: &mut CreatureFrame,
    cfg: &Appearance,
    figure: &Figure,
    pose: &FigurePose,
    outfit: &Outfit,
    shown: Shown,
    place: impl Fn(Vec3) -> Vec3,
) {
    if outfit.is_empty() {
        return;
    }
    let hide_wrist = outfit.held.as_ref().is_some_and(|m| m.gauntlet);
    let kept_quads: usize = outfit
        .worn
        .iter()
        .chain(&outfit.held)
        .flat_map(|m| &m.parts)
        .filter(|p| !(p.wrist && hide_wrist) && shown.keeps(p.mount))
        .map(|p| p.quads.len())
        .sum();
    if kept_quads == 0 {
        return;
    }
    frame.vertices.reserve(kept_quads * 4);
    frame.uvs.reserve(kept_quads * 4);
    frame.indices.reserve(kept_quads * 6);

    let tint = pose.tint;
    let start = frame.indices.len() as u32;
    outfit_quads(cfg, figure, pose, outfit, shown, |corners, color| {
        let corners = corners.map(&place);
        let normal = (corners[1] - corners[0]).cross(corners[3] - corners[0]).normalize_or_zero();
        let color = [color[0] * tint[0], color[1] * tint[1], color[2] * tint[2], 1.0];
        let base = frame.vertices.len() as u32;
        for c in corners {
            frame.vertices.push(PlanetVertex {
                position: c.to_array(),
                normal: normal.to_array(),
                color,
                texture: PlanetVertex::UNTEXTURED,
                light: pose.glow,
            });
            frame.uvs.push([0.5, 0.5]);
        }
        frame.indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    });
    if frame.indices.len() as u32 > start {
        frame.draws.push((None, start..frame.indices.len() as u32));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hero_model::figure;
    use herocraft_common::hero::{atlas, paint};

    fn item(id: &str) -> ItemId {
        items().find(id).unwrap_or_else(|| panic!("objet {id} introuvable"))
    }

    #[test]
    fn worn_armour_flattens_the_hair_and_the_beard_beneath_it() {
        use crate::hero_model::figure_covered;
        let outfit = Outfit::new([item("ironPlateHelmet"), item("ironPlateChestplate")], None);
        assert_eq!(outfit.cover(), Cover { head: true, chest: true });
        assert_eq!(Outfit::new([item("ironPlateLeggings")], None).cover(), Cover::default());
        assert_eq!(Outfit::new([item("ironPlateChestplate")], None).cover(), Cover { head: false, chest: true });
        // Une barbe épaisse et des cheveux tombants : rien ne dépasse plus du casque ni ne tombe
        // sur le plastron
        let mut cfg = atlas().defaut("nain");
        cfg.retouch(true);
        let sheet = paint(&cfg);
        let bare = figure(&cfg, &sheet);
        let covered = figure_covered(&cfg, &sheet, outfit.cover());
        let head = |f: &Figure| -> Vec<Vec3> {
            f.pieces.iter().filter(|p| p.bone == Bone::Head).flat_map(|p| p.quads.iter()).flat_map(|q| q.corners).collect()
        };
        let (k, ..) = proportions(&cfg);
        let reach = |f: &Figure| head(f).iter().fold(0.0_f32, |m, p| m.max(p.z.abs()).max(p.x.abs()));
        let low = |f: &Figure| head(f).iter().fold(f32::MAX, |m, p| m.min(p.y));
        assert!(reach(&bare) > 4.0 * k + 0.5, "la barbe du nain dépasse du visage : {}", reach(&bare));
        assert!(reach(&covered) <= 4.0 * k + 0.2, "la tête couverte va jusqu'à {}", reach(&covered));
        assert!(low(&covered) >= low(&bare), "{} / {}", low(&covered), low(&bare));
    }

    #[test]
    fn the_first_person_body_hides_the_helmet_and_the_arms_on_request() {
        let body = Shown::Body { arms: true };
        assert!(!body.keeps(Mount::Head) && body.keeps(Mount::Body) && body.keeps(Mount::LegL) && body.keeps(Mount::ArmR));
        let without = Shown::Body { arms: false };
        assert!(without.keeps(Mount::Body) && !without.keeps(Mount::ArmL) && !without.keeps(Mount::Hand));
        assert!(Shown::Arms.keeps(Mount::Hand) && !Shown::Arms.keeps(Mount::Body));
    }

    #[test]
    fn bows_and_crossbows_take_the_short_and_hand_models() {
        assert_eq!(model_names("steelBow"), ["SteelBow", "SteelShortBow"]);
        assert_eq!(model_names("ironCrossbow"), ["IronCrossbow", "IronHandCrossbow"]);
        assert_eq!(model_names("flintSword"), ["FlintSword"]);
    }

    #[test]
    fn every_model_file_parses() {
        let dir = models_dir();
        let mut count = 0;
        let mut total_quads = 0;
        for category in CATEGORIES {
            for entry in std::fs::read_dir(dir.join(category)).unwrap() {
                let path = entry.unwrap().path();
                let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
                let text = std::fs::read_to_string(&path).unwrap();
                let model = ItemModel::parse(&text, name.ends_with("Gauntlet"), name.ends_with("Bow"))
                    .unwrap_or_else(|e| panic!("{} : {e}", path.display()));
                assert!(model.quad_count() > 0, "{} est vide", path.display());
                total_quads += model.quad_count();
                count += 1;
            }
        }
        assert!(count >= 394, "{count} modèles");
        assert!(total_quads > 50_000, "{total_quads} quadrilatères au total");
    }

    fn inside((f, t): (Vec3, Vec3), p: Vec3) -> bool {
        p.cmpgt(f).all() && p.cmplt(t).all()
    }

    /// Aucune face absente et aucun texel `.` collé à un voisin ne laisse voir à travers un modèle ;
    /// les ouvertures intentionnelles (non recouvertes par un voisin) restent libres.
    #[test]
    fn no_model_has_holes() {
        let dir = models_dir();
        let mut holes = Vec::new();
        for category in CATEGORIES {
            for entry in std::fs::read_dir(dir.join(category)).unwrap() {
                let path = entry.unwrap().path();
                let name = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
                let text = std::fs::read_to_string(&path).unwrap();
                let model = ItemModel::parse(&text, name.ends_with("Gauntlet"), name.ends_with("Bow")).unwrap();
                let file: ModelFile = serde_json::from_str(&text).unwrap();
                let part_of = |c: &CubeFile| {
                    let mount = Mount::parse(&c.bone).unwrap();
                    let wrist = mount == Mount::ArmR && WRIST.iter().any(|w| c.name.starts_with(w));
                    model.parts.iter().position(|p| p.mount == mount && p.wrist == wrist).unwrap()
                };
                let bounds = |c: &CubeFile| (Vec3::from(c.from), Vec3::from(c.to));
                let key = |n: Vec3, p: Vec3| (n.round().as_ivec3().to_array(), (p.dot(n) * 1000.0).round() as i64);
                let mut planes: HashMap<_, Vec<(Vec3, Vec3)>> = HashMap::new();
                let mut missing = 0;
                for (i, cube) in file.cubes.iter().enumerate() {
                    let part = part_of(cube);
                    planes.clear();
                    for q in &model.parts[part].quads {
                        let n = (q.corners[1] - q.corners[0]).cross(q.corners[3] - q.corners[0]).normalize_or_zero();
                        let (lo, hi) = q.corners.iter().fold((Vec3::MAX, Vec3::MIN), |(lo, hi), c| (lo.min(*c), hi.max(*c)));
                        planes.entry(key(n, q.corners[0])).or_default().push((lo, hi));
                    }
                    let same_part: Vec<(Vec3, Vec3)> =
                        file.cubes.iter().enumerate().filter(|&(j, c)| j != i && part_of(c) == part).map(|(_, c)| bounds(c)).collect();
                    let all_others: Vec<(Vec3, Vec3)> =
                        file.cubes.iter().enumerate().filter(|&(j, _)| j != i).map(|(_, c)| bounds(c)).collect();
                    let (f, t) = bounds(cube);
                    for face in FACES {
                        let frame = FaceFrame::new(face, f, t).unwrap();
                        if frame.lu <= 0.0 || frame.lv <= 0.0 {
                            continue;
                        }
                        let texels = cube.faces.get(face).and_then(|rows| Texels::new(rows, &frame));
                        let touching_all_2d = project_touching(&frame, all_others.iter().copied());
                        let mut ea: Vec<f32> = (1..4).map(|k| k as f32 * frame.lu / 4.0).collect();
                        let mut eb: Vec<f32> = (1..4).map(|k| k as f32 * frame.lv / 4.0).collect();
                        if let Some(ref t_grid) = texels {
                            ea.extend((1..t_grid.w).map(|k| k as f32 * t_grid.cu));
                            eb.extend((1..t_grid.rows.len()).map(|k| k as f32 * t_grid.cv));
                        }
                        for &(of, ot) in &same_part {
                            ea.extend([(of - frame.o).dot(frame.u), (ot - frame.o).dot(frame.u)]);
                            eb.extend([(of - frame.o).dot(frame.v), (ot - frame.o).dot(frame.v)]);
                        }
                        let (ea, eb) = (cuts(frame.lu, ea), cuts(frame.lv, eb));
                        let normal = frame.n * vec3(-1.0, 1.0, 1.0);
                        for a in ea.windows(2) {
                            for b in eb.windows(2) {
                                let (am, bm) = ((a[0] + a[1]) * 0.5, (b[0] + b[1]) * 0.5);
                                let p = frame.at(am, bm);
                                if same_part.iter().any(|&c| inside(c, p + frame.n * OUTSIDE)) {
                                    continue;
                                }
                                if let Some(ref t_grid) = texels {
                                    let col = ((am / t_grid.cu) as usize).min(t_grid.w - 1);
                                    let row = ((bm / t_grid.cv) as usize).min(t_grid.rows.len() - 1);
                                    let ch = t_grid.rows[row].chars().nth(col).unwrap_or('.');
                                    if ch == '.' {
                                        let (ta0, ta1) = (col as f32 * t_grid.cu, (col + 1) as f32 * t_grid.cu);
                                        let (tb0, tb1) = (row as f32 * t_grid.cv, (row + 1) as f32 * t_grid.cv);
                                        let overlaps_neighbor = touching_all_2d
                                            .iter()
                                            .any(|&(a0, a1, b0, b1)| a1 > ta0 + EPS && a0 < ta1 - EPS && b1 > tb0 + EPS && b0 < tb1 - EPS);
                                        if !overlaps_neighbor {
                                            continue;
                                        }
                                    }
                                }
                                let m = mirror(p);
                                let drawn = planes.get(&key(normal, m)).is_some_and(|rects| {
                                    rects.iter().any(|(lo, hi)| m.cmpge(*lo - 1e-4).all() && m.cmple(*hi + 1e-4).all())
                                });
                                if !drawn {
                                    missing += 1;
                                }
                            }
                        }
                    }
                }
                if missing > 0 {
                    holes.push(format!("{} ({missing})", path.file_name().unwrap().to_string_lossy()));
                }
            }
        }
        assert!(holes.is_empty(), "{} modèles troués : {}", holes.len(), holes.join(", "));
    }

    #[test]
    fn mobile_joint_seams_under_arms_are_sealed() {
        let chest = model(item("ironPlateChestplate")).unwrap();
        let body = chest.parts.iter().find(|p| p.mount == Mount::Body).unwrap();
        // `plastron::east` (x=12.7 -> mirror.x=-4.7) a des `.` sous le bras `armR` (`gantelet_d`,
        // y=11.6..18.8, z=-0.6..4.6 -> mirror.z=-2.6..2.6) : rebouchés pour quand le bras se lève
        let sample = mirror(vec3(12.7, 15.0, 2.0));
        let sealed = body.quads.iter().any(|q| {
            let n = (q.corners[1] - q.corners[0]).cross(q.corners[3] - q.corners[0]).normalize_or_zero();
            let (lo, hi) = q.corners.iter().fold((Vec3::MAX, Vec3::MIN), |(lo, hi), c| (lo.min(*c), hi.max(*c)));
            (n.x - -1.0).abs() < 0.01 && (sample.x - lo.x).abs() < 1e-3 && sample.cmpge(lo - 1e-3).all() && sample.cmple(hi + 1e-3).all()
        });
        assert!(sealed, "le flanc du plastron sous le bras doit être fermé en {sample}");
    }

    #[test]
    fn open_helmets_keep_their_face_window() {
        let dir = models_dir().join("armor");
        let cases = [
            ("IronMailHelmet", "capuche"),
            ("BronzeMailHelmet", "capuche"),
            ("AdamantineMailHelmet", "capuche"),
            ("CopperScaleHelmet", "aventail"),
            ("BoneHelmet", "crane"),
            ("AdamantinePlateHelmet", "heaume"),
        ];
        for (model_id, cube_name) in cases {
            let text = std::fs::read_to_string(dir.join(format!("{model_id}.json"))).unwrap();
            let model = ItemModel::parse(&text, false, false).unwrap();
            let file: ModelFile = serde_json::from_str(&text).unwrap();
            let head_part = model.parts.iter().find(|p| p.mount == Mount::Head).unwrap();
            let cube = file.cubes.iter().find(|c| c.name == cube_name).unwrap();
            let (f, t) = (Vec3::from(cube.from), Vec3::from(cube.to));
            let frame = FaceFrame::new("south", f, t).unwrap();
            let rows = cube.faces.get("south").unwrap();
            let grid = Texels::new(rows, &frame).unwrap();
            let others: Vec<(Vec3, Vec3)> = file
                .cubes
                .iter()
                .filter(|c| c.bone == "head" && c.name != cube_name)
                .map(|c| (Vec3::from(c.from), Vec3::from(c.to)))
                .collect();
            let mut open_points = Vec::new();
            for (r, row) in rows.iter().enumerate() {
                for (c, ch) in row.chars().take(grid.w).enumerate() {
                    if ch != '.' {
                        continue;
                    }
                    let (ta0, ta1) = (c as f32 * grid.cu, (c + 1) as f32 * grid.cu);
                    let (tb0, tb1) = (r as f32 * grid.cv, (r + 1) as f32 * grid.cv);
                    let overlaps = others.iter().any(|&(of, ot)| {
                        let d_plane = frame.o.z + OUTSIDE;
                        if !(of.z < d_plane && d_plane < ot.z) {
                            return false;
                        }
                        let (a0, a1) = (of.x - frame.o.x, ot.x - frame.o.x);
                        let (b0, b1) = (frame.o.y - ot.y, frame.o.y - of.y);
                        a1 > ta0 + EPS && a0 < ta1 - EPS && b1 > tb0 + EPS && b0 < tb1 - EPS
                    });
                    if !overlaps {
                        open_points.push(mirror(frame.at((ta0 + ta1) * 0.5, (tb0 + tb1) * 0.5)));
                    }
                }
            }
            assert!(!open_points.is_empty(), "{model_id} doit avoir des texels ouverts");
            for pt in open_points {
                let blocked = head_part.quads.iter().any(|q| {
                    let n = (q.corners[1] - q.corners[0]).cross(q.corners[3] - q.corners[0]).normalize_or_zero();
                    let (lo, hi) = q.corners.iter().fold((Vec3::MAX, Vec3::MIN), |(lo, hi), c| (lo.min(*c), hi.max(*c)));
                    (n.z - 1.0).abs() < 0.01 && (pt.z - lo.z).abs() < 1e-3 && pt.cmpge(lo - 1e-3).all() && pt.cmple(hi + 1e-3).all()
                });
                assert!(!blocked, "{model_id}::{cube_name} a rebouché l'ouverture du visage en {pt}");
            }
        }
    }

    #[test]
    fn flush_embedded_gems_are_not_overfilled() {
        let dir = models_dir().join("weapons");
        for model_id in ["AdamantineGauntlet", "EtheriumMithrilGauntlet", "EtheriumOrichalcumGauntlet", "EtheriumAdamantineGauntlet"] {
            let text = std::fs::read_to_string(dir.join(format!("{model_id}.json"))).unwrap();
            let model = ItemModel::parse(&text, true, false).unwrap();
            let file: ModelFile = serde_json::from_str(&text).unwrap();
            let dos = file.cubes.iter().find(|c| c.name == "dos").unwrap();
            let frame = FaceFrame::new("east", Vec3::from(dos.from), Vec3::from(dos.to)).unwrap();
            let rows = dos.faces.get("east").unwrap();
            let grid = Texels::new(rows, &frame).unwrap();
            let dot_pts: Vec<Vec3> = (0..rows.len())
                .flat_map(|r| {
                    rows[r]
                        .chars()
                        .enumerate()
                        .filter(|&(_, ch)| ch == '.')
                        .map(move |(c, _)| mirror(frame.at((c as f32 + 0.5) * grid.cu, (r as f32 + 0.5) * grid.cv)))
                })
                .collect();
            assert!(!dot_pts.is_empty(), "{model_id} sans texel transparent sur dos");
            let arm_part = model.parts.iter().find(|p| p.mount == Mount::ArmR).unwrap();
            // Le cube `gemme` s'arrête à x = 17.0 (mirror.x = -9.0) ; `dos` ne doit émettre aucun quad dessus
            let dos_mirror_x = mirror(Vec3::from(dos.to)).x;
            for dot_pt in dot_pts {
                let count_on_dot = arm_part
                    .quads
                    .iter()
                    .filter(|q| {
                        let (lo, hi) = q.corners.iter().fold((Vec3::MAX, Vec3::MIN), |(lo, hi), c| (lo.min(*c), hi.max(*c)));
                        (lo.x - dos_mirror_x).abs() < 1e-3
                            && (hi.x - dos_mirror_x).abs() < 1e-3
                            && dot_pt.y >= lo.y - 1e-3
                            && dot_pt.y <= hi.y + 1e-3
                            && dot_pt.z >= lo.z - 1e-3
                            && dot_pt.z <= hi.z + 1e-3
                    })
                    .count();
                assert!(count_on_dot <= 1, "{model_id} ne doit jamais superposer un quad de `dos` sur `{dot_pt}` ({count_on_dot})");
            }
        }
    }

    #[test]
    fn weapons_tools_and_armor_items_have_models() {
        let ids = ["steelSword", "ironPickaxe", "steelBow", "ironCrossbow", "boneHelmet", "copperPlateChestplate", "bronzeShield"];
        for id in ids {
            assert!(model(item(id)).is_some(), "{id} sans modèle");
        }
        let missing: Vec<&str> = items()
            .iter()
            .filter(|s| {
                matches!(s.category.as_str(), "Armes" | "Armures") || (s.category == "Outils" && s.item().ignition_chance().is_none())
            })
            .filter(|s| model(s.item()).is_none())
            .map(|s| s.id.as_str())
            .collect();
        assert!(missing.is_empty(), "objets sans modèle : {missing:?}");
    }

    #[test]
    fn held_sword_points_forward_from_the_right_fist() {
        let mut cfg = atlas().defaut("humain");
        cfg.retouch(true);
        let f = figure(&cfg, &paint(&cfg));
        let outfit = Outfit::new([], Some(item("steelSword")));
        assert!(outfit.holds_in_hand());
        let mut pose = FigurePose::default();
        outfit.raise_holding_arm(&mut pose);
        let mut frame = CreatureFrame::default();
        push_outfit(&mut frame, &cfg, &f, &pose, &outfit, Shown::All, |p| p);
        assert_eq!(frame.vertices.len(), outfit.quad_count() * 4);
        let points: Vec<Vec3> = frame.vertices.iter().map(|v| Vec3::from(v.position)).collect();
        let tip = points.iter().copied().fold(Vec3::splat(f32::MIN), |a, p| if p.z > a.z { p } else { a });
        assert!(tip.z > 10.0, "la lame part devant : {tip}");
        assert!(points.iter().all(|p| p.x < 0.0), "dans la main droite (côté −x)");
    }

    #[test]
    fn quiver_does_not_raise_right_arm_and_stays_in_body_part() {
        for arrow_id in ["ironArrow", "ironBolt"] {
            let outfit = Outfit::new([], Some(item(arrow_id)));
            assert!(outfit.held.is_some());
            assert!(!outfit.holds_in_hand(), "{arrow_id} est un carquois en `body`, pas dans la main");
            let mut pose = FigurePose::default();
            outfit.raise_holding_arm(&mut pose);
            assert_eq!(pose.bone(Bone::RightArm).rotation, Quat::IDENTITY);
        }
    }

    #[test]
    fn held_weapon_and_shield_keep_rigid_proportions_on_all_species() {
        let extent = |species: &str, corpulence: f64, item_id: &str| {
            let mut cfg = atlas().defaut(species);
            cfg.corpulence = corpulence;
            let f = figure(&cfg, &paint(&cfg));
            let m = model(item(item_id)).unwrap();
            let outfit = Outfit::new([], Some(item(item_id)));
            let pose = FigurePose::default();
            let inv_rot = if m.is_upright() { Quat::IDENTITY } else { f.bone_frames(&pose)[Bone::RightHand.index()].rotation.inverse() };
            let (mut lo, mut hi) = (Vec3::MAX, Vec3::MIN);
            outfit_quads(&cfg, &f, &pose, &outfit, Shown::All, |corners, _| {
                for c in corners {
                    let p = inv_rot * c;
                    lo = lo.min(p);
                    hi = hi.max(p);
                }
            });
            hi - lo
        };
        for item_id in ["steelSword", "ironShield"] {
            let base = extent("humain", 0.5, item_id);
            for (species, corp) in [("sylphe", 0.0), ("nain", 1.0), ("demiOrque", 1.0), ("gnome", 0.2)] {
                let ext = extent(species, corp, item_id);
                assert!((ext - base).abs().max_element() < 1e-3, "{item_id} déformé sur {species} : {ext} vs {base}");
            }
        }
    }

    #[test]
    fn bow_moves_to_left_hand_during_bow_shot_and_shield_during_guard() {
        let cfg = atlas().defaut("humain");
        let f = figure(&cfg, &paint(&cfg));

        let bow = Outfit::new([], Some(item("steelBow")));
        let mut rest_pts = Vec::new();
        outfit_quads(&cfg, &f, &FigurePose::default(), &bow, Shown::All, |c, _| rest_pts.extend(c));
        assert!(rest_pts.iter().all(|p| p.x < 0.0), "arc au repos en main droite");

        let mut shot_pose = FigurePose::default();
        shot_pose.bone_mut(Bone::LeftArm).rotation = Bone::LeftArm.rotation_from_degrees([90.0, 0.0, 0.0]);
        shot_pose.bone_mut(Bone::RightArm).rotation = Bone::RightArm.rotation_from_degrees([80.0, 0.0, -10.0]);
        shot_pose.bone_mut(Bone::RightForearm).rotation = Bone::RightForearm.rotation_from_degrees([40.0, 0.0, 0.0]);
        let mut shot_pts = Vec::new();
        outfit_quads(&cfg, &f, &shot_pose, &bow, Shown::All, |c, _| shot_pts.extend(c));
        assert!(shot_pts.iter().all(|p| p.x > 0.0), "arc en main gauche pendant bowShot");
        let (lo, hi) = shot_pts.iter().fold((Vec3::MAX, Vec3::MIN), |(lo, hi), p| (lo.min(*p), hi.max(*p)));
        assert!(hi.y - lo.y > 16.0, "arc dressé verticalement pendant bowShot : {}", hi.y - lo.y);

        let shield = Outfit::new([], Some(item("bronzeShield")));
        assert!((shield.first_person_raise() - FIRST_PERSON_SHIELD_RAISE).abs() < 1e-5);
        let mut parry_pose = FigurePose::default();
        parry_pose.raise_right_arm(FIRST_PERSON_SHIELD_RAISE);
        let mut parry_pts = Vec::new();
        outfit_quads(&cfg, &f, &parry_pose, &shield, Shown::All, |c, _| parry_pts.extend(c));
        assert!(parry_pts.iter().all(|p| p.x < 4.0), "parade droite reste côté droit");

        let mut guard_pose = FigurePose::default();
        guard_pose.bone_mut(Bone::LeftArm).rotation = Bone::LeftArm.rotation_from_degrees([80.0, 0.0, -10.0]);
        guard_pose.bone_mut(Bone::LeftForearm).rotation = Bone::LeftForearm.rotation_from_degrees([70.0, 0.0, 0.0]);
        guard_pose.bone_mut(Bone::RightArm).rotation = Bone::RightArm.rotation_from_degrees([30.0, 0.0, 0.0]);
        let mut guard_pts = Vec::new();
        outfit_quads(&cfg, &f, &guard_pose, &shield, Shown::All, |c, _| guard_pts.extend(c));
        let avg_x = guard_pts.iter().map(|p| p.x).sum::<f32>() / guard_pts.len() as f32;
        assert!(avg_x > 2.5, "bouclier levé devant le bras gauche pendant guard : avg_x={avg_x}");
    }

    #[test]
    fn drop_models_exist_and_have_valid_unit_bounds() {
        for id in ["steelSword", "ironPlateHelmet", "ironShield", "ironArrow", "ironPickaxe"] {
            let m = model(item(id)).unwrap();
            let drop = m.drop_model();
            assert!(!drop.quads.is_empty(), "{id} drop vide");
            assert!(drop.scale >= 1.4 && drop.scale <= 2.0);
            for q in &drop.quads {
                assert!((q.normal.length() - 1.0).abs() < 1e-4);
                let cross = (q.corners[1] - q.corners[0]).cross(q.corners[3] - q.corners[0]);
                assert!(cross.normalize_or_zero().dot(q.normal) > 0.99);
                for c in q.corners {
                    assert!(c.abs().max_element() <= 0.501, "{id} hors [-0.5, 0.5] : {c}");
                }
            }
        }
    }

    #[test]
    fn armor_sits_on_the_figure_and_a_gauntlet_hides_the_wrists() {
        let mut cfg = atlas().defaut("humain");
        cfg.retouch(true);
        let f = figure(&cfg, &paint(&cfg));
        let worn = [item("boneHelmet"), item("copperPlateChestplate"), item("copperPlateLeggings"), item("copperPlateBoots")];
        let outfit = Outfit::new(worn, None);
        assert_eq!(outfit.worn.len(), 4);
        let mut frame = CreatureFrame::default();
        push_outfit(&mut frame, &cfg, &f, &FigurePose::default(), &outfit, Shown::All, |p| p);
        let (lo, hi) =
            frame.vertices.iter().map(|v| Vec3::from(v.position)).fold((Vec3::MAX, Vec3::MIN), |(lo, hi), p| (lo.min(p), hi.max(p)));
        assert!(lo.y > -1.0 && hi.y < f.top + 3.0, "de la tête aux pieds : {lo} → {hi}");
        assert!(hi.x - lo.x < 20.0 && hi.z - lo.z < 16.0, "au ras du corps : {lo} → {hi}");

        let chest = model(item("copperPlateChestplate")).unwrap();
        if chest.parts.iter().any(|p| p.wrist) {
            let with = Outfit { worn: vec![chest.clone()], held: None };
            let gauntlet = Outfit { worn: vec![chest], held: model(item("flintGauntlet")) };
            let (mut a, mut b) = (CreatureFrame::default(), CreatureFrame::default());
            push_outfit(&mut a, &cfg, &f, &FigurePose::default(), &with, Shown::All, |p| p);
            push_outfit(&mut b, &cfg, &f, &FigurePose::default(), &gauntlet, Shown::All, |p| p);
            let gauntlet_quads = gauntlet.held.as_ref().unwrap().quad_count();
            assert!(b.vertices.len() < a.vertices.len() + gauntlet_quads * 4, "les poignets s'effacent sous le gantelet");
        }
    }
}
