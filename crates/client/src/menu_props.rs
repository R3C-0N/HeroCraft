//! Accessoires du campement du menu principal (tente, feu de camp, coffre, bouclier, épée…) :
//! des volumes simples, sans texture, ajoutés au maillage du diorama. Ils ne cherchent pas à
//! reproduire les blocs du jeu mais une scène de camp lisible à l'écran d'accueil.
//!
//! Tout est décrit dans le repère local du diorama (en blocs : x vers le fond de la scène, y vers
//! le haut, z vers la droite de l'écran d'accueil) puis placé par `to_world`.

use glam::{Vec3, vec3};

use crate::planet_mesh::{PlanetMesh, PlanetVertex};

/// Intensité des sommets qui brillent d'eux-mêmes (braises, verre de la lanterne)
pub(crate) const GLOW: f32 = 1.0;

/// Ajoute des volumes simples au maillage du diorama
pub(crate) struct Props<'a> {
    mesh: &'a mut PlanetMesh,
    to_world: &'a dyn Fn(Vec3) -> Vec3,
}

impl<'a> Props<'a> {
    pub(crate) fn new(mesh: &'a mut PlanetMesh, to_world: &'a dyn Fn(Vec3) -> Vec3) -> Self {
        Self { mesh, to_world }
    }

    /// Un quadrilatère (coins locaux, dans l'ordre) d'une couleur ; `outward` oriente sa normale
    fn quad(&mut self, c: [Vec3; 4], color: [f32; 3], light: f32, outward: Option<Vec3>) {
        let mut w = c.map(|p| (self.to_world)(p));
        let mut n = (w[1] - w[0]).cross(w[3] - w[0]);
        if n.length_squared() < 1e-12 {
            n = (w[2] - w[1]).cross(w[3] - w[1]);
        }
        if let Some(dir) = outward
            && n.dot(dir) < 0.0
        {
            w.reverse();
            n = -n;
        }
        let normal = n.normalize_or_zero().to_array();
        let base = self.mesh.vertices.len() as u32;
        for p in w {
            self.mesh.vertices.push(PlanetVertex {
                position: p.to_array(),
                normal,
                color: [color[0], color[1], color[2], 1.0],
                texture: PlanetVertex::UNTEXTURED,
                light,
            });
        }
        self.mesh.indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    /// Un triangle (dessiné comme un quadrilatère dont deux coins se confondent)
    fn tri(&mut self, a: Vec3, b: Vec3, c: Vec3, color: [f32; 3], light: f32, outward: Option<Vec3>) {
        self.quad([a, b, c, c], color, light, outward);
    }

    /// Un pavé de centre `center` et de demi-axes `axes`
    pub(crate) fn cuboid(&mut self, center: Vec3, axes: [Vec3; 3], color: [f32; 3], light: f32) {
        for axis in 0..3 {
            let n = axes[axis];
            let (u, v) = (axes[(axis + 1) % 3], axes[(axis + 2) % 3]);
            for sign in [1.0, -1.0] {
                let fc = center + n * sign;
                self.quad([fc - u - v, fc + u - v, fc + u + v, fc - u + v], color, light, Some(n * sign));
            }
        }
    }

    /// Un pavé posé au sol, tourné de `yaw` (radians, autour de y), de demi-tailles `half`
    pub(crate) fn crate_box(&mut self, foot: Vec3, half: Vec3, yaw: f32, color: [f32; 3], light: f32) {
        let (s, c) = yaw.sin_cos();
        let ax = vec3(c, 0.0, s) * half.x;
        let az = vec3(-s, 0.0, c) * half.z;
        self.cuboid(foot + Vec3::Y * half.y, [ax, Vec3::Y * half.y, az], color, light);
    }

    /// Un prisme à `sides` pans de `a` à `b` (bûches, rouleaux, mâts), et ses deux bouts
    pub(crate) fn prism(&mut self, a: Vec3, b: Vec3, radius: f32, sides: usize, color: [f32; 3], cap: [f32; 3], light: f32) {
        let axis = (b - a).normalize_or(Vec3::Y);
        let helper = if axis.y.abs() < 0.9 { Vec3::Y } else { Vec3::X };
        let u = axis.cross(helper).normalize();
        let v = axis.cross(u);
        let ring = |i: usize| {
            let t = i as f32 / sides as f32 * std::f32::consts::TAU;
            u * t.cos() * radius + v * t.sin() * radius
        };
        for i in 0..sides {
            let (r0, r1) = (ring(i), ring(i + 1));
            self.quad([a + r0, a + r1, b + r1, b + r0], color, light, Some(r0 + r1));
            self.tri(a, a + r1, a + r0, cap, light, Some(-axis));
            self.tri(b, b + r0, b + r1, cap, light, Some(axis));
        }
    }
}

/// Les couleurs des accessoires (albédo linéaire)
mod tint {
    pub const BARK: [f32; 3] = [0.13, 0.10, 0.075];
    pub const BARK_DARK: [f32; 3] = [0.09, 0.07, 0.05];
    pub const HEARTWOOD: [f32; 3] = [0.52, 0.38, 0.22];
    pub const CHARRED: [f32; 3] = [0.05, 0.04, 0.035];
    pub const EMBER: [f32; 3] = [1.0, 0.36, 0.08];
    pub const STONE: [f32; 3] = [0.17, 0.17, 0.18];
    pub const CANVAS: [f32; 3] = [0.66, 0.58, 0.44];
    pub const CANVAS_SHADE: [f32; 3] = [0.50, 0.43, 0.32];
    pub const TENT_INSIDE: [f32; 3] = [0.03, 0.025, 0.02];
    pub const ROPE: [f32; 3] = [0.55, 0.47, 0.33];
    pub const POLE: [f32; 3] = [0.30, 0.20, 0.11];
    pub const PLANK: [f32; 3] = [0.38, 0.23, 0.11];
    pub const IRON: [f32; 3] = [0.24, 0.25, 0.27];
    pub const STEEL: [f32; 3] = [0.70, 0.72, 0.76];
    pub const GOLD: [f32; 3] = [0.80, 0.58, 0.20];
    pub const LEATHER: [f32; 3] = [0.30, 0.16, 0.08];
    pub const RED_CLOTH: [f32; 3] = [0.42, 0.06, 0.06];
    pub const STRAP: [f32; 3] = [0.62, 0.52, 0.36];
    pub const LANTERN_GLASS: [f32; 3] = [1.0, 0.78, 0.45];
}

/// Feu de camp : cercle de pierres, lit de braises et bûches dressées en cône, au pied `foot`
pub(crate) fn campfire(p: &mut Props, foot: Vec3) {
    // Cercle de pierres irrégulières
    for i in 0..11 {
        let t = i as f32 / 11.0 * std::f32::consts::TAU + 0.2;
        let h = ((i * 7 + 3) % 5) as f32 / 5.0;
        let r = 0.78 + 0.05 * h;
        let pos = foot + vec3(t.cos() * r, 0.0, t.sin() * r);
        let half = vec3(0.15 + 0.04 * h, 0.09 + 0.05 * (1.0 - h), 0.12 + 0.03 * h);
        let shade = 0.82 + 0.3 * h;
        p.crate_box(pos, half, t + 0.4 * h, [tint::STONE[0] * shade, tint::STONE[1] * shade, tint::STONE[2] * shade], 0.0);
    }
    // Lit de cendres et de braises
    p.prism(foot + Vec3::Y * 0.005, foot + Vec3::Y * 0.04, 0.62, 10, tint::CHARRED, tint::CHARRED, 0.0);
    for i in 0..9 {
        let t = i as f32 * 2.4;
        let r = 0.12 + 0.05 * (i % 4) as f32;
        let pos = foot + vec3(t.cos() * r, 0.04, t.sin() * r);
        p.crate_box(pos, vec3(0.07, 0.035, 0.05), t, tint::EMBER, GLOW);
    }
    // Deux bûches couchées en croix sous le cône
    for (a, b) in [(vec3(-0.45, 0.08, -0.2), vec3(0.45, 0.08, 0.22)), (vec3(-0.2, 0.08, 0.45), vec3(0.22, 0.08, -0.45))] {
        p.prism(foot + a, foot + b, 0.08, 6, tint::BARK_DARK, tint::EMBER, 0.6);
    }
    // Bûches dressées en cône
    let apex = foot + Vec3::Y * 0.85;
    for i in 0..6 {
        let t = i as f32 / 6.0 * std::f32::consts::TAU + 0.5;
        let base = foot + vec3(t.cos() * 0.5, 0.02, t.sin() * 0.5);
        let top = base.lerp(apex, 0.92);
        p.prism(base, top, 0.065, 6, tint::BARK, tint::CHARRED, 0.35);
    }
}

/// Tente canadienne en toile : faîtière selon `forward`, entrée ouverte vers `forward`
pub(crate) fn tent(p: &mut Props, center: Vec3, forward: Vec3, length: f32, half_width: f32, height: f32) {
    let f = vec3(forward.x, 0.0, forward.z).normalize_or(Vec3::X);
    let r = Vec3::Y.cross(f).normalize();
    let half = length * 0.5;
    let top = |t: f32| center + f * t + Vec3::Y * height;
    let foot = |t: f32, side: f32| center + f * t + r * (side * half_width);

    // Pans du toit (légère avancée à l'entrée), puis le fond
    for side in [-1.0, 1.0] {
        let shade = if side > 0.0 { tint::CANVAS } else { tint::CANVAS_SHADE };
        p.quad([foot(-half, side), foot(half + 0.12, side), top(half + 0.18), top(-half)], shade, 0.0, Some(r * side + Vec3::Y));
        // Coutures de la toile
        for k in [-0.5, 0.0, 0.5] {
            let a = foot(k * half, side).lerp(top(k * half), 0.02) + r * (side * 0.01);
            let b = top(k * half) + r * (side * 0.01);
            p.prism(a, b, 0.012, 4, tint::CANVAS_SHADE, tint::CANVAS_SHADE, 0.0);
        }
    }
    p.tri(foot(-half, -1.0), foot(-half, 1.0), top(-half), tint::CANVAS_SHADE, 0.0, Some(-f));
    // Intérieur sombre vu par l'ouverture, et rabats relevés de part et d'autre
    let inner = half - 0.25;
    p.tri(foot(inner, -1.0) + r * 0.05, foot(inner, 1.0) - r * 0.05, top(inner) - Vec3::Y * 0.04, tint::TENT_INSIDE, 0.0, Some(f));
    p.quad(
        [
            foot(-half, -0.96) + Vec3::Y * 0.01,
            foot(inner, -0.96) + Vec3::Y * 0.01,
            foot(inner, 0.96) + Vec3::Y * 0.01,
            foot(-half, 0.96) + Vec3::Y * 0.01,
        ],
        tint::TENT_INSIDE,
        0.0,
        Some(Vec3::Y),
    );
    for side in [-1.0, 1.0] {
        let edge = foot(half + 0.12, side);
        let fold = foot(half + 0.12, side * 0.42).lerp(top(half + 0.18), 0.12);
        p.tri(top(half + 0.18), edge, fold, tint::CANVAS, 0.0, Some(f));
        // Le rabat roulé, retenu par un lien
        p.prism(edge.lerp(top(half + 0.18), 0.15), edge.lerp(top(half + 0.18), 0.8), 0.05, 6, tint::CANVAS_SHADE, tint::CANVAS_SHADE, 0.0);
    }
    // Mâts, faîtière, haubans et piquets
    for t in [-half, half + 0.12] {
        p.prism(center + f * t, top(t) + Vec3::Y * 0.12, 0.035, 5, tint::POLE, tint::POLE, 0.0);
    }
    p.prism(top(-half - 0.08) + Vec3::Y * 0.03, top(half + 0.24) + Vec3::Y * 0.03, 0.03, 5, tint::POLE, tint::POLE, 0.0);
    for (t, out) in [(half + 0.18, 1.0), (-half, -1.0)] {
        let stake = center + f * (t + out * 0.9);
        p.prism(top(t) + Vec3::Y * 0.08, stake + Vec3::Y * 0.08, 0.012, 4, tint::ROPE, tint::ROPE, 0.0);
        p.prism(stake - Vec3::Y * 0.02, stake + Vec3::Y * 0.12, 0.025, 4, tint::POLE, tint::POLE, 0.0);
    }
    for side in [-1.0, 1.0] {
        for t in [-half * 0.6, half * 0.6] {
            let stake = foot(t, side * 1.35);
            p.prism(foot(t, side).lerp(top(t), 0.45), stake + Vec3::Y * 0.08, 0.01, 4, tint::ROPE, tint::ROPE, 0.0);
            p.prism(stake - Vec3::Y * 0.02, stake + Vec3::Y * 0.1, 0.022, 4, tint::POLE, tint::POLE, 0.0);
        }
    }
}

/// Bûche couchée (siège du héros, réserve de bois)
pub(crate) fn log(p: &mut Props, a: Vec3, b: Vec3, radius: f32) {
    p.prism(a, b, radius, 8, tint::BARK, tint::HEARTWOOD, 0.0);
    // Cernes sombres sur les bouts
    let axis = (b - a).normalize_or(Vec3::X);
    for (end, dir) in [(a, -axis), (b, axis)] {
        p.prism(end + dir * 0.002, end + dir * 0.006, radius * 0.55, 8, tint::PLANK, tint::PLANK, 0.0);
    }
}

/// Coffre de voyage en planches cerclé de fer, posé au sol
pub(crate) fn chest(p: &mut Props, foot: Vec3, yaw: f32) {
    let half = vec3(0.42, 0.26, 0.28);
    p.crate_box(foot, half, yaw, tint::PLANK, 0.0);
    // Couvercle légèrement débordant
    p.crate_box(foot + Vec3::Y * (half.y * 2.0), vec3(0.44, 0.06, 0.30), yaw, [0.33, 0.20, 0.10], 0.0);
    let (s, c) = yaw.sin_cos();
    let along = vec3(c, 0.0, s);
    for k in [-0.7, 0.7] {
        p.crate_box(foot + along * (half.x * k), vec3(0.035, 0.30, 0.305), yaw, tint::IRON, 0.0);
    }
    // Serrure dorée sur la face vers la caméra
    let face = vec3(-s, 0.0, c) * -1.0;
    let side = vec3(c, 0.0, s);
    let _ = side;
    p.crate_box(foot + face * 0.3 + Vec3::Y * 0.36, vec3(0.05, 0.06, 0.02), yaw, tint::GOLD, 0.0);
}

/// Bouclier rond en bois cerclé de fer, adossé (sa face regarde `facing`)
pub(crate) fn shield(p: &mut Props, center: Vec3, facing: Vec3, radius: f32) {
    let n = facing.normalize_or(Vec3::X);
    p.prism(center - n * 0.03, center + n * 0.01, radius, 14, tint::IRON, tint::IRON, 0.0);
    p.prism(center, center + n * 0.03, radius * 0.88, 14, [0.42, 0.25, 0.12], [0.42, 0.25, 0.12], 0.0);
    // Planches et bande peinte
    let helper = if n.y.abs() < 0.9 { Vec3::Y } else { Vec3::X };
    let up = helper - n * helper.dot(n);
    let side = n.cross(up).normalize();
    p.cuboid(center + n * 0.032, [side * (radius * 0.8), up.normalize() * (radius * 0.12), n * 0.004], [0.45, 0.08, 0.06], 0.0);
    p.prism(center + n * 0.03, center + n * 0.08, radius * 0.22, 10, tint::STEEL, tint::STEEL, 0.0);
}

/// Épée posée la pointe au sol, appuyée de `tip` vers `pommel`
pub(crate) fn sword(p: &mut Props, tip: Vec3, pommel: Vec3, flat: Vec3) {
    let axis = (pommel - tip).normalize_or(Vec3::Y);
    let len = (pommel - tip).length();
    let flat = (flat - axis * flat.dot(axis)).normalize_or(Vec3::X);
    let edge = axis.cross(flat).normalize();
    let guard_at = tip + axis * (len * 0.74);
    let blade_c = (tip + guard_at) * 0.5;
    p.cuboid(blade_c, [axis * (len * 0.37), edge * 0.045, flat * 0.012], tint::STEEL, 0.0);
    p.cuboid(guard_at, [axis * 0.03, edge * 0.17, flat * 0.03], tint::GOLD, 0.0);
    p.cuboid(guard_at + axis * (len * 0.11), [axis * (len * 0.09), edge * 0.03, flat * 0.03], tint::LEATHER, 0.0);
    p.cuboid(pommel - axis * 0.03, [axis * 0.035, edge * 0.045, flat * 0.045], tint::GOLD, 0.0);
}

/// Couchage roulé, lié de deux sangles, de `a` à `b`
pub(crate) fn bedroll(p: &mut Props, a: Vec3, b: Vec3, radius: f32) {
    p.prism(a, b, radius, 10, tint::RED_CLOTH, [0.30, 0.04, 0.04], 0.0);
    for k in [0.22, 0.78] {
        let c = a.lerp(b, k);
        let d = (b - a).normalize() * 0.035;
        p.prism(c - d, c + d, radius * 1.06, 10, tint::STRAP, tint::STRAP, 0.0);
    }
}

/// Marmite en fonte avec son anse et son couvercle
pub(crate) fn pot(p: &mut Props, foot: Vec3) {
    p.prism(foot, foot + Vec3::Y * 0.26, 0.2, 10, tint::IRON, tint::IRON, 0.0);
    p.prism(foot + Vec3::Y * 0.26, foot + Vec3::Y * 0.29, 0.21, 10, [0.18, 0.18, 0.2], [0.18, 0.18, 0.2], 0.0);
    p.prism(foot + Vec3::Y * 0.29, foot + Vec3::Y * 0.34, 0.04, 6, tint::IRON, tint::IRON, 0.0);
    for (a, b) in [
        (vec3(0.0, 0.26, -0.2), vec3(0.0, 0.42, -0.08)),
        (vec3(0.0, 0.42, -0.08), vec3(0.0, 0.42, 0.08)),
        (vec3(0.0, 0.42, 0.08), vec3(0.0, 0.26, 0.2)),
    ] {
        p.prism(foot + a, foot + b, 0.012, 4, tint::IRON, tint::IRON, 0.0);
    }
}

/// Lanterne posée au sol, verre brillant
pub(crate) fn lantern(p: &mut Props, foot: Vec3) {
    p.crate_box(foot, vec3(0.1, 0.02, 0.1), 0.3, tint::IRON, 0.0);
    p.crate_box(foot + Vec3::Y * 0.04, vec3(0.075, 0.1, 0.075), 0.3, tint::LANTERN_GLASS, GLOW);
    for (dx, dz) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
        let c = foot + vec3(dx * 0.08, 0.14, dz * 0.08);
        p.prism(c - Vec3::Y * 0.1, c + Vec3::Y * 0.1, 0.012, 4, tint::IRON, tint::IRON, 0.0);
    }
    p.crate_box(foot + Vec3::Y * 0.24, vec3(0.11, 0.03, 0.11), 0.3, tint::IRON, 0.0);
    p.prism(foot + Vec3::Y * 0.27, foot + Vec3::Y * 0.36, 0.03, 6, tint::IRON, tint::IRON, 0.0);
}

/// Petite réserve de bois fendu
pub(crate) fn woodpile(p: &mut Props, foot: Vec3, along: Vec3) {
    let a = vec3(along.x, 0.0, along.z).normalize_or(Vec3::X);
    let side = Vec3::Y.cross(a);
    let r = 0.1;
    for (row, count) in [(0, 3), (1, 2)] {
        for i in 0..count {
            let off = (i as f32 - (count as f32 - 1.0) * 0.5) * (2.0 * r + 0.01);
            let c = foot + side * off + Vec3::Y * (r + row as f32 * r * 1.75);
            p.prism(c - a * 0.38, c + a * 0.38, r, 6, tint::BARK, tint::HEARTWOOD, 0.0);
        }
    }
}

/// Sac de voyage en cuir posé au sol
pub(crate) fn backpack(p: &mut Props, foot: Vec3, yaw: f32) {
    p.crate_box(foot, vec3(0.2, 0.26, 0.13), yaw, tint::LEATHER, 0.0);
    p.crate_box(foot + Vec3::Y * 0.4, vec3(0.21, 0.06, 0.14), yaw, [0.24, 0.12, 0.06], 0.0);
    let (s, c) = yaw.sin_cos();
    let front = vec3(-s, 0.0, c);
    p.crate_box(foot + front * 0.14 + Vec3::Y * 0.06, vec3(0.13, 0.1, 0.03), yaw, [0.26, 0.13, 0.06], 0.0);
    p.prism(
        foot + Vec3::Y * 0.5 - vec3(c, 0.0, s) * 0.2,
        foot + Vec3::Y * 0.5 + vec3(c, 0.0, s) * 0.2,
        0.07,
        8,
        tint::RED_CLOTH,
        tint::RED_CLOTH,
        0.0,
    );
}

/// Champignons luisants : décalage (x, z) et hauteur du chapeau, en blocs
pub(crate) const GLOW_MUSHROOMS: [(f32, f32, f32); 6] =
    [(0.0, 0.0, 0.34), (0.25, 0.2, 0.22), (-0.2, 0.3, 0.18), (0.4, -0.25, 0.26), (-0.35, -0.15, 0.14), (0.15, 0.55, 0.12)];

/// Touffe de champignons bleus luisants
pub(crate) fn glow_mushrooms(p: &mut Props, foot: Vec3) {
    for (i, &(dx, dz, h)) in GLOW_MUSHROOMS.iter().enumerate() {
        let base = foot + vec3(dx, 0.0, dz);
        let lean = vec3(((i * 5) % 3) as f32 * 0.02 - 0.02, 0.0, ((i * 3) % 4) as f32 * 0.015 - 0.02);
        let top = base + Vec3::Y * h + lean;
        p.prism(base, top, 0.018 + h * 0.05, 5, [0.55, 0.75, 0.80], [0.55, 0.75, 0.80], 0.0);
        let r = 0.05 + h * 0.22;
        p.prism(top - Vec3::Y * 0.01, top + Vec3::Y * (r * 0.45), r, 8, [0.25, 0.85, 1.0], [0.35, 0.95, 1.0], 0.0);
    }
}
