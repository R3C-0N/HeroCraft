//! Extrusion voxel 3D des icônes d'objets : chaque pixel opaque d'une icône PNG (16 × 16 ou
//! 32 × 32) devient un prisme d'épaisseur `DEFAULT_ICON_DEPTH` centré sur l'origine, avec
//! fusion gloutonne 2D des faces avant/arrière et fusion 1D des tranches exposées.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use herocraft_common::{ItemId, Texture, items};

/// Épaisseur normalisée d'une icône extrudée (1 pixel-cube sur 16 × 16, même épaisseur sur 32 × 32)
pub const DEFAULT_ICON_DEPTH: f32 = 1.0 / 16.0;

/// Seuil d'opacité d'un texel (en dessous, le pixel est transparent)
const ALPHA_THRESHOLD: u8 = 128;

/// Un quadrilatère coloré de l'icône extrudée, en coordonnées locales (`x, y ∈ [-0.5, 0.5]`,
/// `z ∈ [-depth/2, +depth/2]`) et enroulement antihoraire sortant (`(c1 - c0) × (c3 - c0)` aligné
/// sur `normal`)
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct IconQuad {
    pub corners: [[f32; 3]; 4],
    pub normal: [f32; 3],
    pub color: [f32; 3],
}

/// Maillage extrudé d'une icône d'objet
#[derive(Debug, Clone, Default)]
pub struct ExtrudedIcon {
    pub quads: Vec<IconQuad>,
    pub width: u32,
    pub height: u32,
}

static ICON_CACHE: OnceLock<Mutex<HashMap<ItemId, Option<Arc<ExtrudedIcon>>>>> = OnceLock::new();

/// Extrude les pixels opaques (`alpha >= 128`) de `texture` en volume 3D d'épaisseur `depth`.
///
/// Repère local : `x ∈ [-0.5, 0.5]` (gauche vers droite), `y ∈ [-0.5, 0.5]` (bas `-0.5` vers haut
/// `+0.5`, avec `py = 0` en haut du PNG), `z ∈ [-depth/2, +depth/2]`.
/// Les faces avant (`+Z`) et arrière (`-Z`) fusionnent les rectangles de même couleur RVB ;
/// les tranches exposées (`-X`, `+X`, `+Y`, `-Y`) fusionnent les segments contigus de même couleur.
pub fn extrude_icon(texture: &Texture, depth: f32) -> ExtrudedIcon {
    let w = texture.width as usize;
    let h = texture.height as usize;
    if w == 0 || h == 0 {
        return ExtrudedIcon { quads: Vec::new(), width: texture.width, height: texture.height };
    }

    let mut grid: Vec<Option<[u8; 3]>> = Vec::with_capacity(w * h);
    for idx in 0..(w * h) {
        let base = idx * 4;
        let pixel = texture.rgba.get(base..base + 4).and_then(|c| (c[3] >= ALPHA_THRESHOLD).then_some([c[0], c[1], c[2]]));
        grid.push(pixel);
    }

    let wf = w as f32;
    let hf = h as f32;
    let z0 = -depth * 0.5;
    let z1 = depth * 0.5;
    let to_color = |rgb: [u8; 3]| [rgb[0] as f32 / 255.0, rgb[1] as f32 / 255.0, rgb[2] as f32 / 255.0];

    let mut quads = Vec::new();

    // 1. Faces avant (+Z) et arrière (-Z) : fusion gloutonne 2D des rectangles de même couleur
    let mut visited = vec![false; w * h];
    for py in 0..h {
        for px in 0..w {
            let start = py * w + px;
            if visited[start] {
                continue;
            }
            let Some(rgb) = grid[start] else { continue };

            let mut rw = 1;
            while px + rw < w && !visited[start + rw] && grid[start + rw] == Some(rgb) {
                rw += 1;
            }

            let mut rh = 1;
            while py + rh < h {
                let row = (py + rh) * w + px;
                if (0..rw).any(|dx| visited[row + dx] || grid[row + dx] != Some(rgb)) {
                    break;
                }
                rh += 1;
            }

            for dy in 0..rh {
                let row = (py + dy) * w + px;
                visited[row..row + rw].fill(true);
            }

            let x0 = -0.5 + px as f32 / wf;
            let x1 = -0.5 + (px + rw) as f32 / wf;
            let y1 = 0.5 - py as f32 / hf;
            let y0 = 0.5 - (py + rh) as f32 / hf;
            let color = to_color(rgb);

            // Avant (+Z) : (c1 - c0) = (+dx, 0, 0), (c3 - c0) = (0, +dy, 0) => +Z
            quads.push(IconQuad { corners: [[x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]], normal: [0.0, 0.0, 1.0], color });
            // Arrière (-Z) : (c1 - c0) = (-dx, 0, 0), (c3 - c0) = (0, +dy, 0) => -Z
            quads.push(IconQuad { corners: [[x1, y0, z0], [x0, y0, z0], [x0, y1, z0], [x1, y1, z0]], normal: [0.0, 0.0, -1.0], color });
        }
    }

    // 2. Tranches verticales (-X et +X) : fusion 1D le long de Y
    for px in 0..w {
        let x_left = -0.5 + px as f32 / wf;
        let left_exposed = |py: usize| -> Option<[u8; 3]> {
            let rgb = grid[py * w + px]?;
            (px == 0 || grid[py * w + px - 1].is_none()).then_some(rgb)
        };
        let mut py = 0;
        while py < h {
            let Some(rgb) = left_exposed(py) else {
                py += 1;
                continue;
            };
            let mut py1 = py + 1;
            while py1 < h && left_exposed(py1) == Some(rgb) {
                py1 += 1;
            }
            let y1 = 0.5 - py as f32 / hf;
            let y0 = 0.5 - py1 as f32 / hf;
            // (c1 - c0) = (0, 0, +dz), (c3 - c0) = (0, +dy, 0) => -X
            quads.push(IconQuad {
                corners: [[x_left, y0, z0], [x_left, y0, z1], [x_left, y1, z1], [x_left, y1, z0]],
                normal: [-1.0, 0.0, 0.0],
                color: to_color(rgb),
            });
            py = py1;
        }

        let x_right = -0.5 + (px + 1) as f32 / wf;
        let right_exposed = |py: usize| -> Option<[u8; 3]> {
            let rgb = grid[py * w + px]?;
            (px + 1 == w || grid[py * w + px + 1].is_none()).then_some(rgb)
        };
        let mut py = 0;
        while py < h {
            let Some(rgb) = right_exposed(py) else {
                py += 1;
                continue;
            };
            let mut py1 = py + 1;
            while py1 < h && right_exposed(py1) == Some(rgb) {
                py1 += 1;
            }
            let y1 = 0.5 - py as f32 / hf;
            let y0 = 0.5 - py1 as f32 / hf;
            // (c1 - c0) = (0, 0, -dz), (c3 - c0) = (0, +dy, 0) => +X
            quads.push(IconQuad {
                corners: [[x_right, y0, z1], [x_right, y0, z0], [x_right, y1, z0], [x_right, y1, z1]],
                normal: [1.0, 0.0, 0.0],
                color: to_color(rgb),
            });
            py = py1;
        }
    }

    // 3. Tranches horizontales (+Y et -Y) : fusion 1D le long de X
    for py in 0..h {
        let y_top = 0.5 - py as f32 / hf;
        let top_exposed = |px: usize| -> Option<[u8; 3]> {
            let rgb = grid[py * w + px]?;
            (py == 0 || grid[(py - 1) * w + px].is_none()).then_some(rgb)
        };
        let mut px = 0;
        while px < w {
            let Some(rgb) = top_exposed(px) else {
                px += 1;
                continue;
            };
            let mut px1 = px + 1;
            while px1 < w && top_exposed(px1) == Some(rgb) {
                px1 += 1;
            }
            let x0 = -0.5 + px as f32 / wf;
            let x1 = -0.5 + px1 as f32 / wf;
            // (c1 - c0) = (+dx, 0, 0), (c3 - c0) = (0, 0, -dz) => +Y
            quads.push(IconQuad {
                corners: [[x0, y_top, z1], [x1, y_top, z1], [x1, y_top, z0], [x0, y_top, z0]],
                normal: [0.0, 1.0, 0.0],
                color: to_color(rgb),
            });
            px = px1;
        }

        let y_bottom = 0.5 - (py + 1) as f32 / hf;
        let bottom_exposed = |px: usize| -> Option<[u8; 3]> {
            let rgb = grid[py * w + px]?;
            (py + 1 == h || grid[(py + 1) * w + px].is_none()).then_some(rgb)
        };
        let mut px = 0;
        while px < w {
            let Some(rgb) = bottom_exposed(px) else {
                px += 1;
                continue;
            };
            let mut px1 = px + 1;
            while px1 < w && bottom_exposed(px1) == Some(rgb) {
                px1 += 1;
            }
            let x0 = -0.5 + px as f32 / wf;
            let x1 = -0.5 + px1 as f32 / wf;
            // (c1 - c0) = (+dx, 0, 0), (c3 - c0) = (0, 0, +dz) => -Y
            quads.push(IconQuad {
                corners: [[x0, y_bottom, z0], [x1, y_bottom, z0], [x1, y_bottom, z1], [x0, y_bottom, z1]],
                normal: [0.0, -1.0, 0.0],
                color: to_color(rgb),
            });
            px = px1;
        }
    }

    ExtrudedIcon { quads, width: texture.width, height: texture.height }
}

/// Maillage extrudé de l'icône d'un objet (hors blocs), mis en cache paresseusement et partageable
/// entre fils. Renvoie `None` pour un bloc, un objet inconnu, un PNG illisible ou une icône vide.
pub fn extruded_icon(item: ItemId) -> Option<Arc<ExtrudedIcon>> {
    if item.block().is_some() {
        return None;
    }
    let cache = ICON_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(cached) = cache.lock().unwrap_or_else(|e| e.into_inner()).get(&item) {
        return cached.clone();
    }
    let built = build_extruded_icon(item).map(Arc::new);
    let mut guard = cache.lock().unwrap_or_else(|e| e.into_inner());
    guard.entry(item).or_insert_with(|| built.clone()).clone()
}

fn build_extruded_icon(item: ItemId) -> Option<ExtrudedIcon> {
    let registry = items();
    let sheet = registry.get(item)?;
    let path = registry.asset_path(&sheet.icon);
    let texture = match Texture::load(&path) {
        Ok(tex) => tex,
        Err(e) => {
            log::warn!("Icône {} illisible : {e}", path.display());
            return None;
        }
    };
    let mesh = extrude_icon(&texture, DEFAULT_ICON_DEPTH);
    (!mesh.quads.is_empty()).then_some(mesh)
}

#[cfg(test)]
mod tests {
    use super::*;
    use glam::Vec3;
    use herocraft_common::BlockId;

    fn make_texture(width: u32, height: u32, pixels: &[(u32, u32, [u8; 4])]) -> Texture {
        let mut rgba = vec![0u8; (width * height * 4) as usize];
        for &(px, py, color) in pixels {
            let base = ((py * width + px) * 4) as usize;
            rgba[base..base + 4].copy_from_slice(&color);
        }
        Texture { width, height, rgba }
    }

    fn assert_valid_quad(quad: &IconQuad, depth: f32) {
        let half_z = depth * 0.5 + 1e-5;
        let c: [Vec3; 4] = quad.corners.map(Vec3::from_array);
        let n = Vec3::from_array(quad.normal);
        for p in c {
            assert!(p.is_finite(), "coordonnée non finie : {p:?}");
            assert!(p.x >= -0.5 - 1e-5 && p.x <= 0.5 + 1e-5, "x hors [-0.5, 0.5] : {}", p.x);
            assert!(p.y >= -0.5 - 1e-5 && p.y <= 0.5 + 1e-5, "y hors [-0.5, 0.5] : {}", p.y);
            assert!(p.z >= -half_z && p.z <= half_z, "z hors [-depth/2, depth/2] : {}", p.z);
        }
        assert!((n.length() - 1.0).abs() < 1e-5, "normale non unitaire : {n:?}");
        for ch in quad.color {
            assert!(ch.is_finite() && (0.0..=1.0).contains(&ch), "couleur hors [0, 1] : {ch}");
        }
        let e1 = c[1] - c[0];
        let e3 = c[3] - c[0];
        // Parallélogramme orthogonal (rectangle) et enroulement CCW sortant sur les deux triangles
        assert!(((c[0] + e1 + e3) - c[2]).length() < 1e-5, "quadrilatère non rectangulaire : {quad:?}");
        assert!(e1.dot(e3).abs() < 1e-5, "arêtes non orthogonales : {quad:?}");
        let cross = e1.cross(e3);
        assert!(cross.length() > 1e-8, "quadrilatère dégénéré : {quad:?}");
        assert!(cross.normalize().dot(n) > 0.9999, "enroulement inverse de la normale : cross={cross:?}, n={n:?}");
        let tri1 = (c[1] - c[0]).cross(c[2] - c[0]);
        let tri2 = (c[2] - c[0]).cross(c[3] - c[0]);
        assert!(tri1.normalize().dot(n) > 0.9999);
        assert!(tri2.normalize().dot(n) > 0.9999);
    }

    fn signed_volume(quads: &[IconQuad]) -> f32 {
        let mut vol6 = 0.0f32;
        for q in quads {
            let c: [Vec3; 4] = q.corners.map(Vec3::from_array);
            vol6 += c[0].dot(c[1].cross(c[2])) + c[0].dot(c[2].cross(c[3]));
        }
        vol6 / 6.0
    }

    fn mesh_bounds(quads: &[IconQuad]) -> (Vec3, Vec3) {
        let mut min = Vec3::splat(f32::INFINITY);
        let mut max = Vec3::splat(f32::NEG_INFINITY);
        for q in quads {
            for corner in q.corners {
                let p = Vec3::from_array(corner);
                min = min.min(p);
                max = max.max(p);
            }
        }
        (min, max)
    }

    #[test]
    fn test_winding_and_outward_normals_on_synthetic_icon() {
        // Forme en L de 4 pixels opaques (dont un à alpha == 128) et un pixel semi-transparent à 127
        let red = [255, 40, 20, 255];
        let green = [20, 220, 60, 128];
        let ghost = [10, 10, 255, 127];
        let tex = make_texture(4, 4, &[(1, 0, red), (1, 1, red), (1, 2, green), (2, 2, green), (2, 1, ghost)]);
        let depth = DEFAULT_ICON_DEPTH;
        let mesh = extrude_icon(&tex, depth);

        assert_eq!((mesh.width, mesh.height), (4, 4));
        assert!(!mesh.quads.is_empty());
        for q in &mesh.quads {
            assert_valid_quad(q, depth);
        }

        // Toutes les 6 normales cardinales sont présentes
        for expected in [[0.0, 0.0, 1.0], [0.0, 0.0, -1.0], [-1.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, -1.0, 0.0]] {
            assert!(mesh.quads.iter().any(|q| q.normal == expected), "normale {expected:?} absente");
        }

        // Volume signé exact : 4 pixels (ghost exclu car alpha=127 < 128) × (1/4) × (1/4) × depth
        let expected_volume = 4.0 * 0.25 * 0.25 * depth;
        let volume = signed_volume(&mesh.quads);
        assert!(
            (volume - expected_volume).abs() < 1e-6,
            "volume signé {volume} != {expected_volume} (maillage non fermé ou enroulement incorrect)"
        );

        // py = 0 correspond bien au haut (+0.5) et px = 1 à x ∈ [-0.25, 0.0]
        let (min, max) = mesh_bounds(&mesh.quads);
        assert!((min.x - -0.25).abs() < 1e-6);
        assert!((max.x - 0.25).abs() < 1e-6);
        assert!((min.y - -0.25).abs() < 1e-6);
        assert!((max.y - 0.5).abs() < 1e-6);
        assert!((min.z - -depth * 0.5).abs() < 1e-6);
        assert!((max.z - depth * 0.5).abs() < 1e-6);
    }

    #[test]
    fn test_2d_and_rim_merging() {
        let depth = DEFAULT_ICON_DEPTH;

        // 4 × 4 plein d'une seule couleur : fusion complète en un seul pavé de 6 faces
        let solid = Texture { width: 4, height: 4, rgba: [200, 100, 50, 255].repeat(16) };
        let solid_mesh = extrude_icon(&solid, depth);
        assert_eq!(solid_mesh.quads.len(), 6, "un carré uniforme doit fusionner en exactement 6 faces");
        for q in &solid_mesh.quads {
            assert_valid_quad(q, depth);
            assert!((q.color[0] - 200.0 / 255.0).abs() < 1e-6);
            assert!((q.color[1] - 100.0 / 255.0).abs() < 1e-6);
            assert!((q.color[2] - 50.0 / 255.0).abs() < 1e-6);
        }
        assert!((signed_volume(&solid_mesh.quads) - depth).abs() < 1e-6);

        // Deux moitiés gauche/droite de couleurs distinctes : 2 front + 2 back + 1 -X + 1 +X + 2 +Y + 2 -Y = 10 faces
        let mut split_rgba = Vec::with_capacity(4 * 4 * 4);
        for _py in 0..4 {
            for px in 0..4 {
                split_rgba.extend_from_slice(if px < 2 { &[255, 0, 0, 255] } else { &[0, 0, 255, 255] });
            }
        }
        let split_mesh = extrude_icon(&Texture { width: 4, height: 4, rgba: split_rgba }, depth);
        assert_eq!(split_mesh.quads.len(), 10, "deux moitiés colorées doivent produire 10 faces (aucune face interne)");
        for q in &split_mesh.quads {
            assert_valid_quad(q, depth);
        }
        assert!((signed_volume(&split_mesh.quads) - depth).abs() < 1e-6);

        // Damier 4 × 4 (8 pixels opaques isolés) : aucune fusion possible => 8 × 6 = 48 faces
        let mut checker = Vec::with_capacity(4 * 4 * 4);
        for py in 0..4 {
            for px in 0..4 {
                checker.extend_from_slice(if (px + py) % 2 == 0 { &[120, 180, 240, 255] } else { &[0, 0, 0, 0] });
            }
        }
        let checker_mesh = extrude_icon(&Texture { width: 4, height: 4, rgba: checker }, depth);
        assert_eq!(checker_mesh.quads.len(), 48);
        assert!((signed_volume(&checker_mesh.quads) - 0.5 * depth).abs() < 1e-6);
    }

    #[test]
    fn test_transparent_and_empty_textures_return_empty_quads() {
        let transparent = Texture { width: 16, height: 16, rgba: [255, 255, 255, 127].repeat(256) };
        let mesh = extrude_icon(&transparent, DEFAULT_ICON_DEPTH);
        assert!(mesh.quads.is_empty());
        assert_eq!((mesh.width, mesh.height), (16, 16));

        let zero_alpha = Texture { width: 8, height: 8, rgba: vec![0; 8 * 8 * 4] };
        assert!(extrude_icon(&zero_alpha, DEFAULT_ICON_DEPTH).quads.is_empty());

        let empty = Texture { width: 0, height: 0, rgba: Vec::new() };
        assert!(extrude_icon(&empty, DEFAULT_ICON_DEPTH).quads.is_empty());

        let truncated = Texture { width: 4, height: 4, rgba: Vec::new() };
        assert!(extrude_icon(&truncated, DEFAULT_ICON_DEPTH).quads.is_empty());
    }

    #[test]
    fn test_bundled_sample_icons_16x16_32x32_and_void_stone() {
        // 16 × 16 : ironSword
        let sword = items().find("ironSword").expect("ironSword introuvable");
        let sword_mesh = extruded_icon(sword).expect("ironSword doit s'extruder");
        assert_eq!((sword_mesh.width, sword_mesh.height), (16, 16));
        assert!(!sword_mesh.quads.is_empty());
        // Le cache renvoie la même Arc
        let sword_cached = extruded_icon(sword).unwrap();
        assert!(Arc::ptr_eq(&sword_mesh, &sword_cached));
        for q in &sword_mesh.quads {
            assert_valid_quad(q, DEFAULT_ICON_DEPTH);
        }

        // 32 × 32 : oursTotem (même épaisseur normalisée DEFAULT_ICON_DEPTH)
        let totem = items().find("oursTotem").expect("oursTotem introuvable");
        let totem_mesh = extruded_icon(totem).expect("oursTotem doit s'extruder");
        assert_eq!((totem_mesh.width, totem_mesh.height), (32, 32));
        assert!(!totem_mesh.quads.is_empty());
        let (tmin, tmax) = mesh_bounds(&totem_mesh.quads);
        assert!(((tmax.z - tmin.z) - DEFAULT_ICON_DEPTH).abs() < 1e-6);
        for q in &totem_mesh.quads {
            assert_valid_quad(q, DEFAULT_ICON_DEPTH);
        }

        // Pierre du Néant : voidStone
        let void_stone = items().find("voidStone").expect("voidStone introuvable");
        let void_mesh = extruded_icon(void_stone).expect("voidStone doit s'extruder");
        assert!(!void_mesh.quads.is_empty());
        for q in &void_mesh.quads {
            assert_valid_quad(q, DEFAULT_ICON_DEPTH);
        }

        // Blocs et identifiants inconnus renvoient None
        assert!(extruded_icon(ItemId::from(BlockId::STONE)).is_none());
        assert!(extruded_icon(ItemId(u16::MAX)).is_none());
    }

    #[test]
    fn test_all_bundled_items_extrude_with_valid_geometry() {
        let registry = items();
        assert!(registry.len() >= 530, "attendu au moins 530 objets, trouvé {}", registry.len());
        let mut count = 0usize;
        for sheet in registry.iter() {
            let mesh = extruded_icon(sheet.item()).unwrap_or_else(|| panic!("échec d'extrusion pour {}", sheet.id));
            assert!(!mesh.quads.is_empty(), "{} : aucun quad", sheet.id);
            assert!(mesh.width > 0 && mesh.height > 0, "{} : dimensions nulles", sheet.id);
            for q in &mesh.quads {
                assert_valid_quad(q, DEFAULT_ICON_DEPTH);
            }
            let (min, max) = mesh_bounds(&mesh.quads);
            let span = max - min;
            assert!(span.x > 0.0 && span.y > 0.0, "{} : étendue XY nulle ({span:?})", sheet.id);
            assert!((span.z - DEFAULT_ICON_DEPTH).abs() < 1e-6, "{} : épaisseur Z {} != {}", sheet.id, span.z, DEFAULT_ICON_DEPTH);
            count += 1;
        }
        assert_eq!(count, registry.len());
    }
}
