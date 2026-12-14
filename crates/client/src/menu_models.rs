//! Modèles voxel de la scène du menu principal (tente, feu de camp, héros…), dessinés à la main
//! par Mat et rangés dans `crates/client/assets/menu_scene/` : un OBJ, son MTL et sa texture par
//! modèle (sources dans `tools/modeles_menu/`). Ils sont intégrés au binaire, lus une fois et
//! dessinés avec les créatures (textures fixes de `CreatureRenderer`).
//!
//! Unités : blocs, y vers le haut, chaque accessoire centré sur son pied ; le héros est centré sur
//! son assise, tourné vers le nord (`tangent_frame`).

use std::collections::HashMap;

use glam::Vec3;

use crate::skinned_model::Texture;

macro_rules! model {
    ($name:literal) => {
        (
            $name,
            include_str!(concat!("../assets/menu_scene/", $name, ".obj")),
            include_str!(concat!("../assets/menu_scene/", $name, ".mtl")),
        )
    };
}

/// Les modèles : nom, OBJ, MTL
const MODELS: [(&str, &str, &str); 13] = [
    model!("feu-de-camp"),
    model!("buche"),
    model!("tente"),
    model!("lanterne"),
    model!("coffre"),
    model!("bouclier"),
    model!("couchage"),
    model!("sac"),
    model!("epee"),
    model!("marmite"),
    model!("reserve-de-bois"),
    model!("champignons-luisants"),
    model!("heros"),
];

/// Les textures des modèles, par nom de fichier
const TEXTURES: [(&str, &[u8]); 14] = [
    ("feu-de-camp.png", include_bytes!("../assets/menu_scene/feu-de-camp.png")),
    ("buche.png", include_bytes!("../assets/menu_scene/buche.png")),
    ("tente.png", include_bytes!("../assets/menu_scene/tente.png")),
    ("lanterne.png", include_bytes!("../assets/menu_scene/lanterne.png")),
    ("coffre.png", include_bytes!("../assets/menu_scene/coffre.png")),
    ("bouclier.png", include_bytes!("../assets/menu_scene/bouclier.png")),
    ("couchage.png", include_bytes!("../assets/menu_scene/couchage.png")),
    ("sac.png", include_bytes!("../assets/menu_scene/sac.png")),
    ("epee.png", include_bytes!("../assets/menu_scene/epee.png")),
    ("marmite.png", include_bytes!("../assets/menu_scene/marmite.png")),
    ("reserve-de-bois.png", include_bytes!("../assets/menu_scene/reserve-de-bois.png")),
    ("champignons-luisants.png", include_bytes!("../assets/menu_scene/champignons-luisants.png")),
    ("heros.png", include_bytes!("../assets/menu_scene/heros.png")),
    ("heros-details.png", include_bytes!("../assets/menu_scene/heros-details.png")),
];

/// Une suite de triangles d'une même matière
#[derive(Clone, Debug)]
pub(crate) struct Group {
    /// Fichier de la texture (`None` : couleur seule)
    pub texture: Option<&'static str>,
    /// Couleur multipliée à la texture
    pub color: [f32; 3],
    /// Matière qui brille d'elle-même (`*_lumiere`, `Ke` dans le MTL)
    pub glow: bool,
    /// Coins des triangles : position et coordonnées de texture (v vers le bas)
    pub triangles: Vec<[(Vec3, [f32; 2]); 3]>,
}

/// Un modèle lu
#[derive(Clone, Debug)]
pub(crate) struct Model {
    pub name: &'static str,
    pub groups: Vec<Group>,
}

impl Model {
    /// Centre des parties qui brillent (cristal du héros, braises…)
    pub(crate) fn glow_center(&self) -> Option<Vec3> {
        let (sum, n) = self
            .groups
            .iter()
            .filter(|g| g.glow)
            .flat_map(|g| g.triangles.iter().flatten())
            .fold((Vec3::ZERO, 0usize), |(s, n), (p, _)| (s + *p, n + 1));
        (n > 0).then(|| sum / n as f32)
    }
}

struct Material {
    texture: Option<&'static str>,
    color: [f32; 3],
    glow: bool,
}

fn texture_name(file: &str) -> Option<&'static str> {
    TEXTURES.iter().find(|(name, _)| *name == file).map(|(name, _)| *name)
}

fn parse_mtl(mtl: &str) -> HashMap<String, Material> {
    let mut out = HashMap::new();
    let mut current: Option<(String, Material)> = None;
    for line in mtl.lines() {
        let mut parts = line.split_whitespace();
        match parts.next() {
            Some("newmtl") => {
                if let Some((name, m)) = current.take() {
                    out.insert(name, m);
                }
                let name = parts.next().unwrap_or_default().to_string();
                current = Some((name, Material { texture: None, color: [1.0; 3], glow: false }));
            }
            Some("Kd") => {
                if let Some((_, m)) = current.as_mut() {
                    let v: Vec<f32> = parts.filter_map(|p| p.parse().ok()).collect();
                    if v.len() >= 3 {
                        m.color = [v[0], v[1], v[2]];
                    }
                }
            }
            Some("Ke") | Some("map_Ke") => {
                if let Some((_, m)) = current.as_mut() {
                    m.glow = true;
                }
            }
            Some("map_Kd") => {
                if let Some((_, m)) = current.as_mut() {
                    m.texture = parts.next().and_then(texture_name);
                }
            }
            _ => {}
        }
    }
    if let Some((name, m)) = current {
        out.insert(name, m);
    }
    out
}

/// Lit un OBJ (positions, coordonnées de texture, faces en éventail, `usemtl`)
fn parse(name: &'static str, obj: &str, mtl: &str) -> Model {
    let materials = parse_mtl(mtl);
    let mut positions = Vec::new();
    let mut uvs = Vec::new();
    let mut groups: Vec<Group> = Vec::new();
    let mut current: Option<usize> = None;
    let mut by_material: HashMap<String, usize> = HashMap::new();
    for line in obj.lines() {
        let mut parts = line.split_whitespace();
        match parts.next() {
            Some("v") => {
                let v: Vec<f32> = parts.filter_map(|p| p.parse().ok()).collect();
                positions.push(Vec3::new(v[0], v[1], v[2]));
            }
            Some("vt") => {
                let v: Vec<f32> = parts.filter_map(|p| p.parse().ok()).collect();
                uvs.push([v[0], 1.0 - v[1]]);
            }
            Some("usemtl") => {
                let key = parts.next().unwrap_or_default().to_string();
                let idx = *by_material.entry(key.clone()).or_insert_with(|| {
                    let m = materials.get(&key);
                    groups.push(Group {
                        texture: m.and_then(|m| m.texture),
                        color: m.map_or([1.0; 3], |m| m.color),
                        glow: m.is_some_and(|m| m.glow),
                        triangles: Vec::new(),
                    });
                    groups.len() - 1
                });
                current = Some(idx);
            }
            Some("f") => {
                let corners: Vec<(Vec3, [f32; 2])> = parts
                    .map(|c| {
                        let mut ids = c.split('/');
                        let v: usize = ids.next().and_then(|i| i.parse().ok()).unwrap_or(1);
                        let t: Option<usize> = ids.next().and_then(|i| i.parse().ok());
                        (positions[v - 1], t.map_or([0.5, 0.5], |t| uvs[t - 1]))
                    })
                    .collect();
                let idx = *current.get_or_insert_with(|| {
                    groups.push(Group { texture: None, color: [1.0; 3], glow: false, triangles: Vec::new() });
                    groups.len() - 1
                });
                for i in 1..corners.len().saturating_sub(1) {
                    groups[idx].triangles.push([corners[0], corners[i], corners[i + 1]]);
                }
            }
            _ => {}
        }
    }
    groups.retain(|g| !g.triangles.is_empty());
    Model { name, groups }
}

/// Tous les modèles de la scène, lus une fois
pub(crate) fn models() -> &'static [Model] {
    static MODELS_READ: std::sync::OnceLock<Vec<Model>> = std::sync::OnceLock::new();
    MODELS_READ.get_or_init(|| MODELS.iter().map(|&(name, obj, mtl)| parse(name, obj, mtl)).collect())
}

/// Le modèle `name`
pub(crate) fn model(name: &str) -> Option<&'static Model> {
    models().iter().find(|m| m.name == name)
}

/// Les textures des modèles, décodées une fois
pub(crate) fn texture(file: &str) -> Option<&'static Texture> {
    static DECODED: std::sync::OnceLock<HashMap<&'static str, Texture>> = std::sync::OnceLock::new();
    DECODED
        .get_or_init(|| TEXTURES.iter().filter_map(|&(name, bytes)| Texture::from_png_bytes(bytes).ok().map(|t| (name, t))).collect())
        .get(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_menu_model_reads_with_its_textures() {
        assert_eq!(models().len(), MODELS.len());
        for m in models() {
            assert!(!m.groups.is_empty(), "{} est vide", m.name);
            for g in &m.groups {
                if let Some(file) = g.texture {
                    assert!(texture(file).is_some(), "texture {file} de {} illisible", m.name);
                }
            }
        }
        assert!(model("heros").and_then(Model::glow_center).is_some(), "le cristal du héros doit briller");
    }
}
