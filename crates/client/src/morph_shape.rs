//! La silhouette de lumière de la métamorphose du Druide : le héros, devenu lumière, voit chacun
//! de ses membres s'étirer vers la pièce de la bête qu'il devient (les bras vers les pattes avant
//! ou les ailes, les jambes vers les pattes arrière, le buste vers le corps, la tête vers la tête),
//! un membre après l'autre, puis la lumière retombe sur la bête.
//!
//! Chaque membre est un pavé blanc, dans le repère commun du héros et de la bête (x vers sa
//! gauche, y vers le haut, z vers l'avant, pieds à zéro, en blocs) : il part du pavé que le membre
//! occupe sur le héros posé et finit sur celui de l'os de la bête au repos.

use glam::Vec3;
use herocraft_common::hero::Appearance;
use herocraft_common::tangent_frame;

use crate::creatures::CreatureFrame;
use crate::hero_model::{Bone, Figure, FigurePose};
use crate::planet_mesh::PlanetVertex;

/// Les membres du héros, dans l'ordre où ils changent : les bras d'abord, puis les jambes, le
/// buste et la tête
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

    /// Le membre du héros qui devient l'os `name` de la bête (`legFR` : patte avant droite…)
    fn of_beast_joint(name: &str) -> Limb {
        match name {
            "legFR" | "armR" | "wingR" => Limb::RightArm,
            "legFL" | "armL" | "wingL" => Limb::LeftArm,
            "legBR" | "legR" => Limb::RightLeg,
            "legBL" | "legL" => Limb::LeftLeg,
            "head" => Limb::Head,
            _ => Limb::Torso,
        }
    }

    /// Rang de départ : les membres changent l'un après l'autre
    fn rank(self) -> f32 {
        match self {
            Limb::RightArm | Limb::LeftArm => 0.0,
            Limb::RightLeg | Limb::LeftLeg => 1.0,
            Limb::Torso => 2.0,
            Limb::Head => 3.0,
        }
    }
}

/// Un pavé : coin bas et coin haut
pub(crate) type Cuboid = (Vec3, Vec3);

/// Les pavés des membres du héros dans la pose `pose`, en blocs, dans l'ordre de `Limb::ALL`
pub(crate) fn hero_boxes(cfg: &Appearance, figure: &Figure, pose: &FigurePose) -> [Cuboid; 6] {
    let unit = cfg.taille as f32 / figure.body_height;
    let mut boxes = [(Vec3::splat(f32::MAX), Vec3::splat(f32::MIN)); 6];
    for (bone, quad) in figure.posed_bones(pose, cfg.width_scale()) {
        let i = Limb::ALL.iter().position(|l| *l == Limb::of_bone(bone)).unwrap_or(4);
        for c in quad.corners {
            boxes[i].0 = boxes[i].0.min(c * unit);
            boxes[i].1 = boxes[i].1.max(c * unit);
        }
    }
    // Un membre sans pièce (il n'en manque pas sur un héros) se ramasse au milieu du buste
    let middle = (boxes[4].0 + boxes[4].1) * 0.5;
    boxes.map(|b| if b.0.x > b.1.x { (middle, middle) } else { b })
}

/// Une pièce de la silhouette : d'où elle part sur le héros, où elle finit sur la bête, et à quel
/// rang elle change
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Piece {
    from: Cuboid,
    to: Cuboid,
    rank: f32,
}

/// Les pièces qui mènent du héros (`hero`, de `hero_boxes`) à la bête (`beast`, ses os au repos,
/// de `CreatureModels::bone_boxes`, à sa taille `scale`). Chaque os de la bête sort du membre
/// qui lui correspond ; un membre du héros qu'aucun os ne prend se fond dans le corps de la bête.
pub(crate) fn pieces(hero: &[Cuboid; 6], beast: &[(String, Vec3, Vec3)], scale: f32) -> Vec<Piece> {
    let mut pieces: Vec<Piece> = beast
        .iter()
        .map(|(name, lo, hi)| {
            let limb = Limb::of_beast_joint(name);
            let i = Limb::ALL.iter().position(|l| *l == limb).unwrap_or(4);
            // La queue et ce qui n'a pas d'équivalent pousse en dernier, avec la tête
            let rank = if limb == Limb::Torso && !matches!(name.as_str(), "root" | "chest" | "body") { 3.0 } else { limb.rank() };
            Piece { from: hero[i], to: (*lo * scale, *hi * scale), rank }
        })
        .collect();
    let body = beast.iter().find(|b| b.0 == "root").or(beast.first()).map_or(Vec3::Y * 0.5, |b| (b.1 + b.2) * 0.5 * scale);
    for (i, limb) in Limb::ALL.iter().enumerate() {
        if !beast.iter().any(|b| Limb::of_beast_joint(&b.0) == *limb) {
            pieces.push(Piece { from: hero[i], to: (body, body), rank: limb.rank() });
        }
    }
    pieces
}

/// Lissage d'un pas de 0 à 1
fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Écart entre deux rangs, en part de la métamorphose ; chaque pièce change pendant le reste
const RANK_STEP: f32 = 0.13;

/// Le pavé de la pièce à `s` (de 0 : sur le héros, à 1 : sur la bête). Il gonfle un peu en
/// changeant, comme une lumière qui déborde de la forme
pub(crate) fn piece_at(piece: &Piece, s: f32) -> Cuboid {
    let span = 1.0 - 3.0 * RANK_STEP;
    let t = ease((s - piece.rank * RANK_STEP) / span);
    let puff = Vec3::splat(0.24 * t * (1.0 - t));
    (piece.from.0.lerp(piece.to.0, t) - puff, piece.from.1.lerp(piece.to.1, t) + puff)
}

/// Dessine la silhouette à `s` aux pieds `feet`, tournée de `yaw`, sans texture : des pavés de
/// lumière blanche (le rendu des créatures les éclaire à blanc et le flou lumineux les fait
/// rayonner)
pub(crate) fn push(frame: &mut CreatureFrame, pieces: &[Piece], s: f32, feet: Vec3, yaw: f32, block: f32) {
    const FACES: [([usize; 4], Vec3); 6] = [
        ([0, 4, 6, 2], Vec3::NEG_X),
        ([1, 3, 7, 5], Vec3::X),
        ([0, 1, 5, 4], Vec3::NEG_Y),
        ([2, 6, 7, 3], Vec3::Y),
        ([0, 2, 3, 1], Vec3::NEG_Z),
        ([4, 5, 7, 6], Vec3::Z),
    ];
    let up = feet.normalize_or_zero();
    let (east, north) = tangent_frame(up);
    let forward = north * yaw.cos() + east * yaw.sin();
    let left = up.cross(forward);
    let to_world = |p: Vec3| feet + (left * p.x + up * p.y + forward * p.z) * block;
    let rotate = |n: Vec3| left * n.x + up * n.y + forward * n.z;
    let start = frame.indices.len() as u32;
    for piece in pieces {
        let (lo, hi) = piece_at(piece, s);
        let corners: [Vec3; 8] = std::array::from_fn(|i| {
            Vec3::new(if i & 1 == 0 { lo.x } else { hi.x }, if i & 2 == 0 { lo.y } else { hi.y }, if i & 4 == 0 { lo.z } else { hi.z })
        });
        for (face, normal) in FACES {
            let base = frame.vertices.len() as u32;
            for corner in face {
                frame.vertices.push(PlanetVertex {
                    position: to_world(corners[corner]).to_array(),
                    normal: rotate(normal).to_array(),
                    color: [1.0, 1.0, 1.0, 1.0],
                    texture: PlanetVertex::UNTEXTURED,
                    light: 1.0,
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

    fn cube(c: Vec3) -> Cuboid {
        (c - Vec3::splat(0.1), c + Vec3::splat(0.1))
    }

    #[test]
    fn each_limb_stretches_to_its_beast_bone_one_after_another() {
        let hero: [Cuboid; 6] = Limb::ALL.map(|l| cube(Vec3::Y * (1.0 + l.rank())));
        let beast = vec![
            ("root".to_string(), Vec3::new(-0.3, 0.4, -0.6), Vec3::new(0.3, 0.8, 0.6)),
            ("head".to_string(), Vec3::new(-0.2, 0.6, 0.6), Vec3::new(0.2, 0.9, 0.9)),
            ("legFR".to_string(), Vec3::new(-0.3, 0.0, 0.4), Vec3::new(-0.2, 0.4, 0.5)),
            ("tail".to_string(), Vec3::new(-0.05, 0.6, -1.0), Vec3::new(0.05, 0.7, -0.6)),
        ];
        let pieces = pieces(&hero, &beast, 1.0);
        // 4 os, plus les 3 membres sans os (bras gauche, deux jambes) qui se fondent dans le corps
        assert_eq!(pieces.len(), 7);
        let leg = pieces[2];
        assert_eq!(leg.from, hero[0], "la patte avant droite sort du bras droit");
        assert_eq!(piece_at(&leg, 0.0), hero[0]);
        let end = piece_at(&leg, 1.0);
        assert!(end.0.abs_diff_eq(beast[2].1, 1e-5) && end.1.abs_diff_eq(beast[2].2, 1e-5), "{end:?}");
        // Le bras change avant que la tête ne bouge
        let head = pieces[1];
        assert_eq!(piece_at(&head, 0.3), hero[5]);
        assert!(piece_at(&leg, 0.3).1.distance(hero[0].1) > 0.1);
        assert_eq!(pieces[3].rank, 3.0, "la queue pousse en dernier");
    }
}
