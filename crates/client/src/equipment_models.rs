//! Modèles 3D des outils, des armes et des armures (`assets/items/modeles`, voir son README) :
//! des pavés dont chaque face est une grille de texels colorés, accrochés aux os du pantin
//! (`head`, `body`, `armL`, `armR`, `legL`, `legR`, et `hand` pour l'objet tenu).
//!
//! Le pantin des modèles a les proportions d'un humain (32 texels de haut) et sa main droite côté
//! +x ; la figure du héros a sa droite côté −x et ses proportions d'espèce. Chaque point passe
//! donc en miroir, puis suit la tête, le torse, le bras ou la jambe qui le porte à l'échelle de
//! l'espèce, et se courbe avec le membre à ses articulations. Les texels voisins de même couleur
//! d'un même rang ne font qu'un quadrilatère.
//!
//! Le modèle d'un objet porte le nom de sa fiche avec une majuscule (`steelSword` →
//! `SteelSword`) ; les arcs et arbalètes de la fiche (`steelBow`, `steelCrossbow`) prennent
//! l'arc court et l'arbalète de poing du même matériau.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

use glam::{Quat, Vec3, vec3};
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
    /// L'objet tenu, dans le poing droit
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

/// Le modèle 3D d'un objet
#[derive(Debug)]
pub(crate) struct ItemModel {
    parts: Vec<Part>,
    /// Bouclier : reste droit, il ne suit que le déplacement du poing
    upright: bool,
    /// Gantelet : masque les poignets de l'armure de torse
    gauntlet: bool,
    /// Ce que la pièce recouvre du corps
    cover: Cover,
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
/// Décalage hors de la face pour savoir si un pavé voisin la couvre
const OUTSIDE: f32 = 0.01;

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

/// La grille de texels d'une face : sa lettre à la position `a`, `b` de la face (`None` pour `.`)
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

    fn at(&self, a: f32, b: f32) -> Option<char> {
        let c = ((a / self.cu) as usize).min(self.w - 1);
        let r = ((b / self.cv) as usize).min(self.rows.len() - 1);
        self.rows[r].chars().nth(c).filter(|&ch| ch != '.')
    }
}

/// Le pavé `(from, to)` contient-il strictement `p` ?
fn inside((f, t): (Vec3, Vec3), p: Vec3) -> bool {
    p.cmpgt(f).all() && p.cmplt(t).all()
}

/// Bords triés et sans doublon d'un segment `0..len`
fn cuts(len: f32, mut edges: Vec<f32>) -> Vec<f32> {
    edges.push(0.0);
    edges.push(len);
    edges.retain(|e| (0.0..=len).contains(e));
    edges.sort_by(f32::total_cmp);
    edges.dedup_by(|a, b| (*a - *b).abs() < 1e-4);
    edges
}

/// Les morceaux d'une face qui ne sont ni peints ni collés à un pavé voisin du même os : ils
/// laisseraient voir à travers le modèle (le voisin est plus étroit que la partie laissée vide).
/// Chacun prend la couleur du texel peint le plus proche ; ils sont rendus par rangs, les morceaux
/// voisins d'une même couleur fusionnés.
fn uncovered(
    frame: &FaceFrame,
    texels: Option<&Texels>,
    others: &[(Vec3, Vec3)],
    nearest: impl Fn(Vec3) -> Option<[f32; 3]>,
) -> Vec<(Rect, [f32; 3])> {
    // Les voisins collés à la face (ou qui la traversent), seuls à pouvoir la couvrir
    let plane = frame.o + frame.n * OUTSIDE;
    let axis = frame.n.abs();
    let touching: Vec<(Vec3, Vec3)> = others
        .iter()
        .copied()
        .filter(|&(f, t)| {
            let (lo, hi) = (f.dot(axis), t.dot(axis));
            let d = plane.dot(axis);
            lo < d && d < hi
        })
        .collect();
    let project = |p: Vec3, dir: Vec3| (p - frame.o).dot(dir);
    let mut ea = Vec::new();
    let mut eb = Vec::new();
    if let Some(t) = texels {
        ea.extend((1..t.w).map(|i| i as f32 * t.cu));
        eb.extend((1..t.rows.len()).map(|i| i as f32 * t.cv));
    }
    for &(f, t) in &touching {
        ea.extend([project(f, frame.u), project(t, frame.u)]);
        eb.extend([project(f, frame.v), project(t, frame.v)]);
    }
    let (ea, eb) = (cuts(frame.lu, ea), cuts(frame.lv, eb));
    let mut out = Vec::new();
    for b in eb.windows(2) {
        let bm = (b[0] + b[1]) / 2.0;
        let mut run: Option<(f32, f32, [f32; 3])> = None;
        for a in ea.windows(2) {
            let am = (a[0] + a[1]) / 2.0;
            let hole =
                texels.and_then(|t| t.at(am, bm)).is_none() && !touching.iter().any(|&c| inside(c, frame.at(am, bm) + frame.n * OUTSIDE));
            let color = if hole { nearest(frame.at(am, bm)) } else { None };
            match (&mut run, color) {
                (Some((_, end, c)), Some(color)) if *c == color && (*end - a[0]).abs() < 1e-4 => *end = a[1],
                _ => {
                    if let Some((s, e, c)) = run.take() {
                        out.push(((s, e, b[0], b[1]), c));
                    }
                    run = color.map(|c| (a[0], a[1], c));
                }
            }
        }
        if let Some((s, e, c)) = run {
            out.push(((s, e, b[0], b[1]), c));
        }
    }
    out
}

impl ItemModel {
    fn parse(text: &str, gauntlet: bool) -> anyhow::Result<Self> {
        let file: ModelFile = serde_json::from_str(text)?;
        let palette: HashMap<char, [f32; 3]> = file.palette.iter().filter_map(|(k, v)| Some((*k, color(v)?))).collect();
        let mut parts: Vec<Part> = Vec::new();
        // Pour chaque pavé : sa partie, ses coins, les centres et couleurs de ses texels peints
        let mut cubes: Vec<(usize, (Vec3, Vec3), Painted)> = Vec::new();
        for cube in &file.cubes {
            let mount = Mount::parse(&cube.bone).ok_or_else(|| anyhow::anyhow!("os inconnu : {}", cube.bone))?;
            let wrist = mount == Mount::ArmR && WRIST.iter().any(|w| cube.name.starts_with(w));
            let index = match parts.iter().position(|p| p.mount == mount && p.wrist == wrist) {
                Some(index) => index,
                None => {
                    parts.push(Part { mount, wrist, quads: Vec::new() });
                    parts.len() - 1
                }
            };
            let part = &mut parts[index];
            let (f, t) = (Vec3::from(cube.from), Vec3::from(cube.to));
            let mut painted = Vec::new();
            for (face, rows) in &cube.faces {
                let frame = FaceFrame::new(face, f, t).ok_or_else(|| anyhow::anyhow!("face inconnue : {face}"))?;
                let Some(grid) = Texels::new(rows, &frame) else { continue };
                for (r, row) in rows.iter().enumerate() {
                    let cells: Vec<char> = row.chars().collect();
                    let mut c = 0;
                    while c < cells.len() {
                        let ch = cells[c];
                        let mut end = c + 1;
                        while end < cells.len() && cells[end] == ch {
                            end += 1;
                        }
                        if ch != '.' {
                            let rgb = *palette.get(&ch).ok_or_else(|| anyhow::anyhow!("couleur « {ch} » absente de la palette"))?;
                            let (b0, b1) = (r as f32 * grid.cv, (r + 1) as f32 * grid.cv);
                            part.quads.push(frame.quad((c as f32 * grid.cu, end as f32 * grid.cu, b0, b1), rgb));
                            for k in c..end {
                                painted.push((frame.at((k as f32 + 0.5) * grid.cu, (b0 + b1) / 2.0), rgb));
                            }
                        }
                        c = end;
                    }
                }
            }
            cubes.push((index, (f, t), painted));
        }
        // Les trous : ce que les faces laissent à découvert
        let closest = |painted: &[(Vec3, [f32; 3])], p: Vec3| {
            painted.iter().min_by(|a, b| a.0.distance_squared(p).total_cmp(&b.0.distance_squared(p))).map(|t| t.1)
        };
        for (i, (index, bounds, painted)) in cubes.iter().enumerate() {
            let others: Vec<(Vec3, Vec3)> = cubes.iter().enumerate().filter(|(j, c)| *j != i && c.0 == *index).map(|(_, c)| c.1).collect();
            let cube = &file.cubes[i];
            for face in FACES {
                let frame = FaceFrame::new(face, bounds.0, bounds.1).expect("une des six faces");
                if frame.lu <= 0.0 || frame.lv <= 0.0 {
                    continue;
                }
                let texels = cube.faces.get(face).and_then(|rows| Texels::new(rows, &frame));
                let nearest = |p: Vec3| {
                    closest(painted, p).or_else(|| {
                        let all: Vec<(Vec3, [f32; 3])> = cubes.iter().filter(|c| c.0 == *index).flat_map(|c| c.2.iter().copied()).collect();
                        closest(&all, p)
                    })
                };
                for (rect, rgb) in uncovered(&frame, texels.as_ref(), &others, nearest) {
                    parts[*index].quads.push(frame.quad(rect, rgb));
                }
            }
        }
        let cover = Cover {
            head: parts.iter().any(|p| p.mount == Mount::Head),
            chest: parts.iter().filter(|p| p.mount == Mount::Body).flat_map(|p| &p.quads).flat_map(|q| q.corners).any(|c| c.y > CHEST),
        };
        Ok(Self { parts, upright: file.upright != 0, gauntlet, cover })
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
            return match ItemModel::parse(&text, name.ends_with("Gauntlet")) {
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

    /// Lève le bras droit qui tient un objet, si le geste du moment ne le pose pas déjà
    pub(crate) fn raise_holding_arm(&self, pose: &mut FigurePose) {
        if self.held.is_some() && pose.bone(Bone::RightArm).rotation == Quat::IDENTITY {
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

    /// Un point `p` du miroir du pantin, porté par `mount`, sur la figure au repos
    fn place(&self, mount: Mount, p: Vec3) -> Vec3 {
        match mount {
            Mount::Head => vec3(p.x * self.head, self.shoulders + (p.y - 24.0) * self.head, p.z * self.head),
            Mount::Body => vec3(p.x * self.torso, self.hips + p.y - 12.0, p.z * self.torso),
            Mount::ArmR | Mount::Hand => vec3(-self.arm_x + (p.x + 6.0) * self.arms, self.hips + p.y - 12.0, p.z * self.arms),
            Mount::ArmL => vec3(self.arm_x + (p.x - 6.0) * self.arms, self.hips + p.y - 12.0, p.z * self.arms),
            Mount::LegR | Mount::LegL => vec3(p.x, p.y * self.legs, p.z),
        }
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
    quad: &mut dyn FnMut([Vec3; 4], [f32; 3]),
) {
    let fit = Fit::new(cfg);
    let width = cfg.width_scale();
    let scale = vec3(width, 1.0, width);
    let lift = vec3(0.0, figure.hover, 0.0);
    let (frames, locals) = figure.bone_frames_and_locals(pose);
    let hide_wrist = outfit.held.as_ref().is_some_and(|m| m.gauntlet);
    // Déplacement du poing, que suit seul un bouclier
    let fist = fit.place(Mount::Hand, mirror(FIST));
    let fist_shift = frames[Bone::RightHand.index()].apply(fist) - fist;
    for model in outfit.worn.iter().chain(&outfit.held) {
        for part in &model.parts {
            if part.wrist && hide_wrist {
                continue;
            }
            let bone = part.mount.bone();
            if !shown.keeps(part.mount) {
                continue;
            }
            let joints = figure.joints_of(bone);
            let bone_frame = frames[bone.index()];
            let upright = model.upright && part.mount == Mount::Hand;
            for q in &part.quads {
                let corners = q.corners.map(|p| {
                    let rest = fit.place(part.mount, p);
                    let posed = if upright { rest + fist_shift } else { figure.bent(bone_frame, &locals, joints, rest) };
                    posed * scale + lift
                });
                quad(corners, q.color);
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
    place: &dyn Fn(Vec3) -> Vec3,
) {
    if outfit.is_empty() {
        return;
    }
    let tint = pose.tint;
    let start = frame.indices.len() as u32;
    outfit_quads(cfg, figure, pose, outfit, shown, &mut |corners, color| {
        let corners = corners.map(place);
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
        for category in CATEGORIES {
            for entry in std::fs::read_dir(dir.join(category)).unwrap() {
                let path = entry.unwrap().path();
                let text = std::fs::read_to_string(&path).unwrap();
                let model = ItemModel::parse(&text, false).unwrap_or_else(|e| panic!("{} : {e}", path.display()));
                assert!(model.quad_count() > 0, "{} est vide", path.display());
                count += 1;
            }
        }
        assert!(count >= 394, "{count} modèles");
    }

    /// Aucune face de pavé ne laisse voir à travers un modèle : chaque point d'une face est soit
    /// sous un pavé voisin du même os, soit sur un quadrilatère dessiné
    #[test]
    fn no_model_has_holes() {
        let dir = models_dir();
        let mut holes = Vec::new();
        for category in CATEGORIES {
            for entry in std::fs::read_dir(dir.join(category)).unwrap() {
                let path = entry.unwrap().path();
                let text = std::fs::read_to_string(&path).unwrap();
                let model = ItemModel::parse(&text, false).unwrap();
                let file: ModelFile = serde_json::from_str(&text).unwrap();
                let part_of = |c: &CubeFile| {
                    let mount = Mount::parse(&c.bone).unwrap();
                    let wrist = mount == Mount::ArmR && WRIST.iter().any(|w| c.name.starts_with(w));
                    model.parts.iter().position(|p| p.mount == mount && p.wrist == wrist).unwrap()
                };
                let bounds = |c: &CubeFile| (Vec3::from(c.from), Vec3::from(c.to));
                // Les quadrilatères dessinés, rangés par partie, normale et plan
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
                    let others: Vec<(Vec3, Vec3)> =
                        file.cubes.iter().enumerate().filter(|&(j, c)| j != i && part_of(c) == part).map(|(_, c)| bounds(c)).collect();
                    let (f, t) = bounds(cube);
                    for face in FACES {
                        let frame = FaceFrame::new(face, f, t).unwrap();
                        if frame.lu <= 0.0 || frame.lv <= 0.0 {
                            continue;
                        }
                        // Échantillons : une grille fine, plus les bords des voisins
                        let mut ea: Vec<f32> = (1..4).map(|k| k as f32 * frame.lu / 4.0).collect();
                        let mut eb: Vec<f32> = (1..4).map(|k| k as f32 * frame.lv / 4.0).collect();
                        for &(of, ot) in &others {
                            ea.extend([(of - frame.o).dot(frame.u), (ot - frame.o).dot(frame.u)]);
                            eb.extend([(of - frame.o).dot(frame.v), (ot - frame.o).dot(frame.v)]);
                        }
                        let (ea, eb) = (cuts(frame.lu, ea), cuts(frame.lv, eb));
                        let normal = frame.n * vec3(-1.0, 1.0, 1.0);
                        for a in ea.windows(2) {
                            for b in eb.windows(2) {
                                let p = frame.at((a[0] + a[1]) / 2.0, (b[0] + b[1]) / 2.0);
                                if others.iter().any(|&c| inside(c, p + frame.n * OUTSIDE)) {
                                    continue;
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
    fn weapons_tools_and_armor_items_have_models() {
        let ids = ["steelSword", "ironPickaxe", "steelBow", "ironCrossbow", "boneHelmet", "copperPlateChestplate", "bronzeShield"];
        for id in ids {
            assert!(model(item(id)).is_some(), "{id} sans modèle");
        }
        let missing: Vec<&str> = items()
            .iter()
            .filter(|s| matches!(s.category.as_str(), "Armes" | "Armures"))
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
        let mut pose = FigurePose::default();
        outfit.raise_holding_arm(&mut pose);
        let mut frame = CreatureFrame::default();
        push_outfit(&mut frame, &cfg, &f, &pose, &outfit, Shown::All, &|p| p);
        assert_eq!(frame.vertices.len(), outfit.quad_count() * 4);
        let points: Vec<Vec3> = frame.vertices.iter().map(|v| Vec3::from(v.position)).collect();
        let tip = points.iter().copied().fold(Vec3::splat(f32::MIN), |a, p| if p.z > a.z { p } else { a });
        assert!(tip.z > 10.0, "la lame part devant : {tip}");
        assert!(points.iter().all(|p| p.x < 0.0), "dans la main droite (côté −x)");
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
        push_outfit(&mut frame, &cfg, &f, &FigurePose::default(), &outfit, Shown::All, &|p| p);
        let (lo, hi) =
            frame.vertices.iter().map(|v| Vec3::from(v.position)).fold((Vec3::MAX, Vec3::MIN), |(lo, hi), p| (lo.min(p), hi.max(p)));
        assert!(lo.y > -1.0 && hi.y < f.top + 3.0, "de la tête aux pieds : {lo} → {hi}");
        assert!(hi.x - lo.x < 20.0 && hi.z - lo.z < 16.0, "au ras du corps : {lo} → {hi}");

        let chest = model(item("copperPlateChestplate")).unwrap();
        if chest.parts.iter().any(|p| p.wrist) {
            let with = Outfit { worn: vec![chest.clone()], held: None };
            let gauntlet = Outfit { worn: vec![chest], held: model(item("flintGauntlet")) };
            let (mut a, mut b) = (CreatureFrame::default(), CreatureFrame::default());
            push_outfit(&mut a, &cfg, &f, &FigurePose::default(), &with, Shown::All, &|p| p);
            push_outfit(&mut b, &cfg, &f, &FigurePose::default(), &gauntlet, Shown::All, &|p| p);
            let gauntlet_quads = gauntlet.held.as_ref().unwrap().quad_count();
            assert!(b.vertices.len() < a.vertices.len() + gauntlet_quads * 4, "les poignets s'effacent sous le gantelet");
        }
    }
}
