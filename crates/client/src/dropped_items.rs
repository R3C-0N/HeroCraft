//! Objets tombés au sol : un bloc cassé laisse un petit cube, un objet (butin d'une plante ou
//! d'une bête) une petite plaque à son icône. Il tombe, se pose sur le relief et tourne sur
//! lui-même. Le joueur qui passe à proximité l'attire puis le ramasse dans son
//! inventaire (s'il y a de la place). Un objet oublié disparaît au bout de quelques minutes,
//! sauf une Pierre du Néant : elle reste là où elle est, brille, et son ramassage est signalé
//! (`StoneEvent::Obtained`).

use glam::{Quat, Vec3};
use herocraft_common::{BlockId, ItemId, StoneEvent, StoneKind, blocks};
use herocraft_world::PlanetWorldGenerator;

use crate::block_textures::{block_textures, face_uv};
use crate::collision::VoxelCollider;
use crate::inventory::{Inventory, item_colors};
use crate::planet_mesh::{PlanetMesh, PlanetVertex};

/// Côté du cube dessiné, en blocs
const ITEM_SIZE: f32 = 0.28;
/// Gravité, en blocs par seconde²
const GRAVITY: f32 = 22.0;
/// Délai avant de pouvoir ramasser un objet qui vient de tomber
const PICKUP_DELAY: f32 = 0.4;
/// Délai avant de pouvoir ramasser un objet jeté par le joueur : le temps qu'il s'éloigne
const THROWN_PICKUP_DELAY: f32 = 2.0;
/// Vitesse d'un objet jeté, en blocs par seconde
const THROW_SPEED: f32 = 6.0;
/// En deçà (en blocs, depuis le milieu du corps du joueur), l'objet est attiré vers le joueur
const ATTRACT_RADIUS: f32 = 2.5;
/// En deçà, l'objet entre dans l'inventaire
const PICKUP_RADIUS: f32 = 0.7;
/// Vitesse d'attraction, en blocs par seconde
const ATTRACT_SPEED: f32 = 9.0;
/// Durée de vie d'un objet au sol, en secondes
const LIFETIME: f32 = 300.0;
/// Au-delà, les plus anciens objets disparaissent
const MAX_ITEMS: usize = 512;
/// Taille de la plaque d'un objet, rapportée au cube d'un bloc
const ICON_SCALE: f32 = 1.4;
/// Vitesse de rotation, en radians par seconde
const SPIN_SPEED: f32 = 1.6;

#[derive(Debug, Clone, Copy)]
pub(crate) struct DroppedItem {
    pub item: ItemId,
    /// Centre du cube, dans le repère du monde
    pub position: Vec3,
    velocity: Vec3,
    age: f32,
    /// Phase de rotation et de flottement, pour que les objets voisins ne bougent pas en bloc
    phase: f32,
    /// Attiré par le joueur proche ; sinon (œuf pondu) il reste là où il est posé, et ne se
    /// ramasse qu'en marchant dessus
    attracted: bool,
    /// Délai avant de pouvoir le ramasser
    pickup_delay: f32,
}

#[derive(Default)]
pub(crate) struct DroppedItems {
    items: Vec<DroppedItem>,
    /// Pierres du Néant ramassées depuis le dernier `take_stone_events`
    stone_events: Vec<StoneEvent>,
    /// Les objets ont bougé depuis le dernier maillage
    dirty: bool,
}

impl DroppedItems {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    #[allow(dead_code)]
    pub(crate) fn items(&self) -> &[DroppedItem] {
        &self.items
    }

    /// Plus aucun objet (changement de planète)
    pub(crate) fn clear(&mut self) {
        self.dirty |= !self.items.is_empty();
        self.items.clear();
    }

    /// Fait tomber `item` depuis `center` (le centre du bloc cassé, ou le flanc de la bête tuée),
    /// avec un petit saut vers le haut
    pub(crate) fn spawn(&mut self, item: impl Into<ItemId>, center: Vec3, block_height: f32) {
        let item = item.into();
        let up = center.normalize_or_zero();
        // Phase pseudo-aléatoire tirée de la position : deux objets ne tournent pas à l'unisson
        let phase = (center.x * 12.9898 + center.y * 78.233 + center.z * 37.719).sin().fract().abs() * std::f32::consts::TAU;
        let (t1, t2) = crate::camera::tangent_frame(up);
        let sideways = (t1 * phase.cos() + t2 * phase.sin()) * 0.8;
        self.items.push(DroppedItem {
            item,
            position: center,
            velocity: (up * 3.5 + sideways) * block_height,
            age: 0.0,
            phase,
            attracted: true,
            pickup_delay: PICKUP_DELAY,
        });
        self.evict_oldest();
        self.dirty = true;
    }

    /// Pose `item` sans saut en `center` (un œuf pondu, aux pieds de la bête) : il tombe droit au
    /// sol et y reste, sans être attiré par le joueur qui passe près (il se ramasse en marchant dessus)
    pub(crate) fn lay(&mut self, item: impl Into<ItemId>, center: Vec3) {
        let phase = (center.x * 12.9898 + center.y * 78.233 + center.z * 37.719).sin().fract().abs() * std::f32::consts::TAU;
        self.items.push(DroppedItem {
            item: item.into(),
            position: center,
            velocity: Vec3::ZERO,
            age: 0.0,
            phase,
            attracted: false,
            pickup_delay: PICKUP_DELAY,
        });
        self.evict_oldest();
        self.dirty = true;
    }

    /// Pose `item` en `center`, sans saut (une Pierre du Néant sur l'autel d'un temple) : il
    /// tombe droit au sol et s'attire vers le joueur qui s'approche, comme un butin
    pub(crate) fn place(&mut self, item: impl Into<ItemId>, center: Vec3) {
        let phase = (center.x * 12.9898 + center.y * 78.233 + center.z * 37.719).sin().fract().abs() * std::f32::consts::TAU;
        self.items.push(DroppedItem {
            item: item.into(),
            position: center,
            velocity: Vec3::ZERO,
            age: 0.0,
            phase,
            attracted: true,
            pickup_delay: PICKUP_DELAY,
        });
        self.evict_oldest();
        self.dirty = true;
    }

    /// Jette `item` depuis `from` (devant les yeux du joueur) dans la direction du regard `look`,
    /// un peu vers le haut. Il ne se ramasse qu'au bout de quelques secondes, le temps de s'éloigner.
    pub(crate) fn throw(&mut self, item: impl Into<ItemId>, from: Vec3, look: Vec3, block_height: f32) {
        let up = from.normalize_or_zero();
        let phase =
            (from.x * 12.9898 + from.y * 78.233 + from.z * 37.719).sin().fract().abs() * std::f32::consts::TAU + self.items.len() as f32;
        self.items.push(DroppedItem {
            item: item.into(),
            position: from,
            velocity: (look.normalize_or_zero() * THROW_SPEED + up * 2.0) * block_height,
            age: 0.0,
            phase,
            attracted: true,
            pickup_delay: THROWN_PICKUP_DELAY,
        });
        self.evict_oldest();
        self.dirty = true;
    }

    /// Au-delà de `MAX_ITEMS`, le plus ancien objet disparaît (jamais une Pierre du Néant)
    fn evict_oldest(&mut self) {
        if self.items.len() > MAX_ITEMS
            && let Some(oldest) = self.items.iter().position(|item| !item.item.is_void_stone())
        {
            self.items.remove(oldest);
        }
    }

    /// Les Pierres du Néant ramassées depuis le dernier appel (« Pierre obtenue »)
    pub(crate) fn take_stone_events(&mut self) -> Vec<StoneEvent> {
        std::mem::take(&mut self.stone_events)
    }

    /// Chute, pose sur le relief, attraction vers le joueur et ramassage. `player_center` est le
    /// milieu du corps du joueur, ou rien s'il ne peut pas ramasser (vue satellite). Renvoie le
    /// nombre d'objets ramassés.
    pub(crate) fn update(
        &mut self,
        dt: f32,
        generator: &PlanetWorldGenerator,
        collider: &VoxelCollider,
        player_center: Option<Vec3>,
        inventory: &mut Inventory,
    ) -> usize {
        if self.items.is_empty() {
            return 0;
        }
        herocraft_common::prof_scope!("objets_au_sol");
        let dt = dt.min(0.1);
        let h = collider.block_height();
        let half = ITEM_SIZE * 0.5 * h;
        let mut picked = 0;
        let stone_events = &mut self.stone_events;
        self.items.retain_mut(|item| {
            item.age += dt;
            // Une Pierre du Néant ne disparaît jamais d'elle-même
            if item.age > LIFETIME && !item.item.is_void_stone() {
                return false;
            }
            let up = item.position.normalize_or_zero();

            // Attiré par le joueur proche, à travers tout
            if let Some(center) = player_center.filter(|_| item.age >= item.pickup_delay) {
                let to_player = center - item.position;
                let distance = to_player.length() / h;
                if distance < PICKUP_RADIUS && inventory.add(item.item) {
                    picked += 1;
                    if let Some(kind) = StoneKind::of(item.item) {
                        stone_events.push(StoneEvent::Obtained { kind, item: item.item, position: item.position.to_array() });
                    }
                    return false;
                }
                if item.attracted && distance < ATTRACT_RADIUS && inventory.has_room_for(item.item) {
                    let step = (ATTRACT_SPEED * h * dt).min(to_player.length());
                    item.position += to_player.normalize_or_zero() * step;
                    item.velocity = Vec3::ZERO;
                    return true;
                }
            }

            // Chute vers le centre de la planète, jusqu'au dessus du bloc porteur
            item.velocity -= up * GRAVITY * h * dt;
            let next = item.position + item.velocity * dt;
            let ground = collider.ground_radius(generator, next, 0.5) + half;
            if next.length() <= ground {
                item.position = next.normalize_or_zero() * ground;
                // Posé : plus de vitesse verticale, la glissade s'amortit vite
                let radial = item.velocity.dot(up);
                item.velocity = (item.velocity - up * radial) * (1.0 - (8.0 * dt).min(1.0));
            } else {
                item.position = next;
            }
            true
        });
        // Les objets tournent sans cesse : le maillage est refait à chaque image tant qu'il y en a
        self.dirty = true;
        picked
    }

    /// Maillage des cubes à dessiner avec le relief (même éclairage et mêmes ombres), ou rien
    /// s'il n'a pas changé depuis le dernier appel
    pub(crate) fn take_mesh(&mut self, block_height: f32, time: f32) -> Option<PlanetMesh> {
        if !self.dirty {
            return None;
        }
        self.dirty = false;
        let mut mesh = PlanetMesh::default();
        let half = ITEM_SIZE * 0.5 * block_height;
        for item in &self.items {
            let up = item.position.normalize_or_zero();
            let (t1, t2) = crate::camera::tangent_frame(up);
            let angle = item.phase + time * SPIN_SPEED;
            let spin = Quat::from_axis_angle(up, angle);
            let (ax, az) = (spin * t1, spin * t2);
            // Léger flottement au-dessus du sol, comme un objet à ramasser
            let bob = (0.5 + 0.5 * (item.phase + time * 2.5).sin()) * 0.12 * block_height;
            let center = item.position + up * bob;
            match item.item.block() {
                Some(block) => push_cube(&mut mesh, center, [ax * half, up * half, az * half], block, 0.0),
                None => push_icon(&mut mesh, center, ax, up, block_height, item.item),
            }
        }
        Some(mesh)
    }
}

/// Objet non-bloc au sol centré en `center` : modèle 3D dédié pour les armes, armures, outils et
/// munitions ; sinon icône 3D extrudée rendue via `flat_layer()`. Un objet sans ni modèle ni icône
/// reste un cube gris en dernier recours.
fn push_icon(mesh: &mut PlanetMesh, center: Vec3, ax: Vec3, up: Vec3, block_height: f32, item: ItemId) {
    // Une Pierre du Néant luit de sa propre lumière, même dans la nuit d'une crypte
    let light = if item.is_void_stone() { 1.0 } else { 0.0 };
    let right_dir = ax.normalize_or_zero();
    let up_dir = up.normalize_or_zero();
    let depth_dir = right_dir.cross(up_dir).normalize_or_zero();
    let texture = PlanetVertex::pack_texture(block_textures().flat_layer(), 8, 8);

    if let Some(model) = crate::equipment_models::model(item) {
        let drop = model.drop_model();
        if !drop.quads.is_empty() {
            let full = ITEM_SIZE * drop.scale * block_height;
            mesh.vertices.reserve(drop.quads.len() * 4);
            mesh.indices.reserve(drop.quads.len() * 6);
            for quad in &drop.quads {
                let base = mesh.vertices.len() as u32;
                let normal =
                    (right_dir * quad.normal.x + up_dir * quad.normal.y + depth_dir * quad.normal.z).normalize_or_zero().to_array();
                let color = [quad.color[0], quad.color[1], quad.color[2], 1.0];
                for c in quad.corners {
                    let position = center + right_dir * (c.x * full) + up_dir * (c.y * full) + depth_dir * (c.z * full);
                    mesh.vertices.push(PlanetVertex { position: position.to_array(), normal, color, texture, light });
                }
                mesh.indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
            }
            return;
        }
    }

    let Some(icon) = herocraft_meshing::item_mesh::extruded_icon(item) else {
        let half = ITEM_SIZE * 0.5 * block_height;
        push_cube(mesh, center, [right_dir * half, up_dir * half, depth_dir * half], BlockId::AIR, light);
        return;
    };
    let full = ITEM_SIZE * ICON_SCALE * block_height;
    mesh.vertices.reserve(icon.quads.len() * 4);
    mesh.indices.reserve(icon.quads.len() * 6);
    for quad in &icon.quads {
        let base = mesh.vertices.len() as u32;
        let normal = (right_dir * quad.normal[0] + up_dir * quad.normal[1] + depth_dir * quad.normal[2]).normalize_or_zero().to_array();
        let color = [quad.color[0], quad.color[1], quad.color[2], 1.0];
        for c in quad.corners {
            let position = center + right_dir * (c[0] * full) + up_dir * (c[1] * full) + depth_dir * (c[2] * full);
            mesh.vertices.push(PlanetVertex { position: position.to_array(), normal, color, texture, light });
        }
        mesh.indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
}

/// Cube du bloc `block` centré en `center`, de demi-axes `axes` (le deuxième est le haut),
/// couvert de ses textures comme dans le terrain, éclairé de `light` (`PlanetVertex::light`)
fn push_cube(mesh: &mut PlanetMesh, center: Vec3, axes: [Vec3; 3], block: BlockId, light: f32) {
    let (top, side) = item_colors(block);
    // Faces dans l'ordre de `FACE_DIRS` : +X, -X, +Y, -Y, +Z, -Z
    for (dir, (axis, sign)) in [(0, 1.0), (0, -1.0), (1, 1.0), (1, -1.0), (2, 1.0), (2, -1.0)].into_iter().enumerate() {
        let normal = axes[axis].normalize_or_zero() * sign;
        let (u, v) = (axes[(axis + 1) % 3], axes[(axis + 2) % 3]);
        let face = center + axes[axis] * sign;
        let color = block_textures().face_color(block, dir).unwrap_or(if dir == 2 { top } else { side });
        // Bloc connecté (verre) : la variante encadrée sur ses quatre bords
        let layer = block_textures().connected_layer(blocks().face_texture(block, dir), 0);
        let base = mesh.vertices.len() as u32;
        for (su, sv) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
            let corner = face + u * su + v * sv;
            // Place du coin dans le bloc (0 ou 16 sur chaque axe), d'où ses coordonnées de texture
            let mut local = [0u8; 3];
            for (k, s) in [(axis, sign), ((axis + 1) % 3, su), ((axis + 2) % 3, sv)] {
                local[k] = if s > 0.0 { 16 } else { 0 };
            }
            let (tu, tv) = face_uv(dir, local);
            let texture = PlanetVertex::pack_texture(layer, tu, tv);
            mesh.vertices.push(PlanetVertex {
                position: corner.to_array(),
                normal: normal.to_array(),
                color: [color[0], color[1], color[2], 1.0],
                texture,
                light,
            });
        }
        mesh.indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::camera::OrbitCamera;
    use herocraft_world::{BlockGeometry, PlanetDescriptor};

    /// Un bloc cassé tombe au sol, puis est ramassé quand le joueur s'approche
    #[test]
    fn test_item_falls_then_is_picked_up_nearby() {
        let generator = PlanetWorldGenerator::new(PlanetDescriptor { seed: 2026, ..Default::default() });
        let mut camera = OrbitCamera::new(6.6 * crate::camera::DEFAULT_RADIUS, crate::camera::DEFAULT_RADIUS, &generator);
        camera.set_terrain(std::sync::Arc::new(herocraft_world::TerrainEdits::new(None)));
        let collider = camera.collider.as_ref().unwrap();
        let geometry = BlockGeometry::new(crate::camera::DEFAULT_RADIUS as f64);
        let h = geometry.block_height as f32;
        let feet = camera.player_pos;
        let up = feet.normalize();
        let (t1, _) = crate::camera::tangent_frame(up);

        // Lâché 3 blocs au-dessus du sol, à 6 blocs du joueur : il tombe sans être ramassé
        let mut drops = DroppedItems::new();
        let mut inventory = Inventory::default();
        let start = feet + t1 * 6.0 * h + up * 3.0 * h;
        drops.spawn(BlockId::STONE, start, h);
        for _ in 0..120 {
            drops.update(1.0 / 60.0, &generator, collider, Some(feet + up * 0.9 * h), &mut inventory);
        }
        let item = drops.items()[0];
        let ground = collider.ground_radius(&generator, item.position, 0.5);
        assert!((item.position.length() - ground - ITEM_SIZE * 0.5 * h).abs() < 0.01 * h, "posé sur le sol");
        assert!(item.position.length() < start.length());
        assert_eq!(inventory.selected_block(), None);
        assert!(drops.take_mesh(h, 0.0).is_some_and(|m| m.vertices.len() == 24 && m.indices.len() == 36));

        // Le joueur s'approche à 2 blocs : l'objet est attiré puis ramassé
        let near = item.position - t1 * 2.0 * h;
        let mut picked = 0;
        for _ in 0..60 {
            picked += drops.update(1.0 / 60.0, &generator, collider, Some(near), &mut inventory);
        }
        assert_eq!(picked, 1);
        assert!(drops.items().is_empty());
        assert_eq!(inventory.selected_block(), Some(BlockId::STONE));
    }

    /// Inventaire plein : l'objet reste au sol
    #[test]
    fn test_item_stays_when_inventory_is_full() {
        let generator = PlanetWorldGenerator::new(PlanetDescriptor { seed: 2026, ..Default::default() });
        let mut camera = OrbitCamera::new(6.6 * crate::camera::DEFAULT_RADIUS, crate::camera::DEFAULT_RADIUS, &generator);
        camera.set_terrain(std::sync::Arc::new(herocraft_world::TerrainEdits::new(None)));
        let collider = camera.collider.as_ref().unwrap();
        let h = BlockGeometry::new(crate::camera::DEFAULT_RADIUS as f64).block_height as f32;
        let mut inventory = Inventory::default();
        while inventory.add(BlockId::SAND) {}
        let mut drops = DroppedItems::new();
        let center = camera.player_pos + camera.player_pos.normalize() * 0.9 * h;
        drops.spawn(BlockId::STONE, center, h);
        for _ in 0..60 {
            assert_eq!(drops.update(1.0 / 60.0, &generator, collider, Some(center), &mut inventory), 0);
        }
        assert_eq!(drops.items().len(), 1);
    }

    /// Une Pierre du Néant posée ne disparaît jamais, brille, et son ramassage est signalé
    #[test]
    fn test_void_stone_stays_glows_and_signals_its_pickup() {
        let generator = PlanetWorldGenerator::new(PlanetDescriptor { seed: 2026, ..Default::default() });
        let mut camera = OrbitCamera::new(6.6 * crate::camera::DEFAULT_RADIUS, crate::camera::DEFAULT_RADIUS, &generator);
        camera.set_terrain(std::sync::Arc::new(herocraft_world::TerrainEdits::new(None)));
        let collider = camera.collider.as_ref().unwrap();
        let h = BlockGeometry::new(crate::camera::DEFAULT_RADIUS as f64).block_height as f32;
        let stone = StoneKind::Whole.item().unwrap();
        let feet = camera.player_pos;
        let up = feet.normalize();
        let (t1, _) = crate::camera::tangent_frame(up);
        let mut drops = DroppedItems::new();
        let mut inventory = Inventory::default();
        drops.place(stone, feet + t1 * 20.0 * h + up * 1.0 * h);
        drops.spawn(BlockId::STONE, feet + t1 * 20.0 * h + up * 1.0 * h, h);

        // Bien après la durée de vie d'un objet ordinaire, la Pierre est toujours là
        for _ in 0..((LIFETIME + 5.0) * 10.0) as usize {
            drops.update(0.1, &generator, collider, None, &mut inventory);
        }
        assert_eq!(drops.items().len(), 1);
        assert_eq!(drops.items()[0].item, stone);
        assert!(drops.take_stone_events().is_empty(), "rien de ramassé");
        let mesh = drops.take_mesh(h, 0.0).unwrap();
        assert!(mesh.vertices.iter().all(|v| v.light == 1.0), "la Pierre luit");

        // Le joueur s'approche : elle est ramassée, et « Pierre obtenue » est signalé une fois
        let near = drops.items()[0].position - t1 * 2.0 * h;
        for _ in 0..60 {
            drops.update(1.0 / 60.0, &generator, collider, Some(near), &mut inventory);
        }
        assert_eq!(inventory.count(stone), 1);
        let events = drops.take_stone_events();
        assert!(matches!(events.as_slice(), [StoneEvent::Obtained { kind: StoneKind::Whole, item, .. }] if *item == stone));
        assert!(drops.take_stone_events().is_empty());
    }

    /// Trop d'objets au sol : le plus ancien disparaît, mais jamais une Pierre
    #[test]
    fn test_void_stone_is_never_evicted() {
        let stone = StoneKind::Whole.item().unwrap();
        let mut drops = DroppedItems::new();
        drops.place(stone, Vec3::X);
        for _ in 0..MAX_ITEMS + 10 {
            drops.lay(BlockId::STONE, Vec3::X);
        }
        assert_eq!(drops.items().len(), MAX_ITEMS);
        assert_eq!(drops.items()[0].item, stone);
    }

    #[test]
    fn test_all_items_have_3d_dropped_meshes_without_gray_cube_fallback() {
        let registry = herocraft_common::items::items();
        let flat = PlanetVertex::pack_texture(block_textures().flat_layer(), 8, 8);
        let center = Vec3::new(0.0, 1000.0, 0.0);
        let (ax, up) = crate::camera::tangent_frame(center.normalize());
        let mut equipment_count = 0usize;
        let mut icon_count = 0usize;
        for sheet in registry.iter() {
            let item = sheet.item();
            let mut mesh = PlanetMesh::default();
            push_icon(&mut mesh, center, ax, up, 1.0, item);
            assert!(!mesh.vertices.is_empty(), "{} : maillage vide", sheet.id);
            assert!(mesh.vertices.iter().all(|v| v.texture == flat), "{} : n'utilise pas flat_layer()", sheet.id);
            if crate::equipment_models::model(item).is_some() {
                equipment_count += 1;
            } else {
                icon_count += 1;
            }
        }
        assert_eq!(equipment_count, 391, "tous les équipements ont leur modèle 3D au sol");
        assert_eq!(icon_count, registry.len() - equipment_count);
    }

    #[test]
    fn test_equipment_and_icon_drops_have_valid_geometry_and_lighting() {
        let registry = herocraft_common::items::items();
        let flat = PlanetVertex::pack_texture(block_textures().flat_layer(), 8, 8);
        let center = Vec3::new(0.0, 1000.0, 0.0);
        let (ax, up) = crate::camera::tangent_frame(center.normalize());
        for (id, expected_light) in [
            ("steelSword", 0.0),
            ("ironPlateHelmet", 0.0),
            ("ironPickaxe", 0.0),
            ("ironShield", 0.0),
            ("fibre", 0.0),
            ("oursTotem", 0.0),
            ("voidStone", 1.0),
        ] {
            let item = registry.find(id).unwrap_or_else(|| panic!("{id} introuvable"));
            let mut mesh = PlanetMesh::default();
            push_icon(&mut mesh, center, ax, up, 1.0, item);
            assert!(mesh.vertices.len() > 24, "{id} doit être plus riche qu'un simple cube ({})", mesh.vertices.len());
            assert_eq!(mesh.indices.len() % 3, 0);
            for v in &mesh.vertices {
                assert_eq!(v.texture, flat);
                assert_eq!(v.light, expected_light);
                assert!((Vec3::from_array(v.normal).length() - 1.0).abs() < 1e-4);
            }
        }
    }
}
