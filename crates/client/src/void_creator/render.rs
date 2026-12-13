//! Pipeline WGPU dédié au Créateur du Néant (ciel étoilé animé, maillages opaques à facettes,
//! silhouettes éthérées face-avant uniquement par pré-passe de profondeur, et texels `Nearest`).

use std::collections::HashMap;
use std::ops::Range;
use std::path::Path;

use bytemuck::{Pod, Zeroable};
use herocraft_render::post::SceneTarget;
use herocraft_render::skinned_model::Texture;
use wgpu::util::DeviceExt;

use crate::void_creator::geometry::{ATLAS_SIZE, VoidMesh, VoidVertex, build_void_atlas};

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub(crate) struct VoidUniforms {
    pub view_proj: [[f32; 4]; 4],
    pub inv_view_proj: [[f32; 4]; 4],
    pub camera_pos: [f32; 4],
    pub ambient_params: [f32; 4],
    pub fx_params: [f32; 4],
    pub light_pos: [[f32; 4]; 8],
    pub light_color: [[f32; 4]; 8],
}

impl Default for VoidUniforms {
    fn default() -> Self {
        Self {
            view_proj: glam::Mat4::IDENTITY.to_cols_array_2d(),
            inv_view_proj: glam::Mat4::IDENTITY.to_cols_array_2d(),
            camera_pos: [0.0; 4],
            ambient_params: [0.22, 0.18, 0.38, 0.0],
            fx_params: [0.0; 4],
            light_pos: [[0.0; 4]; 8],
            light_color: [[0.0; 4]; 8],
        }
    }
}

struct GpuMesh {
    vb: wgpu::Buffer,
    ib: wgpu::Buffer,
    vb_cap: usize,
    ib_cap: usize,
}

impl GpuMesh {
    fn new(device: &wgpu::Device, label: &str, init_verts: usize, init_indices: usize) -> Self {
        let vb_cap = init_verts.max(256);
        let ib_cap = init_indices.max(512);
        let vb = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(&format!("{label} VB")),
            size: (vb_cap * std::mem::size_of::<VoidVertex>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let ib = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(&format!("{label} IB")),
            size: (ib_cap * std::mem::size_of::<u32>()) as u64,
            usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self { vb, ib, vb_cap, ib_cap }
    }

    fn upload_batches<'a>(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        label: &str,
        batches: &[(&str, &'a VoidMesh)],
    ) -> Vec<(String, Range<u32>)> {
        let total_v: usize = batches.iter().map(|(_, m)| m.vertices.len()).sum();
        let total_i: usize = batches.iter().map(|(_, m)| m.indices.len()).sum();
        if total_v == 0 || total_i == 0 {
            return Vec::new();
        }
        if total_v > self.vb_cap {
            self.vb_cap = (total_v * 3 / 2).max(256);
            self.vb = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(&format!("{label} VB")),
                size: (self.vb_cap * std::mem::size_of::<VoidVertex>()) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
        }
        if total_i > self.ib_cap {
            self.ib_cap = (total_i * 3 / 2).max(512);
            self.ib = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(&format!("{label} IB")),
                size: (self.ib_cap * std::mem::size_of::<u32>()) as u64,
                usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
        }

        let mut verts = Vec::with_capacity(total_v);
        let mut indices = Vec::with_capacity(total_i);
        let mut draws = Vec::with_capacity(batches.len());

        for (key, mesh) in batches {
            if mesh.indices.is_empty() {
                continue;
            }
            let v_base = verts.len() as u32;
            let i_start = indices.len() as u32;
            verts.extend_from_slice(&mesh.vertices);
            indices.extend(mesh.indices.iter().map(|i| v_base + *i));
            draws.push(((*key).to_string(), i_start..indices.len() as u32));
        }

        queue.write_buffer(&self.vb, 0, bytemuck::cast_slice(&verts));
        queue.write_buffer(&self.ib, 0, bytemuck::cast_slice(&indices));
        draws
    }
}

pub(crate) const REFL_SIZE: u32 = 512;

pub(crate) struct VoidCreatorRenderer {
    pipeline_layout: wgpu::PipelineLayout,
    texture_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    linear_sampler: wgpu::Sampler,
    sky_pipeline: wgpu::RenderPipeline,
    opaque_pipeline: wgpu::RenderPipeline,
    ethereal_pipeline: wgpu::RenderPipeline,
    ethereal_depth_pipeline: wgpu::RenderPipeline,
    ethereal_front_pipeline: wgpu::RenderPipeline,
    fx_pipeline: wgpu::RenderPipeline,
    mirror_water_pipeline: wgpu::RenderPipeline,
    portal_pipeline: wgpu::RenderPipeline,
    refl_sky_pipeline: wgpu::RenderPipeline,
    refl_opaque_pipeline: wgpu::RenderPipeline,
    uniform_buffer: wgpu::Buffer,
    uniform_bind_group: wgpu::BindGroup,
    refl_uniform_buffer: wgpu::Buffer,
    refl_uniform_bind_group: wgpu::BindGroup,
    refl_color_tex: wgpu::Texture,
    refl_color_view: wgpu::TextureView,
    refl_depth_view: wgpu::TextureView,
    refl_active: bool,
    textures: HashMap<String, wgpu::BindGroup>,
    static_mesh: GpuMesh,
    static_draws: Vec<(String, Range<u32>)>,
    draw_arena_statues: bool,
    dyn_mesh: GpuMesh,
    dyn_opaque_draws: Vec<(String, Range<u32>)>,
    dyn_ethereal_draws: Vec<(String, Range<u32>)>,
    dyn_front_draws: Vec<(String, Range<u32>)>,
    dyn_fx_draws: Vec<(String, Range<u32>)>,
    dyn_water_draws: Vec<(String, Range<u32>)>,
    dyn_portal_draws: Vec<(String, Range<u32>)>,
    refl_hero_mesh: GpuMesh,
    refl_hero_draws: Vec<(String, Range<u32>)>,
}

fn create_refl_targets(device: &wgpu::Device, format: wgpu::TextureFormat) -> (wgpu::Texture, wgpu::TextureView, wgpu::TextureView) {
    let size = wgpu::Extent3d { width: REFL_SIZE, height: REFL_SIZE, depth_or_array_layers: 1 };
    let color = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("Fountain Reflection Color"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    let color_view = color.create_view(&wgpu::TextureViewDescriptor::default());
    let depth = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("Fountain Reflection Depth"),
        size,
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Depth32Float,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
        view_formats: &[],
    });
    let depth_view = depth.create_view(&wgpu::TextureViewDescriptor::default());
    (color, color_view, depth_view)
}

impl VoidCreatorRenderer {
    pub(crate) fn new(device: &wgpu::Device, queue: &wgpu::Queue, target: SceneTarget) -> Self {
        let uniform_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Void Creator Uniform Layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                count: None,
            }],
        });

        let texture_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Void Creator Texture Layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Void Creator Pipeline Layout"),
            bind_group_layouts: &[Some(&uniform_layout), Some(&texture_layout)],
            immediate_size: 0,
        });

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("Void Nearest Sampler"),
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Nearest,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });
        let linear_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("Void Linear Sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });

        let uniform_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Void Creator Uniforms"),
            contents: bytemuck::cast_slice(&[VoidUniforms::default()]),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let uniform_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Void Uniform Bind Group"),
            layout: &uniform_layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: uniform_buffer.as_entire_binding() }],
        });

        let refl_uniform_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Void Reflection Uniforms"),
            contents: bytemuck::cast_slice(&[VoidUniforms::default()]),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let refl_uniform_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Void Reflection Uniform Bind Group"),
            layout: &uniform_layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: refl_uniform_buffer.as_entire_binding() }],
        });

        let (refl_color_tex, refl_color_view, refl_depth_view) = create_refl_targets(device, target.format);
        let pipelines = create_pipelines(device, &pipeline_layout, target);

        let mut renderer = Self {
            pipeline_layout,
            texture_layout,
            sampler,
            linear_sampler,
            sky_pipeline: pipelines.sky,
            opaque_pipeline: pipelines.opaque,
            ethereal_pipeline: pipelines.ethereal,
            ethereal_depth_pipeline: pipelines.ethereal_depth,
            ethereal_front_pipeline: pipelines.ethereal_front,
            fx_pipeline: pipelines.fx,
            mirror_water_pipeline: pipelines.mirror_water,
            portal_pipeline: pipelines.portal,
            refl_sky_pipeline: pipelines.refl_sky,
            refl_opaque_pipeline: pipelines.refl_opaque,
            uniform_buffer,
            uniform_bind_group,
            refl_uniform_buffer,
            refl_uniform_bind_group,
            refl_color_tex,
            refl_color_view,
            refl_depth_view,
            refl_active: false,
            textures: HashMap::new(),
            static_mesh: GpuMesh::new(device, "Void Statues", 8192, 16384),
            static_draws: Vec::new(),
            draw_arena_statues: false,
            dyn_mesh: GpuMesh::new(device, "Void Dynamic", 4096, 8192),
            dyn_opaque_draws: Vec::new(),
            dyn_ethereal_draws: Vec::new(),
            dyn_front_draws: Vec::new(),
            dyn_fx_draws: Vec::new(),
            dyn_water_draws: Vec::new(),
            dyn_portal_draws: Vec::new(),
            refl_hero_mesh: GpuMesh::new(device, "Void Reflection Hero", 1024, 2048),
            refl_hero_draws: Vec::new(),
        };

        renderer.set_external_texture(device, "fountain_refl", &renderer.refl_color_view.clone());
        renderer.upload_texture(device, queue, "void_atlas", ATLAS_SIZE, ATLAS_SIZE, &build_void_atlas());
        renderer.upload_texture(device, queue, "white", 1, 1, &[255, 255, 255, 255]);
        let stone_path = herocraft_common::paths::asset_dir("assets/blocks/textures")
            .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/blocks/textures"))
            .join("PierreDuNeant.png");
        if let Ok(tex) = Texture::load(&stone_path) {
            renderer.upload_texture(device, queue, "pierre_du_neant", tex.width, tex.height, &tex.rgba);
        }
        let fx_dir = herocraft_common::skills::asset_dir("assets/effects/textures")
            .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/effects/textures"));
        for (key, file) in [
            ("fx:flame", "flame.png"),
            ("fx:smoke", "smoke.png"),
            ("fx:spark", "spark.png"),
            ("fx:leaf", "leaf.png"),
            ("fx:feather", "feather.png"),
            ("fx:wisp", "wisp.png"),
            ("fx:shard", "shard.png"),
            ("fx:blood", "bloodSplat.png"),
        ] {
            if let Ok(tex) = Texture::load(&fx_dir.join(file)) {
                renderer.upload_texture_linear(device, queue, key, tex.width, tex.height, &tex.rgba);
            }
        }
        renderer
    }

    pub(crate) fn set_target(&mut self, device: &wgpu::Device, target: SceneTarget) {
        if self.refl_color_tex.format() != target.format {
            (self.refl_color_tex, self.refl_color_view, self.refl_depth_view) = create_refl_targets(device, target.format);
            let view = self.refl_color_view.clone();
            self.set_external_texture(device, "fountain_refl", &view);
        }
        let p = create_pipelines(device, &self.pipeline_layout, target);
        self.sky_pipeline = p.sky;
        self.opaque_pipeline = p.opaque;
        self.ethereal_pipeline = p.ethereal;
        self.ethereal_depth_pipeline = p.ethereal_depth;
        self.ethereal_front_pipeline = p.ethereal_front;
        self.fx_pipeline = p.fx;
        self.mirror_water_pipeline = p.mirror_water;
        self.portal_pipeline = p.portal;
        self.refl_sky_pipeline = p.refl_sky;
        self.refl_opaque_pipeline = p.refl_opaque;
    }

    pub(crate) fn set_external_texture(&mut self, device: &wgpu::Device, key: &str, view: &wgpu::TextureView) {
        let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(key),
            layout: &self.texture_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.linear_sampler) },
            ],
        });
        self.textures.insert(key.to_string(), bg);
    }

    pub(crate) fn upload_texture(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, key: &str, width: u32, height: u32, rgba: &[u8]) {
        self.upload_texture_filtered(device, queue, key, width, height, rgba, false);
    }

    pub(crate) fn upload_texture_linear(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        key: &str,
        width: u32,
        height: u32,
        rgba: &[u8],
    ) {
        self.upload_texture_filtered(device, queue, key, width, height, rgba, true);
    }

    fn upload_texture_filtered(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        key: &str,
        width: u32,
        height: u32,
        rgba: &[u8],
        linear: bool,
    ) {
        let texture = device.create_texture_with_data(
            queue,
            &wgpu::TextureDescriptor {
                label: Some(key),
                size: wgpu::Extent3d { width: width.max(1), height: height.max(1), depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8UnormSrgb,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            },
            wgpu::util::TextureDataOrder::LayerMajor,
            rgba,
        );
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let smp = if linear { &self.linear_sampler } else { &self.sampler };
        let bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some(key),
            layout: &self.texture_layout,
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(smp) },
            ],
        });
        self.textures.insert(key.to_string(), bg);
    }

    pub(crate) fn has_static_statues(&self) -> bool {
        !self.static_draws.is_empty()
    }

    pub(crate) fn set_static_statues(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, batches: &[(&str, &VoidMesh)]) {
        self.static_draws = self.static_mesh.upload_batches(device, queue, "Void Statues", batches);
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn update_dynamic(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        uniforms: &VoidUniforms,
        refl_uniforms: Option<&VoidUniforms>,
        draw_arena_statues: bool,
        opaque: &[(&str, &VoidMesh)],
        ethereal_flat: &[(&str, &VoidMesh)],
        ethereal_front: &[(&str, &VoidMesh)],
        fx_sprites: &[(&str, &VoidMesh)],
        water_mirror: &[(&str, &VoidMesh)],
        portal: &[(&str, &VoidMesh)],
        refl_hero: &[(&str, &VoidMesh)],
    ) {
        self.draw_arena_statues = draw_arena_statues;
        queue.write_buffer(&self.uniform_buffer, 0, bytemuck::cast_slice(&[*uniforms]));
        self.refl_active = refl_uniforms.is_some();
        if let Some(ru) = refl_uniforms {
            queue.write_buffer(&self.refl_uniform_buffer, 0, bytemuck::cast_slice(&[*ru]));
            self.refl_hero_draws = self.refl_hero_mesh.upload_batches(device, queue, "Void Reflection Hero", refl_hero);
        } else {
            self.refl_hero_draws.clear();
        }
        let total = opaque.len() + ethereal_flat.len() + ethereal_front.len() + fx_sprites.len() + water_mirror.len() + portal.len();
        let mut combined = Vec::with_capacity(total);
        combined.extend_from_slice(opaque);
        combined.extend_from_slice(ethereal_flat);
        combined.extend_from_slice(ethereal_front);
        combined.extend_from_slice(fx_sprites);
        combined.extend_from_slice(water_mirror);
        combined.extend_from_slice(portal);
        let all_draws = self.dyn_mesh.upload_batches(device, queue, "Void Dyn", &combined);
        let cnt = |b: &[(&str, &VoidMesh)]| b.iter().filter(|(_, m)| !m.indices.is_empty()).count();
        let (c1, c2, c3, c4, c5) = (cnt(opaque), cnt(ethereal_flat), cnt(ethereal_front), cnt(fx_sprites), cnt(water_mirror));
        let mut off = 0;
        self.dyn_opaque_draws = all_draws[off..off + c1].to_vec();
        off += c1;
        self.dyn_ethereal_draws = all_draws[off..off + c2].to_vec();
        off += c2;
        self.dyn_front_draws = all_draws[off..off + c3].to_vec();
        off += c3;
        self.dyn_fx_draws = all_draws[off..off + c4].to_vec();
        off += c4;
        self.dyn_water_draws = all_draws[off..off + c5].to_vec();
        off += c5;
        self.dyn_portal_draws = all_draws[off..].to_vec();
    }

    /// Pré-passe hors-écran du miroir planaire de la Fontaine (vrai reflet en couleurs du héros et du décor).
    pub(crate) fn encode_prepasses(&self, encoder: &mut wgpu::CommandEncoder) {
        if !self.refl_active {
            return;
        }
        let fallback = self.textures.get("void_atlas").or_else(|| self.textures.get("white"));
        let Some(default_bg) = fallback else { return };

        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("Fountain Planar Reflection Pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                depth_slice: None,
                view: &self.refl_color_view,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color { r: 0.01, g: 0.015, b: 0.04, a: 1.0 }),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &self.refl_depth_view,
                depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Discard }),
                stencil_ops: None,
            }),
            occlusion_query_set: None,
            timestamp_writes: None,
            multiview_mask: None,
        });

        pass.set_pipeline(&self.refl_sky_pipeline);
        pass.set_bind_group(0, &self.refl_uniform_bind_group, &[]);
        pass.set_bind_group(1, default_bg, &[]);
        pass.draw(0..3, 0..1);

        pass.set_pipeline(&self.refl_opaque_pipeline);
        pass.set_bind_group(0, &self.refl_uniform_bind_group, &[]);
        if !self.dyn_opaque_draws.is_empty() {
            pass.set_vertex_buffer(0, self.dyn_mesh.vb.slice(..));
            pass.set_index_buffer(self.dyn_mesh.ib.slice(..), wgpu::IndexFormat::Uint32);
            for (key, range) in &self.dyn_opaque_draws {
                let bg = self.textures.get(key).unwrap_or(default_bg);
                pass.set_bind_group(1, bg, &[]);
                pass.draw_indexed(range.clone(), 0, 0..1);
            }
        }
        if !self.refl_hero_draws.is_empty() {
            pass.set_vertex_buffer(0, self.refl_hero_mesh.vb.slice(..));
            pass.set_index_buffer(self.refl_hero_mesh.ib.slice(..), wgpu::IndexFormat::Uint32);
            for (key, range) in &self.refl_hero_draws {
                let bg = self.textures.get(key).unwrap_or(default_bg);
                pass.set_bind_group(1, bg, &[]);
                pass.draw_indexed(range.clone(), 0, 0..1);
            }
        }
    }

    pub(crate) fn draw<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>) {
        let fallback = self.textures.get("void_atlas").or_else(|| self.textures.get("white"));
        let Some(default_bg) = fallback else { return };

        // 1. Ciel animé du Néant
        pass.set_pipeline(&self.sky_pipeline);
        pass.set_bind_group(0, &self.uniform_bind_group, &[]);
        pass.set_bind_group(1, default_bg, &[]);
        pass.draw(0..3, 0..1);

        // 2. Géométrie opaque (dalles, fontaine, miroir, statues si arène visible)
        pass.set_pipeline(&self.opaque_pipeline);
        pass.set_bind_group(0, &self.uniform_bind_group, &[]);

        if self.draw_arena_statues && !self.static_draws.is_empty() {
            pass.set_vertex_buffer(0, self.static_mesh.vb.slice(..));
            pass.set_index_buffer(self.static_mesh.ib.slice(..), wgpu::IndexFormat::Uint32);
            for (key, range) in &self.static_draws {
                let bg = self.textures.get(key).unwrap_or(default_bg);
                pass.set_bind_group(1, bg, &[]);
                pass.draw_indexed(range.clone(), 0, 0..1);
            }
        }

        if !self.dyn_opaque_draws.is_empty() {
            pass.set_vertex_buffer(0, self.dyn_mesh.vb.slice(..));
            pass.set_index_buffer(self.dyn_mesh.ib.slice(..), wgpu::IndexFormat::Uint32);
            for (key, range) in &self.dyn_opaque_draws {
                let bg = self.textures.get(key).unwrap_or(default_bg);
                pass.set_bind_group(1, bg, &[]);
                pass.draw_indexed(range.clone(), 0, 0..1);
            }
        }

        // 2 bis. Portail de la Brèche (vrai rendu planétaire en direct + réfraction optique)
        if !self.dyn_portal_draws.is_empty() {
            pass.set_pipeline(&self.portal_pipeline);
            pass.set_bind_group(0, &self.uniform_bind_group, &[]);
            pass.set_vertex_buffer(0, self.dyn_mesh.vb.slice(..));
            pass.set_index_buffer(self.dyn_mesh.ib.slice(..), wgpu::IndexFormat::Uint32);
            for (key, range) in &self.dyn_portal_draws {
                let bg = self.textures.get(key).unwrap_or(default_bg);
                pass.set_bind_group(1, bg, &[]);
                pass.draw_indexed(range.clone(), 0, 0..1);
            }
        }

        // 2 ter. Surface d'eau miroir de la Fontaine
        if !self.dyn_water_draws.is_empty() {
            pass.set_pipeline(&self.mirror_water_pipeline);
            pass.set_bind_group(0, &self.uniform_bind_group, &[]);
            pass.set_vertex_buffer(0, self.dyn_mesh.vb.slice(..));
            pass.set_index_buffer(self.dyn_mesh.ib.slice(..), wgpu::IndexFormat::Uint32);
            for (key, range) in &self.dyn_water_draws {
                let bg = self.textures.get(key).unwrap_or(default_bg);
                pass.set_bind_group(1, bg, &[]);
                pass.draw_indexed(range.clone(), 0, 0..1);
            }
        }

        // 3. Silhouette éthérée 3D (pré-passe profondeur + rendu Equal : seule la face devant la caméra)
        if !self.dyn_front_draws.is_empty() {
            pass.set_vertex_buffer(0, self.dyn_mesh.vb.slice(..));
            pass.set_index_buffer(self.dyn_mesh.ib.slice(..), wgpu::IndexFormat::Uint32);

            pass.set_pipeline(&self.ethereal_depth_pipeline);
            pass.set_bind_group(0, &self.uniform_bind_group, &[]);
            for (key, range) in &self.dyn_front_draws {
                let bg = self.textures.get(key).unwrap_or(default_bg);
                pass.set_bind_group(1, bg, &[]);
                pass.draw_indexed(range.clone(), 0, 0..1);
            }

            pass.set_pipeline(&self.ethereal_front_pipeline);
            pass.set_bind_group(0, &self.uniform_bind_group, &[]);
            for (key, range) in &self.dyn_front_draws {
                let bg = self.textures.get(key).unwrap_or(default_bg);
                pass.set_bind_group(1, bg, &[]);
                pass.draw_indexed(range.clone(), 0, 0..1);
            }
        }

        // 4. Nappes planes translucides (rubans lumineux, étincelles)
        if !self.dyn_ethereal_draws.is_empty() {
            pass.set_pipeline(&self.ethereal_pipeline);
            pass.set_bind_group(0, &self.uniform_bind_group, &[]);
            pass.set_vertex_buffer(0, self.dyn_mesh.vb.slice(..));
            pass.set_index_buffer(self.dyn_mesh.ib.slice(..), wgpu::IndexFormat::Uint32);
            for (key, range) in &self.dyn_ethereal_draws {
                let bg = self.textures.get(key).unwrap_or(default_bg);
                pass.set_bind_group(1, bg, &[]);
                pass.draw_indexed(range.clone(), 0, 0..1);
            }
        }

        // 5. Effets personnalisés des 15 statues (vent de contour, explosions, flammes & fumées)
        if !self.dyn_fx_draws.is_empty() {
            pass.set_pipeline(&self.fx_pipeline);
            pass.set_bind_group(0, &self.uniform_bind_group, &[]);
            pass.set_vertex_buffer(0, self.dyn_mesh.vb.slice(..));
            pass.set_index_buffer(self.dyn_mesh.ib.slice(..), wgpu::IndexFormat::Uint32);
            for (key, range) in &self.dyn_fx_draws {
                let bg = self.textures.get(key).unwrap_or(default_bg);
                pass.set_bind_group(1, bg, &[]);
                pass.draw_indexed(range.clone(), 0, 0..1);
            }
        }
    }
}

struct VoidPipelines {
    sky: wgpu::RenderPipeline,
    opaque: wgpu::RenderPipeline,
    ethereal: wgpu::RenderPipeline,
    ethereal_depth: wgpu::RenderPipeline,
    ethereal_front: wgpu::RenderPipeline,
    fx: wgpu::RenderPipeline,
    mirror_water: wgpu::RenderPipeline,
    portal: wgpu::RenderPipeline,
    refl_sky: wgpu::RenderPipeline,
    refl_opaque: wgpu::RenderPipeline,
}

fn create_pipelines(device: &wgpu::Device, layout: &wgpu::PipelineLayout, target: SceneTarget) -> VoidPipelines {
    let shader = crate::shaders::create_shader_module(device, "Void Creator Shader", include_str!("void_scene.wgsl"), "void_scene.wgsl");

    let make_sky = |label, sample_count| {
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(label),
            layout: Some(layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_void_sky"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_void_sky"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: target.format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState { count: sample_count, mask: !0, alpha_to_coverage_enabled: false },
            multiview_mask: None,
            cache: crate::shaders::pipeline_cache(),
        })
    };

    let make_mesh = |label, frag_entry, blend: Option<wgpu::BlendState>, write_mask, depth_write, depth_compare, sample_count| {
        device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some(label),
            layout: Some(layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_void_mesh"),
                buffers: &[Some(VoidVertex::layout())],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some(frag_entry),
                targets: &[Some(wgpu::ColorTargetState { format: target.format, blend, write_mask })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState { topology: wgpu::PrimitiveTopology::TriangleList, cull_mode: None, ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(depth_write),
                depth_compare: Some(depth_compare),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState { count: sample_count, mask: !0, alpha_to_coverage_enabled: false },
            multiview_mask: None,
            cache: crate::shaders::pipeline_cache(),
        })
    };

    let sc = target.sample_count;
    VoidPipelines {
        sky: make_sky("Void Sky Pipeline", sc),
        opaque: make_mesh(
            "Void Opaque Pipeline",
            "fs_void_mesh",
            Some(wgpu::BlendState::REPLACE),
            wgpu::ColorWrites::ALL,
            true,
            wgpu::CompareFunction::LessEqual,
            sc,
        ),
        ethereal: make_mesh(
            "Void Ethereal Flat Pipeline",
            "fs_void_ethereal",
            Some(wgpu::BlendState::ALPHA_BLENDING),
            wgpu::ColorWrites::ALL,
            false,
            wgpu::CompareFunction::LessEqual,
            sc,
        ),
        ethereal_depth: make_mesh(
            "Void Ethereal Depth Pipeline",
            "fs_void_depth",
            None,
            wgpu::ColorWrites::empty(),
            true,
            wgpu::CompareFunction::LessEqual,
            sc,
        ),
        ethereal_front: make_mesh(
            "Void Ethereal Front Pipeline",
            "fs_void_ethereal",
            Some(wgpu::BlendState::ALPHA_BLENDING),
            wgpu::ColorWrites::ALL,
            false,
            wgpu::CompareFunction::Equal,
            sc,
        ),
        fx: make_mesh(
            "Void Statue FX Pipeline",
            "fs_void_fx",
            Some(wgpu::BlendState::ALPHA_BLENDING),
            wgpu::ColorWrites::ALL,
            false,
            wgpu::CompareFunction::LessEqual,
            sc,
        ),
        mirror_water: make_mesh(
            "Void Mirror Water Pipeline",
            "fs_void_mirror_water",
            Some(wgpu::BlendState::ALPHA_BLENDING),
            wgpu::ColorWrites::ALL,
            false,
            wgpu::CompareFunction::LessEqual,
            sc,
        ),
        portal: make_mesh(
            "Void Portal Pipeline",
            "fs_void_portal",
            Some(wgpu::BlendState::ALPHA_BLENDING),
            wgpu::ColorWrites::ALL,
            true,
            wgpu::CompareFunction::LessEqual,
            sc,
        ),
        refl_sky: make_sky("Void Reflection Sky Pipeline", 1),
        refl_opaque: make_mesh(
            "Void Reflection Opaque Pipeline",
            "fs_void_mesh",
            Some(wgpu::BlendState::REPLACE),
            wgpu::ColorWrites::ALL,
            true,
            wgpu::CompareFunction::LessEqual,
            1,
        ),
    }
}
