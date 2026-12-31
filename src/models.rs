//! Core domain data, tier progression math, loot selectors, and NBT helpers
//! for Hostile Neural Networks.

use mod_api::{Compound, Host, ItemStack, Tag};

pub const MOD_ID: &str = "hostile_neural_networks";

pub const ITEM_BLANK_DATA_MODEL: &str = "hostile_neural_networks:blank_data_model";
pub const ITEM_PREDICTION_MATRIX: &str = "hostile_neural_networks:prediction_matrix";
pub const ITEM_DEEP_LEARNER: &str = "hostile_neural_networks:deep_learner";

pub const ITEM_OVERWORLD_PREDICTION: &str = "hostile_neural_networks:overworld_prediction";
pub const ITEM_NETHER_PREDICTION: &str = "hostile_neural_networks:nether_prediction";
pub const ITEM_END_PREDICTION: &str = "hostile_neural_networks:end_prediction";

pub const BLOCK_SIMULATION_CHAMBER: &str = "hostile_neural_networks:simulation_chamber";
pub const BLOCK_LOOT_FABRICATOR: &str = "hostile_neural_networks:loot_fabricator";

pub const NBT_HNN_DATA: &str = "hnn_data";
pub const CUSTOM_DATA_COMPONENT: &str = "minecraft:custom_data";

pub const SIMULATION_TICKS: u32 = 300;
pub const FABRICATION_TICKS: u32 = 60;
pub const FABRICATOR_FE_PER_TICK: u32 = 256;
pub const MACHINE_ENERGY_CAPACITY: u32 = 100_000;
pub const MACHINE_ENERGY_MAX_INSERT: u32 = 8_000;

/// Configurable kill thresholds for Data Model tiers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TierConfig {
    pub basic_min: u32,
    pub advanced_min: u32,
    pub superior_min: u32,
    pub self_aware_min: u32,
}

impl Default for TierConfig {
    fn default() -> Self {
        Self {
            basic_min: 6,
            advanced_min: 54,
            superior_min: 354,
            self_aware_min: 1254,
        }
    }
}

/// The five accuracy tiers of a Data Model.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[repr(u8)]
pub enum ModelTier {
    Faulty = 0,
    Basic = 1,
    Advanced = 2,
    Superior = 3,
    SelfAware = 4,
}

impl ModelTier {
    pub fn from_index(idx: i32) -> Self {
        match idx {
            1 => Self::Basic,
            2 => Self::Advanced,
            3 => Self::Superior,
            4 => Self::SelfAware,
            _ => Self::Faulty,
        }
    }

    pub fn from_data(data: u32, cfg: TierConfig) -> Self {
        if data >= cfg.self_aware_min {
            Self::SelfAware
        } else if data >= cfg.superior_min {
            Self::Superior
        } else if data >= cfg.advanced_min {
            Self::Advanced
        } else if data >= cfg.basic_min {
            Self::Basic
        } else {
            Self::Faulty
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Faulty => "Faulty",
            Self::Basic => "Basic",
            Self::Advanced => "Advanced",
            Self::Superior => "Superior",
            Self::SelfAware => "Self Aware",
        }
    }

    /// Success probability in percent (0.0 to 100.0).
    pub fn accuracy_percent(self) -> f32 {
        match self {
            Self::Faulty => 0.0,
            Self::Basic => 5.0,
            Self::Advanced => 22.0,
            Self::Superior => 65.0,
            Self::SelfAware => 99.5,
        }
    }

    /// Success probability in tenths of a percent (`0`..=`1000`).
    pub fn accuracy_permille(self) -> u32 {
        match self {
            Self::Faulty => 0,
            Self::Basic => 50,
            Self::Advanced => 220,
            Self::Superior => 650,
            Self::SelfAware => 995,
        }
    }

    pub fn color_argb(self) -> u32 {
        match self {
            Self::Faulty => 0xFF9E_9E9E,
            Self::Basic => 0xFF66_BB6A,
            Self::Advanced => 0xFF29_B6F6,
            Self::Superior => 0xFFBA_68C8,
            Self::SelfAware => 0xFFFF_B74D,
        }
    }

    pub fn format_code(self) -> &'static str {
        match self {
            Self::Faulty => "§7",
            Self::Basic => "§a",
            Self::Advanced => "§b",
            Self::Superior => "§d",
            Self::SelfAware => "§6",
        }
    }

    pub fn next_threshold(self, cfg: TierConfig) -> Option<u32> {
        match self {
            Self::Faulty => Some(cfg.basic_min),
            Self::Basic => Some(cfg.advanced_min),
            Self::Advanced => Some(cfg.superior_min),
            Self::Superior => Some(cfg.self_aware_min),
            Self::SelfAware => None,
        }
    }
}

/// One selectable output from a Loot Fabricator for a given mob prediction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LootOption {
    pub item_id: &'static str,
    pub count: u32,
    pub label: &'static str,
}

/// Definition of one of the 14 supported mobs.
#[derive(Clone, Copy, Debug)]
pub struct MobDef {
    pub id: &'static str,
    pub name: &'static str,
    pub entity_id: &'static str,
    pub catalyst: &'static str,
    pub generalized_prediction: &'static str,
    pub sim_cost_fe_per_tick: u32,
    pub loot: &'static [LootOption],
    pub accent_rgb: [u8; 3],
}

impl MobDef {
    pub fn model_item_id(&self) -> String {
        format!("{MOD_ID}:data_model_{}", self.id)
    }

    pub fn prediction_item_id(&self) -> String {
        format!("{MOD_ID}:prediction_{}", self.id)
    }

    pub fn dimension_label(&self) -> &'static str {
        match self.generalized_prediction {
            ITEM_NETHER_PREDICTION => "Nether",
            ITEM_END_PREDICTION => "End",
            _ => "Overworld",
        }
    }
}

pub const MOBS: &[MobDef] = &[
    MobDef {
        id: "zombie",
        name: "Zombie",
        entity_id: "minecraft:zombie",
        catalyst: "minecraft:rotten_flesh",
        generalized_prediction: ITEM_OVERWORLD_PREDICTION,
        sim_cost_fe_per_tick: 256,
        loot: &[
            LootOption { item_id: "minecraft:rotten_flesh", count: 64, label: "Rotten Flesh x64" },
            LootOption { item_id: "minecraft:iron_ingot", count: 16, label: "Iron Ingot x16" },
            LootOption { item_id: "minecraft:carrot", count: 32, label: "Carrot x32" },
            LootOption { item_id: "minecraft:potato", count: 32, label: "Potato x32" },
        ],
        accent_rgb: [0x58, 0x9C, 0x52],
    },
    MobDef {
        id: "skeleton",
        name: "Skeleton",
        entity_id: "minecraft:skeleton",
        catalyst: "minecraft:bone",
        generalized_prediction: ITEM_OVERWORLD_PREDICTION,
        sim_cost_fe_per_tick: 256,
        loot: &[
            LootOption { item_id: "minecraft:bone", count: 64, label: "Bone x64" },
            LootOption { item_id: "minecraft:arrow", count: 64, label: "Arrow x64" },
            LootOption { item_id: "minecraft:skeleton_skull", count: 1, label: "Skeleton Skull x1" },
        ],
        accent_rgb: [0xD6, 0xD8, 0xDE],
    },
    MobDef {
        id: "creeper",
        name: "Creeper",
        entity_id: "minecraft:creeper",
        catalyst: "minecraft:gunpowder",
        generalized_prediction: ITEM_OVERWORLD_PREDICTION,
        sim_cost_fe_per_tick: 256,
        loot: &[
            LootOption { item_id: "minecraft:gunpowder", count: 64, label: "Gunpowder x64" },
            LootOption { item_id: "minecraft:creeper_head", count: 1, label: "Creeper Head x1" },
            LootOption { item_id: "minecraft:tnt", count: 4, label: "TNT x4" },
        ],
        accent_rgb: [0x45, 0xC8, 0x4E],
    },
    MobDef {
        id: "spider",
        name: "Spider",
        entity_id: "minecraft:spider",
        catalyst: "minecraft:spider_eye",
        generalized_prediction: ITEM_OVERWORLD_PREDICTION,
        sim_cost_fe_per_tick: 256,
        loot: &[
            LootOption { item_id: "minecraft:string", count: 64, label: "String x64" },
            LootOption { item_id: "minecraft:spider_eye", count: 16, label: "Spider Eye x16" },
            LootOption { item_id: "minecraft:cobweb", count: 4, label: "Cobweb x4" },
        ],
        accent_rgb: [0xA8, 0x33, 0x3A],
    },
    MobDef {
        id: "slime",
        name: "Slime",
        entity_id: "minecraft:slime",
        catalyst: "minecraft:slime_ball",
        generalized_prediction: ITEM_OVERWORLD_PREDICTION,
        sim_cost_fe_per_tick: 256,
        loot: &[
            LootOption { item_id: "minecraft:slime_ball", count: 32, label: "Slimeball x32" },
            LootOption { item_id: "minecraft:slime_block", count: 4, label: "Slime Block x4" },
            LootOption { item_id: "minecraft:sticky_piston", count: 2, label: "Sticky Piston x2" },
        ],
        accent_rgb: [0x6E, 0xE6, 0x67],
    },
    MobDef {
        id: "witch",
        name: "Witch",
        entity_id: "minecraft:witch",
        catalyst: "minecraft:glass_bottle",
        generalized_prediction: ITEM_OVERWORLD_PREDICTION,
        sim_cost_fe_per_tick: 512,
        loot: &[
            LootOption { item_id: "minecraft:redstone", count: 32, label: "Redstone x32" },
            LootOption { item_id: "minecraft:glowstone_dust", count: 32, label: "Glowstone Dust x32" },
            LootOption { item_id: "minecraft:sugar", count: 32, label: "Sugar x32" },
            LootOption { item_id: "minecraft:glass_bottle", count: 16, label: "Glass Bottle x16" },
        ],
        accent_rgb: [0x9C, 0x46, 0xE0],
    },
    MobDef {
        id: "enderman",
        name: "Enderman",
        entity_id: "minecraft:enderman",
        catalyst: "minecraft:ender_pearl",
        generalized_prediction: ITEM_END_PREDICTION,
        sim_cost_fe_per_tick: 512,
        loot: &[
            LootOption { item_id: "minecraft:ender_pearl", count: 6, label: "Ender Pearl x6" },
            LootOption { item_id: "minecraft:end_stone", count: 32, label: "End Stone x32" },
            LootOption { item_id: "minecraft:chorus_fruit", count: 16, label: "Chorus Fruit x16" },
        ],
        accent_rgb: [0xD9, 0x46, 0xEF],
    },
    MobDef {
        id: "blaze",
        name: "Blaze",
        entity_id: "minecraft:blaze",
        catalyst: "minecraft:blaze_rod",
        generalized_prediction: ITEM_NETHER_PREDICTION,
        sim_cost_fe_per_tick: 512,
        loot: &[
            LootOption { item_id: "minecraft:blaze_rod", count: 10, label: "Blaze Rod x10" },
            LootOption { item_id: "minecraft:glowstone_dust", count: 32, label: "Glowstone Dust x32" },
            LootOption { item_id: "minecraft:magma_cream", count: 8, label: "Magma Cream x8" },
        ],
        accent_rgb: [0xFF, 0xA7, 0x26],
    },
    MobDef {
        id: "ghast",
        name: "Ghast",
        entity_id: "minecraft:ghast",
        catalyst: "minecraft:ghast_tear",
        generalized_prediction: ITEM_NETHER_PREDICTION,
        sim_cost_fe_per_tick: 512,
        loot: &[
            LootOption { item_id: "minecraft:ghast_tear", count: 8, label: "Ghast Tear x8" },
            LootOption { item_id: "minecraft:gunpowder", count: 32, label: "Gunpowder x32" },
            LootOption { item_id: "minecraft:fire_charge", count: 16, label: "Fire Charge x16" },
        ],
        accent_rgb: [0xF1, 0xF5, 0xF9],
    },
    MobDef {
        id: "wither_skeleton",
        name: "Wither Skeleton",
        entity_id: "minecraft:wither_skeleton",
        catalyst: "minecraft:wither_skeleton_skull",
        generalized_prediction: ITEM_NETHER_PREDICTION,
        sim_cost_fe_per_tick: 880,
        loot: &[
            LootOption { item_id: "minecraft:wither_skeleton_skull", count: 1, label: "Wither Skull x1" },
            LootOption { item_id: "minecraft:coal", count: 64, label: "Coal x64" },
            LootOption { item_id: "minecraft:bone", count: 64, label: "Bone x64" },
        ],
        accent_rgb: [0x47, 0x55, 0x69],
    },
    MobDef {
        id: "guardian",
        name: "Guardian",
        entity_id: "minecraft:guardian",
        catalyst: "minecraft:prismarine_shard",
        generalized_prediction: ITEM_OVERWORLD_PREDICTION,
        sim_cost_fe_per_tick: 512,
        loot: &[
            LootOption { item_id: "minecraft:prismarine_shard", count: 32, label: "Prismarine Shard x32" },
            LootOption { item_id: "minecraft:prismarine_crystals", count: 16, label: "Prismarine Crystals x16" },
            LootOption { item_id: "minecraft:cod", count: 16, label: "Raw Cod x16" },
        ],
        accent_rgb: [0x22, 0xD3, 0xEE],
    },
    MobDef {
        id: "shulker",
        name: "Shulker",
        entity_id: "minecraft:shulker",
        catalyst: "minecraft:shulker_shell",
        generalized_prediction: ITEM_END_PREDICTION,
        sim_cost_fe_per_tick: 512,
        loot: &[
            LootOption { item_id: "minecraft:shulker_shell", count: 6, label: "Shulker Shell x6" },
            LootOption { item_id: "minecraft:end_rod", count: 16, label: "End Rod x16" },
            LootOption { item_id: "minecraft:purpur_block", count: 32, label: "Purpur Block x32" },
        ],
        accent_rgb: [0xA8, 0x55, 0xF7],
    },
    MobDef {
        id: "wither",
        name: "Wither",
        entity_id: "minecraft:wither",
        catalyst: "minecraft:nether_star",
        generalized_prediction: ITEM_NETHER_PREDICTION,
        sim_cost_fe_per_tick: 2560,
        loot: &[
            LootOption { item_id: "minecraft:nether_star", count: 1, label: "Nether Star x1" },
            LootOption { item_id: "minecraft:soul_sand", count: 16, label: "Soul Sand x16" },
            LootOption { item_id: "minecraft:wither_rose", count: 4, label: "Wither Rose x4" },
        ],
        accent_rgb: [0x38, 0xBD, 0xF8],
    },
    MobDef {
        id: "ender_dragon",
        name: "Ender Dragon",
        entity_id: "minecraft:ender_dragon",
        catalyst: "minecraft:dragon_breath",
        generalized_prediction: ITEM_END_PREDICTION,
        sim_cost_fe_per_tick: 2560,
        loot: &[
            LootOption { item_id: "minecraft:dragon_breath", count: 16, label: "Dragon's Breath x16" },
            LootOption { item_id: "minecraft:end_crystal", count: 1, label: "End Crystal x1" },
            LootOption { item_id: "minecraft:purpur_block", count: 32, label: "Purpur Block x32" },
        ],
        accent_rgb: [0xEC, 0x48, 0x99],
    },
];

pub fn mob_by_index(idx: usize) -> Option<&'static MobDef> {
    MOBS.get(idx)
}

pub fn mob_index_by_id(short_id: &str) -> Option<usize> {
    MOBS.iter().position(|m| m.id == short_id)
}

pub fn mob_index_by_entity_id(entity_id: &str) -> Option<usize> {
    MOBS.iter().position(|m| m.entity_id == entity_id)
}

pub fn mob_index_by_model_item(item_id: &str) -> Option<usize> {
    let short = item_id.strip_prefix("hostile_neural_networks:data_model_")?;
    mob_index_by_id(short)
}

pub fn mob_index_by_prediction_item(item_id: &str) -> Option<usize> {
    let short = item_id.strip_prefix("hostile_neural_networks:prediction_")?;
    mob_index_by_id(short)
}

/// Read `hnn_data` (kill/simulation count) from an `ItemStack`'s `minecraft:custom_data`.
pub fn read_model_data(stack: &ItemStack) -> u32 {
    let Some(comps) = stack.components() else {
        return 0;
    };
    let Some(Tag::Compound(custom)) = comps.as_nbt().get(&CUSTOM_DATA_COMPONENT.into()) else {
        return 0;
    };
    match custom.get(&NBT_HNN_DATA.into()) {
        Some(Tag::Int(n)) => (*n).max(0) as u32,
        Some(Tag::Long(n)) => (*n).max(0) as u32,
        _ => 0,
    }
}

/// Write `hnn_data` into an `ItemStack`'s `minecraft:custom_data` while preserving other custom keys.
pub fn write_model_data(stack: &mut ItemStack, value: u32) {
    let mut custom = match stack
        .components()
        .and_then(|c| c.as_nbt().get(&CUSTOM_DATA_COMPONENT.into()))
    {
        Some(Tag::Compound(existing)) => existing.clone(),
        _ => Compound::new(),
    };
    custom.insert(NBT_HNN_DATA.into(), Tag::Int(value.min(i32::MAX as u32) as i32));
    let mut patch = Compound::new();
    patch.insert(CUSTOM_DATA_COMPONENT.into(), Tag::Compound(custom));
    let _ = stack.apply_components(&patch);
}

/// Convenience helper returning the `MobDef` index and current `hnn_data` for a model stack.
pub fn inspect_model_stack(host: &dyn Host, stack: &ItemStack) -> Option<(usize, u32)> {
    let id = stack.item().id(host);
    let idx = mob_index_by_model_item(&id)?;
    Some((idx, read_model_data(stack)))
}

/// Deterministic SplitMix64 PRNG for accuracy rolls (kept as `xorshift64` for minimal churn).
pub fn xorshift64(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *state;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Roll whether a simulation of the given tier succeeds in producing a Mob Prediction.
pub fn roll_prediction_success(tier: ModelTier, seed: &mut u64) -> bool {
    let permille = tier.accuracy_permille();
    if permille == 0 {
        return false;
    }
    if permille >= 1000 {
        return true;
    }
    (xorshift64(seed) % 1000) < permille as u64
}

/// Consume `cost` FE from a `ModEnergyBuffer` if it holds at least `cost`, returning `true` on success.
pub fn consume_energy(cur: u32, cost: u32) -> Option<u32> {
    if cur >= cost {
        Some(cur - cost)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accuracy_rolls_well_distributed_for_small_seeds() {
        let mut successes = 0usize;
        let trials = 1000u64;
        for seed in 0..trials {
            let mut s = seed;
            // Basic tier has 50% (500 permille) or similar mid-range accuracy.
            if roll_prediction_success(ModelTier::Basic, &mut s) {
                successes += 1;
            }
        }
        let expected = ModelTier::Basic.accuracy_permille() as usize;
        assert!(
            successes.abs_diff(expected) < 80,
            "expected ~{expected} successes out of {trials}, got {successes}"
        );
    }
}
