use glam::{DVec3, Vec3};
use herocraft_common::PlanetFace;

/// Sommet de boîte englobante pour le raymarching SDF analytique des nuages.
/// Chaque groupe de nuages est décrit par un masque d'occupation 11x11 (121 bits) dans son repère local.
#[repr(C)]
#[derive(Copy, Clone, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct CloudVertex {
    pub position: [f32; 3], // Position 3D du sommet dans le monde
    pub _pad0: f32,
    pub frame_u: [f32; 3], // Tangente locale U (alignée sur l'axe u de la face)
    pub _pad1: f32,
    pub frame_v: [f32; 3], // Tangente locale V (alignée sur l'axe v de la face)
    pub _pad2: f32,
    pub frame_w: [f32; 3], // Normale locale W (Up/Radiale)
    pub _pad3: f32,
    pub cloud_center: [f32; 3], // Centre du nuage dans l'espace planétaire
    pub _pad4: f32,
    pub bbox: [f32; 4],   // Emprise locale des cellules occupées [min_x, min_y, max_x, max_y]
    pub mask: [u32; 4],   // Masque 11x11 sur 128 bits (mot 0 = bits 0..31), bit = y * 11 + x
    pub config: [f32; 4], // [taille de cellule, half_depth, id de secteur, rang (météo)]
}

impl CloudVertex {
    pub fn desc() -> wgpu::VertexBufferLayout<'static> {
        wgpu::VertexBufferLayout {
            array_stride: std::mem::size_of::<CloudVertex>() as wgpu::BufferAddress,
            step_mode: wgpu::VertexStepMode::Vertex,
            attributes: &[
                wgpu::VertexAttribute {
                    offset: 0,
                    shader_location: 0,
                    format: wgpu::VertexFormat::Float32x3, // position
                },
                wgpu::VertexAttribute {
                    offset: 16,
                    shader_location: 1,
                    format: wgpu::VertexFormat::Float32x3, // frame_u
                },
                wgpu::VertexAttribute {
                    offset: 32,
                    shader_location: 2,
                    format: wgpu::VertexFormat::Float32x3, // frame_v
                },
                wgpu::VertexAttribute {
                    offset: 48,
                    shader_location: 3,
                    format: wgpu::VertexFormat::Float32x3, // frame_w
                },
                wgpu::VertexAttribute {
                    offset: 64,
                    shader_location: 4,
                    format: wgpu::VertexFormat::Float32x3, // cloud_center
                },
                wgpu::VertexAttribute {
                    offset: 80,
                    shader_location: 5,
                    format: wgpu::VertexFormat::Float32x4, // bbox
                },
                wgpu::VertexAttribute {
                    offset: 96,
                    shader_location: 6,
                    format: wgpu::VertexFormat::Uint32x4, // mask
                },
                wgpu::VertexAttribute {
                    offset: 112,
                    shader_location: 7,
                    format: wgpu::VertexFormat::Float32x4, // config
                },
            ],
        }
    }
}

#[derive(Default, Debug, Clone)]
pub struct CloudMesh {
    pub vertices: Vec<CloudVertex>,
    pub indices: Vec<u32>,
    /// Centre de chaque nuage (8 sommets chacun, dans l'ordre des sommets), avant la dérive du vent
    pub centers: Vec<glam::Vec3>,
    /// Rang de chaque nuage, de 0 à 1 : il se montre quand la couverture nuageuse du lieu le
    /// permet (`cloud_visibility`). Les rangs sous 0,8 donnent le ciel d'avant la météo.
    pub ranks: Vec<f32>,
}

/// Second tampon des nuages : temps qu'il fait sous chacun (visibilité, noirceur), par sommet
/// (`weather::CloudWeather`)
pub const CLOUD_WEATHER_LAYOUT: wgpu::VertexBufferLayout<'static> = wgpu::VertexBufferLayout {
    array_stride: 8,
    step_mode: wgpu::VertexStepMode::Vertex,
    attributes: &[wgpu::VertexAttribute { format: wgpu::VertexFormat::Float32x2, offset: 0, shader_location: 8 }],
};

/// Visibilité d'un nuage de rang `rank` sous une couverture nuageuse `cover` (0 à 1), avec un
/// fondu : 0,7 de couverture montre les nuages de rang inférieur à 0,8, comme avant la météo
pub fn cloud_visibility(rank: f32, cover: f32) -> f32 {
    let threshold = 0.32 + 0.75 * cover;
    ((threshold - rank) / 0.06).clamp(0.0, 1.0)
}

/// Une couche de nuages : altitude, épaisseur, grille de placement et rangs (météo)
pub(crate) struct CloudLayer {
    /// Milieu de la couche au-dessus du rayon de base, en unités du prototype
    pub altitude: f32,
    /// Demi-épaisseur des nuages, en unités du prototype
    pub half_depth: f32,
    /// Secteurs par côté de face
    pub grid: usize,
    /// Grille décalée d'un demi-secteur (formations entre celles d'une grille ordinaire)
    pub offset: bool,
    /// Gigue des places, en part de secteur
    pub jitter: f64,
    /// Rangs tirés dans cet intervalle : au-dessus de 0,8, la formation n'apparaît que par ciel couvert
    pub ranks: (f32, f32),
    /// Tirage minimal de la taille du masque (`random_mask_sized`)
    pub min_size_roll: u64,
    /// Mélangé à la graine du monde : chaque couche a ses propres formes
    pub salt: u64,
}

impl CloudLayer {
    /// Formations par côté de face
    pub(crate) fn sectors(&self) -> usize {
        if self.offset { self.grid - 1 } else { self.grid }
    }
}

/// Les couches de nuages, de bas en haut. 1 unité du prototype vaut 26 blocs environ ; le monde
/// s'arrête à 544 blocs (20,9 unités), le relief à 350 (13,4).
/// - Les cumulus de toujours, vers 391 blocs.
/// - La couche du mauvais temps, juste au-dessus (vers 435 blocs), placée dans les trous des
///   cumulus : grands nuages épais de rang 0,82 à 1, qui ne se montrent que par ciel couvert
///   (pluie, orage, neige) et ferment le ciel.
/// - Des nuages hauts, minces et plus clairsemés (vers 512 blocs), sur une grille plus large qui ne
///   tombe pas sur celle des cumulus.
pub(crate) const CLOUD_LAYERS: [CloudLayer; 3] = [
    CloudLayer {
        altitude: CloudMeshGenerator::CLOUD_ALTITUDE_MID,
        half_depth: CloudMeshGenerator::CLOUD_HALF_DEPTH,
        grid: CloudMeshGenerator::SECTORS_PER_FACE,
        offset: false,
        jitter: 0.22,
        ranks: (0.0, 1.0),
        min_size_roll: 0,
        salt: 0,
    },
    CloudLayer {
        altitude: 16.7,
        half_depth: 0.70,
        grid: CloudMeshGenerator::SECTORS_PER_FACE,
        offset: true,
        jitter: 0.22,
        ranks: (0.82, 1.0),
        min_size_roll: 35,
        salt: 0xB0B0_5EED,
    },
    CloudLayer {
        altitude: 19.6,
        half_depth: 0.30,
        grid: if CloudMeshGenerator::SECTORS_PER_FACE * 2 / 3 < 2 { 2 } else { CloudMeshGenerator::SECTORS_PER_FACE * 2 / 3 },
        offset: false,
        jitter: 0.30,
        ranks: (0.4, 1.2),
        min_size_roll: 0,
        salt: 0xC1C1_0A17,
    },
];

/// Masque d'occupation 11x11 d'un groupe de nuages (bit = y * 11 + x)
pub(crate) type CloudMask = u128;

/// Générateur des nuages : boîtes englobantes contenant chacune un masque 11x11 de cellules,
/// rendu par sphere tracing d'un SDF arrondi (coussin) dans le shader.
pub struct CloudMeshGenerator;

impl CloudMeshGenerator {
    /// Hauteur d'un bloc dans les unités du prototype (rayon 25, 1 024 blocs par face), celles de
    /// toutes les altitudes ci-dessous (multipliées ensuite par `block_scale`)
    #[cfg(test)]
    pub(crate) const BLOCK_HEIGHT: f32 = std::f32::consts::PI * 25.0 / 2048.0;
    /// Milieu de la couche nuageuse au-dessus du rayon de base : 391 blocs au-dessus du fond du
    /// monde, la dalle commençant à 375. Les plus hauts sommets plafonnent à 350 blocs
    /// (`generator.rs`) : les nuages ne traversent plus les montagnes. C'est la plus basse des
    /// couches (`CLOUD_LAYERS`).
    pub(crate) const CLOUD_ALTITUDE_MID: f32 = 15.0;
    /// Bas de la couche nuageuse
    #[cfg(test)]
    pub(crate) const CLOUD_ALTITUDE_BOT: f32 = Self::CLOUD_ALTITUDE_MID - Self::CLOUD_HALF_DEPTH;
    /// Haut de la couche nuageuse (dalle de 1.2, soit 31 blocs d'épaisseur)
    #[cfg(test)]
    pub(crate) const CLOUD_ALTITUDE_TOP: f32 = Self::CLOUD_ALTITUDE_MID + Self::CLOUD_HALF_DEPTH;

    /// Vitesse angulaire du vent qui fait tourner la couche autour de l'axe Y, en radians par
    /// seconde de ciel (cloud_shader.wgsl et weather.rs). 0,0003 : environ 1,7 bloc par seconde
    /// à l'équateur sur la planète de 8 192 blocs par face (0,0035 en faisait près de 20).
    pub const WIND_SPEED: f32 = 0.0003;

    /// Demi-épaisseur des nuages (dalle de 1.2)
    pub(crate) const CLOUD_HALF_DEPTH: f32 = 0.60;

    /// Nombre de secteurs par côté de face (au plus un groupe de nuages par secteur)
    /// 3 sur le prototype de 1 024 blocs par face. Sur une planète plus grande, la couche de nuages
    /// (à altitude fixe en blocs) est relativement plus proche du sol et les secteurs y rétrécissent :
    /// 3/4 de secteurs par bloc de face en plus gardent l'écart du prototype entre deux nuages
    /// (330 blocs environ). Vers les coins des faces, où les secteurs se resserrent encore, les
    /// nuages sont tirés plus petits (`nearest_neighbour`) : deux nuages ne se touchent jamais.
    pub(crate) const SECTORS_PER_FACE: usize =
        if herocraft_world::FACE_SCALE <= 1.0 { 3 } else { (2.25 * herocraft_world::FACE_SCALE) as usize };
    /// Côté de la grille d'occupation d'un nuage
    pub const GRID: usize = 11;
    /// Taille d'une cellule de nuage
    pub const CELL: f32 = 1.0;
    /// Rayon maximal (coin de l'emprise) d'un groupe de nuages, pour l'espacement entre secteurs
    pub const MAX_RADIUS: f32 = 7.3;

    pub fn generate_cloud_mesh(base_radius: f32, seed: u64) -> CloudMesh {
        herocraft_common::prof_scope!("clouds::generate_cloud_mesh");
        // Altitude et taille des nuages mesurées en blocs
        let scale = herocraft_world::block_scale(base_radius as f64) as f32;
        let mut mesh = CloudMesh::default();

        for layer in &CLOUD_LAYERS {
            for &face in &PlanetFace::ALL {
                Self::generate_face_clouds(&mut mesh, layer, face, base_radius, scale, seed);
            }
        }

        mesh
    }

    fn generate_face_clouds(mesh: &mut CloudMesh, layer: &CloudLayer, face: PlanetFace, base_radius: f32, scale: f32, seed: u64) {
        let face_id = face as u64;
        let r_mid = base_radius + layer.altitude * scale;
        let places = Self::layer_places(layer, face, seed);
        let n = layer.sectors();

        for sy in 0..n {
            for sx in 0..n {
                let place = places[sy * n + sx];
                let mut rng = Self::hash_sector(seed ^ layer.salt, face_id, sx as u64, sy as u64);
                // Chaque formation a un rang dans l'intervalle de sa couche : elle se montre quand
                // la couverture nuageuse du lieu le permet (`cloud_visibility`)
                let rank = layer.ranks.0 + (layer.ranks.1 - layer.ranks.0) * (rng % 1000) as f32 / 1000.0;
                let _ = Self::next_rand(&mut rng);

                // Rayon maximal : la moitié de l'écart au plus proche voisin de la couche (avec sa
                // gigue), pour que deux nuages d'une même couche ne se touchent jamais
                let nearest = Self::nearest_neighbour(&places, n, sx, sy, face, r_mid);
                let max_radius = Self::MAX_RADIUS.min(nearest / (2.0 * Self::CELL * scale));
                let mut mask = Self::random_mask_sized(&mut rng, layer.min_size_roll);
                for _ in 0..6 {
                    if Self::mask_radius(mask) <= max_radius {
                        break;
                    }
                    mask = Self::random_mask_sized(&mut rng, layer.min_size_roll);
                }
                if mask == 0 || Self::mask_radius(mask) > max_radius {
                    continue;
                }

                // Repère local tourné d'un quart de tour tiré au hasard : les bords restent sur
                // les axes de la face (choix de Mat), mais les formes ne se répètent plus
                let (u_c, v_c) = place;
                let w = Self::dir(face, u_c, v_c);
                let du = Self::dir(face, u_c + 1e-3, v_c) - Self::dir(face, u_c - 1e-3, v_c);
                let u0 = (du - w * du.dot(w)).normalize();
                let v0 = w.cross(u0).normalize();
                let turn = (Self::next_rand(&mut rng) % 4) as f32 * std::f32::consts::FRAC_PI_2;
                let u = (u0 * turn.cos() + v0 * turn.sin()).normalize();
                let v = w.cross(u).normalize();
                let cloud_center = w * r_mid;

                let cell_size = Self::CELL * scale;
                let bbox = Self::mask_bbox_scaled(mask, cell_size);
                let pad_xy = 0.65_f32 * scale;
                let (min_x, min_y, max_x, max_y) = (bbox[0] - pad_xy, bbox[1] - pad_xy, bbox[2] + pad_xy, bbox[3] + pad_xy);

                let half_depth = layer.half_depth * scale;
                let pad_z = 0.50_f32 * scale;
                // Le shader courbe la dalle pour suivre la sphère : les bords descendent de rho² / 2R
                let rho_max = Self::mask_radius(mask) * scale + pad_xy;
                let sag = rho_max * rho_max / (2.0 * r_mid);
                let min_z = -half_depth - pad_z - sag;
                let max_z = half_depth + pad_z;

                let mask_words = [mask as u32, (mask >> 32) as u32, (mask >> 64) as u32, (mask >> 96) as u32];
                let config = [cell_size, half_depth, (sx * n + sy) as f32, rank];
                mesh.centers.push(cloud_center);
                mesh.ranks.push(rank);

                let base_idx = mesh.vertices.len() as u32;

                // 8 coins de la boîte englobante (bit 0 = x, bit 1 = y, bit 2 = z)
                for &iz in &[min_z, max_z] {
                    for &iy in &[min_y, max_y] {
                        for &ix in &[min_x, max_x] {
                            let pos = cloud_center + u * ix + v * iy + w * iz;
                            mesh.vertices.push(CloudVertex {
                                position: pos.to_array(),
                                _pad0: 0.0,
                                frame_u: u.to_array(),
                                _pad1: 0.0,
                                frame_v: v.to_array(),
                                _pad2: 0.0,
                                frame_w: w.to_array(),
                                _pad3: 0.0,
                                cloud_center: cloud_center.to_array(),
                                _pad4: 0.0,
                                bbox,
                                mask: mask_words,
                                config,
                            });
                        }
                    }
                }

                #[rustfmt::skip]
                let box_indices = [
                    0, 2, 3,  0, 3, 1, // Bas (-Z)
                    4, 5, 7,  4, 7, 6, // Haut (+Z)
                    0, 1, 5,  0, 5, 4, // Sud (-Y)
                    2, 6, 7,  2, 7, 3, // Nord (+Y)
                    0, 4, 6,  0, 6, 2, // Ouest (-X)
                    1, 3, 7,  1, 7, 5, // Est (+X)
                ];

                for &idx in &box_indices {
                    mesh.indices.push(base_idx + idx);
                }
            }
        }
    }

    /// Place (u, v) de chaque formation d'une couche sur une face, rangée par secteur
    /// (`sy * n + sx`) : le centre du secteur, décalé d'un demi-secteur pour la couche qui comble
    /// les trous, puis déplacé au hasard d'un bon quart de secteur. Une grille presque régulière
    /// dessinait des rangées de nuages bien alignées vers l'horizon.
    fn layer_places(layer: &CloudLayer, face: PlanetFace, seed: u64) -> Vec<(f64, f64)> {
        let n = layer.sectors();
        let step = 2.0 / layer.grid as f64;
        let shift = if layer.offset { 0.5 } else { 0.0 };
        let mut places = Vec::with_capacity(n * n);
        for sy in 0..n {
            for sx in 0..n {
                let mut rng = Self::hash_sector(seed ^ layer.salt ^ 0x4A17_7E55, face as u64, sx as u64, sy as u64);
                let jitter = |rng: &mut u64| ((Self::next_rand(rng) % 2001) as f64 / 1000.0 - 1.0) * layer.jitter * step;
                let u = ((sx as f64 + 0.5 + shift) * step - 1.0) * 0.90 + jitter(&mut rng) * 0.90;
                let v = ((sy as f64 + 0.5 + shift) * step - 1.0) * 0.90 + jitter(&mut rng) * 0.90;
                places.push((u, v));
            }
        }
        places
    }

    /// Distance (dans l'espace, au rayon `r_mid`) de la formation (sx, sy) à sa plus proche voisine
    /// sur la face, dans la même couche
    fn nearest_neighbour(places: &[(f64, f64)], n: usize, sx: usize, sy: usize, face: PlanetFace, r_mid: f32) -> f32 {
        let at = |x: usize, y: usize| {
            let (u, v) = places[y * n + x];
            Self::dir(face, u, v) * r_mid
        };
        let here = at(sx, sy);
        (-1..=1i64)
            .flat_map(|dx| (-1..=1i64).map(move |dy| (dx, dy)))
            .filter(|&d| d != (0, 0))
            .map(|(dx, dy)| (sx as i64 + dx, sy as i64 + dy))
            .filter(|&(x, y)| (0..n as i64).contains(&x) && (0..n as i64).contains(&y))
            .map(|(x, y)| at(x as usize, y as usize).distance(here))
            .fold(f32::INFINITY, f32::min)
    }

    fn dir(face: PlanetFace, u: f64, v: f64) -> Vec3 {
        let d: DVec3 = face.uv_to_sphere_direction(u, v).normalize();
        d.as_vec3()
    }

    #[inline]
    pub(crate) fn mask_get(mask: CloudMask, x: i32, y: i32) -> bool {
        let g = Self::GRID as i32;
        x >= 0 && y >= 0 && x < g && y < g && (mask >> (y * g + x)) & 1 == 1
    }

    #[inline]
    fn mask_set(mask: &mut CloudMask, x: i32, y: i32, on: bool) {
        let bit = 1u128 << (y * Self::GRID as i32 + x);
        if on {
            *mask |= bit;
        } else {
            *mask &= !bit;
        }
    }

    /// Distance du centre au coin le plus éloigné de l'emprise
    pub(crate) fn mask_radius(mask: CloudMask) -> f32 {
        let b = Self::mask_bbox(mask);
        (b[0].abs().max(b[2].abs()).powi(2) + b[1].abs().max(b[3].abs()).powi(2)).sqrt()
    }

    /// Emprise locale (repère centré sur la grille) des cellules occupées à une échelle donnée
    fn mask_bbox_scaled(mask: CloudMask, cell_size: f32) -> [f32; 4] {
        let g = Self::GRID as i32;
        let (mut x0, mut y0, mut x1, mut y1) = (g, g, -1, -1);
        for y in 0..g {
            for x in 0..g {
                if Self::mask_get(mask, x, y) {
                    x0 = x0.min(x);
                    y0 = y0.min(y);
                    x1 = x1.max(x);
                    y1 = y1.max(y);
                }
            }
        }
        let half = g as f32 * 0.5;
        [
            (x0 as f32 - half) * cell_size,
            (y0 as f32 - half) * cell_size,
            (x1 as f32 + 1.0 - half) * cell_size,
            (y1 as f32 + 1.0 - half) * cell_size,
        ]
    }

    /// Emprise locale (repère centré sur la grille) des cellules occupées
    fn mask_bbox(mask: CloudMask) -> [f32; 4] {
        Self::mask_bbox_scaled(mask, Self::CELL)
    }

    /// Tire un masque 11x11 : un bruit de valeur lissé, modulé par une enveloppe elliptique
    /// de taille aléatoire (petits, moyens et grands nuages), puis nettoyé :
    /// pas de cellules isolées, pas de filaments d'une cellule, pas de contact uniquement diagonal.
    /// `random_mask` dont la taille est tirée au moins à `min_roll` sur 100 (35 : pas de petits
    /// nuages, pour la couche du mauvais temps)
    pub(crate) fn random_mask_sized(rng: &mut u64, min_roll: u64) -> CloudMask {
        let g = Self::GRID as i32;

        // Enveloppe : union de 1 à 4 lobes elliptiques ; la taille globale varie
        // (~35% petits, ~40% moyens, ~25% grands groupes)
        let size_roll = (min_roll + Self::next_rand(rng) % (100 - min_roll.min(99))).min(99);
        let (lobes, spread, lobe_r) = if size_roll < 35 {
            (1 + (Self::next_rand(rng) % 2) as usize, 1.0, 1.4)
        } else if size_roll < 75 {
            (2 + (Self::next_rand(rng) % 2) as usize, 2.6, 2.5)
        } else {
            (3 + (Self::next_rand(rng) % 2) as usize, 3.3, 2.9)
        };
        let rand01 = |rng: &mut u64| (Self::next_rand(rng) % 1000) as f32 / 1000.0;
        let mut ellipses = Vec::with_capacity(lobes);
        for _ in 0..lobes {
            let ex = 5.5 + (rand01(rng) * 2.0 - 1.0) * spread;
            let ey = 5.5 + (rand01(rng) * 2.0 - 1.0) * spread;
            let aspect = 0.6 + rand01(rng) * 0.8;
            let r = lobe_r * (0.75 + rand01(rng) * 0.5);
            ellipses.push((ex, ey, r * aspect, r / aspect));
        }

        // Bruit de valeur sur un réseau de 2.5 cellules : découpe les bords (encoches, bras, trous)
        let lattice: Vec<f32> = (0..36).map(|_| rand01(rng)).collect();
        let noise = |x: f32, y: f32| {
            let (fx, fy) = (x / 2.5, y / 2.5);
            let (ix, iy) = (fx.floor() as usize, fy.floor() as usize);
            let (tx, ty) = (fx - ix as f32, fy - iy as f32);
            let (sx, sy) = (tx * tx * (3.0 - 2.0 * tx), ty * ty * (3.0 - 2.0 * ty));
            let at = |i: usize, j: usize| lattice[j.min(5) * 6 + i.min(5)];
            let a = at(ix, iy) + (at(ix + 1, iy) - at(ix, iy)) * sx;
            let b = at(ix, iy + 1) + (at(ix + 1, iy + 1) - at(ix, iy + 1)) * sx;
            a + (b - a) * sy
        };

        let mut mask: CloudMask = 0;
        for y in 0..g {
            for x in 0..g {
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                let env = ellipses
                    .iter()
                    .map(|&(ex, ey, rx, ry)| 1.0 - ((px - ex) / rx).powi(2) - ((py - ey) / ry).powi(2))
                    .fold(f32::MIN, f32::max);
                let value = env + (noise(px, py) - 0.5) * 1.1;
                if value > -0.05 {
                    Self::mask_set(&mut mask, x, y, true);
                }
            }
        }

        let mask = Self::clean_mask(mask);
        if mask.count_ones() < 2 {
            // Repli : petit nuage de 2x2 au centre
            let mut m = 0;
            for (x, y) in [(5, 5), (6, 5), (5, 6), (6, 6)] {
                Self::mask_set(&mut m, x, y, true);
            }
            return m;
        }
        mask
    }

    /// Ouverture 2x2 (une cellule n'est gardée que si elle appartient à un bloc 2x2 plein)
    /// puis comblement des contacts uniquement diagonaux
    pub(crate) fn clean_mask(raw: CloudMask) -> CloudMask {
        let g = Self::GRID as i32;
        let block = |x: i32, y: i32| {
            Self::mask_get(raw, x, y) && Self::mask_get(raw, x + 1, y) && Self::mask_get(raw, x, y + 1) && Self::mask_get(raw, x + 1, y + 1)
        };
        let mut mask: CloudMask = 0;
        for y in 0..g {
            for x in 0..g {
                let keep = Self::mask_get(raw, x, y) && (block(x, y) || block(x - 1, y) || block(x, y - 1) || block(x - 1, y - 1));
                Self::mask_set(&mut mask, x, y, keep);
            }
        }

        loop {
            let mut changed = false;
            for y in 0..g - 1 {
                for x in 0..g - 1 {
                    let a = Self::mask_get(mask, x, y);
                    let b = Self::mask_get(mask, x + 1, y);
                    let c = Self::mask_get(mask, x, y + 1);
                    let d = Self::mask_get(mask, x + 1, y + 1);
                    if a && d && !b && !c {
                        Self::mask_set(&mut mask, x + 1, y, true);
                        changed = true;
                    } else if b && c && !a && !d {
                        Self::mask_set(&mut mask, x, y, true);
                        changed = true;
                    }
                }
            }
            if !changed {
                break;
            }
        }
        mask
    }

    /// Générateur pseudo-aléatoire SplitMix64 (déterministe par secteur)
    fn next_rand(state: &mut u64) -> u64 {
        *state = state.wrapping_add(0x9E3779B97F4A7C15);
        let mut z = *state;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
        z ^ (z >> 31)
    }

    fn hash_sector(seed: u64, face: u64, sx: u64, sy: u64) -> u64 {
        let mut h = seed ^ (face.wrapping_mul(0x9E3779B97F4A7C15));
        h = h.wrapping_add(sx.wrapping_mul(0xBF58476D1CE4E5B9));
        h = h ^ (h >> 30);
        h = h.wrapping_add(sy.wrapping_mul(0x94D049BB133111EB));
        h = h ^ (h >> 27);
        h = h.wrapping_mul(0x45D9F3B);
        h ^ (h >> 31)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Rayon de la planète par défaut et échelle en blocs
    const R: f32 = (herocraft_world::REFERENCE_BASE_RADIUS * herocraft_world::DEFAULT_PLANET_SCALE) as f32;
    const S: f32 = herocraft_world::BLOCK_SCALE as f32;

    #[test]
    fn test_cloud_layer_above_highest_peaks_and_shader_constants() {
        // Le relief plafonne à 350 blocs (generator.rs) ; arbres et bâtiments en plus, le bas des
        // nuages, arrondis compris, reste au-dessus
        let bottom_blocks = CloudMeshGenerator::CLOUD_ALTITUDE_BOT / CloudMeshGenerator::BLOCK_HEIGHT;
        assert!(bottom_blocks > 370.0, "Bas des nuages à {bottom_blocks} blocs");
        let top_blocks = CloudMeshGenerator::CLOUD_ALTITUDE_TOP / CloudMeshGenerator::BLOCK_HEIGHT;
        assert!(top_blocks < herocraft_world::WORLD_HEIGHT as f32, "Haut des nuages à {top_blocks} blocs");
        // Vent lent : moins de 3 blocs par seconde au milieu de la couche
        let r_mid = R + CloudMeshGenerator::CLOUD_ALTITUDE_MID * S;
        let block = herocraft_world::block_size(R as f64) as f32;
        let blocks_per_s = CloudMeshGenerator::WIND_SPEED * r_mid / block;
        assert!(blocks_per_s > 0.5 && blocks_per_s < 3.0, "Vent à {blocks_per_s} blocs/s");

        // Les copies du shader suivent les constantes
        let shader = crate::shaders::CLOUD_SHADER;
        let wgsl_const = |name: &str| -> f32 {
            let line = shader.lines().find(|l| l.starts_with(&format!("const {name}: f32 = "))).expect(name);
            line.trim_end_matches(';').rsplit(' ').next().unwrap().parse().unwrap()
        };
        assert_eq!(wgsl_const("WIND_SPEED"), CloudMeshGenerator::WIND_SPEED);
        // Les couches restent sous le haut du monde, chacune au-dessus de la précédente
        for pair in CLOUD_LAYERS.windows(2) {
            assert!(pair[1].altitude - pair[1].half_depth > pair[0].altitude + pair[0].half_depth + 0.2);
        }
        let last = &CLOUD_LAYERS[CLOUD_LAYERS.len() - 1];
        let top = (last.altitude + last.half_depth) / CloudMeshGenerator::BLOCK_HEIGHT;
        assert!(top < herocraft_world::WORLD_HEIGHT as f32, "Haut des nuages hauts à {top} blocs");
    }

    #[test]
    fn test_cloud_mesh_bounded_clusters_and_reasonable_sizes() {
        let mesh = CloudMeshGenerator::generate_cloud_mesh(R, 2026);

        assert!(!mesh.vertices.is_empty(), "Le maillage de nuages ne doit pas être vide");
        assert_eq!(mesh.indices.len() % 3, 0, "Les indices doivent former des triangles complets");

        // Boîtes englobantes : épaisseur + marges + courbure de la dalle
        let last = &CLOUD_LAYERS[CLOUD_LAYERS.len() - 1];
        let r_bot = R + (CloudMeshGenerator::CLOUD_ALTITUDE_BOT - 2.0) * S;
        let r_top = R + (last.altitude + last.half_depth + 1.5) * S;
        for v in &mesh.vertices {
            let r = Vec3::from(v.position).length();
            assert!(r >= r_bot && r <= r_top, "Sommet hors de la couche nuageuse : r = {r}");
        }

        assert_eq!(mesh.vertices.len() % 8, 0);
        assert_eq!(mesh.indices.len() % 36, 0);
    }

    #[test]
    fn test_cloud_vertex_layout_and_frames() {
        assert_eq!(std::mem::size_of::<CloudVertex>(), 128);
        let mesh = CloudMeshGenerator::generate_cloud_mesh(R, 2026);
        for v in &mesh.vertices {
            let u = Vec3::from(v.frame_u);
            let v_dir = Vec3::from(v.frame_v);
            let w = Vec3::from(v.frame_w);
            assert!((u.length() - 1.0).abs() < 1e-4 && (v_dir.length() - 1.0).abs() < 1e-4 && (w.length() - 1.0).abs() < 1e-4);
            assert!(u.dot(v_dir).abs() < 1e-4 && u.dot(w).abs() < 1e-4 && v_dir.dot(w).abs() < 1e-4);
            assert!(CLOUD_LAYERS.iter().any(|l| v.config[1] == l.half_depth * S));
            assert!(v.mask.iter().any(|&w| w != 0), "Chaque nuage doit avoir au moins une cellule");
            assert!(v.bbox[2] > v.bbox[0] && v.bbox[3] > v.bbox[1]);
        }
    }

    #[test]
    fn test_masks_clean_varied_and_spaced() {
        let mesh = CloudMeshGenerator::generate_cloud_mesh(R, 2026);
        let clouds: Vec<&CloudVertex> = mesh.vertices.iter().step_by(8).collect();
        assert!(clouds.len() >= 6 * 6, "Le ciel doit compter assez de nuages (obtenu {})", clouds.len());

        let mut sizes = std::collections::BTreeSet::new();
        let mut radii = Vec::new();
        for c in &clouds {
            let mask = c.mask.iter().enumerate().fold(0u128, |m, (i, &w)| m | ((w as u128) << (32 * i)));
            assert_eq!(CloudMeshGenerator::clean_mask(mask), mask, "Le masque doit déjà être nettoyé");
            // Pas de contact uniquement diagonal
            for y in 0..10 {
                for x in 0..10 {
                    let g = |dx, dy| CloudMeshGenerator::mask_get(mask, x + dx, y + dy);
                    assert!(!(g(0, 0) && g(1, 1) && !g(1, 0) && !g(0, 1)));
                    assert!(!(g(1, 0) && g(0, 1) && !g(0, 0) && !g(1, 1)));
                }
            }
            sizes.insert(mask.count_ones());
            radii.push(CloudMeshGenerator::mask_radius(mask));
        }
        assert!(sizes.len() >= 12, "Les tailles de nuages doivent varier (obtenu {sizes:?})");
        assert!(*sizes.iter().next().unwrap() <= 8, "Il doit y avoir de petits nuages");
        assert!(*sizes.iter().last().unwrap() >= 35, "Il doit y avoir de grands nuages");

        // Les groupes de nuages d'une même couche ne se chevauchent pas
        let layer_of = |c: &CloudVertex| (Vec3::from(c.cloud_center).length() * 100.0).round() as i64;
        for i in 0..clouds.len() {
            for j in i + 1..clouds.len() {
                if layer_of(clouds[i]) != layer_of(clouds[j]) {
                    continue;
                }
                let d = (Vec3::from(clouds[i].cloud_center) - Vec3::from(clouds[j].cloud_center)).length();
                assert!(d > (radii[i] + radii[j]) * S, "Nuages {i} et {j} se chevauchent (d = {d})");
            }
        }
    }

    #[test]
    fn test_bad_weather_layer_fills_the_sky_only_when_overcast() {
        let mesh = CloudMeshGenerator::generate_cloud_mesh(R, 2026);
        let shown = |cover: f32| mesh.ranks.iter().filter(|&&r| cloud_visibility(r, cover) > 0.5).count();
        // Par ciel couvert, bien plus de nuages qu'avant la météo (une seule couche à 80 %)
        assert!(shown(1.0) as f32 > 1.8 * shown(0.7) as f32, "{} contre {}", shown(1.0), shown(0.7));
        // Le ciel ordinaire ne montre aucun nuage de la couche du mauvais temps
        let r_storm = R + CLOUD_LAYERS[1].altitude * S;
        for (c, &r) in mesh.centers.iter().zip(&mesh.ranks) {
            if (c.length() - r_storm).abs() < 1e-3 {
                assert!(cloud_visibility(r, 0.7) < 0.5);
            }
        }
    }

    #[test]
    fn test_clouds_leave_the_grid_and_turn() {
        // Places : écarts au centre du secteur bien plus grands que l'ancienne gigue (1 %)
        let layer = &CLOUD_LAYERS[0];
        let places = CloudMeshGenerator::layer_places(layer, PlanetFace::PosY, 2026);
        let n = layer.sectors();
        let step = 2.0 / n as f64 * 0.9;
        let far = places
            .iter()
            .enumerate()
            .filter(|(i, (u, _))| {
                let sx = i % n;
                let cu = ((sx as f64 + 0.5) * 2.0 / n as f64 - 1.0) * 0.9;
                (u - cu).abs() > 0.08 * step
            })
            .count();
        assert!(far > places.len() / 2, "{far} sur {}", places.len());
        // Repères tournés : pas tous alignés sur un même axe
        let mesh = CloudMeshGenerator::generate_cloud_mesh(R, 2026);
        let first = Vec3::from(mesh.vertices[0].frame_u);
        let turned = mesh.vertices.iter().step_by(8).take(50).filter(|v| Vec3::from(v.frame_u).dot(first).abs() < 0.9).count();
        assert!(turned > 10);
    }
}
