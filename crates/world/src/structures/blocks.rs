use herocraft_common::BlockId;

use super::geometry::Side;

/// Blocs des structures, résolus une fois par identifiant de fiche (`assets/blocks/`)
pub mod block {
    use std::sync::OnceLock;

    use herocraft_common::{BlockId, blocks};

    pub const STONE: BlockId = BlockId::STONE;
    pub const WATER: BlockId = BlockId::WATER;
    pub const DIRT: BlockId = BlockId::DIRT;
    pub const GRASS: BlockId = BlockId::GRASS;
    pub const SAND: BlockId = BlockId::SAND;
    pub const OAK_LOG: BlockId = BlockId::WOOD;

    pub struct StructureBlocks {
        pub birch_log: BlockId,
        pub pine_log: BlockId,
        pub furnace: BlockId,
        pub workbench: BlockId,
        pub brick: BlockId,
        pub white_brick: BlockId,
        pub glass: BlockId,
        pub cut_stone: BlockId,
        pub plank: BlockId,
        pub wood_panel: BlockId,
        pub wheat: BlockId,
        pub carrot: BlockId,
        pub squash: BlockId,
        pub potato: BlockId,
        pub farmland: BlockId,
        pub ladder: BlockId,
        pub torch: BlockId,
        pub cobble: BlockId,
        pub gravel: BlockId,
        pub hard_stone: BlockId,
        pub plank_slab: BlockId,
        pub plank_stairs: BlockId,
        pub cobble_slab: BlockId,
        pub cobble_stairs: BlockId,
        pub brick_slab: BlockId,
        pub brick_stairs: BlockId,
        pub green_leaf: BlockId,
        pub dark_leaf: BlockId,
        pub light_leaf: BlockId,
        pub flint_brick: BlockId,
        pub glowbell_bloom: BlockId,
        pub basalt: BlockId,
        pub oak_fence: BlockId,
        pub birch_fence: BlockId,
        pub cut_stone_fence: BlockId,
        pub silver_fence: BlockId,
        pub lantern: BlockId,
        // Ornements : l'aspect des métaux et du cristal, sans leur valeur. Cassés, ils ne donnent
        // qu'eux-mêmes et aucune recette ne les refond en lingots ni en minerai : piller une ville ne
        // rapporte ni or, ni mithril, ni cristal.
        pub bronze_trim: BlockId,
        pub silver_trim: BlockId,
        pub gilding: BlockId,
        /// Runes dorées gravées au sol, en cercle autour de la mosaïque des temples en ruine
        pub golden_rune: BlockId,
        pub iron_trim: BlockId,
        pub cut_crystal: BlockId,
        // Sols et matériaux des villages des races sans ville
        pub peat: BlockId,
        pub void_rock: BlockId,
        pub pine_fence: BlockId,
        pub bronze_fence: BlockId,
    }

    impl StructureBlocks {
        fn resolve() -> Self {
            let reg = blocks();
            let find = |id: &str| {
                reg.find(id).unwrap_or_else(|| {
                    log::warn!("Bloc de structure « {id} » introuvable dans assets/blocks/");
                    BlockId::AIR
                })
            };
            Self {
                birch_log: find("birchTrunk"),
                pine_log: find("pineTrunk"),
                furnace: find("furnace"),
                workbench: find("workbench"),
                brick: find("brick"),
                white_brick: find("brickWhitewashed"),
                glass: find("glass"),
                cut_stone: find("hardStoneCut"),
                plank: find("plank"),
                wood_panel: find("woodPanel"),
                wheat: find("bleStade4"),
                carrot: find("carotteStade4"),
                squash: find("courgeStade4"),
                potato: find("pommeDeTerreStade4"),
                farmland: find("terreLabouree"),
                ladder: find("ladder"),
                torch: find("torch"),
                cobble: find("cobbleStone"),
                gravel: find("gravel"),
                hard_stone: find("hardStone"),
                plank_slab: find("plankSlab"),
                plank_stairs: find("plankStairs"),
                cobble_slab: find("cobbleStoneSlab"),
                cobble_stairs: find("cobbleStoneStairs"),
                brick_slab: find("brickSlab"),
                brick_stairs: find("brickStairs"),
                green_leaf: find("greenLeaf"),
                dark_leaf: find("darkLeaf"),
                light_leaf: find("lightLeaf"),
                flint_brick: find("flintBrick"),
                glowbell_bloom: find("glowbellBloom"),
                basalt: find("basalt"),
                oak_fence: find("barriereChene"),
                birch_fence: find("barriereBouleau"),
                cut_stone_fence: find("barrierePierreTaillee"),
                silver_fence: find("barriereMithril"),
                lantern: find("lanterne"),
                bronze_trim: find("ornementBronze"),
                silver_trim: find("ornementMithril"),
                gilding: find("ornementOr"),
                golden_rune: find("runeDoree"),
                iron_trim: find("ornementFer"),
                cut_crystal: find("cristalTaille"),
                peat: find("peat"),
                void_rock: find("voidRock"),
                pine_fence: find("barrierePin"),
                bronze_fence: find("barriereBronze"),
            }
        }

        /// Tous les blocs que posent les structures (pour vérifier qu'ils ont leur fiche)
        pub fn all(&self) -> [(BlockId, &'static str); 52] {
            [
                (DIRT, "dirt"),
                (GRASS, "grass"),
                (SAND, "sand"),
                (self.peat, "peat"),
                (self.void_rock, "voidRock"),
                (self.pine_fence, "barrierePin"),
                (self.bronze_fence, "barriereBronze"),
                (self.lantern, "lanterne"),
                (self.oak_fence, "barriereChene"),
                (self.birch_fence, "barriereBouleau"),
                (self.cut_stone_fence, "barrierePierreTaillee"),
                (self.silver_fence, "barriereMithril"),
                (self.iron_trim, "ornementFer"),
                (STONE, "stone"),
                (WATER, "water"),
                (OAK_LOG, "oakTrunk"),
                (self.cut_crystal, "cristalTaille"),
                (self.birch_log, "birchTrunk"),
                (self.pine_log, "pineTrunk"),
                (self.furnace, "furnace"),
                (self.workbench, "workbench"),
                (self.brick, "brick"),
                (self.white_brick, "brickWhitewashed"),
                (self.glass, "glass"),
                (self.cut_stone, "hardStoneCut"),
                (self.plank, "plank"),
                (self.wood_panel, "woodPanel"),
                (self.wheat, "bleStade4"),
                (self.carrot, "carotteStade4"),
                (self.squash, "courgeStade4"),
                (self.potato, "pommeDeTerreStade4"),
                (self.farmland, "terreLabouree"),
                (self.ladder, "ladder"),
                (self.torch, "torch"),
                (self.cobble, "cobbleStone"),
                (self.gravel, "gravel"),
                (self.hard_stone, "hardStone"),
                (self.plank_slab, "plankSlab"),
                (self.plank_stairs, "plankStairs"),
                (self.cobble_slab, "cobbleStoneSlab"),
                (self.cobble_stairs, "cobbleStoneStairs"),
                (self.brick_slab, "brickSlab"),
                (self.brick_stairs, "brickStairs"),
                (self.green_leaf, "greenLeaf"),
                (self.dark_leaf, "darkLeaf"),
                (self.light_leaf, "lightLeaf"),
                (self.bronze_trim, "ornementBronze"),
                (self.flint_brick, "flintBrick"),
                (self.gilding, "ornementOr"),
                (self.silver_trim, "ornementMithril"),
                (self.glowbell_bloom, "glowbellBloom"),
                (self.basalt, "basalt"),
            ]
        }
    }

    static BLOCKS: OnceLock<StructureBlocks> = OnceLock::new();

    #[inline]
    pub fn get() -> &'static StructureBlocks {
        BLOCKS.get_or_init(StructureBlocks::resolve)
    }
}

pub(in crate::structures) use block::get as b;

/// Le bloc `b` tourné : escalier ou échelle dont le dos (la marche haute, la plaque) regarde `back`
pub(in crate::structures) fn facing(b: BlockId, back: Side) -> BlockId {
    // Variantes horizontales d'une forme (`BlockRotation::Horizontal`) : dos en +Z, -X, -Z, +X
    let rotation: u16 = match back {
        Side::South => 0,
        Side::West => 1,
        Side::North => 2,
        Side::East => 3,
    };
    BlockId(b.0 | (rotation << BlockId::ROTATION_SHIFT))
}

/// Pan de toit : l'escalier `id` tourné vers `back`, ou `id` tel quel si ce n'est pas un escalier
/// (toit de feuillage des Elfes des bois)
pub(in crate::structures) fn roofing(id: BlockId, back: Side) -> BlockId {
    if [b().plank_stairs, b().cobble_stairs, b().brick_stairs].contains(&id) { facing(id, back) } else { id }
}
