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
/// Ce que le héros n'a pas pousse dans cette part de la métamorphose, depuis cet instant, une
/// articulation après l'autre
const GROW_FROM: f32 = 0.25;
const GROW_SPAN: f32 = 0.75;
/// Deux pavés de la bête se touchent à moins de cet écart (en blocs)
const TOUCH: f32 = 0.04;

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

/// Une pièce de la silhouette, rattachée à la pièce `parent` (le buste n'en a pas)
#[derive(Debug, Clone, Copy, PartialEq)]
enum Part {
    /// Le buste : il pivote autour du bas du buste du héros (`pivot_from`, à la place relative
    /// `pivot` sur le pavé), qui glisse jusqu'au même point sur la bête (`pivot_to`)
    Torso { from: Placed, to: Placed, pivot: Vec3, pivot_from: Vec3, pivot_to: Vec3 },
    /// Un membre du héros : il tourne autour de son attache. L'attache reste à sa place sur le buste
    /// (`on_torso`, place relative), puis glisse à sa place sur sa pièce parente chez la bête
    /// (`on_parent`) ; `own_from` et `own_to` : l'attache sur le membre, au départ et à l'arrivée.
    /// Sans pendant chez la bête, il rentre dans le buste (`to` à zéro)
    Limb { parent: usize, from: Placed, to: Placed, own_from: Vec3, own_to: Vec3, on_torso: Vec3, on_parent: Vec3, start: f32 },
    /// Ce que le héros n'a pas : il pousse depuis la face (`axis`, `sign`) collée à sa pièce
    /// parente, à la place relative `on_parent`, déjà à sa section finale, seulement en longueur
    Grown { parent: usize, to: Placed, axis: usize, sign: f32, on_parent: Vec3, turn: Quat, start: f32, length: f32 },
}

/// La silhouette qui mène du héros à la bête : chaque pavé de la bête est rattaché au pavé qu'il
/// touche, en partant du corps. Six d'entre eux viennent des membres du héros en tournant, les
/// autres poussent depuis leur parent quand il existe, et l'ensemble garde les pieds au sol.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Morph {
    parts: Vec<Part>,
    /// Le point le plus bas du héros et de la bête
    ground: (f32, f32),
}

impl Placed {
    fn local_of(&self, p: Vec3) -> Vec3 {
        self.rotation.inverse() * (p - self.center)
    }

    fn world_of(&self, local: Vec3) -> Vec3 {
        self.center + self.rotation * local
    }

    /// La place relative de `p` sur ce pavé (de -1 à 1 sur chaque axe)
    fn relative(&self, p: Vec3) -> Vec3 {
        let l = self.local_of(p);
        let div = |a: f32, h: f32| if h > 0.0 { a / h } else { 0.0 };
        Vec3::new(div(l.x, self.half.x), div(l.y, self.half.y), div(l.z, self.half.z))
    }

    /// Le point à la place relative `u`
    fn at(&self, u: Vec3) -> Vec3 {
        self.world_of(u * self.half)
    }

    fn face(&self, axis: usize, sign: f32) -> Vec3 {
        let mut e = Vec3::ZERO;
        e[axis] = sign * self.half[axis];
        self.world_of(e)
    }

    fn clamp(&self, p: Vec3) -> Vec3 {
        self.world_of(self.local_of(p).clamp(-self.half, self.half))
    }

    fn volume(&self) -> f32 {
        self.half.x * self.half.y * self.half.z
    }

    fn lowest(&self) -> f32 {
        self.center.y - (0..3).map(|k| (self.rotation * (Vec3::AXES[k] * self.half[k])).y.abs()).sum::<f32>()
    }
}

const SIDES: [(usize, f32); 6] = [(0, 1.0), (0, -1.0), (1, 1.0), (1, -1.0), (2, 1.0), (2, -1.0)];

/// L'écart entre deux pavés, mesuré depuis le centre et le centre des faces de chacun
fn gap(a: &Placed, b: &Placed) -> f32 {
    let mut d = f32::MAX;
    for (x, y) in [(a, b), (b, a)] {
        for p in SIDES.iter().map(|&(k, s)| x.face(k, s)).chain([x.center]) {
            d = d.min(p.distance(y.clamp(p)));
        }
    }
    d
}

/// La face de `child` collée à `parent` : d'où il pousse
fn contact(child: &Placed, parent: &Placed) -> (usize, f32, Vec3) {
    SIDES
        .iter()
        .map(|&(k, s)| (k, s, child.face(k, s)))
        .min_by(|a, b| a.2.distance(parent.clamp(a.2)).total_cmp(&b.2.distance(parent.clamp(b.2))))
        .unwrap_or((1, -1.0, child.center))
}

fn lowest(boxes: impl Iterator<Item = Placed>) -> f32 {
    boxes.filter(|b| b.volume() > 1e-9).map(|b| b.lowest()).fold(f32::MAX, f32::min)
}

/// Lissage d'un pas de 0 à 1
fn ease(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl Morph {
    /// La silhouette du héros (`hero`, de `hero_boxes`) à la bête (`beast`, ses pavés au repos, de
    /// `CreatureModels::bone_boxes`, à sa taille `scale`)
    pub(crate) fn new(hero: &[Cuboid; 6], beast: &[(String, Cuboid)], scale: f32) -> Self {
        let hero: [Placed; 6] = hero.map(|c| Placed::of(&c));
        let limb_of: Vec<Option<Limb>> = beast.iter().map(|(name, _)| Limb::of_beast_joint(name)).collect();
        let wing: Vec<bool> = beast.iter().map(|(name, _)| name.starts_with("wing")).collect();
        let boxes: Vec<Placed> = beast.iter().map(|(_, c)| Placed::of(&c.map(|p| p * scale))).collect();
        let n = boxes.len();
        let ground = (lowest(hero.iter().copied()), lowest(boxes.iter().copied()));
        let biggest = |it: &mut dyn Iterator<Item = usize>| it.max_by(|&a, &b| boxes[a].volume().total_cmp(&boxes[b].volume()));
        // Le corps : le plus gros pavé du tronc (ou de la bête)
        let Some(body) = biggest(&mut (0..n).filter(|&k| limb_of[k] == Some(Limb::Torso))).or_else(|| biggest(&mut (0..n))) else {
            return Self { parts: Vec::new(), ground };
        };
        // L'arbre, en largeur depuis le corps ; un pavé qui ne touche rien est rattaché au plus
        // proche de ceux déjà placés
        let mut parent: Vec<usize> = vec![body; n];
        let mut depth = vec![0usize; n];
        let mut placed = vec![false; n];
        let mut order = vec![body];
        placed[body] = true;
        let mut i = 0;
        while order.len() < n {
            if i < order.len() {
                let cur = order[i];
                for b in 0..n {
                    if !placed[b] && gap(&boxes[cur], &boxes[b]) < TOUCH {
                        (placed[b], parent[b], depth[b]) = (true, cur, depth[cur] + 1);
                        order.push(b);
                    }
                }
                i += 1;
            } else {
                let pairs = (0..n).filter(|&b| !placed[b]).flat_map(|b| order.iter().map(move |&o| (b, o)));
                let Some((b, o)) = pairs.min_by(|x, y| gap(&boxes[x.1], &boxes[x.0]).total_cmp(&gap(&boxes[y.1], &boxes[y.0]))) else {
                    break;
                };
                (placed[b], parent[b], depth[b]) = (true, o, depth[o] + 1);
                order.push(b);
            }
        }
        // Les membres : la tête du héros devient le pavé qui lui ressemble le plus (le crâne, pas
        // le cou) ; bras et jambes deviennent le haut des pattes (ou des ailes, sans pattes)
        let cost = |h: &Placed, b: &Placed| {
            let f = h.facing(b);
            (f.half - b.half).length() + 0.04 * f.rotation.angle_between(b.rotation)
        };
        let mains: [Option<usize>; 6] = std::array::from_fn(|k| {
            let limb = Limb::ALL[k];
            if limb == Limb::Torso {
                return Some(body);
            }
            let own: Vec<usize> = (0..n).filter(|&b| limb_of[b] == Some(limb)).collect();
            let legs: Vec<usize> = own.iter().copied().filter(|&b| !wing[b]).collect();
            let list = if legs.is_empty() { own } else { legs };
            if limb == Limb::Head {
                return list.into_iter().min_by(|&a, &b| cost(&hero[k], &boxes[a]).total_cmp(&cost(&hero[k], &boxes[b])));
            }
            list.into_iter().min_by(|&a, &b| depth[a].cmp(&depth[b]).then(boxes[b].volume().total_cmp(&boxes[a].volume())))
        });
        // Les attaches du héros : le bas du buste et du cou, le haut des bras et des jambes
        let hero_pivot = |k: usize| {
            let h = &hero[k];
            let down = matches!(Limb::ALL[k], Limb::Torso | Limb::Head);
            h.center + Vec3::Y * if down { -h.half.y } else { h.half.y }
        };
        let torso_from = hero[4].facing(&boxes[body]);
        let mut parts = Vec::with_capacity(n + 6);
        let mut index = vec![0usize; n];
        let mut level = vec![0usize; n];
        for &b in &order {
            index[b] = parts.len();
            let to = boxes[b];
            match mains.iter().position(|m| *m == Some(b)) {
                Some(4) => {
                    let pivot_from = hero_pivot(4);
                    let pivot = torso_from.relative(pivot_from);
                    parts.push(Part::Torso { from: torso_from, to, pivot, pivot_from, pivot_to: to.at(pivot) });
                }
                Some(k) => {
                    let from = hero[k].facing(&to);
                    let p = &boxes[parent[b]];
                    let (_, _, attach) = contact(&to, p);
                    parts.push(Part::Limb {
                        parent: index[parent[b]],
                        from,
                        to,
                        own_from: from.relative(hero_pivot(k)),
                        own_to: to.relative(attach),
                        on_torso: torso_from.relative(hero_pivot(k)),
                        on_parent: p.relative(attach),
                        start: Limb::ALL[k].start(),
                    });
                }
                None => {
                    let p = &boxes[parent[b]];
                    let (axis, sign, at) = contact(&to, p);
                    level[b] = level[parent[b]] + 1;
                    parts.push(Part::Grown {
                        parent: index[parent[b]],
                        to,
                        axis,
                        sign,
                        on_parent: p.relative(at),
                        turn: p.rotation.inverse() * to.rotation,
                        start: 0.0,
                        length: 0.0,
                    });
                }
            }
        }
        // Ce qui pousse attend la pièce qui le porte : une articulation après l'autre, et ce qui
        // pousse sur un membre du héros attend qu'il ait fait la moitié de son tour (les serres ne
        // sortent pas d'un bras encore humain)
        let mut base = vec![GROW_FROM; n];
        for &b in &order {
            if level[b] == 1 {
                base[b] = match parts[index[parent[b]]] {
                    Part::Limb { start, .. } => start + 0.5 * TURN,
                    _ => GROW_FROM,
                };
            } else if level[b] > 1 {
                base[b] = base[parent[b]];
            }
        }
        let step =
            order.iter().filter(|&&b| level[b] > 0).map(|&b| (1.0 - base[b]) / (level[b] + 1) as f32).fold(GROW_SPAN / 2.0, f32::min);
        for &b in &order {
            if let Part::Grown { start, length, .. } = &mut parts[index[b]] {
                (*start, *length) = (base[b] + (level[b] - 1) as f32 * step, 2.0 * step);
            }
        }
        // Un membre du héros sans pendant chez la bête rentre dans le buste
        for k in [0, 1, 2, 3, 5] {
            if mains[k].is_none() {
                let from = hero[k];
                let own = from.relative(hero_pivot(k));
                let on = torso_from.relative(hero_pivot(k));
                parts.push(Part::Limb {
                    parent: 0,
                    from,
                    to: Placed { half: Vec3::ZERO, ..from },
                    own_from: own,
                    own_to: own,
                    on_torso: on,
                    on_parent: on,
                    start: Limb::ALL[k].start(),
                });
            }
        }
        Self { parts, ground }
    }

    /// Les pavés de la silhouette à `s` (de 0 : le héros, à 1 : la bête), dans l'ordre des pièces
    pub(crate) fn at(&self, s: f32) -> Vec<Placed> {
        let mut out: Vec<Placed> = Vec::with_capacity(self.parts.len());
        let mut torso_turn = 0.0;
        for part in &self.parts {
            let placed = match *part {
                Part::Torso { from, to, pivot, pivot_from, pivot_to } => {
                    let t = ease(s / TURN);
                    torso_turn = t;
                    let rotation = from.rotation.slerp(to.rotation, t);
                    let half = from.half.lerp(to.half, t);
                    Placed { center: pivot_from.lerp(pivot_to, t) - rotation * (pivot * half), rotation, half }
                }
                Part::Limb { parent, from, to, own_from, own_to, on_torso, on_parent, start } => {
                    let t = ease((s - start) / TURN);
                    // L'attache reste à sa place sur le buste pendant qu'il bascule (les épaules
                    // restent des épaules), puis glisse à sa place sur la pièce qui la porte
                    let pivot = out[0].at(on_torso).lerp(out[parent].at(on_parent), ease((torso_turn - 0.4) / 0.6));
                    // Le membre garde son orientation dans le monde (les jambes restent sous le
                    // corps) et ne tourne que vers la sienne sur la bête
                    let rotation = from.rotation.slerp(to.rotation, t);
                    // Sa taille suit celle du buste : une petite tête ne reste pas grosse sur un
                    // corps qui a déjà fondu
                    let half = from.half.lerp(to.half, t.max(torso_turn));
                    Placed { center: pivot - rotation * (own_from.lerp(own_to, t) * half), rotation, half }
                }
                Part::Grown { parent, to, axis, sign, on_parent, turn, start, length } => {
                    let g = ease((s - start) / length);
                    let p = out[parent];
                    let rotation = p.rotation * turn;
                    let mut half = to.half;
                    half[axis] *= g;
                    let mut e = Vec3::ZERO;
                    e[axis] = sign * half[axis];
                    Placed { center: p.at(on_parent) - rotation * e, rotation, half }
                }
            };
            out.push(placed);
        }
        // Les pieds restent au sol : la silhouette descend jusqu'à son point le plus bas, tant que
        // les jambes n'ont pas fini de pousser
        let k = ease(s);
        let ground = self.ground.0 * (1.0 - k) + self.ground.1 * k;
        let low = lowest(out.iter().copied());
        if low < f32::MAX {
            for p in &mut out {
                p.center.y += ground - low;
            }
        }
        out
    }
}
/// Lueur des pavés : presque blanche, en gardant assez du soleil pour que chaque face, et donc
/// chaque membre, se lise. Le héros et la bête montent à la même, pour passer sans saut de l'un
/// à la silhouette.
pub(crate) const SHAPE_LIGHT: f32 = 0.7;

/// Dessine la silhouette à `s` aux pieds `feet`, tournée de `yaw`, sans texture : des pavés de
/// lumière blanche (le rendu des créatures les éclaire à blanc et le flou lumineux les fait
/// rayonner)
pub(crate) fn push(frame: &mut CreatureFrame, morph: &Morph, s: f32, feet: Vec3, yaw: f32, block: f32) {
    const FACES: [[usize; 4]; 6] = [[0, 4, 6, 2], [1, 3, 7, 5], [0, 1, 5, 4], [2, 6, 7, 3], [0, 2, 3, 1], [4, 5, 7, 6]];
    let up = feet.normalize_or_zero();
    let (east, north) = tangent_frame(up);
    let forward = north * yaw.cos() + east * yaw.sin();
    let left = up.cross(forward);
    let to_world = |p: Vec3| feet + (left * p.x + up * p.y + forward * p.z) * block;
    let start = frame.indices.len() as u32;
    // Ce qui n'a pas encore poussé (ou est rentré dans le buste) ne se dessine pas
    for placed in morph.at(s).into_iter().filter(|p| p.volume() > 1e-9) {
        let corners = placed.corners().map(to_world);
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

    fn parent_of(part: &Part) -> Option<usize> {
        match *part {
            Part::Torso { .. } => None,
            Part::Limb { parent, .. } | Part::Grown { parent, .. } => Some(parent),
        }
    }

    #[test]
    fn the_torso_tips_forward_into_the_back_instead_of_squashing() {
        let torso = aligned(Vec3::new(-0.25, 0.8, -0.12), Vec3::new(0.25, 1.5, 0.12));
        let hero: [Cuboid; 6] = std::array::from_fn(|i| if i == 4 { torso } else { aligned(Vec3::splat(-0.1), Vec3::splat(0.1)) });
        let back = aligned(Vec3::new(-0.25, 0.5, -0.4), Vec3::new(0.25, 0.75, 0.4));
        let tail = aligned(Vec3::new(-0.05, 0.6, -1.0), Vec3::new(0.05, 0.7, -0.4));
        let beast = vec![("root".to_string(), back), ("tail".to_string(), tail)];
        let morph = Morph::new(&hero, &beast, 1.0);
        assert!(close(&morph.at(0.0)[0].corners(), &torso) && close(&morph.at(1.0)[0].corners(), &back));
        // Il tourne, sans changer de taille : à mi-chemin, son axe long n'est plus vertical
        let mid = morph.at(TURN * 0.5)[0];
        let long = mid.rotation * Vec3::Z * mid.half.z;
        assert!(mid.half.z > 0.3, "{mid:?}");
        assert!(long.y.abs() > 0.1 && long.z.abs() > 0.1, "penché : {long}");
        // Le haut du buste part vers l'avant, pas vers l'arrière
        let top = mid.corners().into_iter().max_by(|a, b| a.y.total_cmp(&b.y)).unwrap();
        assert!(top.z > mid.center.z, "{top}");
        // La queue, que le héros n'a pas, pousse depuis le dos, déjà de sa section finale
        let grown = |s: f32| morph.at(s)[1];
        assert!(grown(GROW_FROM).volume() < 1e-9);
        let half = grown(0.6);
        assert!(half.half.x > 0.049 && half.half.z > 0.05 && half.half.z < 0.3 - 1e-3, "{half:?}");
        assert!(gap(&grown(0.6), &morph.at(0.6)[0]) < 1e-3);
        assert!(close(&grown(1.0).corners(), &tail));
    }

    /// Les formes du Druide, sur le héros par défaut
    /// Une forme : son nom, les pavés de la bête, ceux du héros, la silhouette
    type Form = (&'static str, Vec<(String, Cuboid)>, [Cuboid; 6], Morph);

    fn druid_morphs() -> Vec<Form> {
        let registry = herocraft_common::CreatureRegistry::load_default();
        let (models, _) = crate::creatures::CreatureModels::load(&registry);
        let cfg = Appearance::default();
        let mut figures = crate::hero_model::FigureCache::default();
        let hero = hero_boxes(&cfg, figures.get(&cfg), &FigurePose::default());
        ["forestWolf", "runicBear", "ancientStag", "owlbear", "peregrineFalcon", "sylvanGriffin", "voidChimera", "wendigo"]
            .into_iter()
            .map(|form| {
                let beast = models.bone_boxes(&registry, registry.find(form));
                let morph = Morph::new(&hero, &beast, 1.0);
                (form, beast, hero, morph)
            })
            .collect()
    }

    #[test]
    fn every_form_goes_from_the_hero_to_the_beast_without_coming_apart() {
        for (form, beast, hero, morph) in druid_morphs() {
            // Du héros exact…
            let start: Vec<Placed> = morph.at(0.0).into_iter().filter(|p| p.volume() > 1e-9).collect();
            for h in &hero {
                assert!(start.iter().any(|p| close(&p.corners(), h)), "{form} : héros");
            }
            // … à la bête exacte
            let end: Vec<Placed> = morph.at(1.0).into_iter().filter(|p| p.volume() > 1e-9).collect();
            assert_eq!(end.len(), beast.len(), "{form}");
            for (name, b) in &beast {
                assert!(end.iter().any(|p| p.corners().iter().all(|c| b.iter().any(|q| c.distance(*q) < 1e-3))), "{form} : {name}");
            }
            for k in 0..=20 {
                let s = k as f32 / 20.0;
                let at = morph.at(s);
                // Ce qui pousse reste collé à la pièce qui le porte
                for (i, part) in morph.parts.iter().enumerate() {
                    if let (Part::Grown { .. }, Some(p)) = (part, parent_of(part))
                        && at[i].volume() > 1e-9
                    {
                        let rest = morph.at(1.0);
                        assert!(
                            gap(&at[i], &at[p]) < gap(&rest[i], &rest[p]) + 1e-3,
                            "{form} à {s} : pièce {i} détachée de {p} : {} au lieu de {}",
                            gap(&at[i], &at[p]),
                            gap(&rest[i], &rest[p])
                        );
                    }
                }
                // Les pieds restent au sol
                let ground = morph.ground.0 + (morph.ground.1 - morph.ground.0) * ease(s);
                assert!((lowest(at.iter().copied()) - ground).abs() < 1e-4, "{form} à {s}");
            }
        }
    }

    #[test]
    fn what_grows_on_what_grows_waits_for_it() {
        for (form, _, _, morph) in druid_morphs() {
            for part in &morph.parts {
                if let Part::Grown { parent, start, .. } = *part
                    && let Part::Grown { start: before, .. } = morph.parts[parent]
                {
                    assert!(start > before, "{form}");
                }
                // … et ce qui pousse sur un membre du héros attend qu'il ait fait la moitié de son tour
                if let Part::Grown { parent, start, length, .. } = *part {
                    if let Part::Limb { start: turn, .. } = morph.parts[parent] {
                        assert!(start >= turn + 0.5 * TURN - 1e-6, "{form}");
                    }
                    assert!(start + length <= 1.0 + 1e-6, "{form}");
                }
            }
        }
    }

    /// Les pavés du héros et de chaque forme du Druide, pour les revoir hors du jeu (la maquette) :
    /// `MORPH_JSON=formes.json cargo test -p herocraft_client export_morphs -- --ignored`
    #[test]
    #[ignore]
    fn export_morphs() {
        let placed = |c: &Cuboid| {
            let p = Placed::of(c);
            serde_json::json!({"c": p.center.to_array(), "q": p.rotation.to_array(), "h": p.half.to_array()})
        };
        let mut forms = serde_json::Map::new();
        let mut hero_out = Vec::new();
        for (form, beast, hero, _) in druid_morphs() {
            hero_out = hero.iter().map(placed).collect();
            forms.insert(form.to_string(), beast.iter().map(|(n, c)| serde_json::json!({"n": n, "b": placed(c)})).collect());
        }
        let path = std::env::var("MORPH_JSON").unwrap_or("formes.json".into());
        std::fs::write(path, serde_json::json!({"hero": hero_out, "forms": forms}).to_string()).unwrap();
    }
}
