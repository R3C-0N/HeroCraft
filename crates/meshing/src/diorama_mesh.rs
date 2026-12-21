//! Maillage d'une petite scène voxel préconstruite (diorama des menus), placée au pôle Nord de la
//! planète pour réutiliser directement `shader.wgsl`, l'atmosphère, les ombres et les textures du jeu.

use std::collections::VecDeque;

use glam::Vec3;
use herocraft_common::{BlockId, FACE_DIRS, ShapeTexture, blocks, opposite_face};
use herocraft_world::generator::SEA_LEVEL_BLOCKS;

use crate::block_light::{self, FULL, MAX_LIGHT};
use crate::block_textures::{block_textures, face_uv};
use crate::planet_mesh::{PlanetMesh, PlanetVertex};
use crate::voxel_mesh::{CUBE_FACES, VoxelMeshBuilder};

/// Grille voxel autonome servant à composer une scène compacte réutilisable (menus, vitrines)
pub struct VoxelDiorama {
    sx: usize,
    sy: usize,
    sz: usize,
    voxels: Vec<BlockId>,
    ground_tint: Vec<Option<[f32; 4]>>,
    extra_lights: Vec<(i32, i32, i32, u8)>,
}

impl VoxelDiorama {
    pub fn new(sx: usize, sy: usize, sz: usize) -> Self {
        let count = sx * sy * sz;
        Self { sx, sy, sz, voxels: vec![BlockId::AIR; count], ground_tint: vec![None; sx * sz], extra_lights: Vec::new() }
    }

    pub fn dimensions(&self) -> (usize, usize, usize) {
        (self.sx, self.sy, self.sz)
    }

    #[inline]
    fn idx(&self, x: i32, y: i32, z: i32) -> Option<usize> {
        if (0..self.sx as i32).contains(&x) && (0..self.sy as i32).contains(&y) && (0..self.sz as i32).contains(&z) {
            Some((y as usize * self.sz + z as usize) * self.sx + x as usize)
        } else {
            None
        }
    }

    pub fn set(&mut self, x: i32, y: i32, z: i32, block: BlockId) {
        if let Some(i) = self.idx(x, y, z) {
            self.voxels[i] = block;
        }
    }

    pub fn get(&self, x: i32, y: i32, z: i32) -> BlockId {
        if y < 0 {
            return BlockId::STONE;
        }
        self.idx(x, y, z).map_or(BlockId::AIR, |i| self.voxels[i])
    }

    pub fn fill_box(&mut self, x0: i32, y0: i32, z0: i32, x1: i32, y1: i32, z1: i32, block: BlockId) {
        let (ax, bx) = (x0.min(x1), x0.max(x1));
        let (ay, by) = (y0.min(y1), y0.max(y1));
        let (az, bz) = (z0.min(z1), z0.max(z1));
        for y in ay..=by {
            for z in az..=bz {
                for x in ax..=bx {
                    self.set(x, y, z, block);
                }
            }
        }
    }

    pub fn add_light(&mut self, x: i32, y: i32, z: i32, level: u8) {
        if level > 0 && self.idx(x, y, z).is_some() {
            self.extra_lights.push((x, y, z, level.min(MAX_LIGHT)));
        }
    }

    pub fn set_ground_tint(&mut self, x: i32, z: i32, color: [f32; 4]) {
        if (0..self.sx as i32).contains(&x) && (0..self.sz as i32).contains(&z) {
            self.ground_tint[z as usize * self.sx + x as usize] = Some(color);
        }
    }

    /// Convertit une coordonnée locale `(lx, ly, lz)` en coordonnées monde au pôle Nord (+Y),
    /// autour du niveau de la mer (`base_radius + SEA_LEVEL_BLOCKS * block_size`).
    pub fn local_to_world(&self, local: Vec3, base_radius: f32, ground_y: i32, block_size: f32) -> Vec3 {
        let sea_radius = base_radius + SEA_LEVEL_BLOCKS as f32 * block_size;
        Vec3::new(
            (local.x - self.sx as f32 * 0.5) * block_size,
            sea_radius + (local.y - ground_y as f32) * block_size,
            (local.z - self.sz as f32 * 0.5) * block_size,
        )
    }

    fn compute_light(&self) -> (Vec<u8>, Vec<u8>) {
        let count = self.voxels.len();
        let mut levels = vec![0u8; count];
        let mut covers = vec![0u8; count];
        for (i, &block) in self.voxels.iter().enumerate() {
            covers[i] = if block.is_opaque() {
                FULL
            } else if block.shape().is_some() {
                (0..6).filter(|&dir| block.hides_face(dir)).fold(0, |mask, dir| mask | (1 << dir))
            } else {
                0
            };
        }

        let mut queue = VecDeque::new();
        for y in 0..self.sy as i32 {
            for z in 0..self.sz as i32 {
                for x in 0..self.sx as i32 {
                    let level = self.get(x, y, z).light();
                    if level > 0 {
                        let i = self.idx(x, y, z).unwrap();
                        if levels[i] < level {
                            levels[i] = level.min(MAX_LIGHT);
                            covers[i] = 0;
                            queue.push_back((x, y, z));
                        }
                    }
                }
            }
        }
        for &(x, y, z, level) in &self.extra_lights {
            if let Some(i) = self.idx(x, y, z)
                && levels[i] < level
            {
                levels[i] = level.min(MAX_LIGHT);
                covers[i] = 0;
                queue.push_back((x, y, z));
            }
        }

        while let Some((x, y, z)) = queue.pop_front() {
            let i = self.idx(x, y, z).unwrap();
            let level = levels[i];
            if level <= 1 {
                continue;
            }
            for (dir, (dx, dy, dz)) in FACE_DIRS.into_iter().enumerate() {
                if covers[i] & (1 << dir) != 0 {
                    continue;
                }
                let (nx, ny, nz) = (x + dx, y + dy, z + dz);
                let Some(ni) = self.idx(nx, ny, nz) else { continue };
                if levels[ni] >= level - 1 || covers[ni] & (1 << opposite_face(dir)) != 0 {
                    continue;
                }
                levels[ni] = level - 1;
                queue.push_back((nx, ny, nz));
            }
        }
        (levels, covers)
    }

    /// Maille toute la scène au pôle Nord (+Y) dans le format exact attendu par `shader.wgsl`
    pub fn mesh_at_north_pole(&self, base_radius: f32, ground_y: i32, block_size: f32) -> PlanetMesh {
        let mut vertices = Vec::new();
        let mut indices = Vec::new();
        let (levels, covers) = self.compute_light();
        let textures = block_textures();
        let registry = blocks();

        let corner = |lx: f32, ly: f32, lz: f32| self.local_to_world(Vec3::new(lx, ly, lz), base_radius, ground_y, block_size);
        let light_at = |x: i32, y: i32, z: i32| -> u8 { self.idx(x, y, z).map_or(0, |i| levels[i]) };
        let is_full = |x: i32, y: i32, z: i32| -> bool { self.idx(x, y, z).is_some_and(|i| covers[i] & FULL == FULL) };

        let corner_light = |front: (i32, i32, i32), [s1, s2, c]: [(i32, i32, i32); 3]| -> f32 {
            let (mut sum, mut count) = (light_at(front.0, front.1, front.2) as u32, 1u32);
            for (p, counted) in [
                (s1, !is_full(s1.0, s1.1, s1.2)),
                (s2, !is_full(s2.0, s2.1, s2.2)),
                (c, !is_full(c.0, c.1, c.2) && !(is_full(s1.0, s1.1, s1.2) && is_full(s2.0, s2.1, s2.2))),
            ] {
                if counted {
                    sum += light_at(p.0, p.1, p.2) as u32;
                    count += 1;
                }
            }
            sum as f32 / count as f32
        };

        let get_color = |gx: i32, _gy: i32, gz: i32, block: BlockId, dir: usize| -> [f32; 4] {
            let is_top = dir == 2;
            let side_shade = if is_top { 1.0 } else { 0.78 };
            if block == BlockId::GRASS
                && is_top
                && (0..self.sx as i32).contains(&gx)
                && (0..self.sz as i32).contains(&gz)
                && let Some(tint) = self.ground_tint[gz as usize * self.sx + gx as usize]
            {
                return tint;
            }
            let c = VoxelMeshBuilder::block_color(block, dir);
            let connected = registry.get(block).is_some_and(|sheet| sheet.connected);
            let shade = if block.is_plant() { 1.0 } else { side_shade };
            [c[0] * shade, c[1] * shade, c[2] * shade, if connected { 1.0 } else { c[3] }]
        };

        let face_texture = |block: BlockId, dir: usize, corners: [[u8; 3]; 4]| -> [u32; 4] {
            let layer = registry.face_texture(block, dir);
            corners.map(|c| {
                let (u, v) = face_uv(dir, c);
                PlanetVertex::pack_texture(layer, u, v)
            })
        };

        let get_voxel = |x: i32, y: i32, z: i32| self.get(x, y, z);
        let (sx, sy, sz) = (self.sx as i32, self.sy as i32, self.sz as i32);

        for gy in 0..sy {
            let fy = gy as f32;
            for gz in 0..sz {
                let fz = gz as f32;
                for gx in 0..sx {
                    let fx = gx as f32;
                    let block = self.get(gx, gy, gz);
                    if block.is_air() {
                        continue;
                    }
                    if block.is_plant() {
                        let color = get_color(gx, gy, gz, block, 2);
                        let tex_layer = registry.face_texture(block, 0);
                        let tex = |u: u8, v: u8| PlanetVertex::pack_texture(tex_layer, u, v);
                        let glow =
                            [if block.light() > 0 { block_light::EMISSIVE } else { block_light::intensity(light_at(gx, gy, gz) as f32) };
                                4];
                        for (a, b) in [((0.0, 0.0), (1.0, 1.0)), ((1.0, 0.0), (0.0, 1.0))] {
                            let c0 = corner(fx + a.0, fy, fz + a.1);
                            let c1 = corner(fx + b.0, fy, fz + b.1);
                            let c2 = corner(fx + b.0, fy + 1.0, fz + b.1);
                            let c3 = corner(fx + a.0, fy + 1.0, fz + a.1);
                            let front = [tex(0, 16), tex(16, 16), tex(16, 0), tex(0, 0)];
                            let back = [tex(16, 16), tex(0, 16), tex(0, 0), tex(16, 0)];
                            VoxelMeshBuilder::add_quad(&mut vertices, &mut indices, c0, c1, c2, c3, color, [1.0; 4], glow, front);
                            VoxelMeshBuilder::add_quad(&mut vertices, &mut indices, c1, c0, c3, c2, color, [1.0; 4], glow, back);
                        }
                        continue;
                    }
                    if let Some(shape) = block.shape() {
                        let fence;
                        let boxes = if block.is_fence() {
                            fence = herocraft_common::fence_boxes(herocraft_common::fence_links(|dir| {
                                let d = FACE_DIRS[dir];
                                self.get(gx + d.0, gy + d.1, gz + d.2)
                            }));
                            &fence[..]
                        } else {
                            shape.boxes(block.shape_variant())
                        };
                        let own_light = light_at(gx, gy, gz);
                        for (i, b) in boxes.iter().enumerate() {
                            for (dir, face) in CUBE_FACES.iter().enumerate() {
                                let axis = dir / 2;
                                let on_side = if dir % 2 == 0 { b[axis + 3] == 16 } else { b[axis] == 0 };
                                if on_side {
                                    let d = FACE_DIRS[dir];
                                    if self.get(gx + d.0, gy + d.1, gz + d.2).hides_face(opposite_face(dir)) {
                                        continue;
                                    }
                                } else if VoxelMeshBuilder::box_face_covered(boxes, i, dir) {
                                    continue;
                                }
                                let local: [[u8; 3]; 4] = face.corners.map(|o| {
                                    [
                                        if o.0 > 0 { b[3] } else { b[0] },
                                        if o.1 > 0 { b[4] } else { b[1] },
                                        if o.2 > 0 { b[5] } else { b[2] },
                                    ]
                                });
                                let [c0, c1, c2, c3] =
                                    local.map(|c| corner(fx + c[0] as f32 / 16.0, fy + c[1] as f32 / 16.0, fz + c[2] as f32 / 16.0));
                                let color = get_color(gx, gy, gz, block, dir);
                                let uv_corners = match shape.texture {
                                    ShapeTexture::Crop => local,
                                    ShapeTexture::Stretch => {
                                        local.map(|c| std::array::from_fn(|k| ((c[k] - b[k]) as u32 * 16 / (b[k + 3] - b[k]) as u32) as u8))
                                    }
                                };
                                let tex = face_texture(block, dir, uv_corners);
                                let d = FACE_DIRS[dir];
                                let glow = [if block.light() > 0 {
                                    block_light::EMISSIVE
                                } else {
                                    block_light::intensity(own_light.max(light_at(gx + d.0, gy + d.1, gz + d.2)) as f32)
                                }; 4];
                                VoxelMeshBuilder::add_quad(&mut vertices, &mut indices, c0, c1, c2, c3, color, [1.0; 4], glow, tex);
                            }
                        }
                        continue;
                    }

                    let is_water = block == BlockId::WATER;
                    for dir in [2, 3, 1, 0, 4, 5] {
                        if (is_water && dir == 3)
                            || (gy == 0 && dir == 3)
                            || (gx == sx - 1 && dir == 0)
                            || (gx == 0 && dir == 1)
                            || (gz == sz - 1 && dir == 4)
                            || (gz == 0 && dir == 5)
                        {
                            continue;
                        }
                        let d = FACE_DIRS[dir];
                        let neighbor = self.get(gx + d.0, gy + d.1, gz + d.2);
                        if !VoxelMeshBuilder::shows_face(block, neighbor, dir) || (dir == 3 && neighbor.is_liquid()) {
                            continue;
                        }
                        let face = &CUBE_FACES[dir];
                        let color = get_color(gx, gy, gz, block, dir);
                        let [c0, c1, c2, c3] = face.corners.map(|o| corner(fx + o.0 as f32, fy + o.1 as f32, fz + o.2 as f32));
                        let ao = if is_water && dir != 3 {
                            [1.0; 4]
                        } else {
                            face.ao.map(|[s1, s2, c]| {
                                let at = |o: (i32, i32, i32)| (gx + o.0, gy + o.1, gz + o.2);
                                VoxelMeshBuilder::calc_corner_ao(&get_voxel, at(s1), at(s2), at(c))
                            })
                        };
                        let emissive = block.light() > 0 && !block.is_liquid();
                        let glow = face.ao.map(|offsets| {
                            let at = |o: (i32, i32, i32)| (gx + o.0, gy + o.1, gz + o.2);
                            if emissive { block_light::EMISSIVE } else { block_light::intensity(corner_light(at(d), offsets.map(at))) }
                        });
                        let mut tex = face_texture(block, dir, face.corners.map(|o| [o.0 * 16, o.1 * 16, o.2 * 16]));
                        if registry.get(block).is_some_and(|sheet| sheet.connected) {
                            let mask = VoxelMeshBuilder::connected_mask(dir, |o: (i32, i32, i32)| {
                                self.get(gx + o.0, gy + o.1, gz + o.2).kind() == block.kind()
                            });
                            let layer = textures.connected_layer(registry.face_texture(block, dir), mask);
                            tex = tex.map(|t| (t & !0xFFFF) | layer as u32);
                        }
                        VoxelMeshBuilder::add_quad(&mut vertices, &mut indices, c0, c1, c2, c3, color, ao, glow, tex);
                    }
                }
            }
        }

        PlanetMesh { vertices, indices }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diorama_meshes_at_north_pole_with_lighting() {
        let mut dio = VoxelDiorama::new(8, 6, 8);
        dio.fill_box(0, 0, 0, 7, 1, 7, BlockId::STONE);
        dio.fill_box(0, 2, 0, 7, 2, 7, BlockId::GRASS);
        dio.set_ground_tint(3, 3, [0.18, 0.34, 0.16, 1.0]);
        if let Some(lantern) = blocks().find("lanterne") {
            dio.set(4, 3, 4, lantern);
        } else {
            dio.add_light(4, 3, 4, 15);
        }
        if let Some(slab) = blocks().find("cobbleStoneSlab") {
            dio.set(3, 3, 4, slab);
        }

        let base_radius = 160.0_f32;
        let block_size = herocraft_world::BlockGeometry::new(base_radius as f64).block_height as f32;
        let mesh = dio.mesh_at_north_pole(base_radius, 2, block_size);
        assert!(!mesh.vertices.is_empty());
        assert!(!mesh.indices.is_empty());
        assert!(mesh.indices.len().is_multiple_of(3));

        let sea = base_radius + SEA_LEVEL_BLOCKS as f32 * block_size;
        let max_offset = 10.0 * block_size;
        for v in &mesh.vertices {
            assert!(v.position[0].abs() <= max_offset);
            assert!((v.position[1] - sea).abs() <= max_offset);
            assert!(v.position[2].abs() <= max_offset);
        }
        assert!(mesh.vertices.iter().any(|v| v.light > 0.1), "lumière propagée sur les blocs voisins");
    }
}
