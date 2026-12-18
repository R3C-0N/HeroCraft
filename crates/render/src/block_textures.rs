//! Envoi des textures des blocs (`herocraft_meshing::block_textures`) vers la carte graphique.

use herocraft_meshing::block_textures::{BlockTextureSet, Layer, MIP_LEVELS, TEXTURE_SIZE};

/// Textures des blocs sur la carte graphique
pub struct BlockTextureBinding {
    pub layout: wgpu::BindGroupLayout,
    pub bind_group: wgpu::BindGroup,
}

/// Envoie les couches de `set` au GPU : le groupe de liaison 2 du shader du terrain.
pub fn upload(set: &BlockTextureSet, device: &wgpu::Device, queue: &wgpu::Queue) -> BlockTextureBinding {
    // Au moins une couche : le shader lit le tableau même quand aucun bloc n'a de texture
    let fallback = [Layer::flat()];
    let raw_layers = set.layers();
    let layers: &[Layer] = if raw_layers.is_empty() { &fallback } else { raw_layers };
    let size = wgpu::Extent3d { width: TEXTURE_SIZE, height: TEXTURE_SIZE, depth_or_array_layers: layers.len() as u32 };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("Block Textures"),
        size,
        mip_level_count: MIP_LEVELS,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    for (index, layer) in layers.iter().enumerate() {
        for (level, pixels) in layer.mips.iter().enumerate() {
            let side = TEXTURE_SIZE >> level;
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &texture,
                    mip_level: level as u32,
                    origin: wgpu::Origin3d { x: 0, y: 0, z: index as u32 },
                    aspect: wgpu::TextureAspect::All,
                },
                pixels,
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4 * side), rows_per_image: Some(side) },
                wgpu::Extent3d { width: side, height: side, depth_or_array_layers: 1 },
            );
        }
    }
    let view =
        texture.create_view(&wgpu::TextureViewDescriptor { dimension: Some(wgpu::TextureViewDimension::D2Array), ..Default::default() });
    // Texels nets de près, fondus de loin (sans scintillement). Répétée : le dessus d'une rangée
    // de blocs semblables du relief lointain est un seul quad qui répète la texture.
    let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("Block Texture Sampler"),
        address_mode_u: wgpu::AddressMode::Repeat,
        address_mode_v: wgpu::AddressMode::Repeat,
        mag_filter: wgpu::FilterMode::Nearest,
        min_filter: wgpu::FilterMode::Linear,
        mipmap_filter: wgpu::MipmapFilterMode::Linear,
        ..Default::default()
    });
    // Genre de végétation de chaque couche, pour les saisons (2 bits par couche), puis les plantes
    let classes = set.foliage_words();
    let foliage = wgpu::util::DeviceExt::create_buffer_init(
        device,
        &wgpu::util::BufferInitDescriptor {
            label: Some("Block Foliage Classes"),
            contents: bytemuck::cast_slice(&classes),
            usage: wgpu::BufferUsages::UNIFORM,
        },
    );
    let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("Block Texture Bind Group Layout"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2Array,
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
            wgpu::BindGroupLayoutEntry {
                binding: 2,
                // Le shader de sommets y lit les plantes et les feuillages qui plient au vent
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                count: None,
            },
        ],
    });
    let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("Block Texture Bind Group"),
        layout: &layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&view) },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&sampler) },
            wgpu::BindGroupEntry { binding: 2, resource: foliage.as_entire_binding() },
        ],
    });
    BlockTextureBinding { layout, bind_group }
}
