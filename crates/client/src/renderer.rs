use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use winit::window::Window;

use crate::BlockTextureBinding;
use crate::atmosphere::Atmosphere;
use crate::block_cracks::BlockCracks;
use crate::block_outline::BlockOutline;
use crate::camera::{CameraViewMode, OrbitCamera};
use crate::creature_render::CreatureRenderer;
use crate::gpu_timer::{self, GpuTimer};
use crate::lod::{LodMeshId, PlanetLodManager};
use crate::planet_mesh::{GpuMeshData, PlanetVertex};
use crate::post::{PostProcess, SceneTarget};
use crate::shadow::Shadows;
use crate::ui::{AtmosphereSettings, CloudSettings, LightingSettings, PostSettings, ShadowSettings, UiState};

#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct CameraUniform {
    pub view_proj: [[f32; 4]; 4],
    /// Inverse de la vue l'œil à l'origine (`build_view_rotation_projection_matrix`) : un point
    /// de l'écran donne une direction, ou une position relative à `camera_pos`
    pub inv_view_proj: [[f32; 4]; 4],
    pub camera_pos: [f32; 3],
    pub planet_radius: f32,
    pub light_dir: [f32; 3],
    pub time: f32,
    pub lighting_params: [f32; 4],
    pub lighting_params2: [f32; 4],
    pub cloud_params: [f32; 4],
    /// Aplatissement de la planète vue du sol (common.wgsl, `flatten_point`) : x = surcroît de
    /// rayon du globe apparent, (k - 1) × rayon de la mer, y = k (0 et 1 : vraie courbure),
    /// z et w = distances au sol depuis la caméra où il commence et devient complet.
    pub flatten: [f32; 4],
    /// Direction de la Lune (xyz) et sa phase éclairée (w), calculées une fois par image plutôt
    /// qu'à chaque pixel (`compute_moon_data`)
    pub moon: [f32; 4],
    /// x, y : inverse de la taille de l'image ; z : amplitude du tramage avant l'écriture dans
    /// la cible HDR (`SceneTarget::dither_amplitude`) ; w : part de vue orbitale du relief
    /// (`orbit_factor`)
    pub screen: [f32; 4],
    /// x = échelle des dimensions mesurées en blocs (`herocraft_world::block_scale`), y = taille
    /// d'un bloc en unités du monde
    pub scales: [f32; 4],
    /// Météo au joueur (`WeatherVisual::weather_uniform`) : x = ciel voilé, y = sol mouillé,
    /// z = neige tombée sur le dessus des blocs, w = éclair
    pub weather: [f32; 4],
    /// Saisons (`weather::season_uniform`) : rougeur d'automne et dépouillement d'hiver des
    /// feuillus, au nord (x, y) puis au sud (z, w)
    pub season: [f32; 4],
    /// Temps figé de la vision : x = part de l'effet, y = secondes depuis l'arrêt
    pub frozen: [f32; 4],
    /// Temps figé : position du héros, d'où partent les veines du Néant
    pub frozen_center: [f32; 4],
    /// Lumière des sorts : 4 fois la position et la portée, puis la couleur (`Effects::lights`)
    pub spell_lights: [[f32; 4]; 8],
    /// Météo, suite (`WeatherVisual::weather_ext_uniform`) : x = brouillard, y = sable,
    /// z = blizzard, w = orage qui approche
    pub weather_ext: [f32; 4],
    /// x = arc-en-ciel, y = vent (feuillages), z = temps réel en secondes (modulo une heure), w = pluie qui tombe (ronds dans les flaques)
    pub weather_misc: [f32; 4],
    /// Ciel de nuit (`WeatherVisual::night_sky`) : rotation des étoiles, moment de l'année,
    /// pluie d'étoiles filantes, numéro de la nuit
    pub night_sky: [f32; 4],
    /// x = activité des aurores, y = éblouissement par les lumières alentour
    pub night_extra: [f32; 4],
}

/// Part de vue orbitale (0 au sol, 1 en orbite haute), la même pour tout l'écran : l'eau y lisse
/// ses facettes vers la sphère. Au sol (vues première et troisième personne, `ground_factor` à 1),
/// toujours 0.
fn orbit_factor(eye_distance: f32, planet_radius: f32, ground_factor: f32) -> f32 {
    let scale = planet_radius / 25.0;
    let altitude = eye_distance - planet_radius;
    ((altitude - 3.0 * scale) / (12.0 * scale)).clamp(0.0, 1.0).min(1.0 - ground_factor)
}

pub(crate) use herocraft_render::flattening::planet_flattening;

/// Distance au sol (en blocs) sur laquelle l'aplatissement passe de rien à complet
const FLATTEN_BLEND_BLOCKS: f32 = 16.0;

/// Recul de la caméra en troisième personne (en blocs) pris en compte dans la zone laissée
/// intacte autour d'elle : au-delà, la zone grandirait avec le recul et l'aplatissement, alors
/// déjà fort à son bord, s'y ferait d'un coup (relief étiré en traînées)
const FLATTEN_ARM_BLOCKS: f32 = 4.0;

/// Maillage du relief sur le GPU : positions seules (lues aussi par les passes d'ombre), puis
/// attributs tassés (`GpuMeshData`)
struct GpuMesh {
    /// Place dans les tampons partagés du relief (`terrain_pool`)
    slot: crate::terrain_pool::PoolSlot,
    last_used_sync: u64,
    /// Centre de la boîte englobante, pour trier les draws du plus proche au plus lointain
    center: glam::Vec3,
    /// Demi-diagonale de la boîte englobante (tri des maillages par cascade d'ombre)
    radius: f32,
    /// Distance au centre de la planète du sommet le plus haut (horizon, `terrain_cull`)
    max_radius: f32,
}

/// Centre et demi-diagonale de la boîte englobante, et distance au centre du sommet le plus haut
fn mesh_bounds(vertices: &[PlanetVertex]) -> (glam::Vec3, f32, f32) {
    let (min, max, max_r2) =
        vertices.iter().fold((glam::Vec3::splat(f32::MAX), glam::Vec3::splat(f32::MIN), 0.0_f32), |(lo, hi, r2), v| {
            let p = glam::Vec3::from(v.position);
            (lo.min(p), hi.max(p), r2.max(p.length_squared()))
        });
    ((min + max) * 0.5, (max - min).length() * 0.5, max_r2.sqrt())
}

/// Octets envoyés au GPU au plus par synchronisation (un gros ensemble est étalé sur plusieurs frames)
const LOD_UPLOAD_BUDGET: usize = 6 * 1024 * 1024;

/// Empreinte de l'ensemble des maillages affichés, sans dépendre de leur ordre (la liste est
/// triée par distance à chaque image) : elle change quand un maillage apparaît ou disparaît, et
/// les cartes d'ombre lointaines sont alors redessinées
fn draw_set_fingerprint(ids: &[LodMeshId]) -> u64 {
    use std::hash::{Hash, Hasher};
    ids.iter().fold(ids.len() as u64, |sum, id| {
        let mut hasher = std::hash::DefaultHasher::new();
        id.hash(&mut hasher);
        sum.wrapping_add(hasher.finish())
    })
}

/// Nombre de synchronisations après lequel un maillage non affiché est libéré du GPU
const LOD_GPU_MESH_TTL: u64 = 120;

pub(crate) struct State {
    /// Temps figé par la vision (`time_frozen`) : le ciel s'arrête et l'image se teinte de violet
    pub time_frozen: bool,
    /// Part de l'effet du temps figé, qui suit `time_frozen` en fondu
    pub frozen: f32,
    /// Secondes depuis que le temps s'est figé (l'ondulation du Néant)
    frozen_clock: f32,
    /// Nuit au joueur (0 de jour, 1 en pleine nuit) : étalonnage de nuit du post-traitement
    night: f32,
    #[allow(dead_code)]
    pub window: Arc<Window>,
    pub surface: wgpu::Surface<'static>,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub config: wgpu::SurfaceConfiguration,
    pub size: winit::dpi::PhysicalSize<u32>,
    /// Lumière des sorts en cours, recopiée dans l'uniforme de la caméra
    pub(crate) spell_lights: [[f32; 4]; 8],
    /// Effets d'écran des compétences (éclat, bords teintés, lignes de vitesse)
    pub(crate) screen_fx: herocraft_render::post::ScreenFx,
    /// Captures d'écran à prendre à la prochaine image (`capture`)
    pub(crate) capture_requests: Vec<crate::capture::CaptureRequest>,
    /// La surface se copie : les captures sont possibles
    capture_supported: bool,

    // Pipeline Ciel & Atmosphère 3D
    pub sky_pipeline: wgpu::RenderPipeline,

    // Pipeline Nuages 3D physiques réels (traversables et visibles à leur altitude)
    pub cloud_pipeline: wgpu::RenderPipeline,
    pub cloud_vertex_buffer: wgpu::Buffer,
    pub cloud_index_buffer: wgpu::Buffer,
    pub num_cloud_indices: u32,
    /// Temps qu'il fait sous chaque nuage (visibilité, noirceur), un couple par sommet
    cloud_weather_buffer: wgpu::Buffer,
    cloud_weather: crate::weather::CloudWeather,
    /// Pluie et neige autour du joueur
    precipitation: crate::precipitation::Precipitation,
    /// Effets des compétences
    effects: crate::effects::EffectRenderer,
    fires: crate::fire_render::FireRenderer,
    /// Cartes de papier découpé des cinématiques
    cards: crate::paper_cards::CardRenderer,
    /// Créateur du Néant (espace plat sur mesure avant la 1re vision)
    void_creator: crate::void_creator::VoidCreatorRenderer,
    void_mode: bool,
    portal_active: bool,
    portal_color: wgpu::Texture,
    portal_color_view: wgpu::TextureView,
    portal_msaa_view: Option<wgpu::TextureView>,
    portal_depth_view: wgpu::TextureView,

    // Pipeline Planète & Voxels 3D
    pub render_pipeline: wgpu::RenderPipeline,
    pub camera_buffer: wgpu::Buffer,
    pub camera_bind_group: wgpu::BindGroup,
    pub depth_texture: wgpu::Texture,
    pub depth_view: wgpu::TextureView,
    /// Échantillonnage et format HDR de la passe 3D
    scene_target: SceneTarget,
    /// Échantillonnage avec MSAA (4 si l'adaptateur le permet, sinon 1)
    max_sample_count: u32,
    /// Puce graphique intégrée : réglages allégés par défaut
    integrated_gpu: bool,
    /// Gardés pour recréer les pipelines de la passe 3D quand le MSAA change
    render_pipeline_layout: wgpu::PipelineLayout,
    terrain_pipeline_layout: wgpu::PipelineLayout,
    /// Cible HDR de la passe 3D, bloom et composition vers la swapchain
    post: PostProcess,
    bloom_enabled: bool,
    /// Ombres portées du relief et des nuages, calculées depuis le soleil avant la passe 3D
    shadows: Shadows,
    /// Atmosphère physique (tables précalculées) et rayons crépusculaires
    atmosphere: Atmosphere,
    sun_dir: glam::Vec3,
    ground_factor: f32,
    clouds_visible: bool,
    /// Un couple de buffers par maillage de feuille LOD, envoyé une seule fois au GPU
    lod_gpu_meshes: HashMap<LodMeshId, GpuMesh>,
    /// Tampons partagés où vivent tous les maillages du relief
    terrain_pool: crate::terrain_pool::TerrainPool,
    /// Maillages à dessiner cette frame, dans l'ordre des feuilles
    lod_draw_list: Vec<LodMeshId>,
    /// Empreinte de cet ensemble (`draw_set_fingerprint`), lue par les ombres lointaines
    terrain_fingerprint: u64,
    /// Morceaux de `lod_draw_list` visibles depuis la caméra, du plus proche au plus lointain
    lod_visible_list: Vec<LodMeshId>,
    /// Champ de vision et horizon de la dernière caméra (`update_camera`)
    terrain_cull: Option<crate::terrain_cull::TerrainCull>,
    camera_eye: glam::Vec3,
    lod_sync_count: u64,
    lod_uploads_pending: bool,
    /// Contour du bloc visé
    block_outline: BlockOutline,
    /// Fissures du bloc en train de casser
    block_cracks: BlockCracks,
    /// Silhouettes des autres joueurs en ligne
    player_outlines: BlockOutline,
    /// Créatures : maillage refait à chaque image, textures des espèces
    creatures: CreatureRenderer,
    /// Blocs tombés au sol : petits cubes dessinés avec le relief, refaits à chaque frame
    dropped_items: GrowableMesh,
    /// Diorama 3D préconstruit des menus (pôle Nord, maillé une fois et réutilisé)
    menu_diorama: GrowableMesh,
    menu_diorama_bounds: Option<(glam::Vec3, f32)>,
    menu_diorama_mode: bool,
    menu_diorama_uploaded: bool,
    /// Textures des blocs, lues par le shader du terrain (groupe 2)
    block_textures: BlockTextureBinding,

    // Rendu Interface Utilisateur egui
    pub egui_renderer: egui_wgpu::Renderer,

    // Paramètres Vidéo & Menu
    pub vsync_mode: wgpu::PresentMode,
    pub novsync_mode: wgpu::PresentMode,
    pub simulated_time: f32,
    pub last_uniform_time: std::time::Instant,

    // Mesure du temps GPU par passe (feature `profiling` uniquement)
    gpu_timer: Option<GpuTimer>,
    /// Durées CPU des étapes du dernier `render` (à-coups et banc d'essai)
    pub render_timings: RenderTimings,
    view_mode: CameraViewMode,
    /// Levé par le pilote quand le périphérique GPU est perdu (`set_device_lost_callback`)
    device_lost: Arc<AtomicBool>,
    /// Images d'affilée refusées par la surface : au-delà de `MAX_FAILED_ACQUIRES`, le
    /// périphérique est tenu pour perdu même si le pilote ne l'a pas signalé
    failed_acquires: u32,
}

/// Une seconde d'images refusées d'affilée (à 60 FPS) : la surface ne reviendra pas
const MAX_FAILED_ACQUIRES: u32 = 60;

#[cfg(test)]
use herocraft_world::sky::SUN_PERIOD;
pub(crate) use herocraft_world::sky::{compute_sun_dir, local_hour, time_for_local_hour};

/// Calcule la direction unitaire et la phase de la Lune en temps réel (une fois par image, pour
/// tous les shaders : `CameraUniform::moon`)
/// - Période orbitale : 21 minutes (1260 secondes)
/// - Inclinaison orbitale lunaire : ~28.5° (0.497 rad)
/// - Cycle synodique complet (retour à la même phase) : 21 jours de jeu (420 minutes)
pub(crate) fn compute_moon_data(time: f32, sun_dir: glam::Vec3) -> (glam::Vec3, f32) {
    let l_sun = sun_dir.normalize();
    let moon_tilt: f32 = 0.497;
    let u_moon = glam::Vec3::new(moon_tilt.cos(), moon_tilt.sin(), 0.0);
    let v_moon = glam::Vec3::new(0.0, 0.0, 1.0);
    let moon_period = 1260.0_f32; // 21 minutes
    let moon_angle = (time / moon_period) * std::f32::consts::TAU + 3.69;
    let moon_dir = (u_moon * moon_angle.cos() + v_moon * moon_angle.sin()).normalize();
    let sun_moon_dot = moon_dir.dot(l_sun);
    let moon_phase = ((-sun_moon_dot + 1.0) * 0.5).clamp(0.0, 1.0);
    (moon_dir, moon_phase)
}

/// Pipelines de la passe 3D qui dépendent de sa cible (MSAA ou non, format HDR) : ciel, relief
/// et nuages. Recréés quand le MSAA est coupé ou rétabli (`State::set_msaa`).
struct ScenePipelines {
    sky: wgpu::RenderPipeline,
    terrain: wgpu::RenderPipeline,
    cloud: wgpu::RenderPipeline,
}

impl ScenePipelines {
    fn new(
        device: &wgpu::Device,
        render_layout: &wgpu::PipelineLayout,
        terrain_layout: &wgpu::PipelineLayout,
        target: SceneTarget,
    ) -> Self {
        let shader = crate::shaders::create_shader_module(device, "Planet Shader", include_str!("shader.wgsl"), "shader.wgsl");
        // Pipeline Ciel & Atmosphère 3D (Étoiles, Soleil, Halo spatial, Ciel bleu)
        let sky_shader = crate::shaders::create_shader_module(device, "Sky Shader", include_str!("sky_shader.wgsl"), "sky_shader.wgsl");

        let sky_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Sky Render Pipeline"),
            layout: Some(render_layout),
            vertex: wgpu::VertexState {
                module: &sky_shader,
                entry_point: Some("vs_sky"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &sky_shader,
                entry_point: Some("fs_sky"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: target.format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                polygon_mode: wgpu::PolygonMode::Fill,
                unclipped_depth: false,
                conservative: false,
            },
            // Dessiné après le terrain, seulement sur les pixels restés à la profondeur du fond :
            // la marche dans l'atmosphère n'est pas calculée sous le relief
            depth_stencil: Some(wgpu::DepthStencilState {
                format: wgpu::TextureFormat::Depth32Float,
                depth_write_enabled: Some(false),
                depth_compare: Some(wgpu::CompareFunction::LessEqual),
                stencil: wgpu::StencilState::default(),
                bias: wgpu::DepthBiasState::default(),
            }),
            multisample: wgpu::MultisampleState { count: target.sample_count, mask: !0, alpha_to_coverage_enabled: false },
            multiview_mask: None,
            cache: crate::shaders::pipeline_cache(),
        });

        let render_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Planet Render Pipeline"),
            layout: Some(terrain_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[Some(crate::terrain_pool::position_layout()), Some(crate::terrain_pool::attribute_layout())],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: target.format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                polygon_mode: wgpu::PolygonMode::Fill,
                unclipped_depth: false,
                conservative: false,
            },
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
        });

        // -------------------------------------------------------------
        // Pipeline Nuages 3D physiques réels (traversables et visibles à leur altitude)
        // -------------------------------------------------------------
        let cloud_shader = crate::shaders::create_shader_module(device, "Cloud Shader", crate::shaders::CLOUD_SHADER, "cloud_shader.wgsl");

        let cloud_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Cloud Render Pipeline"),
            layout: Some(render_layout),
            vertex: wgpu::VertexState {
                module: &cloud_shader,
                entry_point: Some("vs_cloud"),
                buffers: &[Some(crate::cloud_mesh::CloudVertex::desc()), Some(crate::cloud_mesh::CLOUD_WEATHER_LAYOUT)],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &cloud_shader,
                entry_point: Some("fs_cloud"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: target.format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None, // Visible des deux côtés pour pouvoir entrer et traverser les nuages
                polygon_mode: wgpu::PolygonMode::Fill,
                unclipped_depth: false,
                conservative: false,
            },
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
        });

        Self { sky: sky_pipeline, terrain: render_pipeline, cloud: cloud_pipeline }
    }
}

/// Image de la fenêtre qu'on n'a pas pu obtenir pour cette frame
#[derive(Debug)]
pub(crate) enum FrameError {
    /// Surface périmée ou perdue : la reconfigurer
    Lost,
    /// Périphérique GPU perdu : plus aucune image ne s'affichera (`State::device_lost`)
    DeviceLost,
    /// Fenêtre cachée, délai dépassé... : sauter la frame
    Skipped(#[allow(dead_code, reason = "lu seulement par le Debug du journal (main.rs)")] String),
}

impl State {
    pub(crate) async fn new(window: Arc<Window>, _ui_state: &UiState) -> Self {
        herocraft_common::prof_scope!("render::State::new");
        let size = window.inner_size();
        crate::benchmark::set_meta("Résolution", format!("{} × {}", size.width, size.height));

        // 1. Instance WGPU
        // `WGPU_BACKEND` (vulkan, dx12, gl...) force une API graphique : utile quand le pilote
        // Vulkan d'une puce plante et que celui de DirectX 12 tient
        let instance = wgpu::Instance::new(
            wgpu::InstanceDescriptor { backends: wgpu::Backends::all(), ..wgpu::InstanceDescriptor::new_without_display_handle() }
                .with_env(),
        );

        // 2. Surface
        let surface = instance.create_surface(window.clone()).expect("Échec de création de la surface WGPU");

        // 3. Adaptateur GPU
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: Some(&surface),
                force_fallback_adapter: false,
                apply_limit_buckets: false,
            })
            .await
            .expect("Aucun adaptateur GPU compatible trouvé");

        let adapter_info = adapter.get_info();
        log::info!(
            "Adaptateur WGPU sélectionné : {:?} ({:?}, pilote {} {})",
            adapter_info.name,
            adapter_info.backend,
            adapter_info.driver,
            adapter_info.driver_info
        );
        herocraft_common::profiler::set_meta(
            "gpu",
            format!(
                "{} ({:?}, {:?}, pilote {} {})",
                adapter_info.name, adapter_info.backend, adapter_info.device_type, adapter_info.driver, adapter_info.driver_info
            ),
        );
        crate::benchmark::set_meta(
            "Carte graphique",
            format!(
                "{} ({:?}, {:?}, pilote {} {})",
                adapter_info.name, adapter_info.backend, adapter_info.device_type, adapter_info.driver, adapter_info.driver_info
            ),
        );

        // 4. Device et Queue
        let adapter_limits = adapter.limits();
        let mut required_limits = if adapter_limits.max_compute_workgroups_per_dimension == 0 {
            wgpu::Limits::downlevel_webgl2_defaults().using_resolution(adapter_limits.clone())
        } else {
            wgpu::Limits::default()
        };
        // Débloque la taille maximale de buffer jusqu'à la capacité matérielle réelle du GPU
        required_limits.max_buffer_size = adapter_limits.max_buffer_size;

        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                // Cible HDR allégée de la passe 3D quand la carte sait y dessiner (`SceneTarget`)
                // Cache des pipelines du pilote (Vulkan) quand il existe : `shaders::init_pipeline_cache`
                required_features: GpuTimer::wanted_features(adapter.features())
                    | (adapter.features() & (wgpu::Features::RG11B10UFLOAT_RENDERABLE | wgpu::Features::PIPELINE_CACHE)),
                required_limits,
                label: Some("HeroCraft Device"),
                memory_hints: Default::default(),
                experimental_features: wgpu::ExperimentalFeatures::disabled(),
                trace: wgpu::Trace::Off,
            })
            .await
            .expect("Échec d'obtention du device WGPU");
        // Étapes journalisées : un plantage du pilote (sans message) se situe d'après la dernière
        log::info!("Device WGPU obtenu");
        // Sans ce rappel, wgpu tait la perte du périphérique : chaque image échoue ensuite en
        // « Validation » et la fenêtre reste figée sur la dernière image
        let device_lost = Arc::new(AtomicBool::new(false));
        let lost_flag = device_lost.clone();
        device.set_device_lost_callback(move |reason, message| {
            if reason != wgpu::DeviceLostReason::Destroyed {
                log::error!("Périphérique GPU perdu ({reason:?}) : {message}");
            }
            lost_flag.store(true, Ordering::Relaxed);
        });
        crate::shaders::init_pipeline_cache(&adapter_info, &device);
        let terrain_pool = crate::terrain_pool::TerrainPool::new(&device);
        let gpu_timer = GpuTimer::new(&device, &queue);
        log::info!("Tampons du relief prêts");

        // 5. Configuration de la surface
        let surface_caps = surface.get_capabilities(&adapter);
        let surface_format = surface_caps.formats.iter().copied().find(|f| f.is_srgb()).unwrap_or(surface_caps.formats[0]);

        // Détection des modes de présentation pour V-Sync activé / désactivé
        let vsync_mode = if surface_caps.present_modes.contains(&wgpu::PresentMode::AutoVsync) {
            wgpu::PresentMode::AutoVsync
        } else {
            wgpu::PresentMode::Fifo
        };

        let novsync_mode = if surface_caps.present_modes.contains(&wgpu::PresentMode::AutoNoVsync) {
            wgpu::PresentMode::AutoNoVsync
        } else if surface_caps.present_modes.contains(&wgpu::PresentMode::Immediate) {
            wgpu::PresentMode::Immediate
        } else if surface_caps.present_modes.contains(&wgpu::PresentMode::Mailbox) {
            wgpu::PresentMode::Mailbox
        } else {
            vsync_mode
        };

        let present_mode = vsync_mode;
        log::info!("Mode de présentation WGPU initial (V-Sync) : {:?}", present_mode);
        herocraft_common::profiler::set_meta("present_mode_initial", format!("{:?}", present_mode));

        // Captures d'écran (`capture`) : l'image affichée doit pouvoir être copiée
        let capture_supported = surface_caps.usages.contains(wgpu::TextureUsages::COPY_SRC) && crate::capture::readable(surface_format);
        if !capture_supported {
            log::warn!("Captures d'écran indisponibles sur cette surface ({surface_format:?}).");
        }
        let config = wgpu::SurfaceConfiguration {
            usage: if capture_supported {
                wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC
            } else {
                wgpu::TextureUsages::RENDER_ATTACHMENT
            },
            format: surface_format,
            color_space: Default::default(),
            width: size.width.max(1),
            height: size.height.max(1),
            present_mode,
            alpha_mode: surface_caps.alpha_modes[0],
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
        };
        surface.configure(&device, &config);

        use wgpu::util::DeviceExt;

        // Uniform Camera
        let sun_dir = compute_sun_dir(0.0);
        let default_radius = (herocraft_world::REFERENCE_BASE_RADIUS * herocraft_world::DEFAULT_PLANET_SCALE) as f32;
        let initial_uniform = CameraUniform {
            view_proj: glam::Mat4::IDENTITY.to_cols_array_2d(),
            inv_view_proj: glam::Mat4::IDENTITY.to_cols_array_2d(),
            camera_pos: [0.0, 0.0, default_radius * 6.6],
            planet_radius: default_radius,
            light_dir: sun_dir.to_array(),
            time: 0.0,
            lighting_params: [0.25, 1.0, 2.10, 1.0],
            lighting_params2: [1.0, 1.0, 0.0, 0.0],
            cloud_params: [0.45, 1.0, 1.0, 0.0],
            flatten: [0.0, 1.0, 0.0, 0.0],
            moon: [0.0, 1.0, 0.0, 0.0],
            screen: [1.0 / config.width as f32, 1.0 / config.height as f32, 0.0, 1.0],
            scales: [
                herocraft_world::block_scale(default_radius as f64) as f32,
                herocraft_world::block_size(default_radius as f64) as f32,
                0.0,
                0.0,
            ],
            weather: [0.0; 4],
            season: [0.0; 4],
            frozen: [0.0; 4],
            frozen_center: [0.0; 4],
            spell_lights: [[0.0; 4]; 8],
            weather_ext: [0.0; 4],
            weather_misc: [0.0; 4],
            night_sky: [0.0; 4],
            night_extra: [0.0; 4],
        };

        let camera_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Camera Buffer"),
            contents: bytemuck::cast_slice(&[initial_uniform]),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });

        let camera_bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer { ty: wgpu::BufferBindingType::Uniform, has_dynamic_offset: false, min_binding_size: None },
                count: None,
            }],
            label: Some("camera_bind_group_layout"),
        });

        let camera_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            layout: &camera_bind_group_layout,
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: camera_buffer.as_entire_binding() }],
            label: Some("camera_bind_group"),
        });

        // Détection du support matériel MSAA 4x sur le format HDR de la passe 3D. Coupé au
        // lancement sur une puce intégrée (réglable ensuite, `VideoSettings::msaa`).
        let integrated_gpu = adapter_info.device_type == wgpu::DeviceType::IntegratedGpu;
        let max_sample_count = PostProcess::sample_count(&adapter);
        let sample_count = if integrated_gpu { 1 } else { max_sample_count };
        log::info!("Anti-Aliasing MSAA 4x : {} (sample_count = {}, puce intégrée : {})", sample_count == 4, sample_count, integrated_gpu);
        herocraft_common::profiler::set_meta("msaa_sample_count", sample_count.to_string());
        let scene_target = SceneTarget::new(device.features(), sample_count);
        log::info!("Cible HDR de la passe 3D : {}", scene_target.describe());
        crate::benchmark::set_meta("Cible HDR", scene_target.describe());
        crate::benchmark::set_meta(
            "Réglages de référence",
            if integrated_gpu {
                "puce intégrée : ombres et rayons allégés, MSAA coupé".into()
            } else {
                format!("ombres et rayons fins, MSAA {}", if max_sample_count > 1 { "4×" } else { "non pris en charge" })
            },
        );

        let (depth_texture, depth_view) = Self::create_depth_texture(&device, &config, sample_count);
        let post = PostProcess::new(&device, &config, scene_target);

        // Groupe 0 du ciel, du terrain et des nuages : caméra et tables de l'atmosphère.
        // Le terrain lit en plus les cartes d'ombre (groupe 1).
        let shadows = Shadows::new(&device, &camera_bind_group_layout);
        let atmosphere =
            Atmosphere::new(&device, &camera_buffer, &shadows.receiver_layout, &depth_view, scene_target, (config.width, config.height));
        let render_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Render Pipeline Layout"),
            bind_group_layouts: &[Some(&atmosphere.scene_layout)],
            immediate_size: 0,
        });
        let creatures = CreatureRenderer::new(&device, &queue, &atmosphere.scene_layout, &shadows.receiver_layout, scene_target);
        // Le terrain lit aussi les textures des blocs (groupe 2)
        let block_textures = herocraft_render::block_textures::upload(crate::block_textures::block_textures(), &device, &queue);
        let terrain_pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Terrain Pipeline Layout"),
            bind_group_layouts: &[Some(&atmosphere.scene_layout), Some(&shadows.receiver_layout), Some(&block_textures.layout)],
            immediate_size: 0,
        });

        let scene_pipelines = ScenePipelines::new(&device, &render_pipeline_layout, &terrain_pipeline_layout, scene_target);

        let cloud_mesh = crate::cloud_mesh::CloudMeshGenerator::generate_cloud_mesh(default_radius, 2026);
        let cloud_vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Cloud Vertex Buffer"),
            contents: bytemuck::cast_slice(&cloud_mesh.vertices),
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        });
        let cloud_index_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Cloud Index Buffer"),
            contents: bytemuck::cast_slice(&cloud_mesh.indices),
            usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
        });
        let num_cloud_indices = cloud_mesh.indices.len() as u32;
        let cloud_weather = crate::weather::CloudWeather::new(cloud_mesh.centers, cloud_mesh.ranks);
        let cloud_weather_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Cloud Weather Buffer"),
            contents: bytemuck::cast_slice(&cloud_weather.vertex_values()),
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        });
        let precipitation = crate::precipitation::Precipitation::new(&device, &atmosphere.scene_layout, scene_target, integrated_gpu);
        let effects = crate::effects::EffectRenderer::new(&device, &queue, &atmosphere.scene_layout, scene_target);
        let fires = crate::fire_render::FireRenderer::new(&device, &atmosphere.scene_layout, scene_target);
        let cards = crate::paper_cards::CardRenderer::new(&device, &queue, scene_target, crate::paper_cards::CardImages::empty());
        let mut void_creator = crate::void_creator::VoidCreatorRenderer::new(&device, &queue, scene_target);
        let (portal_color, portal_color_view, portal_msaa_view, portal_depth_view) = Self::create_portal_targets(&device, scene_target);
        void_creator.set_external_texture(&device, "rift_portal", &portal_color_view);

        // -------------------------------------------------------------
        // Rendu Interface Utilisateur egui
        // -------------------------------------------------------------
        let block_outline = BlockOutline::new(&device, &render_pipeline_layout, scene_target);
        let block_cracks = BlockCracks::new(&device, &render_pipeline_layout, scene_target);
        let dropped_items = GrowableMesh::new(&device, "Dropped Items");
        let menu_diorama = GrowableMesh::new(&device, "Menu Diorama");
        let player_outlines = BlockOutline::players(&device, &render_pipeline_layout, scene_target, crate::network::MAX_REMOTE_PLAYERS);

        let egui_renderer = egui_wgpu::Renderer::new(&device, config.format, egui_wgpu::RendererOptions::default());

        Self {
            window,
            surface,
            device,
            queue,
            config,
            size,
            capture_requests: Vec::new(),
            screen_fx: Default::default(),
            spell_lights: [[0.0; 4]; 8],
            capture_supported,
            sky_pipeline: scene_pipelines.sky,
            cloud_pipeline: scene_pipelines.cloud,
            cloud_vertex_buffer,
            cloud_index_buffer,
            num_cloud_indices,
            cloud_weather_buffer,
            cloud_weather,
            precipitation,
            effects,
            fires,
            cards,
            void_creator,
            void_mode: false,
            portal_active: false,
            portal_color,
            portal_color_view,
            portal_msaa_view,
            portal_depth_view,
            render_pipeline: scene_pipelines.terrain,
            render_pipeline_layout,
            terrain_pipeline_layout,
            camera_buffer,
            camera_bind_group,
            depth_texture,
            depth_view,
            scene_target,
            max_sample_count,
            integrated_gpu,
            post,
            bloom_enabled: true,
            shadows,
            atmosphere,
            sun_dir,
            ground_factor: 0.0,
            clouds_visible: false,
            lod_gpu_meshes: HashMap::new(),
            terrain_pool,
            lod_draw_list: Vec::new(),
            terrain_fingerprint: 0,
            lod_visible_list: Vec::new(),
            terrain_cull: None,
            camera_eye: glam::Vec3::ZERO,
            lod_sync_count: 0,
            lod_uploads_pending: false,
            block_outline,
            block_cracks,
            player_outlines,
            creatures,
            dropped_items,
            menu_diorama,
            menu_diorama_bounds: None,
            menu_diorama_mode: false,
            menu_diorama_uploaded: false,
            block_textures,
            egui_renderer,
            vsync_mode,
            novsync_mode,
            simulated_time: 0.0,
            time_frozen: false,
            frozen: 0.0,
            frozen_clock: 0.0,
            night: 0.0,
            last_uniform_time: std::time::Instant::now(),
            gpu_timer,
            render_timings: RenderTimings::default(),
            view_mode: CameraViewMode::SatelliteOrbit,
            device_lost,
            failed_acquires: 0,
        }
    }

    /// Périphérique GPU perdu (pilote planté, carte réinitialisée…) : plus rien ne s'affichera,
    /// il faut relancer le jeu
    pub(crate) fn device_lost(&self) -> bool {
        self.device_lost.load(Ordering::Relaxed)
    }

    fn create_portal_targets(
        device: &wgpu::Device,
        target: SceneTarget,
    ) -> (wgpu::Texture, wgpu::TextureView, Option<wgpu::TextureView>, wgpu::TextureView) {
        const PORTAL_SIZE: u32 = 768;
        let size = wgpu::Extent3d { width: PORTAL_SIZE, height: PORTAL_SIZE, depth_or_array_layers: 1 };
        let color = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Portal Planet Color"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: target.format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let color_view = color.create_view(&wgpu::TextureViewDescriptor::default());
        let msaa_view = (target.sample_count > 1).then(|| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some("Portal Planet MSAA"),
                    size,
                    mip_level_count: 1,
                    sample_count: target.sample_count,
                    dimension: wgpu::TextureDimension::D2,
                    format: target.format,
                    usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                    view_formats: &[],
                })
                .create_view(&wgpu::TextureViewDescriptor::default())
        });
        let depth_view = device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some("Portal Planet Depth"),
                size,
                mip_level_count: 1,
                sample_count: target.sample_count,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Depth32Float,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
            })
            .create_view(&wgpu::TextureViewDescriptor::default());
        (color, color_view, msaa_view, depth_view)
    }

    fn create_depth_texture(
        device: &wgpu::Device,
        config: &wgpu::SurfaceConfiguration,
        sample_count: u32,
    ) -> (wgpu::Texture, wgpu::TextureView) {
        let size = wgpu::Extent3d { width: config.width.max(1), height: config.height.max(1), depth_or_array_layers: 1 };
        let desc = wgpu::TextureDescriptor {
            label: Some("Depth Texture"),
            size,
            mip_level_count: 1,
            sample_count,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        };
        let texture = device.create_texture(&desc);
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        (texture, view)
    }

    pub(crate) fn resize(&mut self, new_size: winit::dpi::PhysicalSize<u32>) {
        herocraft_common::prof_scope!("render::resize");
        if new_size.width > 0 && new_size.height > 0 {
            self.size = new_size;
            crate::benchmark::set_meta("Résolution", format!("{} × {}", new_size.width, new_size.height));
            self.config.width = new_size.width;
            self.config.height = new_size.height;
            self.surface.configure(&self.device, &self.config);

            let (depth_texture, depth_view) = Self::create_depth_texture(&self.device, &self.config, self.scene_target.sample_count);
            self.depth_texture = depth_texture;
            self.depth_view = depth_view;

            self.post.resize(&self.device, &self.config);
            self.atmosphere.resize(&self.device, &self.depth_view, (self.config.width, self.config.height));
        }
    }

    /// Carte graphique intégrée au processeur (Intel UHD, Iris…)
    pub(crate) fn integrated_gpu(&self) -> bool {
        self.integrated_gpu
    }

    /// Coupe ou rétablit le MSAA 4x : la profondeur, la cible HDR (dont le format suit, voir
    /// `SceneTarget::new`) et tous les pipelines de la passe 3D sont recréés (rien à faire si
    /// l'échantillonnage ne change pas)
    pub(crate) fn set_msaa(&mut self, enabled: bool) {
        let sample_count = if enabled { self.max_sample_count } else { 1 };
        if sample_count == self.scene_target.sample_count {
            return;
        }
        herocraft_common::prof_scope!("render::set_msaa");
        let target = SceneTarget::new(self.device.features(), sample_count);
        self.scene_target = target;
        let device = &self.device;
        (self.depth_texture, self.depth_view) = Self::create_depth_texture(device, &self.config, sample_count);
        self.post.set_target(device, &self.config, target);
        self.atmosphere.set_target(device, &self.shadows.receiver_layout, &self.depth_view, target);
        let pipelines = ScenePipelines::new(device, &self.render_pipeline_layout, &self.terrain_pipeline_layout, target);
        (self.sky_pipeline, self.render_pipeline, self.cloud_pipeline) = (pipelines.sky, pipelines.terrain, pipelines.cloud);
        self.creatures.set_target(device, target);
        self.block_outline.set_target(device, &self.render_pipeline_layout, target);
        self.player_outlines.set_target(device, &self.render_pipeline_layout, target);
        self.block_cracks.set_target(device, &self.render_pipeline_layout, target);
        self.precipitation.set_target(device, target);
        self.effects.set_target(device, target);
        self.fires.set_target(device, target);
        self.cards.set_target(device, target);
        self.void_creator.set_target(device, target);
        (self.portal_color, self.portal_color_view, self.portal_msaa_view, self.portal_depth_view) =
            Self::create_portal_targets(device, target);
        self.void_creator.set_external_texture(device, "rift_portal", &self.portal_color_view);
        log::info!("Anti-Aliasing MSAA : sample_count = {}, cible HDR : {}", sample_count, target.describe());
        herocraft_common::profiler::set_meta("msaa_sample_count", sample_count.to_string());
        crate::benchmark::set_meta("Cible HDR", target.describe());
    }

    pub(crate) fn set_vsync(&mut self, enabled: bool) {
        let target_mode = if enabled { self.vsync_mode } else { self.novsync_mode };
        if self.config.present_mode != target_mode {
            self.config.present_mode = target_mode;
            self.surface.configure(&self.device, &self.config);
            log::info!("Mode de présentation WGPU mis à jour : {:?}", target_mode);
            herocraft_common::profiler::set_meta("present_mode_final", format!("{:?}", target_mode));
            crate::benchmark::set_meta("Présentation", format!("{:?}", target_mode));
        }
    }

    pub(crate) fn update_camera(
        &mut self,
        camera: &OrbitCamera,
        lighting: &LightingSettings,
        clouds: &CloudSettings,
        flatten_strength: f32,
        weather: &crate::weather::WeatherVisual,
    ) {
        herocraft_common::prof_scope!("render::update_camera");
        let now = std::time::Instant::now();
        let dt = now.duration_since(self.last_uniform_time).as_secs_f32();
        self.last_uniform_time = now;
        self.view_mode = camera.view_mode();
        // Le temps figé de la vision vient et repart en un peu plus d'une seconde ; le ciel s'arrête
        let step = dt / 1.2;
        self.frozen = if self.time_frozen { (self.frozen + step).min(1.0) } else { (self.frozen - step).max(0.0) };
        if self.frozen > 0.0 {
            self.frozen_clock += dt;
        } else {
            self.frozen_clock = 0.0;
        }
        self.simulated_time += dt * lighting.moon_speed * self.time_scale();

        let view_proj = camera.build_view_projection_matrix();
        // En f64 : la projection a un plan proche à 0,01 et lointain à des milliers d'unités
        let inv_view_proj = camera.build_view_rotation_projection_matrix().as_dmat4().inverse().as_mat4();
        let eye = camera.eye_position();
        let sun_dir = compute_sun_dir(self.simulated_time);
        let (moon_dir, moon_phase) = compute_moon_data(self.simulated_time, sun_dir);
        self.camera_eye = eye;

        // Facteur de présence au sol (1.0 = plein sol FPS/TPS, 0.0 = orbite spatiale profonde)
        let ground_factor = if camera.view_mode() != crate::camera::CameraViewMode::SatelliteOrbit {
            1.0_f32
        } else {
            let t_orbit = ((camera.effective_distance - camera.base_radius) / (camera.base_radius * 1.8)).clamp(0.0, 1.0);
            1.0 - t_orbit
        };

        // En vue satellite (ou lors de la transition sol -> satellite), les nuages disparaissent totalement
        let cloud_vis = if self.menu_diorama_mode {
            1.0_f32
        } else if camera.view_mode() == crate::camera::CameraViewMode::SatelliteOrbit {
            0.0_f32
        } else {
            let fade_dist = (camera.base_radius * 0.2).max(1.0);
            ((camera.base_radius - camera.effective_distance) / fade_dist).clamp(0.0, 1.0)
        };
        let effective_cloud_density = clouds.density * cloud_vis;
        self.sun_dir = sun_dir;
        self.ground_factor = ground_factor;
        self.clouds_visible = effective_cloud_density > 0.01;

        let block = camera.base_radius * std::f32::consts::FRAC_PI_4 * (2.0 / herocraft_world::FACE_BLOCKS as f32);
        // Repère du sol, pour les détails fins (ronds de pluie, gouttes) : la position absolue n'a
        // pas assez de chiffres en f32 pour un dixième de bloc. Le shader part de la position
        // relative à la caméra, plus celle de la caméra sur les mêmes axes fixes, ramenée sur une
        // période de 1 024 blocs.
        let ground_origin = {
            let e = eye.as_dvec3();
            let (ta, tb) = ground_axes(e);
            let b = block as f64;
            [(e.dot(ta) / b).rem_euclid(1024.0) as f32, (e.dot(tb) / b).rem_euclid(1024.0) as f32]
        };
        let sea_radius = camera.base_radius + herocraft_world::SEA_LEVEL_BLOCKS as f32 * block;
        // Sur le diorama plat du pôle Nord (menu principal), aucun aplatissement de courbure
        let flatten = if self.menu_diorama_mode {
            [0.0_f32; 4]
        } else {
            let k = planet_flattening(eye.length(), camera.base_radius, flatten_strength);
            // Rien n'est déplacé à portée de visée, comptée depuis la tête du joueur (la caméra est
            // derrière elle en troisième personne)
            let flatten_start =
                (crate::block_interaction::REACH_BLOCKS as f32 + 2.0) * block + camera.effective_distance.min(FLATTEN_ARM_BLOCKS * block);
            [(k - 1.0) * sea_radius, k, flatten_start, flatten_start + FLATTEN_BLEND_BLOCKS * block]
        };

        let sun_up = sun_dir.dot(eye.normalize_or_zero());
        self.night = ((0.05 - sun_up) / 0.2).clamp(0.0, 1.0);
        let uniform = CameraUniform {
            view_proj: view_proj.to_cols_array_2d(),
            inv_view_proj: inv_view_proj.to_cols_array_2d(),
            camera_pos: eye.to_array(),
            planet_radius: camera.base_radius,
            light_dir: sun_dir.to_array(),
            time: self.simulated_time,
            lighting_params: [lighting.moon_intensity, lighting.sun_intensity, lighting.night_ambient, lighting.day_ambient],
            lighting_params2: [lighting.moon_speed, lighting.fog_intensity, effective_cloud_density, ground_factor],
            cloud_params: [clouds.roundness, clouds.shadow_intensity, clouds.sunset_glow, clouds.micro_noise],
            flatten,
            moon: [moon_dir.x, moon_dir.y, moon_dir.z, moon_phase],
            screen: [
                1.0 / self.config.width as f32,
                1.0 / self.config.height as f32,
                self.scene_target.dither_amplitude(),
                orbit_factor(eye.length(), camera.base_radius, ground_factor),
            ],
            scales: [herocraft_world::block_scale(camera.base_radius as f64) as f32, block, ground_origin[0], ground_origin[1]],
            weather: weather.weather_uniform(),
            season: weather.season,
            frozen: [self.frozen, self.frozen_clock, 0.0, 0.0],
            frozen_center: [camera.player_pos.x, camera.player_pos.y, camera.player_pos.z, 0.0],
            spell_lights: self.spell_lights,
            weather_ext: weather.weather_ext_uniform(),
            weather_misc: [weather.rainbow, weather.wind, weather.clock % 3600.0, weather.precipitation * (1.0 - weather.snow)],
            night_sky: weather.night_sky,
            night_extra: weather.night_extra,
        };
        self.terrain_cull = Some(crate::terrain_cull::TerrainCull::new(view_proj, eye, sea_radius, uniform.flatten, block));
        self.queue.write_buffer(&self.camera_buffer, 0, bytemuck::cast_slice(&[uniform]));
    }

    /// Cascades centrées sur le joueur, à appeler après `update_camera`
    pub(crate) fn update_shadows(&mut self, camera: &OrbitCamera, settings: &ShadowSettings) {
        let (_, _, _, forward) = camera.look_vectors();
        let fingerprint =
            if self.menu_diorama_mode { 0xD10A_A010_u64 ^ self.menu_diorama.num_indices as u64 } else { self.terrain_fingerprint };
        self.shadows.update(
            &self.device,
            &self.queue,
            settings,
            camera.player_pos,
            forward,
            self.sun_dir,
            camera.base_radius,
            self.ground_factor,
            self.clouds_visible,
            fingerprint,
        );
    }

    /// Paramètres de l'atmosphère, à appeler après `update_shadows` (les rayons suivent les ombres)
    pub(crate) fn update_atmosphere(&mut self, camera: &OrbitCamera, settings: &AtmosphereSettings, lighting: &LightingSettings) {
        self.atmosphere.update(&self.device, &self.queue, settings, lighting, camera.base_radius, self.shadows.is_active());
    }

    /// Vitesse du temps du monde : un ralenti énorme quand le temps est figé, jamais tout à fait nul
    pub(crate) fn time_scale(&self) -> f32 {
        0.01 + 0.99 * (1.0 - self.frozen).powi(3)
    }

    /// `overcast` : ciel voilé par la météo au joueur (0 à 1)
    pub(crate) fn update_post(&mut self, settings: &PostSettings, overcast: f32) {
        self.bloom_enabled = settings.bloom_enabled && settings.bloom_intensity > 0.0;
        let aspect = self.config.width as f32 / self.config.height.max(1) as f32;
        self.post.update(&self.queue, settings, overcast, [self.frozen, self.frozen_clock, aspect], self.screen_fx, self.night);
    }

    /// Synchronise les buffers GPU avec les feuilles LOD affichées : seuls les nouveaux maillages
    /// sont envoyés, ceux qui ne sont plus affichés sont libérés après `LOD_GPU_MESH_TTL` synchronisations.
    /// Les envois sont limités à `LOD_UPLOAD_BUDGET` octets par appel : tant que le nouvel ensemble
    /// n'est pas entièrement sur le GPU, l'ancien reste affiché (voir `has_pending_lod_uploads`).
    pub(crate) fn sync_lod_meshes(&mut self, lod: &PlanetLodManager) {
        use rayon::prelude::*;
        herocraft_common::prof_scope!("render::sync_lod_meshes");
        self.lod_sync_count += 1;
        let sync = self.lod_sync_count;
        let mut uploaded_bytes = 0usize;
        // Premier affichage : rien à garder à l'écran, tout est envoyé d'un coup
        let budget = if self.lod_draw_list.is_empty() { usize::MAX } else { LOD_UPLOAD_BUDGET };
        let mut new_list = Vec::new();
        let mut to_upload = Vec::new();
        let mut complete = true;

        for (id, mesh) in lod.visible_meshes() {
            if mesh.indices.is_empty() {
                continue;
            }
            if let Some(gpu_mesh) = self.lod_gpu_meshes.get_mut(&id) {
                gpu_mesh.last_used_sync = sync;
            } else if uploaded_bytes < budget {
                uploaded_bytes += GpuMeshData::upload_size(mesh);
                to_upload.push((id, mesh));
            } else {
                complete = false;
            }
            new_list.push(id);
        }

        // Sommets tassés au format du GPU sur tous les cœurs (le plus long de l'envoi), puis
        // tampons créés ici
        let packed: Vec<_> = {
            herocraft_common::prof_scope!("render::pack_lod_meshes");
            to_upload.par_iter().map(|(id, mesh)| (*id, GpuMeshData::new(mesh), mesh_bounds(&mesh.vertices))).collect()
        };
        for (id, data, (center, radius, max_radius)) in packed {
            let slot = self.terrain_pool.insert(&self.device, &self.queue, &data);
            if let Some(old) = self.lod_gpu_meshes.remove(&id) {
                self.terrain_pool.release(old.slot);
            }
            let gpu_mesh = GpuMesh { slot, last_used_sync: sync, center, radius, max_radius };
            self.lod_gpu_meshes.insert(id, gpu_mesh);
        }

        if complete {
            self.terrain_fingerprint = draw_set_fingerprint(&new_list);
            if self.terrain_pool.gpu_culling() {
                // Table du tri sur le GPU, du plus proche au plus lointain (ordre de la passe 3D)
                let eye = self.camera_eye;
                let mut table: Vec<&GpuMesh> = new_list.iter().filter_map(|id| self.lod_gpu_meshes.get(id)).collect();
                table.sort_by_cached_key(|m| m.center.distance_squared(eye).to_bits());
                self.terrain_pool.set_draw_table(
                    &self.device,
                    &self.queue,
                    table.into_iter().map(|m| (&m.slot, m.center, m.radius, m.max_radius)),
                );
            }
            self.lod_draw_list = new_list;
        } else {
            // Ensemble incomplet : l'ancien reste affiché, ses maillages sont protégés
            for id in &self.lod_draw_list {
                if let Some(m) = self.lod_gpu_meshes.get_mut(id) {
                    m.last_used_sync = sync;
                }
            }
        }
        self.lod_uploads_pending = !complete;

        let generation = lod.generation();
        let pool = &mut self.terrain_pool;
        self.lod_gpu_meshes.retain(|id, m| {
            let keep = (id.generation == generation || m.last_used_sync == sync) && sync - m.last_used_sync <= LOD_GPU_MESH_TTL;
            if !keep {
                pool.release(m.slot.clone());
            }
            keep
        });
        herocraft_common::prof_value!("render.terrain_pool_octets", self.terrain_pool.reserved_bytes());
        herocraft_common::prof_value!("render.upload_octets", uploaded_bytes);
        herocraft_common::prof_value!("render.draws_terrain", self.lod_draw_list.len());
        herocraft_common::prof_value!("render.maillages_gpu_en_memoire", self.lod_gpu_meshes.len());
    }

    /// Coins du bloc visé à cerner (ou rien), à appeler après `update_camera`
    pub(crate) fn set_block_outline(&mut self, corners: Option<[glam::Vec3; 8]>) {
        self.block_outline.update(&self.queue, corners.as_slice(), self.camera_eye);
    }

    /// Bloc en train de casser (ses coins et l'avancement de 0 à 1), à appeler après `update_camera`
    pub(crate) fn set_block_cracks(&mut self, cracks: Option<([glam::Vec3; 8], f32)>) {
        self.block_cracks.update(&self.queue, cracks, self.camera_eye);
    }

    /// Silhouettes des autres joueurs (8 coins chacune), à appeler après `update_camera`
    pub(crate) fn set_player_outlines(&mut self, boxes: &[[glam::Vec3; 8]]) {
        self.player_outlines.update(&self.queue, boxes, self.camera_eye);
    }

    /// Textures des espèces de créatures, dans l'ordre du registre
    pub(crate) fn set_creature_textures(&mut self, textures: &[Option<crate::skinned_model::Texture>]) {
        self.creatures.set_textures(&self.device, &self.queue, textures);
    }

    /// Modèles des espèces : leurs os sont appliqués sur le GPU (`creatures::Skinning::Gpu`)
    pub(crate) fn set_creature_models(&mut self, models: &crate::creatures::CreatureModels) {
        if self.gpu_skinning() {
            self.creatures.set_models(&self.device, models);
        }
    }

    /// Les os des créatures peuvent être appliqués sur le GPU (compute shaders disponibles)
    pub(crate) fn gpu_skinning(&self) -> bool {
        self.device.limits().max_compute_workgroups_per_dimension > 0 && self.device.limits().max_storage_buffers_per_shader_stage >= 6
    }

    /// Planche du héros vu à la troisième personne
    pub(crate) fn set_hero_sheet(&mut self, appearance: &herocraft_common::hero::Appearance) {
        self.creatures.set_hero_sheet(&self.device, &self.queue, appearance);
    }

    /// Début d'une image de créatures : voir `CreatureRenderer::begin_villagers`
    pub(crate) fn begin_villagers(&mut self) {
        self.creatures.begin_villagers();
    }

    /// Indice de texture de la planche d'un habitant
    pub(crate) fn villager_texture(&mut self, source: crate::creature_render::SheetSource) -> usize {
        self.creatures.villager_texture(&self.device, &self.queue, source)
    }

    /// Descripteur GPU d'une figure humanoïde (téléversée une fois dans le tampon de skinning),
    /// ou `None` si le GPU ne supporte pas le compute skinning.
    pub(crate) fn villager_gpu_mesh(
        &mut self,
        key: &str,
        figure: &crate::hero_model::Figure,
    ) -> Option<crate::hero_model::FigureGpuHandle> {
        self.creatures.register_figure(&self.device, &self.queue, key, figure)
    }

    /// Maillage des créatures de l'image (`creatures::build_frame`)
    pub(crate) fn set_creature_frame(&mut self, frame: &crate::creatures::CreatureFrame) {
        self.creatures.upload(&self.device, &self.queue, frame);
    }

    /// Cubes des blocs tombés au sol, dans le format du relief
    pub(crate) fn set_dropped_items(&mut self, mesh: &crate::planet_mesh::PlanetMesh) {
        self.dropped_items.upload(&self.device, &self.queue, mesh);
    }

    /// Diorama 3D préconstruit des menus : téléversé une fois sur le GPU puis réutilisé
    pub(crate) fn set_menu_diorama(&mut self, mesh: &crate::planet_mesh::PlanetMesh) {
        self.menu_diorama.upload(&self.device, &self.queue, mesh);
        if mesh.vertices.is_empty() {
            self.menu_diorama_bounds = None;
        } else {
            let (center, radius, _) = mesh_bounds(&mesh.vertices);
            self.menu_diorama_bounds = Some((center, radius));
        }
        self.menu_diorama_uploaded = true;
    }

    pub(crate) fn has_menu_diorama(&self) -> bool {
        self.menu_diorama_uploaded
    }

    pub(crate) fn set_menu_diorama_mode(&mut self, active: bool) {
        self.menu_diorama_mode = active;
    }

    fn menu_diorama_caster(&self) -> Option<crate::shadow::Caster<'_>> {
        let (center, radius) = self.menu_diorama_bounds?;
        (self.menu_diorama.num_indices > 0).then_some(crate::shadow::Caster {
            center,
            radius,
            positions: &self.menu_diorama.positions,
            indices: &self.menu_diorama.index_buffer,
            index_format: wgpu::IndexFormat::Uint32,
            num_indices: self.menu_diorama.num_indices,
        })
    }

    /// Des maillages LOD restent à envoyer : appeler `sync_lod_meshes` à la prochaine frame
    pub(crate) fn has_pending_lod_uploads(&self) -> bool {
        self.lod_uploads_pending
    }

    /// Direction du Soleil à la dernière image (jour ou nuit pour l'ambiance sonore)
    pub(crate) fn sun_dir(&self) -> glam::Vec3 {
        self.sun_dir
    }

    pub(crate) fn update_cloud_mesh(&mut self, base_radius: f32, seed: u64) {
        herocraft_common::prof_scope!("render::update_cloud_mesh");
        use wgpu::util::DeviceExt;
        let cloud_mesh = crate::cloud_mesh::CloudMeshGenerator::generate_cloud_mesh(base_radius, seed);
        self.cloud_vertex_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Cloud Vertex Buffer"),
            contents: bytemuck::cast_slice(&cloud_mesh.vertices),
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        });
        self.cloud_index_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Cloud Index Buffer"),
            contents: bytemuck::cast_slice(&cloud_mesh.indices),
            usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
        });
        self.num_cloud_indices = cloud_mesh.indices.len() as u32;
        self.cloud_weather = crate::weather::CloudWeather::new(cloud_mesh.centers, cloud_mesh.ranks);
        self.cloud_weather_buffer = self.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Cloud Weather Buffer"),
            contents: bytemuck::cast_slice(&self.cloud_weather.vertex_values()),
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        });
    }

    /// Relit le temps qu'il fait sous quelques nuages ; le tampon est renvoyé à chaque tour complet
    pub(crate) fn update_cloud_weather(&mut self, model: &herocraft_world::WeatherModel) {
        herocraft_common::prof_scope!("render::update_cloud_weather");
        if self.cloud_weather.advance(model, self.simulated_time as f64) {
            self.queue.write_buffer(&self.cloud_weather_buffer, 0, bytemuck::cast_slice(&self.cloud_weather.vertex_values()));
        }
    }

    /// Dessus des colonnes où s'arrête la pluie
    pub(crate) fn set_precipitation_columns(&mut self, columns: &[crate::precipitation::Column]) {
        self.precipitation.set_columns(&self.queue, columns);
    }

    /// Averse de cette image (`None` : rien ne tombe)
    pub(crate) fn update_precipitation(&mut self, frame: Option<crate::precipitation::PrecipFrame>) {
        self.precipitation.update(&self.queue, frame);
    }

    /// Les quadrilatères des effets de compétences de cette image
    pub(crate) fn update_effects(&mut self, quads: &[crate::effects::EffectQuad]) {
        self.effects.update(&self.queue, quads);
    }

    /// Les flammes des feux de cette image
    pub(crate) fn update_fires(&mut self, visual: &mut crate::fire_render::FireVisual) {
        self.fires.update(&self.queue, visual);
    }

    /// Les cartes de papier de la cinématique en cours (aucune hors des cinématiques)
    pub(crate) fn update_cards(&mut self, uniform: &crate::paper_cards::CardUniform, cards: &[crate::paper_cards::CardInstance]) {
        self.cards.update(&self.queue, uniform, cards);
    }

    /// Charge l'atlas des découpes du plan en cours (`None` : le libère) et prépare le suivant
    pub(crate) fn prepare_cards(&mut self, (current, next): (Option<crate::paper_cards::CardSet>, Option<crate::paper_cards::CardSet>)) {
        self.cards.prepare(&self.device, &self.queue, current.as_ref(), next.as_ref());
    }

    /// Les découpes chargées pour les cartes de papier
    pub(crate) fn card_layers(&self) -> &crate::paper_cards::CardLayers {
        &self.cards.layers
    }

    pub(crate) fn set_void_mode(&mut self, active: bool) {
        self.void_mode = active;
    }

    pub(crate) fn set_portal_active(&mut self, active: bool) {
        self.portal_active = active;
    }

    pub(crate) fn clear_time_freeze(&mut self) {
        self.time_frozen = false;
        self.frozen = 0.0;
        self.frozen_clock = 0.0;
    }

    pub(crate) fn sync_void_creator(&mut self, creator: &mut crate::void_creator::VoidCreator) {
        let aspect = (self.size.width.max(1) as f32) / (self.size.height.max(1) as f32);
        creator.sync_renderer(&self.device, &self.queue, &mut self.void_creator, aspect);
    }

    pub(crate) fn render(
        &mut self,
        paint_jobs: &[egui::ClippedPrimitive],
        screen_descriptor: &egui_wgpu::ScreenDescriptor,
        textures_delta: &egui::TexturesDelta,
    ) -> Result<(), FrameError> {
        herocraft_common::prof_scope!("render::render");
        let start = std::time::Instant::now();
        self.render_timings = RenderTimings::default();
        {
            herocraft_common::prof_scope!("render::egui_textures");
            for (id, delta) in &textures_delta.set {
                for delta in delta {
                    self.egui_renderer.update_texture(&self.device, &self.queue, *id, delta);
                }
            }
        }

        // Bloque si le GPU est en retard ou en attente de V-Sync
        let acquire_start = std::time::Instant::now();
        let output = {
            herocraft_common::prof_scope!("render::acquire_frame");
            match self.surface.get_current_texture() {
                wgpu::CurrentSurfaceTexture::Success(t) | wgpu::CurrentSurfaceTexture::Suboptimal(t) => t,
                wgpu::CurrentSurfaceTexture::Outdated | wgpu::CurrentSurfaceTexture::Lost => return Err(FrameError::Lost),
                // Sans gestionnaire d'erreurs, toute autre erreur de validation aurait déjà
                // arrêté le jeu (wgpu panique) : seule la perte du périphérique arrive ici.
                // Le rappel de perte n'est appelé qu'au prochain `poll` : on le force, et on
                // tranche au bout d'une seconde d'échecs s'il ne vient pas
                wgpu::CurrentSurfaceTexture::Validation => {
                    self.failed_acquires += 1;
                    let _ = self.device.poll(wgpu::PollType::Poll);
                    if self.device_lost() || self.failed_acquires >= MAX_FAILED_ACQUIRES {
                        self.device_lost.store(true, Ordering::Relaxed);
                        return Err(FrameError::DeviceLost);
                    }
                    return Err(FrameError::Skipped("Validation".to_string()));
                }
                other => return Err(FrameError::Skipped(format!("{other:?}"))),
            }
        };
        self.failed_acquires = 0;
        self.render_timings.acquire = acquire_start.elapsed();
        let swapchain_view = output.texture.create_view(&wgpu::TextureViewDescriptor::default());

        let mut encoder = self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("Render Encoder") });

        if let Some(timer) = self.gpu_timer.as_mut() {
            timer.begin_frame(&self.device, self.view_mode);
        }
        let timer_queries = self.gpu_timer.as_ref().and_then(|t| t.query_set());
        let timer_inside_passes = self.gpu_timer.as_ref().is_some_and(|t| t.inside_passes);

        // 0. Pré-passes du Créateur du Néant (miroir Fontaine) et tables/ombres planétaires (monde normal ou fenêtre du Portail)
        if self.void_mode {
            self.void_creator.encode_prepasses(&mut encoder);
        }
        let mut main_terrain: Option<crate::terrain_pool::PreparedDraws> = None;
        if !self.void_mode || self.portal_active {
            self.atmosphere.encode_luts(&mut encoder);
            self.creatures.encode_skinning(&mut encoder);
            {
                herocraft_common::prof_scope!("render::encode_shadows");
                let mut terrain: Vec<Option<crate::terrain_pool::PreparedDraws>> =
                    (0..self.shadows.cascade_count()).map(|_| None).collect();
                if !self.menu_diorama_mode {
                    if self.terrain_pool.gpu_culling() {
                        herocraft_common::prof_scope!("render::terrain_gpu_cull");
                        let cascades = self.shadows.cascades_to_draw();
                        let mut passes: Vec<_> = cascades.iter().filter_map(|&i| self.shadows.cull_pass(i)).collect();
                        passes.push(self.terrain_cull.map_or_else(crate::terrain_pool::CullPass::everything, |c| c.gpu_pass()));
                        let mut draws = self.terrain_pool.cull(&self.device, &self.queue, &mut encoder, &mut passes);
                        main_terrain = draws.pop();
                        for (i, d) in cascades.into_iter().zip(draws) {
                            terrain[i] = Some(d);
                        }
                    } else {
                        self.terrain_pool.begin_frame(&self.device, self.lod_draw_list.len() * (self.shadows.cascade_count() + 1));
                        for i in self.shadows.cascades_to_draw() {
                            let meshes = self
                                .lod_draw_list
                                .iter()
                                .filter_map(|id| self.lod_gpu_meshes.get(id))
                                .filter(|m| self.shadows.touches(i, m.center, m.radius));
                            terrain[i] = Some(self.terrain_pool.prepare_draws(&self.queue, meshes.map(|m| &m.slot)));
                        }
                    }
                }
                let clouds = (self.num_cloud_indices > 0).then_some((
                    &self.cloud_vertex_buffer,
                    &self.cloud_weather_buffer,
                    &self.cloud_index_buffer,
                    self.num_cloud_indices,
                ));
                let timestamps = timer_queries.map(|q| (q, gpu_timer::TS_SHADOW_BEGIN, gpu_timer::TS_SHADOW_END));
                let diorama_caster = if self.menu_diorama_mode { self.menu_diorama_caster() } else { None };
                self.shadows.encode(
                    &mut encoder,
                    &self.camera_bind_group,
                    &self.terrain_pool,
                    &terrain,
                    diorama_caster,
                    if self.void_mode { None } else { self.creatures.shadow_caster() },
                    clouds,
                    timestamps,
                );
            }
        }

        // 0 bis. Rendu hors-écran de la vraie planète à travers la fenêtre du Portail
        if self.void_mode && self.portal_active {
            let (p_view, p_resolve, p_store) = match &self.portal_msaa_view {
                Some(msaa) => (msaa, Some(&self.portal_color_view), wgpu::StoreOp::Discard),
                None => (&self.portal_color_view, None, wgpu::StoreOp::Store),
            };
            let mut portal_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                multiview_mask: None,
                label: Some("Portal Planet Render Pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    depth_slice: None,
                    view: p_view,
                    resolve_target: p_resolve,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color { r: 0.04, g: 0.08, b: 0.16, a: 1.0 }), store: p_store },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.portal_depth_view,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Discard }),
                    stencil_ops: None,
                }),
                occlusion_query_set: None,
                timestamp_writes: None,
            });
            if let Some(draws) = main_terrain.take() {
                portal_pass.set_pipeline(&self.render_pipeline);
                portal_pass.set_bind_group(0, &self.atmosphere.scene_bind_group, &[]);
                portal_pass.set_bind_group(1, &self.shadows.receiver_bind_group, &[]);
                portal_pass.set_bind_group(2, &self.block_textures.bind_group, &[]);
                self.terrain_pool.draw(&mut portal_pass, &draws, true);
            } else if !self.terrain_pool.gpu_culling() {
                let (meshes, eye, cull) = (&self.lod_gpu_meshes, self.camera_eye, self.terrain_cull);
                self.lod_visible_list.clear();
                self.lod_visible_list.extend(
                    self.lod_draw_list
                        .iter()
                        .copied()
                        .filter(|id| meshes.get(id).is_some_and(|m| cull.is_none_or(|c| c.is_visible(m.center, m.radius, m.max_radius)))),
                );
                if !self.lod_visible_list.is_empty() {
                    let draws = self.terrain_pool.prepare_draws(
                        &self.queue,
                        self.lod_visible_list.iter().filter_map(|id| self.lod_gpu_meshes.get(id)).map(|m| &m.slot),
                    );
                    portal_pass.set_pipeline(&self.render_pipeline);
                    portal_pass.set_bind_group(0, &self.atmosphere.scene_bind_group, &[]);
                    portal_pass.set_bind_group(1, &self.shadows.receiver_bind_group, &[]);
                    portal_pass.set_bind_group(2, &self.block_textures.bind_group, &[]);
                    self.terrain_pool.draw(&mut portal_pass, &draws, true);
                }
                let _ = eye;
            }
            self.creatures.draw(&mut portal_pass, &self.atmosphere.scene_bind_group, &self.shadows.receiver_bind_group);
            portal_pass.set_pipeline(&self.sky_pipeline);
            portal_pass.set_bind_group(0, &self.atmosphere.scene_bind_group, &[]);
            portal_pass.draw(0..3, 0..1);
            if self.num_cloud_indices > 0 {
                portal_pass.set_pipeline(&self.cloud_pipeline);
                portal_pass.set_bind_group(0, &self.atmosphere.scene_bind_group, &[]);
                portal_pass.set_vertex_buffer(0, self.cloud_vertex_buffer.slice(..));
                portal_pass.set_vertex_buffer(1, self.cloud_weather_buffer.slice(..));
                portal_pass.set_index_buffer(self.cloud_index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                portal_pass.draw_indexed(0..self.num_cloud_indices, 0, 0..1);
            }
        }

        // 1. Passe 3D HDR (Ciel étoilé + Soleil + Halo atmosphérique + Planète & Voxels avec MSAA 4x si supporté)
        {
            herocraft_common::prof_scope!("render::encode_3d_pass");
            let (color_view, resolve_target) = self.post.scene_attachment();
            // Avec MSAA, seule la cible HDR résolue est relue par le post-traitement
            let store_op = if resolve_target.is_some() { wgpu::StoreOp::Discard } else { wgpu::StoreOp::Store };

            let mut render_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                multiview_mask: None,
                label: Some("3D World Render Pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    depth_slice: None,
                    view: color_view,
                    resolve_target,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color { r: 0.01, g: 0.015, b: 0.03, a: 1.0 }),
                        store: store_op,
                    },
                })],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.depth_view,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store }),
                    stencil_ops: None,
                }),
                occlusion_query_set: None,
                timestamp_writes: timer_queries.map(|query_set| wgpu::RenderPassTimestampWrites {
                    query_set,
                    beginning_of_pass_write_index: Some(gpu_timer::TS_3D_BEGIN),
                    end_of_pass_write_index: Some(gpu_timer::TS_3D_END),
                }),
            });

            // 1.a. Relief planétaire & Voxels, du plus proche au plus lointain : le test de
            // profondeur précoce élimine les fragments cachés avant d'exécuter le shader
            if self.void_mode {
                self.void_creator.draw(&mut render_pass);
            } else if self.menu_diorama_mode {
                if self.menu_diorama.num_indices > 0 {
                    render_pass.set_pipeline(&self.render_pipeline);
                    render_pass.set_bind_group(0, &self.atmosphere.scene_bind_group, &[]);
                    render_pass.set_bind_group(1, &self.shadows.receiver_bind_group, &[]);
                    render_pass.set_bind_group(2, &self.block_textures.bind_group, &[]);
                    render_pass.set_vertex_buffer(0, self.menu_diorama.positions.slice(..));
                    render_pass.set_vertex_buffer(1, self.menu_diorama.attributes.slice(..));
                    render_pass.set_index_buffer(self.menu_diorama.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                    render_pass.draw_indexed(0..self.menu_diorama.num_indices, 0, 0..1);
                }
                self.creatures.draw(&mut render_pass, &self.atmosphere.scene_bind_group, &self.shadows.receiver_bind_group);
                if let Some(query_set) = timer_queries.filter(|_| timer_inside_passes) {
                    render_pass.write_timestamp(query_set, gpu_timer::TS_AFTER_TERRAIN);
                }

                // 1.b. Ciel : atmosphère, Soleil, Lune et étoiles sur les pixels non couverts
                render_pass.set_pipeline(&self.sky_pipeline);
                render_pass.set_bind_group(0, &self.atmosphere.scene_bind_group, &[]);
                render_pass.draw(0..3, 0..1);
                if let Some(query_set) = timer_queries.filter(|_| timer_inside_passes) {
                    render_pass.write_timestamp(query_set, gpu_timer::TS_AFTER_SKY);
                }

                // 1.c. Nuages 3D physiques réels (visibles dès le menu, notamment dans Options > Nuages)
                if self.num_cloud_indices > 0 {
                    render_pass.set_pipeline(&self.cloud_pipeline);
                    render_pass.set_bind_group(0, &self.atmosphere.scene_bind_group, &[]);
                    render_pass.set_vertex_buffer(0, self.cloud_vertex_buffer.slice(..));
                    render_pass.set_vertex_buffer(1, self.cloud_weather_buffer.slice(..));
                    render_pass.set_index_buffer(self.cloud_index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                    render_pass.draw_indexed(0..self.num_cloud_indices, 0, 0..1);
                }

                // 1.c ter. Flammes des feux de camp, opaques (les mêmes que les feux du jeu)
                self.fires.draw(&mut render_pass, &self.atmosphere.scene_bind_group);

                // 1.d bis. Flammes, braises, fumée, lucioles et Pierre du Néant avant le bloom
                self.effects.draw(&mut render_pass, &self.atmosphere.scene_bind_group);
            } else {
                // Les morceaux hors du champ de vision ou sous l'horizon ne sont pas dessinés
                if let Some(draws) = main_terrain.take() {
                    render_pass.set_pipeline(&self.render_pipeline);
                    render_pass.set_bind_group(0, &self.atmosphere.scene_bind_group, &[]);
                    render_pass.set_bind_group(1, &self.shadows.receiver_bind_group, &[]);
                    render_pass.set_bind_group(2, &self.block_textures.bind_group, &[]);
                    self.terrain_pool.draw(&mut render_pass, &draws, true);
                }
                let (meshes, eye, cull) = (&self.lod_gpu_meshes, self.camera_eye, self.terrain_cull);
                self.lod_visible_list.clear();
                if !self.terrain_pool.gpu_culling() {
                    self.lod_visible_list.extend(
                        self.lod_draw_list.iter().copied().filter(|id| {
                            meshes.get(id).is_some_and(|m| cull.is_none_or(|c| c.is_visible(m.center, m.radius, m.max_radius)))
                        }),
                    );
                    self.lod_visible_list
                        .sort_by_cached_key(|id| meshes.get(id).map_or(u32::MAX, |m| m.center.distance_squared(eye).to_bits()));
                    herocraft_common::prof_value!("render.draws_terrain_visibles", self.lod_visible_list.len());
                    if !self.lod_visible_list.is_empty() {
                        // Tous les morceaux visibles en un dessin indirect (ou un dessin chacun), depuis
                        // les tampons partagés attachés une seule fois
                        let draws = self.terrain_pool.prepare_draws(
                            &self.queue,
                            self.lod_visible_list.iter().filter_map(|id| self.lod_gpu_meshes.get(id)).map(|m| &m.slot),
                        );
                        render_pass.set_pipeline(&self.render_pipeline);
                        render_pass.set_bind_group(0, &self.atmosphere.scene_bind_group, &[]);
                        render_pass.set_bind_group(1, &self.shadows.receiver_bind_group, &[]);
                        render_pass.set_bind_group(2, &self.block_textures.bind_group, &[]);
                        self.terrain_pool.draw(&mut render_pass, &draws, true);
                    }
                }
                // Créatures, éclairées comme le relief
                self.creatures.draw(&mut render_pass, &self.atmosphere.scene_bind_group, &self.shadows.receiver_bind_group);
                // Blocs tombés au sol : même pipeline que le relief (éclairage, ombres reçues)
                if self.dropped_items.num_indices > 0 {
                    render_pass.set_pipeline(&self.render_pipeline);
                    render_pass.set_bind_group(0, &self.atmosphere.scene_bind_group, &[]);
                    render_pass.set_bind_group(1, &self.shadows.receiver_bind_group, &[]);
                    render_pass.set_bind_group(2, &self.block_textures.bind_group, &[]);
                    render_pass.set_vertex_buffer(0, self.dropped_items.positions.slice(..));
                    render_pass.set_vertex_buffer(1, self.dropped_items.attributes.slice(..));
                    render_pass.set_index_buffer(self.dropped_items.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                    render_pass.draw_indexed(0..self.dropped_items.num_indices, 0, 0..1);
                }
                // Fissures puis contour du bloc visé, sur la profondeur du relief
                self.block_cracks.draw(&mut render_pass, &self.atmosphere.scene_bind_group);
                self.block_outline.draw(&mut render_pass, &self.atmosphere.scene_bind_group);
                self.player_outlines.draw(&mut render_pass, &self.atmosphere.scene_bind_group);
                if let Some(query_set) = timer_queries.filter(|_| timer_inside_passes) {
                    render_pass.write_timestamp(query_set, gpu_timer::TS_AFTER_TERRAIN);
                }

                // 1.b. Ciel : atmosphère, Soleil, Lune et étoiles sur les pixels non couverts
                render_pass.set_pipeline(&self.sky_pipeline);
                render_pass.set_bind_group(0, &self.atmosphere.scene_bind_group, &[]);
                render_pass.draw(0..3, 0..1);
                if let Some(query_set) = timer_queries.filter(|_| timer_inside_passes) {
                    render_pass.write_timestamp(query_set, gpu_timer::TS_AFTER_SKY);
                }

                // 1.c. Nuages 3D physiques réels (traversables et visibles à leur altitude)
                if self.num_cloud_indices > 0 {
                    render_pass.set_pipeline(&self.cloud_pipeline);
                    render_pass.set_bind_group(0, &self.atmosphere.scene_bind_group, &[]);
                    render_pass.set_vertex_buffer(0, self.cloud_vertex_buffer.slice(..));
                    render_pass.set_vertex_buffer(1, self.cloud_weather_buffer.slice(..));
                    render_pass.set_index_buffer(self.cloud_index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                    render_pass.draw_indexed(0..self.num_cloud_indices, 0, 0..1);
                }

                // 1.c bis. Cartes de papier des cinématiques, opaques
                self.cards.draw(&mut render_pass);

                // 1.c ter. Flammes des feux, opaques, plus vives que la scène pour que le bloom les fasse luire
                self.fires.draw(&mut render_pass, &self.atmosphere.scene_bind_group);

                // 1.d. Pluie et neige, transparentes, devant le relief et les nuages
                self.precipitation.draw(&mut render_pass, &self.atmosphere.scene_bind_group);

                // 1.d bis. Effets des compétences, lueurs ajoutées avant le bloom
                self.effects.draw(&mut render_pass, &self.atmosphere.scene_bind_group);
            }
        }

        // 1.e. Rayons crépusculaires : l'air à l'ombre du relief et des nuages ne diffuse pas le soleil
        if !self.void_mode {
            herocraft_common::prof_scope!("render::encode_god_rays");
            let timestamps = timer_queries.map(|q| (q, gpu_timer::TS_GOD_RAYS_BEGIN, gpu_timer::TS_GOD_RAYS_END));
            self.atmosphere.encode_god_rays(&mut encoder, self.post.hdr_view(), &self.shadows.receiver_bind_group, timestamps);
        }

        // 2. Bloom puis composition HDR (exposition + tonemapper) vers la swapchain
        {
            herocraft_common::prof_scope!("render::encode_post");
            let timestamps = timer_queries.map(|q| (q, gpu_timer::TS_POST_BEGIN, gpu_timer::TS_POST_END));
            self.post.encode(&mut encoder, &swapchain_view, self.bloom_enabled, timestamps);
        }

        // Captures demandées, sans l'interface : l'image telle qu'elle est avant la passe egui
        let requests = std::mem::take(&mut self.capture_requests);
        let mut captures = Vec::new();
        if self.capture_supported {
            for r in requests.iter().filter(|r| !r.with_ui) {
                captures.push(crate::capture::encode(&self.device, &mut encoder, &output.texture, r.path.clone()));
            }
        } else if !requests.is_empty() {
            log::warn!("Capture impossible : la surface ne se copie pas.");
        }

        // 3. Passe 2D Interface Utilisateur egui (sample_count = 1 sur la swapchain)
        {
            herocraft_common::prof_scope!("render::egui_update_buffers");
            self.egui_renderer.update_buffers(&self.device, &self.queue, &mut encoder, paint_jobs, screen_descriptor);
        }

        {
            herocraft_common::prof_scope!("render::encode_egui_pass");
            let mut ui_pass = encoder
                .begin_render_pass(&wgpu::RenderPassDescriptor {
                    multiview_mask: None,
                    label: Some("egui Render Pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        depth_slice: None,
                        view: &swapchain_view,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Load, // Conserver le rendu 3D
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    depth_stencil_attachment: None,
                    occlusion_query_set: None,
                    timestamp_writes: timer_queries.map(|query_set| wgpu::RenderPassTimestampWrites {
                        query_set,
                        beginning_of_pass_write_index: Some(gpu_timer::TS_UI_BEGIN),
                        end_of_pass_write_index: Some(gpu_timer::TS_UI_END),
                    }),
                })
                .forget_lifetime();

            self.egui_renderer.render(&mut ui_pass, paint_jobs, screen_descriptor);
        }
        if self.capture_supported {
            for r in requests.iter().filter(|r| r.with_ui) {
                captures.push(crate::capture::encode(&self.device, &mut encoder, &output.texture, r.path.clone()));
            }
        }

        let submit_start = std::time::Instant::now();
        self.render_timings.prepare = submit_start.duration_since(start).saturating_sub(self.render_timings.acquire);
        {
            herocraft_common::prof_scope!("render::submit");
            if let Some(timer) = self.gpu_timer.as_ref() {
                timer.resolve(&mut encoder);
            }
            self.queue.submit(std::iter::once(encoder.finish()));
            if let Some(timer) = self.gpu_timer.as_mut() {
                timer.end_frame();
            }
        }
        let present_start = std::time::Instant::now();
        self.render_timings.submit = present_start.duration_since(submit_start);
        {
            herocraft_common::prof_scope!("render::present");
            self.queue.present(output);
        }
        self.render_timings.present = present_start.elapsed();
        if !captures.is_empty() {
            crate::capture::finish(&self.device, captures);
        }

        for id in &textures_delta.free {
            self.egui_renderer.free_texture(id);
        }

        Ok(())
    }
}

/// Durées CPU des étapes d'un `render`
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct RenderTimings {
    /// Attente d'une image libre de la chaîne de présentation (le GPU est en retard, ou V-Sync)
    pub acquire: std::time::Duration,
    /// Textures de l'interface et encodage des passes
    pub prepare: std::time::Duration,
    /// Envoi des commandes au GPU
    pub submit: std::time::Duration,
    pub present: std::time::Duration,
}

/// Petit maillage réécrit souvent (blocs tombés au sol), dans les tampons du relief (positions,
/// attributs tassés) : ils ne sont recréés que s'il grossit au-delà de leur taille. Indices sur
/// 32 bits : `write_buffer` veut des tailles multiples de 4 octets.
struct GrowableMesh {
    label: &'static str,
    positions: wgpu::Buffer,
    attributes: wgpu::Buffer,
    index_buffer: wgpu::Buffer,
    /// Sommets et indices que les buffers peuvent contenir
    capacity: (usize, usize),
    num_indices: u32,
}

impl GrowableMesh {
    fn new(device: &wgpu::Device, label: &'static str) -> Self {
        let (positions, attributes, index_buffer) = Self::buffers(device, label, (1, 1));
        Self { label, positions, attributes, index_buffer, capacity: (1, 1), num_indices: 0 }
    }

    fn buffers(device: &wgpu::Device, label: &str, capacity: (usize, usize)) -> (wgpu::Buffer, wgpu::Buffer, wgpu::Buffer) {
        let buffer = |size: usize, usage| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: size as wgpu::BufferAddress,
                usage: usage | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        (
            buffer(capacity.0 * std::mem::size_of::<[f32; 3]>(), wgpu::BufferUsages::VERTEX),
            buffer(capacity.0 * std::mem::size_of::<crate::planet_mesh::PackedAttributes>(), wgpu::BufferUsages::VERTEX),
            buffer(capacity.1 * std::mem::size_of::<u32>(), wgpu::BufferUsages::INDEX),
        )
    }

    fn upload(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, mesh: &crate::planet_mesh::PlanetMesh) {
        self.num_indices = mesh.indices.len() as u32;
        if mesh.indices.is_empty() {
            return;
        }
        if mesh.vertices.len() > self.capacity.0 || mesh.indices.len() > self.capacity.1 {
            self.capacity = (mesh.vertices.len().next_power_of_two(), mesh.indices.len().next_power_of_two());
            (self.positions, self.attributes, self.index_buffer) = Self::buffers(device, self.label, self.capacity);
        }
        let (positions, attributes) = crate::planet_mesh::split_vertices(&mesh.vertices);
        queue.write_buffer(&self.positions, 0, bytemuck::cast_slice(&positions));
        queue.write_buffer(&self.attributes, 0, bytemuck::cast_slice(&attributes));
        queue.write_buffer(&self.index_buffer, 0, bytemuck::cast_slice(&mesh.indices));
    }
}

/// Axes fixes du sol sous la caméra `eye` : les deux axes du monde les plus couchés (ceux de la
/// face du cube où elle se trouve). Même choix que `ground_axes` dans common.wgsl. Fixes au monde :
/// un repère tiré de la position de la caméra tournerait avec elle et ferait glisser les motifs.
fn ground_axes(eye: glam::DVec3) -> (glam::DVec3, glam::DVec3) {
    let a = eye.abs();
    if a.y >= a.x && a.y >= a.z {
        (glam::DVec3::X, glam::DVec3::Z)
    } else if a.x >= a.z {
        (glam::DVec3::Z, glam::DVec3::Y)
    } else {
        (glam::DVec3::X, glam::DVec3::Y)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Un point fixe du sol garde ses coordonnées de sol (`ground_uv`, modulo 1 024 blocs) quand
    /// la caméra se déplace : les ronds de pluie ne glissent plus avec le joueur
    #[test]
    fn test_ground_uv_stays_fixed_in_the_world_when_the_camera_moves() {
        let block = 0.25_f64;
        let ground = |p: glam::DVec3, eye: glam::DVec3| {
            let (ta, tb) = ground_axes(eye);
            let rel = p - eye;
            let o = [(eye.dot(ta) / block).rem_euclid(1024.0), (eye.dot(tb) / block).rem_euclid(1024.0)];
            [(rel.dot(ta) / block + o[0]).rem_euclid(1024.0), (rel.dot(tb) / block + o[1]).rem_euclid(1024.0)]
        };
        let p = glam::DVec3::new(130.3, 2047.6, -411.9);
        let a = ground(p, glam::DVec3::new(120.0, 2050.0, -400.0));
        let b = ground(p, glam::DVec3::new(160.5, 2049.0, -380.25));
        assert!((a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6, "{a:?} {b:?}");
    }

    #[test]
    fn test_draw_set_fingerprint_ignores_order() {
        let id = |x: u32| LodMeshId {
            generation: 3,
            key: herocraft_world::quadtree::QuadNodeKey::new(herocraft_common::PlanetFace::PosX, 4, x, 1),
            voxel: x.is_multiple_of(2),
            revision: 0,
        };
        let ids = [id(1), id(2), id(3)];
        let shuffled = [id(3), id(1), id(2)];
        assert_eq!(draw_set_fingerprint(&ids), draw_set_fingerprint(&shuffled));
        // Un maillage en plus, en moins, ou remplacé : l'empreinte change
        assert_ne!(draw_set_fingerprint(&ids), draw_set_fingerprint(&ids[..2]));
        assert_ne!(draw_set_fingerprint(&ids), draw_set_fingerprint(&[id(1), id(2), id(4)]));
        let mut edited = ids;
        edited[1].revision = 1;
        assert_ne!(draw_set_fingerprint(&ids), draw_set_fingerprint(&edited));
    }

    #[test]
    fn test_orbit_factor_matches_former_shader() {
        let r = 25.0_f32;
        // Au sol : jamais orbital, quelle que soit l'altitude
        assert_eq!(orbit_factor(r * 6.6, r, 1.0), 0.0);
        // En orbite : de 3 à 15 « échelles » (r / 25) au-dessus du rayon
        assert_eq!(orbit_factor(r + 2.0, r, 0.0), 0.0);
        assert!((orbit_factor(r + 9.0, r, 0.0) - 0.5).abs() < 1e-5);
        assert_eq!(orbit_factor(r * 6.6, r, 0.0), 1.0);
        // Transition sol vers satellite : la présence au sol borne la part orbitale
        assert!((orbit_factor(r * 6.6, r, 0.3) - 0.7).abs() < 1e-5);
    }

    #[test]
    fn test_camera_uniform_size_and_alignment() {
        assert_eq!(std::mem::size_of::<CameraUniform>(), 528);
        assert_eq!(std::mem::align_of::<CameraUniform>(), 16);
    }

    #[test]
    fn test_shaders_wgsl_validation() {
        let sky_shader = include_str!("sky_shader.wgsl");
        let terrain_shader = include_str!("shader.wgsl");
        let ui_shader = include_str!("ui_shader.wgsl");
        let creature = include_str!("creature.wgsl");
        let effects = include_str!("effects.wgsl");
        let fire = include_str!("fire.wgsl");

        for (name, source) in [
            ("sky_shader.wgsl", sky_shader),
            ("shader.wgsl", terrain_shader),
            ("ui_shader.wgsl", ui_shader),
            ("creature.wgsl", creature),
            ("effects.wgsl", effects),
            ("fire.wgsl", fire),
        ] {
            // Assemblage naga_oil (imports de common.wgsl) puis validation complète
            let module = if name == "ui_shader.wgsl" {
                naga::front::wgsl::parse_str(source).unwrap_or_else(|e| panic!("Failed to parse {name}:\n{e}"))
            } else {
                crate::shaders::compose(source, name).unwrap_or_else(|e| panic!("Failed to compose {name}:\n{e}"))
            };
            let mut validator = naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all());
            validator.validate(&module).unwrap_or_else(|e| panic!("Failed to validate {name}:\n{e}"));
        }
    }

    #[test]
    fn test_lunar_orbit_mechanics_and_phases() {
        let mut min_phase = 1.0_f32;
        let mut max_phase = 0.0_f32;

        // Période synodique complète : 25200s (21 jours de 1200s, soit 20 révolutions lunaires de 1260s)
        let synodic_period = 25200.0_f32;
        let steps = 420; // Échantillonnage toutes les 60 secondes

        for step in 0..=steps {
            let t = (step as f32) * (synodic_period / steps as f32);
            let sun_dir = compute_sun_dir(t);
            let (moon_dir, phase) = compute_moon_data(t, sun_dir);

            // Vérifie que les vecteurs sont toujours unitaires
            assert!((sun_dir.length() - 1.0).abs() < 1e-5);
            assert!((moon_dir.length() - 1.0).abs() < 1e-5);
            // Vérifie que la phase est bien bornée [0.0, 1.0]
            assert!((0.0..=1.0).contains(&phase));

            if phase < min_phase {
                min_phase = phase;
            }
            if phase > max_phase {
                max_phase = phase;
            }
        }

        // Sur un cycle synodique complet de 21 jours, la Lune doit couvrir de la Nouvelle Lune (~0) à la Pleine Lune (~1)
        assert!(min_phase < 0.05, "La nouvelle lune doit approcher 0.0 (obtenu: {min_phase})");
        assert!(max_phase > 0.95, "La pleine lune doit approcher 1.0 (obtenu: {max_phase})");

        // Première nuit (t = 600s, 10 min de jeu) : pleine lune éclatante
        let sun_first_night = compute_sun_dir(600.0);
        let (_moon_dir_first_night, phase_first_night) = compute_moon_data(600.0, sun_first_night);
        assert!(phase_first_night > 0.95, "La première nuit doit avoir une pleine lune éclatante (obtenu: {phase_first_night})");

        // Nuit du 11ème jour (t = 10.5 jours * 1200s + 600s = 13200s) : nouvelle lune (nuit sans lune)
        let sun_new_moon_night = compute_sun_dir(13200.0);
        let (_moon_dir_new_moon, phase_new_moon) = compute_moon_data(13200.0, sun_new_moon_night);
        assert!(phase_new_moon < 0.05, "La nuit de nouvelle lune doit approcher 0.0 (obtenu: {phase_new_moon})");
    }

    #[test]
    fn test_clouds_disappear_in_satellite_view() {
        use crate::camera::{CameraViewMode, OrbitCamera};
        let desc = herocraft_world::PlanetDescriptor::default();
        let world_gen = herocraft_world::PlanetWorldGenerator::new(desc);

        // 1. Vue Satellite (distance par défaut = 165.0)
        let mut cam = OrbitCamera::new(6.6 * crate::camera::DEFAULT_RADIUS, crate::camera::DEFAULT_RADIUS, &world_gen);
        assert_eq!(cam.view_mode(), CameraViewMode::SatelliteOrbit);

        let calc_vis = |cam: &OrbitCamera| {
            if cam.view_mode() == CameraViewMode::SatelliteOrbit {
                0.0_f32
            } else {
                let fade_dist = (cam.base_radius * 0.2).max(1.0);
                ((cam.base_radius - cam.effective_distance) / fade_dist).clamp(0.0, 1.0)
            }
        };

        let cloud_vis_satellite = calc_vis(&cam);
        assert_eq!(cloud_vis_satellite, 0.0, "Les nuages doivent être totalement invisibles en vue satellite");

        // 2. Vue Sol (FPS: distance = 0.0)
        cam.effective_distance = 0.0;
        assert_eq!(cam.view_mode(), CameraViewMode::FirstPerson);
        let cloud_vis_fps = calc_vis(&cam);
        assert_eq!(cloud_vis_fps, 1.0, "Les nuages doivent être à 100% visibles au sol en FPS");

        // 3. Vue Sol (TPS: distance = 15.0)
        cam.effective_distance = 15.0;
        assert_eq!(cam.view_mode(), CameraViewMode::ThirdPerson);
        let cloud_vis_tps = calc_vis(&cam);
        assert_eq!(cloud_vis_tps, 1.0, "Les nuages doivent être à 100% visibles au sol en TPS");
    }

    #[test]
    fn test_sky_visibility_at_ground_vs_satellite_across_scales() {
        use crate::camera::{CameraViewMode, OrbitCamera};
        let desc = herocraft_world::PlanetDescriptor::default();
        let world_gen = herocraft_world::PlanetWorldGenerator::new(desc);

        for &radius in &[25.0, 50.0, 100.0] {
            let scale = radius / 25.0;
            let mut cam = OrbitCamera::new(radius * 6.6, radius, &world_gen);

            let calc_ground_factor = |cam: &OrbitCamera| {
                if cam.view_mode() != CameraViewMode::SatelliteOrbit {
                    1.0_f32
                } else {
                    let t_orbit = ((cam.effective_distance - cam.base_radius) / (cam.base_radius * 1.8)).clamp(0.0, 1.0);
                    1.0 - t_orbit
                }
            };

            // 1. Vue Sol FPS : le ciel doit être à 100% visible
            cam.effective_distance = 0.0;
            assert_eq!(cam.view_mode(), CameraViewMode::FirstPerson);
            assert_eq!(calc_ground_factor(&cam), 1.0, "Ciel non visible au sol en FPS pour rayon {}", radius);

            // 2. Vue Sol TPS (ex: à mi-distance du rayon) : le ciel doit être à 100% visible
            cam.effective_distance = radius * 0.5;
            assert_eq!(cam.view_mode(), CameraViewMode::ThirdPerson);
            assert_eq!(calc_ground_factor(&cam), 1.0, "Ciel non visible au sol en TPS pour rayon {}", radius);

            // 3. Vue Satellite complète : transition vers l'espace profond
            cam.effective_distance = radius * 6.6;
            assert_eq!(cam.view_mode(), CameraViewMode::SatelliteOrbit);
            assert_eq!(calc_ground_factor(&cam), 0.0, "L'espace doit être actif en vue satellite pour rayon {}", radius);

            // 4. Formule du shader de ciel : vérifie la compatibilité de l'altitude au sol
            let ground_max = 58.0 * scale;
            let ground_fade = 20.0 * scale;
            // Même au sommet d'une montagne (ex: base_radius + 20.0 * scale)
            let mountain_cam_dist = radius + 20.0 * scale;
            let alt_ground_factor = ((ground_max - mountain_cam_dist) / ground_fade).clamp(0.0, 1.0);
            // Au sol, avec cam.effective_distance = 0.0
            cam.effective_distance = 0.0;
            let combined_ground = alt_ground_factor.max(calc_ground_factor(&cam));
            assert_eq!(combined_ground, 1.0, "Le ciel doit être 100% visible en montagne au sol pour rayon {}", radius);
        }
    }
}

#[cfg(test)]
mod sky_tests {
    use super::*;

    /// À midi local le Soleil est au plus haut, à minuit au plus bas, et l'heure réglée se relit
    #[test]
    fn test_local_hour_follows_the_sun() {
        let up = glam::Vec3::new(0.3, 0.2, -0.9).normalize();
        let noon = time_for_local_hour(100.0, up, 12.0).unwrap();
        let midnight = time_for_local_hour(100.0, up, 0.0).unwrap();
        assert!((100.0..100.0 + SUN_PERIOD).contains(&noon));
        assert!(compute_sun_dir(noon).dot(up) > 0.9);
        assert!(compute_sun_dir(midnight).dot(up) < -0.9);
        for hour in [0.0, 6.5, 12.0, 18.25, 23.9] {
            let t = time_for_local_hour(500.0, up, hour).unwrap();
            assert!((local_hour(t, up).unwrap() - hour).abs() < 1e-2, "{hour}");
        }
        // Lever au matin, coucher le soir
        assert!(compute_sun_dir(time_for_local_hour(0.0, up, 9.0).unwrap()).dot(up) > 0.0);
        assert!(compute_sun_dir(time_for_local_hour(0.0, up, 21.0).unwrap()).dot(up) < 0.0);
    }
}
