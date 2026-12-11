//! Le corps du héros vu à la première personne : en baissant les yeux, on voit son torse, ses
//! jambes et ses pieds, avec la tenue peinte sur sa planche.
//!
//! - **Sans tête.** La tête (cheveux, barbe, cornes…) ne se dessine pas : l'œil est dedans.
//! - **En retrait.** Le cou se tient sous le centre de la tête, derrière l'œil. En regardant vers
//!   le bas, la tête se penche autour du cou (`OrbitCamera::first_person_offset`) : l'œil avance
//!   devant la poitrine, et l'on voit son corps et ses pieds, pas l'intérieur des épaules.
//! - **Accroupi.** Les genoux plient, les hanches descendent et le buste se penche vers l'avant
//!   au même pas que l'œil (`OrbitCamera::crouch_blend`), qui passe devant les pieds pour voir ce
//!   qu'il y a en dessous.
//! - **L'armure** portée habille le corps, sauf le casque.
//! - **Les bras** suivent le corps, sauf quand les bras du geste ou de l'objet tenu
//!   (`push_first_person_arms`) sont dessinés devant l'œil : ceux du corps se cachent alors, avec
//!   leurs manches d'armure, pour ne pas en voir quatre.

use glam::Vec3;
use herocraft_common::hero::{Appearance, SHEET_SIZE};
use herocraft_common::tangent_frame;

use crate::creatures::CreatureFrame;
use crate::equipment_models::{Outfit, Shown, push_outfit};
use crate::hero_model::{Bone, Figure, FigureGpuHandle, FigurePose, HERO_TEXTURE, push_figure_skinned_hiding, world_placement};
use crate::planet_mesh::PlanetVertex;

/// Recul du corps derrière l'œil, en blocs : le cou sous le centre de la tête (l'œil est à l'avant
/// de la tête, `HEAD_EYE_FORWARD` de la caméra)
const BACK_OFFSET: f32 = 0.12;
/// Inclinaison du buste vers l'avant, accroupi, en degrés
const CROUCH_LEAN_DEGREES: f32 = 15.0;
/// Les yeux descendent de cette part de la taille du héros, accroupi (comme la caméra)
const CROUCH_DROP: f32 = 0.2 * 0.97;

/// Os jamais dessinés à la première personne
const HEAD: [Bone; 1] = [Bone::Head];
/// La tête et les bras, quand les bras du geste sont devant l'œil
const HEAD_AND_ARMS: [Bone; 7] =
    [Bone::Head, Bone::RightArm, Bone::LeftArm, Bone::RightForearm, Bone::LeftForearm, Bone::RightHand, Bone::LeftHand];

/// Ajoute à la pose `pose` la posture accroupie, de 0 (debout) à 1 (accroupi) : genoux pliés,
/// hanches descendues, buste penché. Les pieds restent au sol, sous les hanches.
pub(crate) fn crouch(figure: &Figure, pose: &mut FigurePose, blend: f32) {
    let c = blend.clamp(0.0, 1.0);
    if c <= 0.0 {
        return;
    }
    // Lissé : le mouvement part et s'arrête en douceur
    let c = c * c * (3.0 - 2.0 * c);
    let hips = figure.pivot(Bone::RightLeg).y;
    let knee = figure.pivot(Bone::RightShin).y;
    let torso = (figure.pivot(Bone::Head).y - figure.pivot(Bone::Torso).y).max(0.0);
    let lean = CROUCH_LEAN_DEGREES * c;
    // Le buste penché abaisse déjà le cou ; les hanches descendent du reste
    let lowered_neck = torso * (1.0 - lean.to_radians().cos());
    let drop = (CROUCH_DROP * figure.body_height * c - lowered_neck).clamp(0.0, 0.6 * hips);
    // Cuisse et tibia de longueurs voisines : chacun s'incline du même angle, le pied sous la hanche
    let (thigh, shin) = ((hips - knee).max(1e-3), knee.max(1e-3));
    let bend = ((hips - drop) / (thigh + shin)).clamp(-1.0, 1.0).acos().to_degrees();
    pose.bone_mut(Bone::Body).translation.y -= drop;
    let torso_bone = pose.bone_mut(Bone::Torso);
    torso_bone.rotation = Bone::Torso.rotation_from_degrees([lean, 0.0, 0.0]) * torso_bone.rotation;
    for (leg, shin) in [(Bone::RightLeg, Bone::RightShin), (Bone::LeftLeg, Bone::LeftShin)] {
        pose.bone_mut(leg).rotation *= leg.rotation_from_degrees([bend, 0.0, 0.0]);
        pose.bone_mut(shin).rotation *= shin.rotation_from_degrees([2.0 * bend, 0.0, 0.0]);
    }
}

/// Où se tiennent les pieds du corps vu à la première personne : un peu en arrière de ceux du joueur
pub(crate) fn body_feet(player_pos: Vec3, yaw: f32, block: f32) -> Vec3 {
    let up = player_pos.normalize_or_zero();
    let (east, north) = tangent_frame(up);
    let forward = north * yaw.cos() + east * yaw.sin();
    player_pos - forward * BACK_OFFSET * block
}

/// Ajoute le corps du héros, sans la tête, au maillage des créatures, avec l'armure de `outfit`
/// (sans le casque). `arms` : dessiner aussi ses bras (faux quand ceux du geste sont devant l'œil). `handle` : le maillage GPU de la figure,
/// quand le skinning est là ; sinon, la figure est posée sur le processeur.
#[allow(clippy::too_many_arguments)]
pub(crate) fn push_body(
    frame: &mut CreatureFrame,
    cfg: &Appearance,
    figure: &Figure,
    handle: Option<&FigureGpuHandle>,
    player_pos: Vec3,
    yaw: f32,
    pose: &FigurePose,
    outfit: &Outfit,
    arms: bool,
    block: f32,
) {
    let hidden: &[Bone] = if arms { &HEAD } else { &HEAD_AND_ARMS };
    let feet = body_feet(player_pos, yaw, block);
    let place = world_placement(cfg, figure, feet, yaw, pose, block);
    push_outfit(frame, cfg, figure, pose, outfit, Shown::Body { arms }, &place);
    if let Some(handle) = handle {
        push_figure_skinned_hiding(frame, cfg, figure, handle, feet, yaw, pose, HERO_TEXTURE, hidden, block);
        return;
    }
    let up = feet.normalize_or_zero();
    let (east, north) = tangent_frame(up);
    let forward = north * yaw.cos() + east * yaw.sin();
    let left = up.cross(forward);
    let unit = cfg.taille as f32 / figure.body_height * block;
    let to_world = |p: Vec3| feet + (left * p.x + up * p.y + forward * p.z) * unit;
    let rotate = |n: Vec3| left * n.x + up * n.y + forward * n.z;
    let sheet = SHEET_SIZE as f32;
    let margin = 0.01_f32;
    let color = [pose.tint[0], pose.tint[1], pose.tint[2], 1.0];
    let start = frame.indices.len() as u32;
    for (bone, quad) in figure.posed_bones(pose, cfg.width_scale()) {
        if hidden.contains(&bone) {
            continue;
        }
        let c = quad.corners;
        let normal = rotate((c[1] - c[0]).cross(c[3] - c[0]).normalize_or_zero());
        let [u, v, w, h] = quad.uv;
        let (u0, v0, u1, v1) = ((u + margin) / sheet, (v + margin) / sheet, (u + w - margin) / sheet, (v + h - margin) / sheet);
        let base = frame.vertices.len() as u32;
        for (p, uv) in c.iter().zip([[u0, v1], [u1, v1], [u1, v0], [u0, v0]]) {
            frame.vertices.push(PlanetVertex {
                position: to_world(*p).to_array(),
                normal: normal.to_array(),
                color,
                texture: PlanetVertex::UNTEXTURED,
                light: pose.glow,
            });
            frame.uvs.push(uv);
        }
        frame.indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    frame.draws.push((Some(HERO_TEXTURE), start..frame.indices.len() as u32));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hero_model::figure;
    use herocraft_common::hero::{atlas, paint};

    fn hero() -> (Appearance, Figure) {
        let mut cfg = atlas().defaut("humain");
        cfg.retouch(true);
        let f = figure(&cfg, &paint(&cfg));
        (cfg, f)
    }

    #[test]
    fn crouching_lowers_the_neck_and_keeps_the_feet_under_the_hips() {
        let (_, f) = hero();
        let standing = f.bone_frames(&FigurePose::default());
        let mut pose = FigurePose::default();
        crouch(&f, &mut pose, 1.0);
        let crouched = f.bone_frames(&pose);
        let at = |frames: &[crate::hero_model::BoneFrame; Bone::COUNT], bone: Bone, p: Vec3| frames[bone.index()].apply(p);
        let neck = f.pivot(Bone::Head);
        let (high, low) = (at(&standing, Bone::Torso, neck), at(&crouched, Bone::Torso, neck));
        let drop = (high.y - low.y) / f.body_height;
        assert!((drop - CROUCH_DROP).abs() < 0.03, "le cou descend comme l'œil : {drop}");
        assert!(low.z > high.z + 2.0, "le buste se penche vers l'avant : {} → {}", high.z, low.z);
        // Le pied, au bout du tibia, reste au sol et sous la hanche
        let foot = Vec3::new(f.pivot(Bone::RightShin).x, 0.0, f.pivot(Bone::RightShin).z);
        let foot = at(&crouched, Bone::RightShin, foot);
        let hip = at(&crouched, Bone::RightLeg, f.pivot(Bone::RightLeg));
        assert!(foot.y.abs() < 0.5, "le pied reste au sol : {}", foot.y);
        assert!((foot.z - hip.z).abs() < 0.5, "le pied sous la hanche : {} / {}", foot.z, hip.z);
        assert!(
            f.bone_frames(&{
                let mut p = FigurePose::default();
                crouch(&f, &mut p, 0.0);
                p
            }) == standing
        );
    }

    #[test]
    fn the_head_is_never_drawn_and_the_arms_only_on_request() {
        let (cfg, f) = hero();
        let feet = Vec3::new(0.0, 1000.0, 0.0);
        let count = |arms| {
            let mut frame = CreatureFrame::default();
            push_body(&mut frame, &cfg, &f, None, feet, 0.0, &FigurePose::default(), &Outfit::default(), arms, 1.0);
            frame.indices.len() / 6
        };
        let all = f.quad_count();
        let head = f.pieces.iter().filter(|p| p.bone == Bone::Head).map(|p| p.quads.len()).sum::<usize>();
        assert!(head > 0);
        assert_eq!(count(true), all - head);
        assert!(count(false) < count(true));
    }
}
