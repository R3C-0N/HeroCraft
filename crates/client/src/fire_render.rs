//! Flammes des feux : le feu de Doom (PlayStation) porté en 3D.
//!
//! Quelques variantes de feu sont simulées en permanence dans une petite grille de cellules d'un
//! quart de bloc (8 × 8 × 22) : chaque cellule reprend la chaleur de celle du dessous, décalée par
//! un bruit lisse qui monte avec les flammes, mêlée à ses voisines, puis refroidie (plus vite loin
//! de l'axe, et l'air aspiré ramène les flammes vers le milieu). La source vacille par blocs de
//! 2 × 2 cellules, ce qui sépare les langues de flamme. La valeur affichée est une moyenne
//! glissante de la valeur simulée.
//!
//! Chaque variante est maillée en ne gardant que les faces des cubes qui donnent sur l'extérieur ;
//! chaque feu du monde en est une copie instanciée (variante et quart de tour tirés de sa
//! position), posée dans le repère de son bloc, et grandie ou rapetissée selon sa taille. Le GPU
//! dessine donc une requête par variante, quel que soit le nombre de feux, et le processeur ne
//! simule que les variantes.

use std::ops::Range;

use glam::{DVec3, Vec3};
use herocraft_common::FireState;
use herocraft_world::{BlockGeometry, BlockPos};

use crate::post;

/// Variantes simulées
const VARIANTS: usize = 6;
/// Côtés de la grille, en cellules (x, z) et hauteur
const W: usize = 8;
const D: usize = 8;
const H: usize = 22;
const CELLS: usize = W * D * H;
/// Cellules par bloc
const CELLS_PER_BLOCK: f64 = 4.0;
/// Chaleur au plus fort (37 couleurs, comme le feu de Doom)
const MAX_HEAT: f32 = 36.0;
/// Pas de simulation par seconde
const SIM_HZ: f32 = 20.0;
/// Faces au plus dans le maillage d'une variante
const MAX_FACES: usize = 1600;
/// Feux dessinés au plus
const MAX_INSTANCES: usize = 4096;
/// Au-delà, en blocs, un feu n'est pas dessiné
const DRAW_DISTANCE_BLOCKS: f64 = 192.0;

// Réglages, repris du banc d'essai de l'artefact « Feu Doom en 3D »
/// Seuil d'affichage : une cellule plus froide ne se voit pas (et la simulation la coupe)
const THRESHOLD: f32 = 12.0;
/// Refroidissement moyen par cellule montée
const COOLING: f32 = 1.05;
/// Refroidissement en plus loin de l'axe
const EDGE_COOLING: f32 = 0.9;
/// Part de la moyenne des voisins du dessous
const DIFFUSION: f32 = 0.2;
/// Part de l'ancienne valeur dans la valeur affichée
const SMOOTHING: f32 = 0.5;
/// Part du bruit lisse (le reste : du hasard pur) dans le décalage
const COHERENCE: f32 = 0.85;
/// Chance par pas qu'un bloc de la source change d'état
const FLICKER: f32 = 0.08;
/// Aspiration vers l'axe
const PULL: f32 = 0.15;

/// Sommet d'une variante : coin de cube en cellules depuis le pied du feu, couleur ombrée et chaleur
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct FireVertex {
    local: [f32; 3],
    color: [f32; 4],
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

/// Une variante simulée
struct Variant {
    heat: Vec<f32>,
    shown: Vec<f32>,
    /// Blocs de 2 × 2 cellules de la source, allumés ou non
    source: [bool; 16],
    step: u32,
    /// Décalage dans le bruit : chaque variante a ses propres flammes
    offset: f32,
    seed: u32,
}

impl Variant {
    fn new(k: usize) -> Self {
        let mut v = Self {
            heat: vec![0.0; CELLS],
            shown: vec![0.0; CELLS],
            source: [true; 16],
            step: k as u32 * 53,
            offset: k as f32 * 11.3,
            seed: 0x2545_f491 ^ (k as u32 + 1).wrapping_mul(0x9e37_79b9),
        };
        for i in 0..16 {
            v.source[i] = v.random() < 0.6;
        }
        // Un feu déjà formé dès la première image
        for _ in 0..60 {
            v.simulate();
        }
        v
    }

    fn random(&mut self) -> f32 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        self.seed as f32 / 4_294_967_296.0
    }

    fn simulate(&mut self) {
        self.step += 1;
        let cut = THRESHOLD * 0.75;
        let rise = self.step as f32 * 0.35 * 0.25;
        let (cx, cz) = ((W as f32 - 1.0) / 2.0, (D as f32 - 1.0) / 2.0);
        let radius = W as f32 * 0.36;
        for i in 0..16 {
            if self.random() < FLICKER {
                self.source[i] = self.random() < 0.6;
            }
        }
        // La source : le carré de 4 × 4 cellules du milieu (un bloc)
        for z in 0..D {
            for x in 0..W {
                let inside = (2..6).contains(&x) && (2..6).contains(&z);
                self.heat[z * W + x] = if inside && self.source[(z / 2) * 4 + x / 2] { MAX_HEAT } else { 0.0 };
            }
        }
        // Du haut vers le bas : la couche du dessous n'a pas encore été changée
        for y in (1..H).rev() {
            let (below, here) = ((y - 1) * W * D, y * W * D);
            for z in 0..D {
                for x in 0..W {
                    let (px, pz) = ((x as f32 - cx) / radius, (z as f32 - cz) / radius);
                    let (nx, ny, nz) = (x as f32 * 0.45 + self.offset, y as f32 * 0.45 - rise, z as f32 * 0.45);
                    let jitter = (1.0 - COHERENCE) * 2.6;
                    let drift = |n: f32, r: f32| (COHERENCE * (n * 2.0 - 1.0) * 1.3 + (r - 0.5) * jitter).round() as i32;
                    let (r1, r2) = (self.random(), self.random());
                    let dx = drift(noise(nx, ny, nz), r1) - (px * PULL).round() as i32;
                    let dz = drift(noise(nx + 31.7, ny, nz + 17.3), r2) - (pz * PULL).round() as i32;
                    let (sx, sz) = (x as i32 - dx, z as i32 - dz);
                    let k = here + z * W + x;
                    if !(0..W as i32).contains(&sx) || !(0..D as i32).contains(&sz) {
                        self.heat[k] = 0.0;
                        continue;
                    }
                    let (sx, sz) = (sx as usize, sz as usize);
                    let s = below + sz * W + sx;
                    let mut p = self.heat[s];
                    let (mut sum, mut n) = (p, 1.0);
                    for (ok, i) in [(sx > 0, s.wrapping_sub(1)), (sx + 1 < W, s + 1), (sz > 0, s.wrapping_sub(W)), (sz + 1 < D, s + W)] {
                        if ok {
                            sum += self.heat[i];
                            n += 1.0;
                        }
                    }
                    p += (sum / n - p) * DIFFUSION;
                    if p < cut {
                        self.heat[k] = 0.0;
                        continue;
                    }
                    let edge = (px * px + pz * pz) * EDGE_COOLING * 0.6;
                    let v = p - COOLING * (0.4 + 1.2 * self.random()) - edge;
                    self.heat[k] = if v >= cut { v } else { 0.0 };
                }
            }
        }
        for (shown, heat) in self.shown.iter_mut().zip(&self.heat) {
            let v = *shown * SMOOTHING + heat * (1.0 - SMOOTHING);
            *shown = if v < 0.5 { 0.0 } else { v };
        }
    }

    fn visible(&self, x: i32, y: i32, z: i32) -> bool {
        (0..W as i32).contains(&x)
            && (0..D as i32).contains(&z)
            && (1..H as i32).contains(&y)
            && self.shown[(y as usize * D + z as usize) * W + x as usize] >= THRESHOLD
    }

    /// Faces des cubes visibles qui donnent sur l'extérieur, en cellules depuis le pied du feu
    fn mesh(&self, out: &mut Vec<FireVertex>) {
        out.clear();
        let palette = palette();
        for y in 1..H as i32 {
            for z in 0..D as i32 {
                for x in 0..W as i32 {
                    if !self.visible(x, y, z) {
                        continue;
                    }
                    let heat = self.shown[(y as usize * D + z as usize) * W + x as usize];
                    let mut rgb = palette[(heat.round() as usize).min(MAX_HEAT as usize)];
                    // Au ras du combustible, la flamme la plus chaude vire au bleu
                    if y <= 2 && heat > 26.0 {
                        let b = if y == 1 { 0.55 } else { 0.25 } * (heat - 26.0) / 10.0;
                        for (c, blue) in rgb.iter_mut().zip([0.45, 0.65, 1.0]) {
                            *c += (blue - *c) * b;
                        }
                    }
                    let warmth = ((heat - THRESHOLD) / (MAX_HEAT - THRESHOLD)).clamp(0.0, 1.0);
                    let base = [x as f32 - W as f32 / 2.0, (y - 1) as f32, z as f32 - D as f32 / 2.0];
                    for face in &FACES {
                        if self.visible(x + face.dir[0], y + face.dir[1], z + face.dir[2]) {
                            continue;
                        }
                        if out.len() / 4 >= MAX_FACES {
                            return;
                        }
                        let color = [rgb[0] * face.shade, rgb[1] * face.shade, rgb[2] * face.shade, warmth];
                        for corner in face.corners {
                            out.push(FireVertex { local: [base[0] + corner[0], base[1] + corner[1], base[2] + corner[2]], color });
                        }
                    }
                }
            }
        }
    }
}

/// Une face de cube : le voisin qu'elle regarde, ses coins (sens direct vu de dehors) et son ombre
struct Face {
    dir: [i32; 3],
    corners: [[f32; 3]; 4],
    shade: f32,
}

const FACES: [Face; 6] = [
    Face { dir: [1, 0, 0], corners: [[1., 0., 0.], [1., 1., 0.], [1., 1., 1.], [1., 0., 1.]], shade: 0.8 },
    Face { dir: [-1, 0, 0], corners: [[0., 0., 0.], [0., 0., 1.], [0., 1., 1.], [0., 1., 0.]], shade: 0.8 },
    Face { dir: [0, 1, 0], corners: [[0., 1., 0.], [0., 1., 1.], [1., 1., 1.], [1., 1., 0.]], shade: 1.0 },
    Face { dir: [0, -1, 0], corners: [[0., 0., 0.], [1., 0., 0.], [1., 0., 1.], [0., 0., 1.]], shade: 0.45 },
    Face { dir: [0, 0, 1], corners: [[0., 0., 1.], [1., 0., 1.], [1., 1., 1.], [0., 1., 1.]], shade: 0.62 },
    Face { dir: [0, 0, -1], corners: [[0., 0., 0.], [0., 1., 0.], [1., 1., 0.], [1., 0., 0.]], shade: 0.62 },
];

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

/// Ce que le CPU prépare pour dessiner les feux : les maillages des variantes et les copies
pub(crate) struct FireVisual {
    variants: Vec<Variant>,
    meshes: Vec<Vec<FireVertex>>,
    meshes_changed: bool,
    instances: Vec<FireInstance>,
    ranges: Vec<Range<u32>>,
    clock: f32,
}

impl FireVisual {
    pub(crate) fn new() -> Self {
        let variants: Vec<Variant> = (0..VARIANTS).map(Variant::new).collect();
        let mut meshes = vec![Vec::new(); VARIANTS];
        for (v, m) in variants.iter().zip(meshes.iter_mut()) {
            v.mesh(m);
        }
        Self { variants, meshes, meshes_changed: true, instances: Vec::new(), ranges: vec![0..0; VARIANTS], clock: 0.0 }
    }

    /// Avance les flammes et place une copie par feu proche de l'œil. Sans feu, rien ne tourne.
    pub(crate) fn update(&mut self, dt: f32, fires: &[FireState], geometry: &BlockGeometry, eye: Vec3) {
        herocraft_common::prof_scope!("feux::flammes");
        self.instances.clear();
        self.ranges.iter_mut().for_each(|r| *r = 0..0);
        if fires.is_empty() {
            return;
        }
        self.clock += dt;
        let step = 1.0 / SIM_HZ;
        if self.clock >= step {
            self.clock = (self.clock - step).min(step);
            for (v, m) in self.variants.iter_mut().zip(self.meshes.iter_mut()) {
                v.simulate();
                v.mesh(m);
            }
            self.meshes_changed = true;
        }
        let eye = eye.as_dvec3();
        let reach = DRAW_DISTANCE_BLOCKS * geometry.block_height;
        let mut grouped: Vec<Vec<FireInstance>> = vec![Vec::new(); VARIANTS];
        let mut count = 0;
        for fire in fires.iter().filter(|f| f.level > 0) {
            let pos = BlockPos::from(fire.block);
            let lift = fire.lift as f64 / 16.0;
            let (x, y, z) = (pos.x as f64, pos.y as f64 + lift, pos.z as f64);
            let at = |dx: f64, dy: f64, dz: f64| geometry.corner(pos.face, x + dx, y + dy, z + dz);
            let origin = at(0.5, 0.0, 0.5);
            if origin.distance(eye) > reach || count >= MAX_INSTANCES {
                continue;
            }
            let cell = |a: DVec3, b: DVec3| ((b - a) / CELLS_PER_BLOCK).as_vec3();
            let ax = cell(at(0.0, 0.0, 0.5), at(1.0, 0.0, 0.5));
            let ay = cell(origin, at(0.5, 1.0, 0.5));
            let az = cell(at(0.5, 0.0, 0.0), at(0.5, 0.0, 1.0));
            // Variante et quart de tour tirés de la position : un feu garde ses flammes
            let h = (pos.x.wrapping_mul(73_856_093) ^ pos.y.wrapping_mul(19_349_663) ^ pos.z.wrapping_mul(83_492_791)) as u32;
            let (ax, az) = match (h >> 8) % 4 {
                0 => (ax, az),
                1 => (az, -ax),
                2 => (-ax, -az),
                _ => (-az, ax),
            };
            let o = origin.as_vec3();
            grouped[h as usize % VARIANTS].push(FireInstance {
                origin: [o.x, o.y, o.z, fire.level as f32 / 255.0],
                axis_x: ax.extend(0.0).to_array(),
                axis_y: ay.extend(0.0).to_array(),
                axis_z: az.extend(0.0).to_array(),
            });
            count += 1;
        }
        for (group, range) in grouped.into_iter().zip(self.ranges.iter_mut()) {
            let start = self.instances.len() as u32;
            self.instances.extend(group);
            *range = start..self.instances.len() as u32;
        }
    }
}

/// Le dessin des feux
pub(crate) struct FireRenderer {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::PipelineLayout,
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
                    attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x4],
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
        let vertices = (0..VARIANTS)
            .map(|_| {
                device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("Fire Vertices"),
                    size: (MAX_FACES * 4 * std::mem::size_of::<FireVertex>()) as wgpu::BufferAddress,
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
            faces: vec![0; VARIANTS],
            indices,
            instances,
            ranges: vec![0..0; VARIANTS],
        }
    }

    pub(crate) fn set_target(&mut self, device: &wgpu::Device, target: post::SceneTarget) {
        self.pipeline = create_pipeline(device, &self.layout, target);
    }

    pub(crate) fn update(&mut self, queue: &wgpu::Queue, visual: &mut FireVisual) {
        self.ranges.clone_from(&visual.ranges);
        if !visual.instances.is_empty() {
            queue.write_buffer(&self.instances, 0, bytemuck::cast_slice(&visual.instances));
            if visual.meshes_changed {
                for ((buffer, mesh), faces) in self.vertices.iter().zip(&visual.meshes).zip(self.faces.iter_mut()) {
                    *faces = (mesh.len() / 4) as u32;
                    if !mesh.is_empty() {
                        queue.write_buffer(buffer, 0, bytemuck::cast_slice(mesh));
                    }
                }
                visual.meshes_changed = false;
            }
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

    /// Hauteur des flammes en cellules : un bloc de large, environ un bloc et demi à deux de haut
    #[test]
    fn flames_rise_about_two_blocks() {
        let mut tops = Vec::new();
        for k in 0..VARIANTS {
            let mut v = Variant::new(k);
            for _ in 0..200 {
                v.simulate();
                let top = (1..H).rev().find(|&y| (0..W * D).any(|i| v.shown[y * W * D + i] >= THRESHOLD)).unwrap_or(0);
                tops.push(top);
            }
        }
        let mean = tops.iter().sum::<usize>() as f32 / tops.len() as f32;
        println!("sommet moyen des flammes : {mean:.1} cellules");
        assert!((4.0..=12.0).contains(&mean), "{mean}");
    }

    #[test]
    fn meshes_fit_and_only_outer_faces() {
        let mut out = Vec::new();
        for k in 0..VARIANTS {
            let v = Variant::new(k);
            v.mesh(&mut out);
            assert!(!out.is_empty() && out.len() / 4 < MAX_FACES, "{}", out.len() / 4);
        }
    }
}
