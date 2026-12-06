//! La silhouette de lumière de la métamorphose du Druide : le héros, devenu lumière, bascule et
//! se change en bête. Le buste plonge en avant et devient le dos, les bras tournent vers le sol et
//! deviennent les pattes avant (ou les ailes), les jambes les pattes arrière, la tête suit ; puis
//! ce que le héros n'a pas (museau, oreilles, queue, crinière) pousse, et la lumière retombe sur
//! la bête.
//!
//! Chaque membre est un pavé blanc, dans le repère commun du héros et de la bête (x vers sa
//! gauche, y vers le haut, z vers l'avant, pieds à zéro, en blocs). Un pavé tourne plutôt que de
//! s'écraser : son axe long sur le héros devient son axe long sur la bête (la hauteur du buste,
//! la longueur du dos), et seule sa taille s'ajuste un peu en chemin.

use glam::{Mat3, Quat, Vec3};
use herocraft_common::hero::Appearance;
use herocraft_common::tangent_frame;

use crate::creatures::CreatureFrame;
use crate::hero_model::{Bone, Figure, FigurePose};
use crate::planet_mesh::PlanetVertex;

/// Les membres du héros
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Limb {
    RightArm,
    LeftArm,
    RightLeg,
    LeftLeg,
    Torso,
    Head,
}

impl Limb {
    const ALL: [Limb; 6] = [Limb::RightArm, Limb::LeftArm, Limb::RightLeg, Limb::LeftLeg, Limb::Torso, Limb::Head];

    fn of_bone(bone: Bone) -> Limb {
        match bone {
            Bone::RightArm | Bone::RightForearm | Bone::RightHand => Limb::RightArm,
            Bone::LeftArm | Bone::LeftForearm | Bone::LeftHand => Limb::LeftArm,
            Bone::RightLeg | Bone::RightShin => Limb::RightLeg,
            Bone::LeftLeg | Bone::LeftShin => Limb::LeftLeg,
            Bone::Head => Limb::Head,
            Bone::Body | Bone::Torso => Limb::Torso,
        }
    }

    /// Le membre du héros qui devient l'os `name` de la bête (`legFR` : patte avant droite…), ou
    /// rien pour ce que le héros n'a pas (la queue)
    fn of_beast_joint(name: &str) -> Option<Limb> {
        match name {
            "legFR" | "armR" | "wingR" => Some(Limb::RightArm),
            "legFL" | "armL" | "wingL" => Some(Limb::LeftArm),
            "legBR" | "legR" => Some(Limb::RightLeg),
            "legBL" | "legL" => Some(Limb::LeftLeg),
            "head" => Some(Limb::Head),
            "root" | "chest" | "body" => Some(Limb::Torso),
            _ => None,
        }
    }

    /// Quand le membre se met à tourner, en part de la métamorphose : le buste plonge d'abord,
    /// les bras et les jambes suivent, la tête vient en dernier
    fn start(self) -> f32 {
        match self {
            Limb::Torso => 0.0,
            Limb::RightArm | Limb::RightLeg => 0.1,
            Limb::LeftArm | Limb::LeftLeg => 0.15,
            Limb::Head => 0.25,
        }
    }
}

/// Part de la métamorphose que prend un membre pour tourner
const TURN: f32 = 0.5;
/// Ce que le héros n'a pas pousse ensuite, un pavé après l'autre, chacun en cette part
const GROW: f32 = 0.3;
/// Début et écart de la pousse
const GROW_START: f32 = 0.55;
const GROW_STEP: f32 = 0.04;

/// Un pavé, par ses 8 coins (bit 0 : x, bit 1 : y, bit 2 : z) : un pavé penché garde ses faces
pub(crate) type Cuboid = [Vec3; 8];

/// Le pavé droit entre les coins `lo` et `hi`
pub(crate) fn aligned(lo: Vec3, hi: Vec3) -> Cuboid {
    std::array::from_fn(|i| {
        Vec3::new(if i & 1 == 0 { lo.x } else { hi.x }, if i & 2 == 0 { lo.y } else { hi.y }, if i & 4 == 0 { lo.z } else { hi.z })
    })
}

fn center(c: &Cuboid) -> Vec3 {
    c.iter().copied().sum::<Vec3>() / 8.0
}

/// Les pavés des membres du héros dans la pose `pose`, en blocs, dans l'ordre de `Limb::ALL`
pub(crate) fn hero_boxes(cfg: &Appearance, figure: &Figure, pose: &FigurePose) -> [Cuboid; 6] {
    let unit = cfg.taille as f32 / figure.body_height;
    let mut bounds = [(Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)); 6];
    for (bone, quad) in figure.posed_bones(pose, cfg.width_scale()) {
        let i = Limb::ALL.iter().position(|l| *l == Limb::of_bone(bone)).unwrap_or(4);
        for c in quad.corners {
            bounds[i].0 = bounds[i].0.min(c * unit);
            bounds[i].1 = bounds[i].1.max(c * unit);
        }
    }
    // Un membre sans pièce (il n'en manque pas sur un héros) se ramasse au milieu du buste
    let middle = (bounds[4].0 + bounds[4].1) * 0.5;
    bounds.map(|b| if b.0.x > b.1.x { [middle; 8] } else { aligned(b.0, b.1) })
}

/// Un pavé posé : son centre, son orientation et ses demi-côtés
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Placed {
    center: Vec3,
    rotation: Quat,
    half: Vec3,
}

impl Placed {
    /// Le pavé de coins `c` (bit 0 : x, bit 1 : y, bit 2 : z). Un pavé retourné en miroir garde
    /// sa forme, avec un axe changé de sens
    fn of(c: &Cuboid) -> Self {
        let axes = [c[1] - c[0], c[2] - c[0], c[4] - c[0]];
        let half = Vec3::new(axes[0].length(), axes[1].length(), axes[2].length()) * 0.5;
        let unit = axes.map(|a| a.normalize_or(Vec3::ZERO));
        let (x, y) = (unit[0].normalize_or(Vec3::X), unit[1].normalize_or(Vec3::Y));
        let z = x.cross(y).normalize_or(Vec3::Z);
        let y = z.cross(x);
        Self { center: center(c), rotation: Quat::from_mat3(&Mat3::from_cols(x, y, z)).normalize(), half }
    }

    fn corners(&self) -> Cuboid {
        std::array::from_fn(|i| {
            let sign =
                Vec3::new(if i & 1 == 0 { -1.0 } else { 1.0 }, if i & 2 == 0 { -1.0 } else { 1.0 }, if i & 4 == 0 { -1.0 } else { 1.0 });
            self.center + self.rotation * (sign * self.half)
        })
    }

    /// Le même pavé, réduit à rien contre `anchor` (le point de `anchor` le plus proche) : ce
    /// qui pousse sort du corps ou de la tête, au lieu de flotter à côté
    fn seed(&self, anchor: Option<&Placed>) -> Self {
        let center = anchor.map_or(self.center, |a| {
            let local = a.rotation.inverse() * (self.center - a.center);
            a.center + a.rotation * local.clamp(-a.half, a.half)
        });
        Self { center, half: Vec3::ZERO, ..*self }
    }

    /// Ce pavé, vu dans l'orientation qui l'amène sur `to` en tournant le moins (et, à angle égal,
    /// en basculant le haut vers l'avant : le buste plonge, il ne se renverse pas) et en changeant
    /// le moins de taille
    fn facing(&self, to: &Placed) -> Self {
        let mut best = (f32::MAX, *self);
        for p in axis_rotations() {
            let rotation = self.rotation * Quat::from_mat3(&p);
            // Le pavé reste le même : ses demi-côtés suivent ses axes permutés
            let half = (p.transpose() * self.half).abs();
            let front = (rotation * (to.rotation.inverse() * Vec3::Z)).dot(Vec3::Y);
            let cost = (half - to.half).length() + 0.04 * rotation.angle_between(to.rotation) - 0.02 * front;
            if cost < best.0 {
                best = (cost, Self { center: self.center, rotation, half });
            }
        }
        best.1
    }
}

/// Les 24 rotations qui mènent les axes sur les axes
fn axis_rotations() -> Vec<Mat3> {
    let mut out = Vec::new();
    for (a, b, c) in [(0, 1, 2), (0, 2, 1), (1, 0, 2), (1, 2, 0), (2, 0, 1), (2, 1, 0)] {
        for signs in 0..8 {
            let axis = |k: usize, bit: usize| {
                let mut v = Vec3::ZERO;
                v[k] = if signs & bit == 0 { 1.0 } else { -1.0 };
                v
            };
            let m = Mat3::from_cols(axis(a, 1), axis(b, 2), axis(c, 4));
            if m.determinant() > 0.0 {
                out.push(m);
            }
        }
    }
    out
}

/// Une pièce de la silhouette : d'où elle part, où elle finit, et quand elle change
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Piece {
    from: Placed,
    to: Placed,
    start: f32,
    length: f32,
}

/// Les pièces qui mènent du héros (`hero`, de `hero_boxes`) à la bête (`beast`, ses pavés au
/// repos, de `CreatureModels::bone_boxes`, à sa taille `scale`). Le plus gros pavé de chaque
/// membre de la bête vient du membre du héros en tournant ; ses autres pavés (museau, oreilles…)
/// et ce que le héros n'a pas (la queue) poussent ensuite ; un membre du héros sans pendant se
/// fond dans le corps de la bête.
pub(crate) fn pieces(hero: &[Cuboid; 6], beast: &[(String, Cuboid)], scale: f32) -> Vec<Piece> {
    let placed: Vec<(Option<Limb>, Placed)> =
        beast.iter().map(|(name, c)| (Limb::of_beast_joint(name), Placed::of(&c.map(|p| p * scale)))).collect();
    let volume = |p: &Placed| p.half.x * p.half.y * p.half.z;
    let mut pieces = Vec::new();
    let mut grown = 0.0;
    let mut grow = |to: Placed, anchor: Option<Placed>, pieces: &mut Vec<Piece>| {
        pieces.push(Piece { from: to.seed(anchor.as_ref()), to, start: (GROW_START + GROW_STEP * grown).min(1.0 - GROW), length: GROW });
        grown += 1.0;
    };
    let body = placed.iter().filter(|p| p.0 == Some(Limb::Torso)).map(|p| p.1).max_by(|a, b| volume(a).total_cmp(&volume(b)));
    for (i, limb) in Limb::ALL.iter().enumerate() {
        let from = Placed::of(&hero[i]);
        let main = (0..placed.len())
            .filter(|&k| placed[k].0 == Some(*limb))
            .max_by(|&a, &b| volume(&placed[a].1).total_cmp(&volume(&placed[b].1)));
        match main {
            Some(k) => {
                let to = placed[k].1;
                pieces.push(Piece { from: from.facing(&to), to, start: limb.start(), length: TURN });
            }
            // Pas de pendant : le membre se fond dans le corps
            None => {
                let to = Placed { center: body.map_or(Vec3::Y * 0.5, |b| b.center), half: Vec3::ZERO, ..from };
                pieces.push(Piece { from, to, start: limb.start(), length: TURN });
            }
        }
    }
    // Ce qui pousse : d'abord les pièces des membres, puis ce que le héros n'a pas
    // (contre la pièce principale de leur membre, la queue contre le corps)
    let mains: Vec<Placed> = pieces.iter().map(|p| p.to).collect();
    let main_of = |limb: Limb| Limb::ALL.iter().position(|l| *l == limb).map(|i| mains[i]).filter(|m| m.half != Vec3::ZERO);
    for (limb, p) in &placed {
        if let Some(limb) = limb
            && !mains.contains(p)
        {
            grow(*p, main_of(*limb), &mut pieces);
        }
    }
    for (limb, p) in &placed {
        if limb.is_none() {
            grow(*p, body, &mut pieces);
        }
    }
    pieces
}

/// Lissage d'un pas de 0 à 1
fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Le pavé de la pièce à `s` (de 0 : sur le héros, à 1 : sur la bête)
pub(crate) fn piece_at(piece: &Piece, s: f32) -> Cuboid {
    let t = ease((s - piece.start) / piece.length);
    // En chemin, chaque pavé se resserre un peu : des jours s'ouvrent entre les membres
    let shrink = 1.0 - 0.6 * t * (1.0 - t);
    Placed {
        center: piece.from.center.lerp(piece.to.center, t),
        rotation: piece.from.rotation.slerp(piece.to.rotation, t),
        half: piece.from.half.lerp(piece.to.half, t) * shrink,
    }
    .corners()
}

/// Lueur des pavés : presque blanche, en gardant assez du soleil pour que chaque face, et donc
/// chaque membre, se lise. Le héros et la bête montent à la même, pour passer sans saut de l'un
/// à la silhouette.
pub(crate) const SHAPE_LIGHT: f32 = 0.7;

/// Dessine la silhouette à `s` aux pieds `feet`, tournée de `yaw`, sans texture : des pavés de
/// lumière blanche (le rendu des créatures les éclaire à blanc et le flou lumineux les fait
/// rayonner)
pub(crate) fn push(frame: &mut CreatureFrame, pieces: &[Piece], s: f32, feet: Vec3, yaw: f32, block: f32) {
    const FACES: [[usize; 4]; 6] = [[0, 4, 6, 2], [1, 3, 7, 5], [0, 1, 5, 4], [2, 6, 7, 3], [0, 2, 3, 1], [4, 5, 7, 6]];
    let up = feet.normalize_or_zero();
    let (east, north) = tangent_frame(up);
    let forward = north * yaw.cos() + east * yaw.sin();
    let left = up.cross(forward);
    let to_world = |p: Vec3| feet + (left * p.x + up * p.y + forward * p.z) * block;
    let start = frame.indices.len() as u32;
    for piece in pieces {
        let corners = piece_at(piece, s).map(to_world);
        for face in FACES {
            let normal = (corners[face[1]] - corners[face[0]]).cross(corners[face[3]] - corners[face[0]]).normalize_or_zero();
            let base = frame.vertices.len() as u32;
            for corner in face {
                frame.vertices.push(PlanetVertex {
                    position: corners[corner].to_array(),
                    normal: normal.to_array(),
                    color: [1.0, 1.0, 1.0, 1.0],
                    texture: PlanetVertex::UNTEXTURED,
                    light: SHAPE_LIGHT,
                });
                frame.uvs.push([0.0, 0.0]);
            }
            frame.indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        }
    }
    frame.draws.push((None, start..frame.indices.len() as u32));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: &Cuboid, b: &Cuboid) -> bool {
        // Un même pavé, coins dans un ordre peut-être différent
        a.iter().all(|p| b.iter().any(|q| p.abs_diff_eq(*q, 1e-4)))
    }

    #[test]
    fn the_torso_tips_forward_into_the_back_instead_of_squashing() {
        let torso = aligned(Vec3::new(-0.25, 0.8, -0.12), Vec3::new(0.25, 1.5, 0.12));
        let hero: [Cuboid; 6] = std::array::from_fn(|i| if i == 4 { torso } else { aligned(Vec3::splat(-0.1), Vec3::splat(0.1)) });
        let back = aligned(Vec3::new(-0.25, 0.5, -0.4), Vec3::new(0.25, 0.75, 0.4));
        let tail = aligned(Vec3::new(-0.05, 0.6, -1.0), Vec3::new(0.05, 0.7, -0.4));
        let beast = vec![("root".to_string(), back), ("tail".to_string(), tail)];
        let pieces = pieces(&hero, &beast, 1.0);
        let body = pieces[4];
        assert!(close(&piece_at(&body, 0.0), &torso) && close(&piece_at(&body, 1.0), &back));
        // Il tourne, sans changer de taille : à mi-chemin, son axe long n'est plus vertical
        let mid = Placed::of(&piece_at(&body, TURN * 0.5));
        let long = mid.rotation * Vec3::Z * mid.half.z;
        assert!(mid.half.z > 0.3, "{mid:?}");
        assert!(long.y.abs() > 0.1 && long.z.abs() > 0.1, "penché : {long}");
        // Le haut du buste part vers l'avant, pas vers l'arrière
        let top = piece_at(&body, TURN * 0.5).iter().copied().max_by(|a, b| a.y.total_cmp(&b.y)).unwrap();
        assert!(top.z > 0.0, "{top}");
        // La queue, que le héros n'a pas, pousse à la fin, à sa place
        let grown = pieces.last().unwrap();
        assert!(Placed::of(&piece_at(grown, 0.3)).half.length() < 1e-4);
        // … collée au dos, pas flottante derrière
        let seed = piece_at(grown, 0.0)[0];
        assert!(seed.z >= -0.4 - 1e-4 && seed.z < -0.3, "{seed}");
        assert!(close(&piece_at(grown, 1.0), &tail));
    }

    /// Les pièces de chaque forme du Druide, pour les revoir hors du jeu :
    /// `MORPH_JSON=formes.json cargo test -p herocraft_client export_morphs -- --ignored`
    #[test]
    #[ignore]
    fn export_morphs() {
        let registry = herocraft_common::CreatureRegistry::load_default();
        let (models, _) = crate::creatures::CreatureModels::load(&registry);
        let cfg = Appearance::default();
        let mut figures = crate::hero_model::FigureCache::default();
        let figure = figures.get(&cfg);
        let hero = hero_boxes(&cfg, figure, &FigurePose::default());
        let placed = |p: &Placed| serde_json::json!({"c": p.center.to_array(), "q": p.rotation.to_array(), "h": p.half.to_array()});
        let mut out = serde_json::Map::new();
        for form in ["forestWolf", "runicBear", "ancientStag", "owlbear", "peregrineFalcon", "sylvanGriffin", "voidChimera", "wendigo"] {
            let beast = models.bone_boxes(&registry, registry.find(form));
            let list: Vec<_> = pieces(&hero, &beast, 1.0)
                .iter()
                .map(|p| serde_json::json!({"from": placed(&p.from), "to": placed(&p.to), "start": p.start, "length": p.length}))
                .collect();
            out.insert(form.to_string(), serde_json::Value::Array(list));
        }
        let path = std::env::var("MORPH_JSON").unwrap_or("formes.json".into());
        std::fs::write(path, serde_json::to_string(&out).unwrap()).unwrap();
    }
}
