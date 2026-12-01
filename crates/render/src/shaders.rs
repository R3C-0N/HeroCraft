//! Assemblage des shaders WGSL avec naga_oil : `common.wgsl`, `atmosphere.wgsl` et
//! `shadow_common.wgsl` sont des modules importables (`#import herocraft::common::{...}`)
//! partagés par le ciel, le terrain, les nuages et les passes de l'atmosphère.

use std::borrow::Cow;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};

use naga_oil::compose::{ComposableModuleDescriptor, Composer, NagaModuleDescriptor, ShaderLanguage, ShaderType};

const MODULES: [(&str, &str); 3] = [
    (include_str!("common.wgsl"), "common.wgsl"),
    (include_str!("atmosphere.wgsl"), "atmosphere.wgsl"),
    (include_str!("shadow_common.wgsl"), "shadow_common.wgsl"),
];

/// Shader des nuages 3D, partagé par le rendu des nuages (renderer.rs du client) et leurs ombres
pub const CLOUD_SHADER: &str = include_str!("cloud_shader.wgsl");

/// Modules déjà assemblés, par fichier : l'assemblage par naga_oil coûte des dizaines de
/// millisecondes, et les pipelines sont recréés quand la cible de la passe 3D change (MSAA)
static COMPOSED: OnceLock<Mutex<HashMap<(String, u64), naga::Module>>> = OnceLock::new();

fn content_hash(source: &str) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    source.hash(&mut hasher);
    hasher.finish()
}

/// Assemble un shader WGSL et ses imports en un module naga (message d'erreur lisible sinon)
pub fn compose(source: &str, file_path: &str) -> anyhow::Result<naga::Module> {
    let key = (file_path.to_string(), content_hash(source));
    let composed = COMPOSED.get_or_init(Default::default);
    if let Some(module) = composed.lock().unwrap_or_else(|e| e.into_inner()).get(&key) {
        return Ok(module.clone());
    }
    let module = compose_uncached(source, file_path)?;
    composed.lock().unwrap_or_else(|e| e.into_inner()).insert(key, module.clone());
    Ok(module)
}

fn compose_uncached(source: &str, file_path: &str) -> anyhow::Result<naga::Module> {
    herocraft_common::prof_scope!("render::shaders::compose");
    let mut composer = Composer::default();
    for &(source, file_path) in MODULES.iter() {
        let added = composer.add_composable_module(ComposableModuleDescriptor {
            source,
            file_path,
            language: ShaderLanguage::Wgsl,
            ..Default::default()
        });
        if let Err(e) = added {
            return Err(anyhow::anyhow!(e.emit_to_string(&composer)));
        }
    }
    composer
        .make_naga_module(NagaModuleDescriptor { source, file_path, shader_type: ShaderType::Wgsl, ..Default::default() })
        .map_err(|e| anyhow::anyhow!(e.emit_to_string(&composer)))
}

/// Crée un module de shader wgpu à partir d'une source WGSL utilisant les imports partagés
pub fn create_shader_module(device: &wgpu::Device, label: &str, source: &str, file_path: &str) -> wgpu::ShaderModule {
    let module = compose(source, file_path).unwrap_or_else(|e| panic!("Échec d'assemblage de {file_path} :\n{e}"));
    device.create_shader_module(wgpu::ShaderModuleDescriptor { label: Some(label), source: wgpu::ShaderSource::Naga(Cow::Owned(module)) })
}

/// Cache des pipelines du pilote (Vulkan), et le fichier où il est gardé d'une partie à l'autre :
/// les shaders déjà compilés par le pilote ne le sont plus au lancement ni au changement de MSAA
static PIPELINE_CACHE: OnceLock<(wgpu::PipelineCache, PathBuf)> = OnceLock::new();

/// Dossier des caches du jeu, à côté des sauvegardes
const CACHE_DIR: &str = "cache";

/// Ouvre le cache des pipelines du device du jeu, s'il en a la fonction (`Features::PIPELINE_CACHE`)
pub fn init_pipeline_cache(adapter_info: &wgpu::AdapterInfo, device: &wgpu::Device) {
    if !device.features().contains(wgpu::Features::PIPELINE_CACHE) {
        return;
    }
    let Some(key) = wgpu::util::pipeline_cache_key(adapter_info) else { return };
    let cache_dir = herocraft_common::paths::data_path(CACHE_DIR);
    let path = cache_dir.join(key);
    // Témoin posé pendant la reprise du cache, retiré par `confirm_pipeline_cache` une fois les
    // pipelines créés : s'il est encore là, le lancement précédent a planté (certains pilotes,
    // Intel sous Vulkan notamment, plantent sur un cache qu'ils refusent au lieu de l'écarter).
    // Le cache est alors jeté, et le jeu repart avec un cache neuf au lieu de replanter.
    let marker = path.with_extension("ouverture");
    if marker.exists() {
        log::warn!("Le lancement précédent a planté en reprenant le cache des pipelines : cache jeté ({})", path.display());
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(&marker);
    }
    let data = std::fs::read(&path).ok();
    if data.is_some() {
        let _ = std::fs::create_dir_all(&cache_dir).and_then(|_| std::fs::write(&marker, b""));
    }
    log::info!("Cache des pipelines : {} ({})", path.display(), if data.is_some() { "reprise" } else { "nouveau" });
    // SAFETY: les données viennent de `PipelineCache::get_data` (fichier écrit par
    // `save_pipeline_cache`) ; un fichier d'un autre pilote ou abîmé est écarté (`fallback`)
    let cache = unsafe {
        device.create_pipeline_cache(&wgpu::PipelineCacheDescriptor {
            label: Some("HeroCraft Pipeline Cache"),
            data: data.as_deref(),
            fallback: true,
        })
    };
    let _ = PIPELINE_CACHE.set((cache, path));
}

/// Les pipelines sont créés sans plantage : le cache repris est sain, son témoin est retiré
pub fn confirm_pipeline_cache() {
    if let Some((_, path)) = PIPELINE_CACHE.get() {
        let _ = std::fs::remove_file(path.with_extension("ouverture"));
    }
}

/// Le cache à passer à chaque création de pipeline (`None` sans cache)
pub fn pipeline_cache() -> Option<&'static wgpu::PipelineCache> {
    PIPELINE_CACHE.get().map(|(cache, _)| cache)
}

/// Enregistre le cache des pipelines (à la fermeture du jeu)
pub fn save_pipeline_cache() {
    let Some((cache, path)) = PIPELINE_CACHE.get() else { return };
    let Some(data) = cache.get_data() else { return };
    if let Err(e) = herocraft_common::fs_util::atomic_write(path, &data) {
        log::warn!("Cache des pipelines non enregistré ({}) : {e}", path.display());
    }
}

#[cfg(test)]
mod tests {
    /// Les shaders de cette crate s'assemblent (imports naga_oil) et passent la validation de naga
    #[test]
    fn test_shaders_wgsl_validation() {
        for (name, source) in [
            ("cloud_shader.wgsl", super::CLOUD_SHADER),
            ("post_shader.wgsl", include_str!("post_shader.wgsl")),
            ("shadow_caster.wgsl", include_str!("shadow_caster.wgsl")),
            ("atmosphere_lut.wgsl", include_str!("atmosphere_lut.wgsl")),
            ("god_rays.wgsl", include_str!("god_rays.wgsl")),
            ("block_outline.wgsl", include_str!("block_outline.wgsl")),
            ("block_cracks.wgsl", include_str!("block_cracks.wgsl")),
            ("precipitation.wgsl", include_str!("precipitation.wgsl")),
            ("terrain_cull.wgsl", include_str!("terrain_cull.wgsl")),
        ] {
            let module = if matches!(name, "post_shader.wgsl" | "shadow_caster.wgsl" | "terrain_cull.wgsl") {
                naga::front::wgsl::parse_str(source).unwrap_or_else(|e| panic!("Failed to parse {name}:\n{e}"))
            } else {
                super::compose(source, name).unwrap_or_else(|e| panic!("Failed to compose {name}:\n{e}"))
            };
            let mut validator = naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all());
            validator.validate(&module).unwrap_or_else(|e| panic!("Failed to validate {name}:\n{e}"));
        }
    }
}
