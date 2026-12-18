//! Modèles 3D des créatures. Chaque espèce est dessinée avec le modèle glTF à squelette et la
//! texture que cite sa description (`assets/creatures/*.json`).
//!
//! Les animations aussi viennent de la fiche : pour chacune (`repos`, `marche`, `course`,
//! `attaque`, `coup`, et les inactivités comme `broute` ou `sommeil`), les os qui oscillent autour
//! d'une pose. L'action que diffuse la simulation (`CreatureAction`) choisit l'animation ; la marche
//! et la course avancent au rythme du chemin parcouru, pour que les pattes ne glissent pas, et l'on
//! passe d'une animation à l'autre en fondu.
//!
//! Les os sont appliqués ici, sur le processeur (quelques centaines de sommets par bête) : le
//! maillage de toutes les créatures est refait à chaque image, puis dessiné par
//! `creature_render` avec l'éclairage et les ombres du relief.
//!
//! En ligne, les créatures viennent du serveur ; en solo, la simulation `CreatureWorld` tourne
//! dans le jeu. Les deux donnent les mêmes `CreatureView`. Une bête frappée rougit, une bête morte
//! bascule sur le flanc ; `aimed_creature` dit laquelle est sous le réticule.

use std::collections::HashMap;
use std::ops::Range;

use glam::{EulerRot, Quat, Vec3};
use herocraft_common::{CreatureAction, CreatureRegistry, CreatureSpecies, CreatureState, MOOD_HEARTS, tangent_frame};
use log::warn;

use crate::planet_mesh::PlanetVertex;
use crate::skinned_model::{Animation, SkinnedModel, Texture, skin_normal, skin_point};

/// Corps solide d'une entité, qui repousse le joueur : pieds, cap, forme à l'échelle, fixe
pub(crate) type Obstacle = (Vec3, f32, herocraft_common::Collider, bool);

/// Les corps solides des entités vivantes (un piège, de résistance 0, n'en a pas)
pub(crate) fn obstacles(views: &[CreatureView], registry: &CreatureRegistry) -> Vec<Obstacle> {
    views
        .iter()
        .filter(|v| v.death <= 0.0)
        .filter_map(|v| {
            let species = registry.get(v.species?)?;
            let mut body = species.collider();
            body.half_width *= v.scale;
            body.half_length *= v.scale;
            body.height *= v.scale;
            (body.resistance > 0.0).then_some((v.feet, v.yaw, body, species.walk_speed <= 0.0))
        })
        .collect()
}

/// Une créature à dessiner
#[derive(Debug, Clone, Copy)]
pub(crate) struct CreatureView {
    pub id: herocraft_common::CreatureId,
    /// Rang de son espèce dans le registre (`None` : espèce inconnue de ce client)
    pub species: Option<usize>,
    /// Pieds (repère du centre de la planète)
    pub feet: Vec3,
    /// Cap dans le plan tangent (0 = nord, π/2 = est)
    pub yaw: f32,
    /// Coup reçu : 1 juste après, 0 une fois passé
    pub hurt: f32,
    /// Mort : 0 vivante, puis de 0 à 1 pendant qu'elle bascule sur le flanc
    pub death: f32,
    /// Ce qu'elle fait, pour choisir son animation
    pub action: CreatureAction,
    /// Taille par rapport à un adulte (un petit est plus petit)
    pub scale: f32,
    /// Humeur d'élevage (bits `MOOD_*` : cœurs, apprivoisée, rassasiée)
    pub mood: u8,
    /// Joueur qui l'a invoquée, et allure copiée (`CreatureState::copy`)
    pub summoner: Option<herocraft_common::PlayerId>,
    pub copy: Option<u32>,
    /// Teinte multipliée à sa couleur (leurre d'ombre, ombre d'Étherium)
    pub tint: Option<[f32; 3]>,
    /// Lueur blanche du corps, de 0 à 1 (bête qui sort d'une métamorphose)
    pub glow: f32,
}

impl CreatureView {
    pub(crate) fn new(species: Option<usize>, state: &CreatureState) -> Self {
        Self {
            id: state.creature_id,
            species,
            feet: state.position,
            yaw: state.yaw,
            hurt: state.hurt,
            death: state.death,
            action: state.action,
            scale: state.scale,
            mood: state.mood,
            summoner: state.summoner,
            copy: state.copy,
            tint: None,
            glow: 0.0,
        }
    }
}

/// Rouge d'une bête qui vient d'être frappée, multiplié à sa texture
const HURT_TINT: [f32; 3] = [1.0, 0.35, 0.35];
/// Part du temps de la blessure (depuis le coup) où le corps luit en blanc
const HURT_FLASH: f32 = 0.45;
/// Recul du corps au coup, en blocs (pour un adulte)
const HURT_RECOIL: f32 = 0.18;

/// Éclat blanc d'une créature touchée, de 1 au coup à 0 (`hurt` va de 1 au coup à 0)
pub(crate) fn hurt_flash(hurt: f32) -> f32 {
    let t = ((hurt - (1.0 - HURT_FLASH)) / HURT_FLASH).clamp(0.0, 1.0);
    // Plein blanc pendant la première moitié, puis il s'efface
    (t * 2.0).min(1.0)
}

/// Recul d'une créature touchée, en blocs : il part vite et revient doucement
pub(crate) fn hurt_recoil(hurt: f32) -> f32 {
    let since = 1.0 - hurt.clamp(0.0, 1.0);
    if hurt <= 0.0 {
        return 0.0;
    }
    let out = (since / 0.15).min(1.0);
    let back = ((since - 0.15) / 0.6).clamp(0.0, 1.0);
    HURT_RECOIL * out * (1.0 - back * back * (3.0 - 2.0 * back))
}

/// Rapidité avec laquelle la vitesse mesurée suit la vraie, par seconde : les positions arrivent
/// au rythme du réseau, pas des images
const SPEED_SMOOTHING: f32 = 6.0;
/// Sous cette fraction de son allure de marche, la bête est à l'arrêt : elle quitte la marche
const STILL_RATIO: f32 = 0.1;
/// Durée du fondu d'une animation à la suivante, en secondes
const BLEND_TIME: f32 = 0.3;
/// Côté du pavé gris d'une espèce sans modèle, en blocs
const PLACEHOLDER_SIZE: f32 = 0.6;
/// Niveaux de détail de l'animation : au-delà de ces distances à la caméra (en blocs), la pose
/// d'une bête n'est recalculée qu'une image sur 2, puis une sur 4 (les images sont réparties entre
/// les bêtes). De loin, la différence ne se voit pas ; le calcul des os, lui, est divisé d'autant.
const POSE_LOD_DISTANCES: [f32; 2] = [40.0, 90.0];

/// Mouvement d'un os de la fiche, son nœud trouvé dans le modèle, angles en radians
#[derive(Debug, Clone, Copy)]
struct Motion {
    node: usize,
    rotation: Vec3,
    rotation_fixe: Vec3,
    translation: Vec3,
    translation_fixe: Vec3,
    phase: f32,
    frequence: f32,
}

/// Une animation de la fiche, prête à jouer sur son modèle
#[derive(Debug, Clone)]
struct RigAnimation {
    /// Animation du glTF jouée dessous
    clip: Option<String>,
    cycle: f32,
    foulee: Option<f32>,
    motions: Vec<Motion>,
}

/// Le modèle d'une espèce et ses animations
struct Rig {
    model: SkinnedModel,
    animations: HashMap<String, RigAnimation>,
}

impl Rig {
    /// Associe les animations de la fiche aux os du modèle. Renvoie aussi les os de la fiche que le
    /// modèle n'a pas. Une fiche sans animations joue l'animation `repos` du glTF en marchant,
    /// comme le bestiaire.
    fn new(model: SkinnedModel, species: &CreatureSpecies) -> (Self, Vec<String>) {
        let mut animations = HashMap::new();
        let mut missing = Vec::new();
        for (name, animation) in &species.model.animations {
            let mut motions = Vec::new();
            for (pattern, m) in &animation.os {
                let nodes = model.nodes_matching(pattern);
                if nodes.is_empty() {
                    missing.push(format!("{name}/{pattern}"));
                }
                let radians = |a: [f32; 3]| Vec3::from(a.map(f32::to_radians));
                motions.extend(nodes.into_iter().enumerate().map(|(k, node)| Motion {
                    node,
                    rotation: radians(m.rotation),
                    rotation_fixe: radians(m.rotation_fixe),
                    translation: Vec3::from(m.translation),
                    translation_fixe: Vec3::from(m.translation_fixe),
                    phase: m.phase + k as f32 * m.decalage,
                    frequence: m.frequence,
                }));
            }
            if let Some(clip) = animation.clip.as_ref().filter(|c| model.animation(c).is_none()) {
                missing.push(format!("{name}/clip {clip}"));
            }
            animations.insert(
                name.clone(),
                RigAnimation { clip: animation.clip.clone(), cycle: animation.cycle, foulee: animation.foulee, motions },
            );
        }
        if animations.is_empty()
            && let Some(clip) = model.animation("repos")
        {
            let cycle = clip.duration.max(1e-3);
            let foulee = Some(species.walk_speed.max(0.1) * cycle);
            animations.insert("marche".into(), RigAnimation { clip: Some("repos".into()), cycle, foulee, motions: Vec::new() });
        }
        (Self { model, animations }, missing)
    }

    /// Animation `name` de la fiche, ou celle qui la remplace : la course faute de mieux devient la
    /// marche, le reste le repos (`None` : la pose de repos du modèle)
    fn resolve<'a>(&self, name: &'a str) -> Option<&'a str> {
        let fallbacks: &[&'a str] = match name {
            "course" => &[name, "marche", "repos"],
            _ => &[name, "repos"],
        };
        fallbacks.iter().copied().find(|n| self.animations.contains_key(*n))
    }

    /// Ajoute à `pose` (angles d'Euler et déplacement de chaque nœud) l'animation `name` à la
    /// fraction `phase` de son cycle, avec le poids `weight`
    fn accumulate(&self, name: &str, phase: f32, weight: f32, pose: &mut [(Vec3, Vec3)]) {
        let Some(animation) = self.animations.get(name) else { return };
        for m in &animation.motions {
            let wave = (std::f32::consts::TAU * (phase * m.frequence + m.phase)).sin();
            let (angles, offset) = &mut pose[m.node];
            *angles += (m.rotation_fixe + m.rotation * wave) * weight;
            *offset += (m.translation_fixe + m.translation * wave) * weight;
        }
    }

    /// Les matrices des os de la bête au repos, telle qu'elle paraît sans allure en cours
    /// (`CreatureAnimator::pose` : le glTF, puis les mouvements posés par-dessus, la queue
    /// pendante comprise)
    fn rest_matrices(&self, species: &CreatureSpecies) -> Vec<glam::Mat4> {
        let current = self.resolve(CreatureAction::Repos.animation_name(species)).unwrap_or("");
        let mut pose = vec![(Vec3::ZERO, Vec3::ZERO); self.model.node_count()];
        self.accumulate(current, 0.0, 1.0, &mut pose);
        let offsets: Vec<(Quat, Vec3)> = pose.into_iter().map(|(a, t)| (Quat::from_euler(EulerRot::YXZ, a.y, a.x, a.z), t)).collect();
        let clip = self.clip(current, 0.0);
        self.model.posed_matrices(clip.map(|(a, _)| a), clip.map_or(0.0, |(_, t)| t), &offsets)
    }

    /// Animation du glTF de l'animation `name`, et l'instant à jouer pour la fraction `phase`
    fn clip(&self, name: &str, phase: f32) -> Option<(&Animation, f32)> {
        let clip = self.model.animation(self.animations.get(name)?.clip.as_ref()?)?;
        Some((clip, phase.rem_euclid(1.0) * clip.duration))
    }
}

/// Le pavé de 24 sommets `c`, posé par `matrices` : ses axes sont ceux de ses faces (un pavé
/// modelé penché, comme une queue, le reste), ses coins dans l'ordre bit 0 : x, bit 1 : y, bit 2 : z
fn oriented(c: &[crate::skinned_model::ModelVertex], matrices: &[glam::Mat4], lift: Vec3) -> [Vec3; 8] {
    let points: Vec<Vec3> = c.iter().map(|v| skin_point(matrices, v, v.position) + lift).collect();
    let normals: Vec<Vec3> = c.iter().map(|v| skin_normal(matrices, v)).collect();
    let a = normals.first().copied().unwrap_or(Vec3::X).normalize_or(Vec3::X);
    let b = normals.iter().copied().find(|n| n.dot(a).abs() < 0.5).unwrap_or(a.any_orthonormal_vector());
    let z = a.cross(b).normalize_or(a.any_orthonormal_vector());
    let y = z.cross(a);
    let axes = [a, y, z];
    let span = axes.map(|axis| points.iter().fold((f32::MAX, f32::MIN), |(lo, hi), p| (lo.min(p.dot(axis)), hi.max(p.dot(axis)))));
    std::array::from_fn(|i| (0..3).map(|k| axes[k] * if i & (1 << k) == 0 { span[k].0 } else { span[k].1 }).sum())
}

/// Les modèles des espèces du registre, dans son ordre (`None` : modèle illisible)
pub(crate) struct CreatureModels {
    rigs: Vec<Option<Rig>>,
}

impl CreatureModels {
    /// Lit le modèle et la texture de chaque espèce. Les textures, dans le même ordre, sont pour le
    /// rendu ; un fichier illisible est signalé, l'espèce est alors dessinée en pavé gris.
    pub(crate) fn load(registry: &CreatureRegistry) -> (Self, Vec<Option<Texture>>) {
        let mut rigs = Vec::new();
        let mut textures = Vec::new();
        for species in registry.iter() {
            if species.humanoid {
                // Dessiné avec le corps des héros (`hero_model`)
                rigs.push(None);
                textures.push(None);
                continue;
            }
            let model = SkinnedModel::load(&registry.asset_path(&species.model.mesh));
            let texture = Texture::load(&registry.asset_path(&species.model.texture)).map_err(anyhow::Error::msg);
            match (model, texture) {
                (Ok(model), Ok(texture)) => {
                    let (rig, missing) = Rig::new(model, species);
                    if !missing.is_empty() {
                        warn!("Créature {} : os ou animations inconnus du modèle, ignorés : {}.", species.id, missing.join(", "));
                    }
                    rigs.push(Some(rig));
                    textures.push(Some(texture));
                }
                (Err(e), _) | (_, Err(e)) => {
                    warn!("Créature {} : modèle ou texture illisible ({e}), dessinée en pavé gris.", species.id);
                    rigs.push(None);
                    textures.push(None);
                }
            }
        }
        (Self { rigs }, textures)
    }

    fn get(&self, species: Option<usize>) -> Option<&Rig> {
        self.rigs.get(species?)?.as_ref()
    }

    /// Les pavés du corps de l'espèce `species` posée au repos (`registry`) : pour chacun, le nom
    /// de son os et ses 8 coins (bit 0 : x, bit 1 : y, bit 2 : z), en tailles de bête, dans le
    /// repère de la bête (x vers sa gauche, y vers le haut, z vers l'avant, pieds à zéro). Les
    /// bêtes sont faites de pavés de 24 sommets : chacun est repris tel quel, penché comme son os,
    /// si bien que les pavés réunis dessinent la bête exacte. Un modèle fait autrement donne un
    /// pavé par os, qui enveloppe ses sommets.
    pub(crate) fn bone_boxes(&self, registry: &CreatureRegistry, species: Option<usize>) -> Vec<(String, [Vec3; 8])> {
        let (Some(rig), Some(def)) = (self.get(species), species.and_then(|s| registry.get(s))) else { return Vec::new() };
        let model = &rig.model;
        let matrices = rig.rest_matrices(def);
        let lift = Vec3::Y * model.feet_height;
        let heaviest =
            |v: &crate::skinned_model::ModelVertex| v.joints[(0..4).max_by(|&a, &b| v.weights[a].total_cmp(&v.weights[b])).unwrap_or(0)];
        let bounds = |vs: &[crate::skinned_model::ModelVertex]| {
            vs.iter().fold((Vec3::MAX, Vec3::MIN), |(lo, hi), v| (lo.min(v.position), hi.max(v.position)))
        };
        // Chaque coin, emporté comme le sommet du pavé le plus proche (ou comme l'os du pavé)
        let posed = |vs: &[crate::skinned_model::ModelVertex], lo: Vec3, hi: Vec3, joint: u16| -> [Vec3; 8] {
            std::array::from_fn(|i| {
                let p = Vec3::new(
                    if i & 1 == 0 { lo.x } else { hi.x },
                    if i & 2 == 0 { lo.y } else { hi.y },
                    if i & 4 == 0 { lo.z } else { hi.z },
                );
                let near = vs.iter().min_by(|a, b| a.position.distance_squared(p).total_cmp(&b.position.distance_squared(p)));
                match near.filter(|v| v.position.distance_squared(p) < 1e-6) {
                    Some(v) => skin_point(&matrices, v, p) + lift,
                    None => matrices.get(joint as usize).copied().unwrap_or(glam::Mat4::IDENTITY).transform_point3(p) + lift,
                }
            })
        };
        let name = |joint: u16| model.joint_name(joint).unwrap_or("").to_string();
        let is_box = |c: &[crate::skinned_model::ModelVertex]| {
            let mut corners: Vec<[i32; 3]> = c.iter().map(|v| (v.position * 1024.0).round().as_ivec3().to_array()).collect();
            corners.sort_unstable();
            corners.dedup();
            corners.len() == 8
        };
        if !model.vertices.is_empty() && model.vertices.len().is_multiple_of(24) && model.vertices.chunks(24).all(is_box) {
            return model.vertices.chunks(24).map(|c| (name(heaviest(&c[0])), oriented(c, &matrices, lift))).collect();
        }
        let mut joints: Vec<u16> = model.vertices.iter().map(heaviest).collect();
        joints.sort_unstable();
        joints.dedup();
        joints
            .into_iter()
            .map(|j| {
                let vs: Vec<_> = model.vertices.iter().filter(|v| heaviest(v) == j).copied().collect();
                let (lo, hi) = bounds(&vs);
                (name(j), posed(&[], lo, hi, j))
            })
            .collect()
    }

    /// Pour chaque espèce, la distance de ses pieds au plus lointain de ses sommets au repos, en
    /// tailles de bête, avec une marge pour les membres qui s'étendent en bougeant
    pub(crate) fn reaches(&self) -> Vec<f32> {
        self.rigs
            .iter()
            .map(|rig| {
                rig.as_ref().map_or(0.0, |rig| {
                    let lift = Vec3::Y * rig.model.feet_height;
                    rig.model.vertices.iter().map(|v| (v.position + lift).length()).fold(0.0, f32::max) * 1.5
                })
            })
            .collect()
    }

    /// Sommets de liaison de tous les modèles, pour le GPU (`skinning.wgsl`), et pour chaque espèce
    /// (dans l'ordre du registre) son premier sommet dans cette liste (0 sans modèle)
    pub(crate) fn gpu_vertices(&self) -> (Vec<GpuModelVertex>, Vec<u32>) {
        let mut vertices = Vec::new();
        let mut starts = Vec::with_capacity(self.rigs.len());
        for rig in &self.rigs {
            starts.push(vertices.len() as u32);
            if let Some(rig) = rig {
                vertices.extend(rig.model.vertices.iter().map(|v| GpuModelVertex {
                    position: v.position.extend(v.uv[0]).to_array(),
                    normal: v.normal.extend(v.uv[1]).to_array(),
                    weights: v.weights,
                    joints: v.joints.map(u32::from),
                }));
            }
        }
        (vertices, starts)
    }
}

/// Sommet de liaison d'un modèle tel que le lit `skinning.wgsl` : position et u, normale et v,
/// poids et rangs des quatre os
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct GpuModelVertex {
    pub position: [f32; 4],
    pub normal: [f32; 4],
    pub weights: [f32; 4],
    pub joints: [u32; 4],
}

/// Pose d'une créature : l'animation du glTF jouée dessous et son instant, puis la rotation et le
/// déplacement ajoutés à chaque nœud
type Pose<'r> = (Option<(&'r Animation, f32)>, Vec<(Quat, Vec3)>);
/// Pose mise en cache : l'image où elle a été calculée, l'espèce, puis les matrices des os
type CachedPose = (u64, Option<usize>, Vec<glam::Mat4>);

/// L'allure de chaque créature : vitesse mesurée, animation jouée et celle qu'elle quitte
#[derive(Default)]
pub(crate) struct CreatureAnimator {
    gaits: HashMap<herocraft_common::CreatureId, Gait>,
    /// Images animées (une par `update`)
    frame: u64,
    /// Dernière pose calculée de chaque bête, et l'image où elle l'a été (niveaux de détail)
    poses: std::cell::RefCell<HashMap<herocraft_common::CreatureId, CachedPose>>,
}

/// Une image sur combien la pose d'une bête à `distance` blocs de la caméra est recalculée
fn pose_interval(distance: f32) -> u64 {
    if distance > POSE_LOD_DISTANCES[1] {
        4
    } else if distance > POSE_LOD_DISTANCES[0] {
        2
    } else {
        1
    }
}

struct Gait {
    last_feet: Vec3,
    /// Vitesse lissée, en blocs par seconde
    speed: f32,
    /// Animation jouée et fraction de son cycle
    current: String,
    phase: f32,
    /// Animation quittée, qui s'efface pendant le fondu, et fraction de son cycle
    previous: Option<(String, f32)>,
    /// Avancée du fondu, de 0 à 1
    blend: f32,
}

impl CreatureAnimator {
    /// Choisit et avance l'animation de chaque créature selon son action et le chemin parcouru
    /// depuis l'image précédente (`dt` secondes) ; `block` : taille d'un bloc
    pub(crate) fn update(&mut self, views: &[CreatureView], registry: &CreatureRegistry, models: &CreatureModels, dt: f32, block: f32) {
        self.gaits.retain(|id, _| views.iter().any(|v| v.id == *id));
        self.poses.get_mut().retain(|id, _| views.iter().any(|v| v.id == *id));
        self.frame += 1;
        for view in views {
            let gait = self.gaits.entry(view.id).or_insert(Gait {
                last_feet: view.feet,
                speed: 0.0,
                current: String::new(),
                phase: 0.0,
                previous: None,
                blend: 1.0,
            });
            let up = view.feet.normalize_or_zero();
            let step = view.feet - gait.last_feet;
            let moved = (step - up * step.dot(up)).length() / block;
            gait.last_feet = view.feet;
            if dt <= 0.0 {
                continue;
            }
            gait.speed += (moved / dt - gait.speed) * (SPEED_SMOOTHING * dt).min(1.0);
            let (Some(species), Some(rig)) = (view.species.and_then(|s| registry.get(s)), models.get(view.species)) else { continue };
            // Une entité invoquée qui apparaît joue son apparition une seule fois, au rythme du serveur
            if let CreatureAction::Apparition(done) = view.action
                && rig.animations.contains_key("apparition")
            {
                gait.current = "apparition".into();
                gait.phase = (done as f32 / 255.0).min(0.999);
                gait.previous = None;
                gait.blend = 1.0;
                continue;
            }

            let wanted = wanted_animation(view, species, rig, gait.speed);
            if wanted != gait.current {
                // De la marche à la course, les pattes gardent leur pas
                let stride = |name: &str| rig.animations.get(name).is_some_and(|a| a.foulee.is_some());
                let keep = stride(&gait.current) && stride(wanted);
                let phase = if keep { gait.phase } else { 0.0 };
                gait.previous = (!gait.current.is_empty()).then(|| (std::mem::take(&mut gait.current), gait.phase));
                gait.current = wanted.to_string();
                gait.phase = phase;
                gait.blend = if gait.previous.is_some() { 0.0 } else { 1.0 };
            }
            let advance = |name: &str, phase: f32| {
                let Some(a) = rig.animations.get(name) else { return phase };
                let step = match a.foulee {
                    Some(foulee) => moved / foulee,
                    None => dt / a.cycle,
                };
                (phase + step).rem_euclid(1.0)
            };
            gait.phase = advance(&gait.current, gait.phase);
            gait.blend = (gait.blend + dt / BLEND_TIME).min(1.0);
            gait.previous =
                if gait.blend >= 1.0 { None } else { gait.previous.take().map(|(name, phase)| (name.clone(), advance(&name, phase))) };
        }
    }

    /// Animation jouée par la créature `id`
    #[cfg(test)]
    pub(crate) fn current(&self, id: herocraft_common::CreatureId) -> Option<&str> {
        self.gaits.get(&id).map(|g| g.current.as_str())
    }

    /// Matrices des os de la bête pour cette image : recalculées, ou celles d'une image récente
    /// si elle est loin de `eye` (`pose_interval`) ; `block` : taille d'un bloc
    fn bone_matrices(&self, view: &CreatureView, species: &CreatureSpecies, rig: &Rig, eye: Option<Vec3>, block: f32) -> Vec<glam::Mat4> {
        let interval = eye.map_or(1, |eye| pose_interval(view.feet.distance(eye) / block));
        let mut poses = self.poses.borrow_mut();
        if interval > 1 {
            // Une bête qui change d'espèce (forme d'un joueur) n'a plus les mêmes os
            if let Some((at, _, matrices)) = poses.get(&view.id).filter(|p| p.1 == view.species) {
                // Chaque bête a son tour, décalé selon son identifiant
                let due = (self.frame + view.id.0).is_multiple_of(interval);
                if !due && self.frame - at < interval {
                    return matrices.clone();
                }
            }
        }
        let (clip, offsets) = self.pose(view, species, rig);
        let matrices = rig.model.posed_matrices(clip.map(|(a, _)| a), clip.map_or(0.0, |(_, t)| t), &offsets);
        if eye.is_some() {
            poses.insert(view.id, (self.frame, view.species, matrices.clone()));
        }
        matrices
    }

    /// Pose de la créature : l'animation du glTF à jouer dessous, et la rotation et le déplacement
    /// ajoutés à chaque nœud
    fn pose<'r>(&self, view: &CreatureView, species: &CreatureSpecies, rig: &'r Rig) -> Pose<'r> {
        let mut pose = vec![(Vec3::ZERO, Vec3::ZERO); rig.model.node_count()];
        let (current, phase, previous, blend) = match self.gaits.get(&view.id).filter(|g| !g.current.is_empty()) {
            Some(g) => (g.current.as_str(), g.phase, g.previous.as_ref().map(|(n, p)| (n.as_str(), *p)), g.blend),
            None => (rig.resolve(view.action.animation_name(species)).unwrap_or(""), 0.0, None, 1.0),
        };
        rig.accumulate(current, phase, blend, &mut pose);
        if let Some((name, phase)) = previous {
            rig.accumulate(name, phase, 1.0 - blend, &mut pose);
        }
        // Frappée, elle sursaute : un cycle de `coup` pendant qu'elle rougit
        let hurt = view.hurt.clamp(0.0, 1.0);
        if hurt > 0.0 && view.death <= 0.0 {
            rig.accumulate("coup", 1.0 - hurt, 1.0, &mut pose);
        }
        let offsets = pose.into_iter().map(|(a, t)| (Quat::from_euler(EulerRot::YXZ, a.y, a.x, a.z), t)).collect();
        (rig.clip(current, phase), offsets)
    }
}

/// L'animation que l'action de la créature demande, ou celle qui la remplace
fn wanted_animation<'a>(view: &CreatureView, species: &'a CreatureSpecies, rig: &Rig, speed: f32) -> &'a str {
    let moving = speed >= STILL_RATIO * species.walk_speed.max(0.1);
    let name = match view.action {
        // Bloquée ou en train de se tourner : elle se tient au repos
        CreatureAction::Marche | CreatureAction::Course if !moving => "repos",
        action => action.animation_name(species),
    };
    rig.resolve(name).unwrap_or("")
}

/// Le maillage des créatures d'une image : sommets (comme le relief), coordonnées de texture, et
/// une plage d'indices par espèce
#[derive(Default)]
pub(crate) struct CreatureFrame {
    pub vertices: Vec<PlanetVertex>,
    pub uvs: Vec<[f32; 2]>,
    /// Indices ; ceux qui portent `SKINNED_INDEX` désignent un sommet animé sur le GPU (rang dans
    /// la sortie de `skinned`), placé après `vertices` à l'envoi
    pub indices: Vec<u32>,
    /// Plages d'indices, chacune avec la texture de son espèce (`None` : pavés gris, sans texture)
    pub draws: Vec<(Option<usize>, Range<u32>)>,
    /// Esprits translucides (renard du menu), dessinés après les autres, et leur halo : plages
    /// placées après celles de `draws`
    pub ghosts: Vec<(Option<usize>, Range<u32>)>,
    pub halo: Range<u32>,
    /// Bêtes dont le GPU applique les os (`Skinning::Gpu`), et les matrices de leurs os
    pub skinned: Vec<SkinnedInstance>,
    pub bone_matrices: Vec<[[f32; 4]; 4]>,
    /// Sommets que produit le GPU pour `skinned`
    pub skinned_vertices: u32,
}

/// Bit des indices qui désignent un sommet animé sur le GPU (`CreatureFrame::indices`)
pub(crate) const SKINNED_INDEX: u32 = 1 << 31;

/// Où sont appliqués les os des bêtes
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Skinning {
    /// Chaque sommet transformé ici, puis envoyé (tests, et référence du GPU)
    #[cfg_attr(not(test), allow(dead_code))]
    Cpu,
    /// Les matrices des os seules sont envoyées : un compute shader (`skinning.wgsl`) place les
    /// sommets, des milliers de fois plus vite qu'ici
    Gpu,
}

/// Une bête animée sur le GPU : son repère, sa taille, sa teinte, et où lire et écrire
/// (miroir de `Instance` dans `skinning.wgsl`)
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct SkinnedInstance {
    /// x vers sa gauche, y vers le haut, z vers l'avant, multipliés par sa taille
    pub left: [f32; 4],
    pub up: [f32; 4],
    pub forward: [f32; 4],
    /// Pieds (xyz) et hauteur des pieds du modèle (w)
    pub feet: [f32; 4],
    /// Teinte (rgb)
    pub tint: [f32; 4],
    /// Espèce, nombre de sommets du modèle, première matrice d'os, premier sommet de sortie
    pub species: u32,
    pub vertex_count: u32,
    pub first_matrix: u32,
    pub first_output: u32,
}

/// Construit le maillage de toutes les créatures ; `block` : taille d'un bloc
/// `eye` : position de la caméra, pour animer moins souvent les bêtes lointaines (`None` : toutes
/// à chaque image)
pub(crate) fn build_frame(
    views: &[CreatureView],
    registry: &CreatureRegistry,
    models: &CreatureModels,
    animator: &CreatureAnimator,
    block: f32,
    skinning: Skinning,
    eye: Option<Vec3>,
) -> CreatureFrame {
    let mut frame = CreatureFrame::default();
    let mut hearts = Vec::new();
    let mut views = views.to_vec();
    // Une espèce sans modèle passe avec les pavés gris : une plage par texture
    let texture_of = |v: &CreatureView| v.species.filter(|_| models.get(v.species).is_some());
    views.sort_by_key(|v| texture_of(v));
    for view in &views {
        let texture = texture_of(view);
        let start = frame.indices.len() as u32;
        // Repère de la créature : x vers sa gauche, y vers le haut, z vers l'avant
        let up = view.feet.normalize_or_zero();
        let (east, north) = tangent_frame(up);
        let forward = north * view.yaw.cos() + east * view.yaw.sin();
        let left = up.cross(forward);
        // Morte, elle bascule sur le flanc autour de son axe de la tête à la queue
        let roll = view.death.clamp(0.0, 1.0) * std::f32::consts::FRAC_PI_2;
        let (left, up) = (left * roll.cos() - up * roll.sin(), up * roll.cos() + left * roll.sin());
        let hurt = view.hurt.clamp(0.0, 1.0);
        let base = view.tint.or_else(|| view.species.and_then(|s| registry.get(s)).and_then(|s| s.tint)).unwrap_or([1.0; 3]);
        // Au coup, un éclat blanc (le premier quart du temps de la blessure), puis la rougeur
        // qui s'efface ; et le corps recule un instant
        let flash = hurt_flash(hurt).max(view.glow.clamp(0.0, 1.0));
        let redness = (hurt / (1.0 - HURT_FLASH)).min(1.0) * (1.0 - flash);
        let tint = [0, 1, 2].map(|i| {
            let red = base[i] * (1.0 + (HURT_TINT[i] - 1.0) * redness);
            red + (1.0 - red) * flash
        });
        let recoil = hurt_recoil(hurt) * block * view.scale.clamp(0.1, 1.5);
        // Un petit est dessiné plus petit
        let size = block * view.scale.clamp(0.1, 1.5);
        let feet = view.feet - forward * recoil;
        let to_world = |p: Vec3| feet + (left * p.x + up * p.y + forward * p.z) * size;
        let rotate = |n: Vec3| (left * n.x + up * n.y + forward * n.z).normalize_or_zero();

        match (models.get(texture), texture.and_then(|s| registry.get(s))) {
            (Some(rig), Some(species)) => {
                let model = &rig.model;
                let matrices = animator.bone_matrices(view, species, rig, eye, block);
                if skinning == Skinning::Gpu {
                    let (left, up, forward) = (left * size, up * size, forward * size);
                    let first_output = frame.skinned_vertices;
                    frame.skinned.push(SkinnedInstance {
                        left: left.extend(0.0).to_array(),
                        up: up.extend(0.0).to_array(),
                        forward: forward.extend(0.0).to_array(),
                        feet: feet.extend(model.feet_height).to_array(),
                        // w : l'éclat du coup, qui éclaire le corps comme une lumière de bloc
                        tint: [tint[0], tint[1], tint[2], flash],
                        species: texture.unwrap_or(0) as u32,
                        vertex_count: model.vertices.len() as u32,
                        first_matrix: frame.bone_matrices.len() as u32,
                        first_output,
                    });
                    frame.bone_matrices.extend(matrices.iter().map(|m| m.to_cols_array_2d()));
                    frame.skinned_vertices += model.vertices.len() as u32;
                    frame.indices.extend(model.indices.iter().map(|i| SKINNED_INDEX | (first_output + i)));
                    let end = frame.indices.len() as u32;
                    match frame.draws.last_mut() {
                        Some((last, range)) if *last == texture && range.end == start => range.end = end,
                        _ => frame.draws.push((texture, start..end)),
                    }
                    if view.mood & MOOD_HEARTS != 0 && view.death <= 0.0 {
                        hearts.push((
                            view.feet + up / size * (species.body.height * view.scale + HEART_GAP) * block,
                            up / size,
                            forward / size,
                        ));
                    }
                    continue;
                }
                let base = frame.vertices.len() as u32;
                for v in &model.vertices {
                    let p = skin_point(&matrices, v, v.position) + Vec3::Y * model.feet_height;
                    frame.vertices.push(PlanetVertex {
                        position: to_world(p).to_array(),
                        normal: rotate(skin_normal(&matrices, v)).to_array(),
                        color: [tint[0], tint[1], tint[2], 1.0],
                        texture: PlanetVertex::UNTEXTURED,
                        light: flash,
                    });
                    frame.uvs.push(v.uv);
                }
                frame.indices.extend(model.indices.iter().map(|i| base + i));
            }
            _ => push_placeholder(&mut frame, to_world, rotate, tint),
        }

        let end = frame.indices.len() as u32;
        match frame.draws.last_mut() {
            Some((last, range)) if *last == texture && range.end == start => range.end = end,
            _ => frame.draws.push((texture, start..end)),
        }
        if view.mood & MOOD_HEARTS != 0 && view.death <= 0.0 {
            let height = texture.and_then(|s| registry.get(s)).map_or(PLACEHOLDER_SIZE, |s| s.body.height);
            hearts.push((view.feet + up * (height * view.scale + HEART_GAP) * block, up, forward));
        }
    }
    // Cœurs des bêtes amoureuses ou tout juste apprivoisées, sans texture, après tout le reste
    if !hearts.is_empty() {
        let start = frame.indices.len() as u32;
        for (base, up, forward) in hearts {
            push_heart(&mut frame, base, up, forward, block);
        }
        frame.draws.push((None, start..frame.indices.len() as u32));
    }
    frame
}

/// Hauteur des cœurs au-dessus du dos d'une bête, et côté d'un de leurs pixels, en blocs
const HEART_GAP: f32 = 0.35;
const HEART_PIXEL: f32 = 0.07;
/// Rouge des cœurs
const HEART_COLOR: [f32; 4] = [0.9, 0.12, 0.2, 1.0];
/// Dessin d'un cœur, ligne du haut d'abord
const HEART: [&str; 4] = [".X.X.", "XXXXX", ".XXX.", "..X.."];

/// Cœur en pixels de relief posé en `base` (le bas de la pointe), deux fois, croisés : il se voit
/// de face comme de profil
fn push_heart(frame: &mut CreatureFrame, base: Vec3, up: Vec3, forward: Vec3, block: f32) {
    let side = up.cross(forward);
    let px = HEART_PIXEL * block;
    // Repères directs (de travers, haut, profondeur) : les faces regardent vers l'extérieur
    for (across, depth) in [(side, forward), (forward, -side)] {
        for (row, line) in HEART.iter().enumerate() {
            for (col, _) in line.char_indices().filter(|&(_, c)| c == 'X') {
                let center = base + across * (col as f32 - 2.0) * px + up * (HEART.len() - 1 - row) as f32 * px;
                push_cube(frame, center, [across * px * 0.5, up * px * 0.5, depth * px * 0.5]);
            }
        }
    }
}

/// Cube rouge de centre `center` et de demi-axes `axes` (le deuxième vers le haut)
fn push_cube(frame: &mut CreatureFrame, center: Vec3, axes: [Vec3; 3]) {
    for axis in 0..3 {
        for sign in [1.0, -1.0] {
            let normal = axes[axis].normalize_or_zero() * sign;
            let (u, v) = (axes[(axis + 1) % 3], axes[(axis + 2) % 3]);
            let face = center + axes[axis] * sign;
            let base = frame.vertices.len() as u32;
            // Sens des sommets selon le côté : la face regarde vers l'extérieur
            let corners = if sign > 0.0 {
                [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)]
            } else {
                [(-1.0, -1.0), (-1.0, 1.0), (1.0, 1.0), (1.0, -1.0)]
            };
            for (su, sv) in corners {
                let p = face + u * su + v * sv;
                frame.vertices.push(PlanetVertex {
                    position: p.to_array(),
                    normal: normal.to_array(),
                    color: HEART_COLOR,
                    texture: PlanetVertex::UNTEXTURED,
                    light: 0.0,
                });
                frame.uvs.push([0.0, 0.0]);
            }
            frame.indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        }
    }
}

/// Créature vivante sous le réticule : la première que touche le rayon parti de `eye` dans la
/// direction `dir` (unitaire), à moins de `max_distance`. Renvoie son identifiant et la distance.
/// Chaque bête est une boîte de son corps (`CreatureSpecies::body`), tournée selon son cap ; `block`
/// : taille d'un bloc.
pub(crate) fn aimed_creature(
    views: &[CreatureView],
    registry: &CreatureRegistry,
    eye: Vec3,
    dir: Vec3,
    max_distance: f32,
    block: f32,
) -> Option<(herocraft_common::CreatureId, f32)> {
    aimed_body(views.iter().filter(|v| v.death <= 0.0), registry, eye, dir, max_distance, block)
}

/// Bête morte, couchée sur le flanc, sous le réticule (à dépecer), comme `aimed_creature`
pub(crate) fn aimed_corpse(
    views: &[CreatureView],
    registry: &CreatureRegistry,
    eye: Vec3,
    dir: Vec3,
    max_distance: f32,
    block: f32,
) -> Option<(herocraft_common::CreatureId, f32)> {
    aimed_body(views.iter().filter(|v| v.death > 0.0), registry, eye, dir, max_distance, block)
}

/// Bête de `views` que touche en premier le rayon. Une bête morte est couchée sur le flanc : sa
/// boîte a la hauteur et la largeur échangées.
fn aimed_body<'a>(
    views: impl Iterator<Item = &'a CreatureView>,
    registry: &CreatureRegistry,
    eye: Vec3,
    dir: Vec3,
    max_distance: f32,
    block: f32,
) -> Option<(herocraft_common::CreatureId, f32)> {
    views
        .filter_map(|view| {
            let body = view.species.and_then(|s| registry.get(s)).map(|s| s.body);
            let (half_width, half_length, height) = body
                .map_or((PLACEHOLDER_SIZE * 0.5, PLACEHOLDER_SIZE * 0.5, PLACEHOLDER_SIZE), |b| (b.half_width, b.half_length, b.height));
            let (half_width, height) = if view.death > 0.0 { (height * 0.5, (half_width * 2.0).max(0.4)) } else { (half_width, height) };
            let k = view.scale.clamp(0.1, 1.0);
            let (half_width, half_length, height) = (half_width * k, half_length * k, height * k);
            let up = view.feet.normalize_or_zero();
            let (east, north) = tangent_frame(up);
            let forward = north * view.yaw.cos() + east * view.yaw.sin();
            let left = up.cross(forward);
            // Le rayon dans le repère de la bête, en blocs, pieds à l'origine
            let o = (eye - view.feet) / block;
            let (o, d) = (Vec3::new(o.dot(left), o.dot(up), o.dot(forward)), Vec3::new(dir.dot(left), dir.dot(up), dir.dot(forward)));
            let (lo, hi) = (Vec3::new(-half_width, 0.0, -half_length), Vec3::new(half_width, height, half_length));
            let (mut near, mut far) = (0.0_f32, max_distance / block);
            for axis in 0..3 {
                if d[axis].abs() < 1e-6 {
                    if o[axis] < lo[axis] || o[axis] > hi[axis] {
                        return None;
                    }
                    continue;
                }
                let (a, b) = ((lo[axis] - o[axis]) / d[axis], (hi[axis] - o[axis]) / d[axis]);
                near = near.max(a.min(b));
                far = far.min(a.max(b));
            }
            (near <= far).then_some((view.id, near * block))
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
}

/// Pavé gris d'une espèce sans modèle
fn push_placeholder(frame: &mut CreatureFrame, to_world: impl Fn(Vec3) -> Vec3, rotate: impl Fn(Vec3) -> Vec3, tint: [f32; 3]) {
    const FACES: [([usize; 4], Vec3); 6] = [
        ([0, 4, 6, 2], Vec3::NEG_X),
        ([1, 3, 7, 5], Vec3::X),
        ([0, 1, 5, 4], Vec3::NEG_Y),
        ([2, 6, 7, 3], Vec3::Y),
        ([0, 2, 3, 1], Vec3::NEG_Z),
        ([4, 5, 7, 6], Vec3::Z),
    ];
    let h = PLACEHOLDER_SIZE * 0.5;
    let corners: [Vec3; 8] = std::array::from_fn(|i| {
        Vec3::new(if i & 1 == 0 { -h } else { h }, if i & 2 == 0 { 0.0 } else { PLACEHOLDER_SIZE }, if i & 4 == 0 { -h } else { h })
    });
    for (face, normal) in FACES {
        let base = frame.vertices.len() as u32;
        for corner in face {
            frame.vertices.push(PlanetVertex {
                position: to_world(corners[corner]).to_array(),
                normal: rotate(normal).to_array(),
                color: [0.5 * tint[0], 0.5 * tint[1], 0.5 * tint[2], 1.0],
                texture: PlanetVertex::UNTEXTURED,
                light: 0.0,
            });
            frame.uvs.push([0.0, 0.0]);
        }
        frame.indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use herocraft_common::CreatureId;

    fn setup() -> (CreatureRegistry, CreatureModels) {
        let registry = CreatureRegistry::load_default();
        let (models, textures) = CreatureModels::load(&registry);
        assert!(registry.iter().zip(&textures).all(|(s, t)| s.humanoid || t.is_some()));
        (registry, models)
    }

    #[test]
    fn bone_boxes_wrap_the_beast_as_it_stands() {
        let (registry, models) = setup();
        for form in ["forestWolf", "runicBear"] {
            let species = registry.find(form);
            let boxes = models.bone_boxes(&registry, species);
            // Un pavé par pavé du modèle, pas un par os : la silhouette finit sur la bête exacte
            assert_eq!(boxes.len(), models.get(species).unwrap().model.vertices.len() / 24, "{form}");
            // Chaque coin est un sommet de la bête posée : les pavés penchés (la queue) aussi
            let drawn_points: Vec<Vec3> = {
                let rig = models.get(species).unwrap();
                let m = rig.rest_matrices(registry.get(species.unwrap()).unwrap());
                rig.model.vertices.iter().map(|v| skin_point(&m, v, v.position) + Vec3::Y * rig.model.feet_height).collect()
            };
            for (name, corners) in &boxes {
                for c in corners {
                    assert!(drawn_points.iter().any(|p| p.distance(*c) < 1e-3), "{form} {name} : {c}");
                }
            }
            for joint in ["root", "head", "tail", "legFR", "legBL"] {
                assert!(boxes.iter().any(|b| b.0 == joint), "{form} : {joint}");
            }
            // Mêmes limites que la bête dessinée au repos, à quelques pixels près
            let rig = models.get(species).unwrap();
            let def = registry.get(species.unwrap()).unwrap();
            let m = rig.rest_matrices(def);
            let lift = Vec3::Y * rig.model.feet_height;
            let drawn = rig.model.vertices.iter().map(|v| skin_point(&m, v, v.position) + lift);
            let (lo, hi) = drawn.fold((Vec3::MAX, Vec3::MIN), |(lo, hi), p| (lo.min(p), hi.max(p)));
            let corners = boxes.iter().flat_map(|b| b.1);
            let (blo, bhi) = corners.fold((Vec3::MAX, Vec3::MIN), |(lo, hi), p| (lo.min(p), hi.max(p)));
            assert!(blo.abs_diff_eq(lo, 0.01) && bhi.abs_diff_eq(hi, 0.01), "{form} : {blo} {bhi} / {lo} {hi}");
        }
    }

    /// Mesure : `cargo test --release -p herocraft_client bench_build_frame -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn bench_build_frame() {
        let (registry, models) = setup();
        let species: Vec<usize> = (0..registry.len()).filter(|&s| models.get(Some(s)).is_some()).collect();
        let views: Vec<CreatureView> = (0..80)
            .map(|i| {
                let feet = Vec3::new(i as f32 * 2.0, 0.0, 1000.0);
                let action = if i % 2 == 0 { CreatureAction::Marche } else { CreatureAction::Repos };
                CreatureView {
                    id: herocraft_common::CreatureId(i as u64),
                    species: Some(species[i % species.len()]),
                    feet,
                    yaw: i as f32,
                    hurt: 0.0,
                    death: 0.0,
                    action,
                    scale: 1.0,
                    mood: 0,
                    summoner: None,
                    copy: None,
                    tint: None,
                    glow: 0.0,
                }
            })
            .collect();
        let mut animator = CreatureAnimator::default();
        let mut moving = views.clone();
        let (mut total, mut total_gpu) = (std::time::Duration::ZERO, std::time::Duration::ZERO);
        let mut vertices = 0;
        for frame in 0..300 {
            for v in moving.iter_mut() {
                v.feet.x += 0.05;
            }
            animator.update(&moving, &registry, &models, 1.0 / 60.0, 1.0);
            let t = std::time::Instant::now();
            let built = build_frame(&moving, &registry, &models, &animator, 1.0, Skinning::Cpu, None);
            let cpu = t.elapsed();
            let t = std::time::Instant::now();
            let gpu = std::hint::black_box(build_frame(&moving, &registry, &models, &animator, 1.0, Skinning::Gpu, None));
            if frame >= 60 {
                total += cpu;
                total_gpu += t.elapsed();
            }
            assert_eq!(gpu.skinned_vertices as usize, built.vertices.len());
            vertices = built.vertices.len();
        }
        println!(
            "build_frame, 80 bêtes, {vertices} sommets : {:.3} ms par image avec les os sur le CPU, {:.4} ms sur le GPU",
            total.as_secs_f64() * 1000.0 / 240.0,
            total_gpu.as_secs_f64() * 1000.0 / 240.0
        );
        // Niveaux de détail : les mêmes bêtes vues depuis l'une d'elles, réparties sur 160 blocs
        let eye = Some(Vec3::new(0.0, 0.0, 1000.0));
        let mut lod_total = std::time::Duration::ZERO;
        for frame in 0..300 {
            for v in moving.iter_mut() {
                v.feet.x += 0.05;
            }
            animator.update(&moving, &registry, &models, 1.0 / 60.0, 1.0);
            let t = std::time::Instant::now();
            std::hint::black_box(build_frame(&moving, &registry, &models, &animator, 1.0, Skinning::Gpu, eye));
            if frame >= 60 {
                lod_total += t.elapsed();
            }
        }
        println!("  avec les niveaux de détail (bêtes de 0 à 160 blocs) : {:.4} ms", lod_total.as_secs_f64() * 1000.0 / 240.0);
    }

    /// Une bête lointaine garde sa pose entre deux recalculs, une proche est recalculée à chaque image
    #[test]
    fn distant_creatures_are_posed_less_often() {
        let (registry, models) = setup();
        let species = (0..registry.len()).find(|&s| models.get(Some(s)).is_some()).unwrap();
        let view = |id: CreatureId, z: f32| CreatureView {
            id,
            species: Some(species),
            feet: Vec3::new(0.0, 0.0, z),
            yaw: 0.0,
            hurt: 0.0,
            death: 0.0,
            action: CreatureAction::Marche,
            scale: 1.0,
            mood: 0,
            summoner: None,
            copy: None,
            tint: None,
            glow: 0.0,
        };
        let eye = Some(Vec3::ZERO);
        let mut animator = CreatureAnimator::default();
        let (mut near_changes, mut far_changes) = (0, 0);
        let mut last: Option<(Vec<f32>, Vec<f32>)> = None;
        for step in 0..16 {
            let views = [view(CreatureId(1), 10.0 + step as f32 * 0.1), view(CreatureId(2), 200.0 + step as f32 * 0.1)];
            animator.update(&views, &registry, &models, 1.0 / 60.0, 1.0);
            let frame = build_frame(&views, &registry, &models, &animator, 1.0, Skinning::Gpu, eye);
            let bones = |k: usize| {
                let n = frame.skinned[k].first_matrix as usize;
                let end = frame.skinned.get(k + 1).map_or(frame.bone_matrices.len(), |i| i.first_matrix as usize);
                frame.bone_matrices[n..end].iter().flatten().flatten().copied().collect::<Vec<f32>>()
            };
            let now = (bones(0), bones(1));
            if let Some((near, far)) = &last {
                near_changes += (near != &now.0) as usize;
                far_changes += (far != &now.1) as usize;
            }
            last = Some(now);
        }
        assert_eq!(near_changes, 15, "la bête proche bouge à chaque image");
        assert!((3..=4).contains(&far_changes), "la bête lointaine change de pose une image sur 4 ({far_changes} fois sur 15)");
    }

    #[test]
    fn test_model_stands_on_the_feet_and_faces_its_heading() {
        let (registry, models) = setup();
        let boar = registry.find("sanglier").unwrap();
        let feet = Vec3::new(0.0, 0.0, 1000.0);
        let (east, north) = tangent_frame(feet.normalize());
        let animator = CreatureAnimator::default();
        for (yaw, heading) in [(0.0, north), (std::f32::consts::FRAC_PI_2, east)] {
            let view = CreatureView {
                id: CreatureId(1),
                species: Some(boar),
                feet,
                yaw,
                hurt: 0.0,
                death: 0.0,
                action: CreatureAction::Repos,
                scale: 1.0,
                mood: 0,
                summoner: None,
                copy: None,
                tint: None,
                glow: 0.0,
            };
            let frame = build_frame(&[view], &registry, &models, &animator, 1.0, Skinning::Cpu, None);
            assert_eq!(frame.draws, vec![(Some(boar), 0..frame.indices.len() as u32)]);
            assert_eq!(frame.vertices.len(), frame.uvs.len());
            let points: Vec<Vec3> = frame.vertices.iter().map(|v| Vec3::from(v.position)).collect();
            // Les pattes touchent le sol, rien n'est dessous
            let lowest = points.iter().map(|p| p.length() - feet.length()).fold(f32::MAX, f32::min);
            assert!(lowest.abs() < 1e-3, "{lowest}");
            // Le groin (le point le plus en avant) est du côté du cap
            let front = points.iter().map(|p| (*p - feet).dot(heading)).fold(f32::MIN, f32::max);
            let back = points.iter().map(|p| (*p - feet).dot(heading)).fold(f32::MAX, f32::min);
            assert!(front > -back, "tête à {front}, queue à {back}");
        }
    }

    /// Plus grand écart entre deux poses, la seconde ramenée de `shift`
    fn max_shift(a: &[PlanetVertex], b: &[PlanetVertex], shift: Vec3) -> f32 {
        a.iter().zip(b).map(|(a, b)| (Vec3::from(a.position) + shift).distance(Vec3::from(b.position))).fold(0.0, f32::max)
    }

    #[test]
    fn test_legs_swing_while_walking_and_barely_move_at_rest() {
        let (registry, models) = setup();
        let boar = registry.find("sanglier").unwrap();
        let feet = Vec3::new(0.0, 0.0, 1000.0);
        let (_, north) = tangent_frame(feet.normalize());
        let mut animator = CreatureAnimator::default();
        let mut view = CreatureView {
            id: CreatureId(7),
            species: Some(boar),
            feet,
            yaw: 0.0,
            hurt: 0.0,
            death: 0.0,
            action: CreatureAction::Repos,
            scale: 1.0,
            mood: 0,
            summoner: None,
            copy: None,
            tint: None,
            glow: 0.0,
        };
        let mesh = |animator: &CreatureAnimator, view: CreatureView| {
            build_frame(&[view], &registry, &models, animator, 1.0, Skinning::Cpu, None).vertices
        };
        let still = mesh(&animator, view);

        // Au repos, elle respire à peine
        for _ in 0..10 {
            animator.update(&[view], &registry, &models, 0.05, 1.0);
        }
        assert_eq!(animator.current(CreatureId(7)), Some("repos"));
        let idle = max_shift(&still, &mesh(&animator, view), Vec3::ZERO);
        assert!(idle < 0.03, "{idle}");

        // En marche, à son allure : les pattes balancent
        view.action = CreatureAction::Marche;
        let speed = registry.get(boar).unwrap().walk_speed;
        for _ in 0..20 {
            view.feet += north * speed * 0.05;
            animator.update(&[view], &registry, &models, 0.05, 1.0);
        }
        assert_eq!(animator.current(CreatureId(7)), Some("marche"));
        let walking = max_shift(&still, &mesh(&animator, view), view.feet - feet);
        assert!(walking > 0.05, "rien ne bouge ({walking})");

        // Marche demandée mais bête bloquée : elle reste au repos
        for _ in 0..30 {
            animator.update(&[view], &registry, &models, 0.05, 1.0);
        }
        assert_eq!(animator.current(CreatureId(7)), Some("repos"));
    }

    #[test]
    fn test_action_picks_the_animation_of_the_species_sheet() {
        let (registry, models) = setup();
        let feet = Vec3::new(0.0, 0.0, 1000.0);
        let (_, north) = tangent_frame(feet.normalize());
        let play = |id: &str, action: CreatureAction, speed: f32| {
            let species = registry.find(id).unwrap();
            let mut animator = CreatureAnimator::default();
            let mut view = CreatureView {
                id: CreatureId(1),
                species: Some(species),
                feet,
                yaw: 0.0,
                hurt: 0.0,
                death: 0.0,
                action,
                scale: 1.0,
                mood: 0,
                summoner: None,
                copy: None,
                tint: None,
                glow: 0.0,
            };
            for _ in 0..10 {
                view.feet += north * speed * 0.05;
                animator.update(&[view], &registry, &models, 0.05, 1.0);
            }
            animator.current(CreatureId(1)).unwrap().to_string()
        };
        assert_eq!(play("loup", CreatureAction::Course, 3.0), "course");
        assert_eq!(play("loup", CreatureAction::Attaque, 0.0), "attaque");
        let wolf = registry.get(registry.find("loup").unwrap()).unwrap();
        let sleep = wolf.pauses().position(|(name, _)| name == "sommeil").unwrap() as u8;
        assert_eq!(play("loup", CreatureAction::Pause(sleep), 0.0), "sommeil");
        // Le lapin n'attaque pas : il reste au repos
        assert_eq!(play("lapin", CreatureAction::Attaque, 0.0), "repos");
    }

    #[test]
    fn test_sleeping_creature_lies_down_and_switch_is_blended() {
        let (registry, models) = setup();
        let cow = registry.find("vache").unwrap();
        let species = registry.get(cow).unwrap();
        let sleep = species.pauses().position(|(name, _)| name == "sommeil").unwrap() as u8;
        let feet = Vec3::new(0.0, 0.0, 1000.0);
        let height = |vertices: &[PlanetVertex]| vertices.iter().map(|v| Vec3::from(v.position).z - feet.z).fold(0.0, f32::max);
        let mut animator = CreatureAnimator::default();
        let mut view = CreatureView {
            id: CreatureId(2),
            species: Some(cow),
            feet,
            yaw: 0.0,
            hurt: 0.0,
            death: 0.0,
            action: CreatureAction::Repos,
            scale: 1.0,
            mood: 0,
            summoner: None,
            copy: None,
            tint: None,
            glow: 0.0,
        };
        animator.update(&[view], &registry, &models, 0.05, 1.0);
        let standing = height(&build_frame(&[view], &registry, &models, &animator, 1.0, Skinning::Cpu, None).vertices);
        view.action = CreatureAction::Pause(sleep);
        animator.update(&[view], &registry, &models, 0.05, 1.0);
        let midway = height(&build_frame(&[view], &registry, &models, &animator, 1.0, Skinning::Cpu, None).vertices);
        for _ in 0..20 {
            animator.update(&[view], &registry, &models, 0.05, 1.0);
        }
        let lying = height(&build_frame(&[view], &registry, &models, &animator, 1.0, Skinning::Cpu, None).vertices);
        assert!(lying < standing - 0.3, "debout {standing}, couchée {lying}");
        // Le fondu passe par une hauteur intermédiaire
        assert!(midway < standing - 0.01 && midway > lying + 0.01, "{standing} {midway} {lying}");
    }

    #[test]
    fn test_every_sheet_bone_exists_in_its_model() {
        let registry = CreatureRegistry::load_default();
        for species in registry.iter() {
            if species.humanoid {
                continue;
            }
            let model = SkinnedModel::load(&registry.asset_path(&species.model.mesh)).unwrap();
            let (rig, missing) = Rig::new(model, species);
            assert!(missing.is_empty(), "{} : {missing:?}", species.id);
            assert!(rig.animations.contains_key("repos"), "{} : pas de repos", species.id);
            assert!(rig.animations.contains_key("coup"), "{} : pas de coup", species.id);
            if species.walk_speed > 0.0 {
                assert!(rig.animations.contains_key("marche") && rig.animations.contains_key("course"), "{}", species.id);
            }
        }
    }

    #[test]
    fn test_unknown_species_gets_a_placeholder() {
        let (registry, models) = setup();
        let views = [
            CreatureView {
                id: CreatureId(3),
                species: None,
                feet: Vec3::new(0.0, 1000.0, 0.0),
                yaw: 1.0,
                hurt: 0.0,
                death: 0.0,
                action: CreatureAction::Repos,
                scale: 1.0,
                mood: 0,
                summoner: None,
                copy: None,
                tint: None,
                glow: 0.0,
            },
            CreatureView {
                id: CreatureId(4),
                species: registry.find("lapin"),
                feet: Vec3::new(0.0, 1000.0, 0.0),
                yaw: 1.0,
                hurt: 0.0,
                death: 0.0,
                action: CreatureAction::Repos,
                scale: 1.0,
                mood: 0,
                summoner: None,
                copy: None,
                tint: None,
                glow: 0.0,
            },
        ];
        let frame = build_frame(&views, &registry, &models, &CreatureAnimator::default(), 1.0, Skinning::Cpu, None);
        assert_eq!(frame.draws.len(), 2);
        assert_eq!(frame.draws[0].0, None);
        assert_eq!(frame.draws[0].1, 0..36);
    }

    #[test]
    fn test_hurt_creature_turns_red_and_dead_one_lies_on_its_side() {
        let (registry, models) = setup();
        let cow = registry.find("vache").unwrap();
        let feet = Vec3::new(0.0, 0.0, 1000.0);
        let animator = CreatureAnimator::default();
        let view = CreatureView {
            id: CreatureId(1),
            species: Some(cow),
            feet,
            yaw: 0.0,
            hurt: 0.0,
            death: 0.0,
            action: CreatureAction::Repos,
            scale: 1.0,
            mood: 0,
            summoner: None,
            copy: None,
            tint: None,
            glow: 0.0,
        };
        let frame = |view: CreatureView| build_frame(&[view], &registry, &models, &animator, 1.0, Skinning::Cpu, None).vertices;
        assert!(frame(view).iter().all(|v| v.color == [1.0; 4]));
        assert!(frame(CreatureView { hurt: 0.5, ..view }).iter().all(|v| v.color[0] == 1.0 && v.color[1] < 0.5));
        // Juste au coup : un éclat blanc, qui éclaire le corps
        assert!(frame(CreatureView { hurt: 1.0, ..view }).iter().all(|v| v.color[1] > 0.99 && v.light > 0.99));

        // Debout, la bête est plus haute que large ; couchée, sa hauteur passe sur le côté
        let height = |vertices: Vec<PlanetVertex>| vertices.iter().map(|v| Vec3::from(v.position).z - feet.z).fold(0.0, f32::max);
        let species = registry.get(cow).unwrap();
        assert!(height(frame(view)) > species.body.half_width * 2.0);
        assert!(height(frame(CreatureView { death: 1.0, ..view })) < species.body.height * 0.75);
    }

    #[test]
    fn test_crosshair_aims_at_the_nearest_living_creature() {
        let (registry, _) = setup();
        let boar = registry.find("sanglier").unwrap();
        let feet = Vec3::new(0.0, 0.0, 1000.0);
        let (_, north) = tangent_frame(feet.normalize());
        let near = CreatureView {
            id: CreatureId(1),
            species: Some(boar),
            feet: feet + north * 3.0,
            yaw: 1.0,
            hurt: 0.0,
            death: 0.0,
            action: CreatureAction::Repos,
            scale: 1.0,
            mood: 0,
            summoner: None,
            copy: None,
            tint: None,
            glow: 0.0,
        };
        let far = CreatureView { id: CreatureId(2), feet: feet + north * 5.0, ..near };
        let eye = feet + Vec3::Z * 0.4;
        assert_eq!(aimed_creature(&[far, near], &registry, eye, north, 6.0, 1.0).map(|(id, _)| id), Some(CreatureId(1)));
        let (_, distance) = aimed_creature(&[near], &registry, eye, north, 6.0, 1.0).unwrap();
        assert!(distance > 2.0 && distance < 3.0, "{distance}");
        // Trop loin, à côté, ou déjà morte : rien n'est visé
        assert!(aimed_creature(&[near], &registry, eye, north, 2.0, 1.0).is_none());
        assert!(aimed_creature(&[near], &registry, eye, -north, 6.0, 1.0).is_none());
        let dead = CreatureView { death: 0.5, ..near };
        assert_eq!(aimed_creature(&[dead, far], &registry, eye, north, 6.0, 1.0).map(|(id, _)| id), Some(CreatureId(2)));
    }
}

#[cfg(test)]
pub(crate) mod apercu {
    use super::*;
    use crate::skinned_model::Texture;
    use herocraft_common::CreatureId;

    /// Dessine `frame` (une bête aux pieds `feet`) dans la case de coin (`ox`, `oy`) et de côté
    /// `cell` d'une image `w` de large : vue de trois quarts, z-buffer, texels au plus proche
    pub(crate) fn rasterize(
        img: &mut [[u8; 3]],
        depth: &mut [f32],
        w: usize,
        frame: &CreatureFrame,
        tex: &Texture,
        feet: Vec3,
        (ox, oy, cell): (usize, usize, usize),
        scale: f32,
    ) {
        // x = est, y = haut (z monde), profondeur = nord, inclinée
        let (ca, sa) = (0.5f32.cos(), 0.5f32.sin());
        let project = |p: Vec3| {
            let q = p - feet;
            let (x, up, n) = (q.x, q.z, q.y);
            // Caméra au sud, au-dessus : le nord s'éloigne et monte à l'écran
            let (y, d) = (up * ca + n * sa, n * ca - up * sa);
            (ox as f32 + cell as f32 * 0.5 + x * scale, oy as f32 + cell as f32 * 0.85 - y * scale, d)
        };
        let light = Vec3::new(0.4, 0.5, 0.75).normalize();
        for t in frame.indices.chunks(3) {
            let ids = [t[0] as usize, t[1] as usize, t[2] as usize];
            let p: Vec<(f32, f32, f32)> = ids.iter().map(|&k| project(Vec3::from(frame.vertices[k].position))).collect();
            let n = Vec3::from(frame.vertices[ids[0]].normal);
            let shade = 0.55 + 0.45 * Vec3::new(n.x, n.z, n.y).dot(light).abs();
            let (minx, maxx) = (
                p.iter().map(|a| a.0).fold(f32::MAX, f32::min).max(ox as f32) as usize,
                p.iter().map(|a| a.0).fold(f32::MIN, f32::max).min((ox + cell - 1) as f32) as usize,
            );
            let (miny, maxy) = (
                p.iter().map(|a| a.1).fold(f32::MAX, f32::min).max(oy as f32) as usize,
                p.iter().map(|a| a.1).fold(f32::MIN, f32::max).min((oy + cell - 1) as f32) as usize,
            );
            let area = (p[1].0 - p[0].0) * (p[2].1 - p[0].1) - (p[2].0 - p[0].0) * (p[1].1 - p[0].1);
            if area.abs() < 1e-6 {
                continue;
            }
            for y in miny..=maxy {
                for x in minx..=maxx {
                    let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                    let w0 = ((p[1].0 - px) * (p[2].1 - py) - (p[2].0 - px) * (p[1].1 - py)) / area;
                    let w1 = ((p[2].0 - px) * (p[0].1 - py) - (p[0].0 - px) * (p[2].1 - py)) / area;
                    let w2 = 1.0 - w0 - w1;
                    if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                        continue;
                    }
                    let d = w0 * p[0].2 + w1 * p[1].2 + w2 * p[2].2;
                    if d >= depth[y * w + x] {
                        continue;
                    }
                    // Les cœurs n'ont pas de texture : leur couleur seule
                    let color = frame.vertices[ids[0]].color;
                    if color == HEART_COLOR {
                        depth[y * w + x] = d;
                        img[y * w + x] = [0, 1, 2].map(|c| (color[c] * 255.0 * shade).min(255.0) as u8);
                        continue;
                    }
                    let uv = [0, 1].map(|c| w0 * frame.uvs[ids[0]][c] + w1 * frame.uvs[ids[1]][c] + w2 * frame.uvs[ids[2]][c]);
                    let tx = ((uv[0] * tex.width as f32) as u32).min(tex.width - 1);
                    let ty = ((uv[1] * tex.height as f32) as u32).min(tex.height - 1);
                    let o = ((ty * tex.width + tx) * 4) as usize;
                    if tex.rgba[o + 3] < 128 {
                        continue;
                    }
                    depth[y * w + x] = d;
                    img[y * w + x] = [0, 1, 2].map(|c| (tex.rgba[o + c] as f32 * shade * color[c]).min(255.0) as u8);
                }
            }
        }
    }

    pub(crate) fn save(img: &[[u8; 3]], w: usize, h: usize) {
        let out = std::env::var("APERCU").unwrap_or("apercu.png".into());
        let file = std::fs::File::create(out).unwrap();
        let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w as u32, h as u32);
        enc.set_color(png::ColorType::Rgb);
        enc.write_header().unwrap().write_image_data(&img.concat()).unwrap();
    }

    /// Échelle d'une bête dans une case de côté `cell`
    fn scale_for(species: &CreatureSpecies, cell: usize) -> f32 {
        cell as f32 * 0.8 / (species.body.height.max(species.body.half_length * 2.0) * 1.3).max(0.5)
    }

    /// Toutes les créatures en marche, hors jeu
    #[test]
    #[ignore]
    fn apercu_creatures() {
        let registry = CreatureRegistry::load_default();
        let (models, textures) = CreatureModels::load(&registry);
        let (cols, cell) = (5usize, 220usize);
        let rows = registry.len().div_ceil(cols);
        let (w, h) = (cols * cell, rows * cell);
        let mut img = vec![[200u8, 222, 236]; w * h];
        let mut depth = vec![f32::MAX; w * h];
        let feet = Vec3::new(0.0, 0.0, 1000.0);
        let mut animator = CreatureAnimator::default();
        for (i, species) in registry.iter().enumerate() {
            let mut v = CreatureView {
                id: herocraft_common::CreatureId(i as u64),
                species: Some(i),
                feet,
                yaw: 0.6,
                hurt: 0.0,
                death: 0.0,
                action: CreatureAction::Marche,
                scale: 1.0,
                mood: 0,
                summoner: None,
                copy: None,
                tint: None,
                glow: 0.0,
            };
            // Un peu de marche pour une pose animée
            let (_, north) = tangent_frame(feet.normalize());
            for _ in 0..7 {
                v.feet += north * species.walk_speed.max(0.5) * 0.05;
                animator.update(&[v], &registry, &models, 0.05, 1.0);
            }
            let frame = build_frame(&[CreatureView { feet, ..v }], &registry, &models, &animator, 1.0, Skinning::Cpu, None);
            rasterize(
                &mut img,
                &mut depth,
                w,
                &frame,
                textures[i].as_ref().unwrap(),
                feet,
                ((i % cols) * cell, (i / cols) * cell, cell),
                scale_for(species, cell),
            );
        }
        save(&img, w, h);
    }

    /// Élevage : chaque bête qui s'élève, adulte amoureuse (cœurs) à côté de son petit
    /// nouveau-né, puis à mi-croissance
    #[test]
    #[ignore]
    fn apercu_elevage() {
        let registry = CreatureRegistry::load_default();
        let (models, textures) = CreatureModels::load(&registry);
        let bred: Vec<usize> = (0..registry.len()).filter(|&i| registry.get(i).unwrap().breeding.is_some()).collect();
        let (cols, cell) = (3usize, 220usize);
        let (w, h) = (cols * cell, bred.len() * cell);
        let mut img = vec![[200u8, 222, 236]; w * h];
        let mut depth = vec![f32::MAX; w * h];
        let feet = Vec3::new(0.0, 0.0, 1000.0);
        let animator = CreatureAnimator::default();
        for (row, &i) in bred.iter().enumerate() {
            let species = registry.get(i).unwrap();
            for (col, (scale, mood)) in [(1.0, MOOD_HEARTS), (0.5, 0), (0.75, MOOD_HEARTS)].into_iter().enumerate() {
                let view = CreatureView {
                    id: herocraft_common::CreatureId(i as u64),
                    species: Some(i),
                    feet,
                    yaw: 0.6,
                    hurt: 0.0,
                    death: 0.0,
                    action: CreatureAction::Repos,
                    scale,
                    mood,
                    summoner: None,
                    copy: None,
                    tint: None,
                    glow: 0.0,
                };
                let frame = build_frame(&[view], &registry, &models, &animator, 1.0, Skinning::Cpu, None);
                // Même échelle pour l'adulte et ses petits, cœurs compris
                rasterize(
                    &mut img,
                    &mut depth,
                    w,
                    &frame,
                    textures[i].as_ref().unwrap(),
                    feet,
                    (col * cell, row * cell, cell),
                    scale_for(species, cell) * 0.8,
                );
            }
        }
        save(&img, w, h);
    }

    /// Une ligne par créature, une colonne par animation de sa fiche, chacune au quart de son cycle
    /// (`APERCU_PHASE` pour une autre fraction, `APERCU_ESPECES=loup,ours` pour n'en voir que
    /// quelques-unes)
    #[test]
    #[ignore]
    fn apercu_animations() {
        let registry = CreatureRegistry::load_default();
        let (models, textures) = CreatureModels::load(&registry);
        let phase: f32 = std::env::var("APERCU_PHASE").ok().and_then(|p| p.parse().ok()).unwrap_or(0.25);
        let only: Option<Vec<String>> = std::env::var("APERCU_ESPECES").ok().map(|s| s.split(',').map(String::from).collect());
        let species: Vec<usize> =
            (0..registry.len()).filter(|&i| only.as_ref().is_none_or(|o| o.contains(&registry.get(i).unwrap().id))).collect();
        let cell: usize = std::env::var("APERCU_CASE").ok().and_then(|c| c.parse().ok()).unwrap_or(180);
        let cols = species.iter().map(|&i| registry.get(i).unwrap().model.animations.len()).max().unwrap_or(1).max(1);
        let (w, h) = (cols * cell, species.len() * cell);
        let mut img = vec![[200u8, 222, 236]; w * h];
        let mut depth = vec![f32::MAX; w * h];
        let feet = Vec3::new(0.0, 0.0, 1000.0);
        for (row, &i) in species.iter().enumerate() {
            let s = registry.get(i).unwrap();
            for (col, name) in s.model.animations.keys().enumerate() {
                let mut animator = CreatureAnimator::default();
                let coup = name == "coup";
                animator.gaits.insert(
                    CreatureId(1),
                    Gait {
                        last_feet: feet,
                        speed: 0.0,
                        current: if coup { "repos".into() } else { name.clone() },
                        phase,
                        previous: None,
                        blend: 1.0,
                    },
                );
                let view = CreatureView {
                    id: CreatureId(1),
                    species: Some(i),
                    feet,
                    yaw: 1.2,
                    hurt: if coup { 1.0 - phase } else { 0.0 },
                    death: 0.0,
                    action: CreatureAction::Repos,
                    scale: 1.0,
                    mood: 0,
                    summoner: None,
                    copy: None,
                    tint: None,
                    glow: 0.0,
                };
                let frame = build_frame(&[view], &registry, &models, &animator, 1.0, Skinning::Cpu, None);
                rasterize(
                    &mut img,
                    &mut depth,
                    w,
                    &frame,
                    textures[i].as_ref().unwrap(),
                    feet,
                    (col * cell, row * cell, cell),
                    scale_for(s, cell),
                );
            }
        }
        save(&img, w, h);
    }
}
