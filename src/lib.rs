//! Main entry point for the Hostile Neural Networks Horizon mod (`MIT`).

pub mod machines;
pub mod models;

use mod_api::{
    Block, BlocksEvent, Command, EntityInteractEvent, Flow, Hooks, HostSide, Identifier,
    InteractionResult, Item, ItemPart, ItemStack, ItemTooltipEvent, ItemsEvent, MobDiedEvent,
    ModContainer, ModEnergyBuffer, RegisterCommandsEvent, Registrar, RegistrationContext,
    RunModCommandEvent, ServerHost, Text, UseItemEvent,
};

use machines::{LootFabricatorPart, SimulationChamberPart};
use models::{
    BLOCK_LOOT_FABRICATOR, BLOCK_SIMULATION_CHAMBER, ITEM_BLANK_DATA_MODEL, ITEM_DEEP_LEARNER,
    ITEM_END_PREDICTION, ITEM_NETHER_PREDICTION, ITEM_OVERWORLD_PREDICTION, ITEM_PREDICTION_MATRIX,
    MACHINE_ENERGY_CAPACITY, MACHINE_ENERGY_MAX_INSERT, MOBS, MOD_ID, ModelTier, TierConfig,
    mob_index_by_entity_id, mob_index_by_model_item, mob_index_by_prediction_item, read_model_data,
    write_model_data,
};

fn format_model_status(idx: usize, kills: u32) -> String {
    let mob = &MOBS[idx];
    let cfg = TierConfig::default();
    let tier = ModelTier::from_data(kills, cfg);
    let next_str = match tier.next_threshold(cfg) {
        Some(n) => format!(" ({kills}/{n})"),
        None => format!(" ({kills}, MAX)"),
    };
    format!(
        "{}{} §7- {}{} §8[{:.1}%]",
        tier.format_code(),
        mob.name,
        tier.name(),
        next_str,
        tier.accuracy_percent()
    )
}

pub struct DeepLearnerPart;

#[mod_api::horizon_part]
impl ItemPart for DeepLearnerPart {
    fn use_item(&self, host: HostSide<'_>, event: &mut UseItemEvent<'_>) -> Option<InteractionResult> {
        let server = match host {
            HostSide::Server(s) => s,
            HostSide::Client(_) => return Some(InteractionResult::Success),
        };
        let player = server.player(event.player)?;
        let mut found = Vec::new();
        if let Some(slots) = player.inventory_slots(server) {
            for (_slot, st) in slots {
                if let Some(mob_idx) = mob_index_by_model_item(&st.item().id(server)) {
                    found.push((mob_idx, read_model_data(&st)));
                }
            }
        }
        let _ = player.tell(server, Text::literal("§b[Deep Learner] §fModel Status:"));
        if found.is_empty() {
            let _ = player.tell(
                server,
                Text::literal(
                    "§7  No Data Models in inventory. Craft one or right-click a mob with a Blank Data Model.",
                ),
            );
        } else {
            for (idx, kills) in found {
                let _ = player.tell(server, Text::literal(format!("  {}", format_model_status(idx, kills))));
            }
        }
        Some(InteractionResult::Consume)
    }
}

#[derive(Default)]
pub struct HostileNeuralNetworks;

#[mod_api::horizon_mod]
impl Hooks for HostileNeuralNetworks {
    fn register(&self, r: &mut dyn Registrar, _cx: &RegistrationContext) {
        // Simulation Chamber block entity, 4-slot container, and 100,000 FE buffer.
        let sim_be = r
            .block_entity_type("simulation_chamber")
            .blocks(&[BLOCK_SIMULATION_CHAMBER])
            .build();
        let _ = r.block_entity_part(&sim_be, SimulationChamberPart);
        let sim_key = r.block_key(BLOCK_SIMULATION_CHAMBER);
        r.block_container(
            &sim_key,
            ModContainer {
                slots: 4,
                faces: [
                    vec![2, 3], // Down: outputs
                    vec![0, 1], // Up: inputs
                    vec![0, 1], // North: inputs
                    vec![0, 1], // South: inputs
                    vec![0, 1], // West: inputs
                    vec![0, 1], // East: inputs
                ],
                inputs: vec![0, 1],
                outputs: vec![2, 3],
                menu: Some("hostile_neural_networks:simulation_chamber".to_owned()),
            },
        );
        r.block_energy(
            &sim_key,
            ModEnergyBuffer {
                capacity: MACHINE_ENERGY_CAPACITY as i32,
                max_insert: MACHINE_ENERGY_MAX_INSERT as i32,
                max_extract: 0,
                insert_faces: [true; 6],
                extract_faces: [false; 6],
            },
        );

        // Loot Fabricator block entity, 5-slot container, and 100,000 FE buffer.
        let fab_be = r
            .block_entity_type("loot_fabricator")
            .blocks(&[BLOCK_LOOT_FABRICATOR])
            .build();
        let _ = r.block_entity_part(&fab_be, LootFabricatorPart);
        let fab_key = r.block_key(BLOCK_LOOT_FABRICATOR);
        r.block_container(
            &fab_key,
            ModContainer {
                slots: 5,
                faces: [
                    vec![1, 2, 3, 4], // Down: outputs
                    vec![0],          // Up: prediction input
                    vec![0],          // North
                    vec![0],          // South
                    vec![0],          // West
                    vec![0],          // East
                ],
                inputs: vec![0],
                outputs: vec![1, 2, 3, 4],
                menu: Some("hostile_neural_networks:loot_fabricator".to_owned()),
            },
        );
        r.block_energy(
            &fab_key,
            ModEnergyBuffer {
                capacity: MACHINE_ENERGY_CAPACITY as i32,
                max_insert: MACHINE_ENERGY_MAX_INSERT as i32,
                max_extract: 0,
                insert_faces: [true; 6],
                extract_faces: [false; 6],
            },
        );

        // Deep Learner portable right-click status readout.
        let dl_key = r.item_key(ITEM_DEEP_LEARNER);
        r.item_part(dl_key, DeepLearnerPart);
    }

    fn blocks(&self, _cx: &RegistrationContext, event: &mut BlocksEvent<'_>) {
        for id in [BLOCK_SIMULATION_CHAMBER, BLOCK_LOOT_FABRICATOR] {
            let mut block = Block::new(id, "minecraft:iron_block");
            block.properties.hardness = Some(3.5);
            block.properties.explosion_resistance = Some(6.0);
            event.blocks.push(block);
        }
    }

    fn items(&self, _cx: &RegistrationContext, event: &mut ItemsEvent<'_>) {
        let base_items = [
            (ITEM_BLANK_DATA_MODEL, 16),
            (ITEM_PREDICTION_MATRIX, 64),
            (ITEM_DEEP_LEARNER, 1),
            (ITEM_OVERWORLD_PREDICTION, 64),
            (ITEM_NETHER_PREDICTION, 64),
            (ITEM_END_PREDICTION, 64),
        ];
        for (id, max_stack) in base_items {
            let mut item = Item::new(id, "minecraft:paper");
            item.max_stack_size = Some(max_stack);
            event.items.push(item);
        }

        for mob in MOBS {
            let mut model_item = Item::new(mob.model_item_id(), "minecraft:paper");
            model_item.max_stack_size = Some(1);
            event.items.push(model_item);

            let mut pred_item = Item::new(mob.prediction_item_id(), "minecraft:paper");
            pred_item.max_stack_size = Some(64);
            event.items.push(pred_item);
        }
    }

    fn entity_interact(
        &self,
        host: HostSide<'_>,
        event: &mut EntityInteractEvent<'_>,
    ) -> Option<InteractionResult> {
        let stack = event.stack?;
        let mob_idx = mob_index_by_entity_id(event.kind)?;
        let mob = &MOBS[mob_idx];

        let server = match host {
            HostSide::Server(s) => {
                if stack.item().id(s) != ITEM_BLANK_DATA_MODEL {
                    return None;
                }
                s
            }
            HostSide::Client(c) => {
                if stack.item().id(c) != ITEM_BLANK_DATA_MODEL {
                    return None;
                }
                return Some(InteractionResult::Success);
            }
        };

        let player = server.players().acting_player()?;
        let model_id = mob.model_item_id();
        let Ok(ident) = Identifier::parse(&model_id) else {
            return None;
        };
        let key = server.item_key(&ident)?;
        let mut new_model = ItemStack::new(key, 1)?;
        write_model_data(&mut new_model, 0);

        // Consume one Blank Data Model from the interacting hand and give the attuned Data Model.
        let hand_slot = match event.hand {
            mod_api::Hand::Main => player.selected_slot(server).unwrap_or(0) as u32,
            mod_api::Hand::Off => 40,
        };
        let count = stack.count();
        if count <= 1 {
            let _ = player.set_inventory_slot(server, hand_slot, Some(new_model));
        } else {
            let mut remainder = stack.clone();
            let _ = remainder.set_count(count - 1);
            let _ = player.set_inventory_slot(server, hand_slot, Some(remainder));
            let _ = player.give_stack(server, new_model);
        }

        let _ = player.tell(
            server,
            Text::literal(format!("§b[HNN] §fAttuned Data Model: §a{}", mob.name)),
        );
        Some(InteractionResult::SuccessServer)
    }

    fn mob_died(&self, host: &mut dyn ServerHost, event: &mut MobDiedEvent<'_>) {
        if event.killer == 0 {
            return;
        }
        let Some(mob_idx) = mob_index_by_entity_id(event.kind) else {
            return;
        };
        let killer_id = event.killer;
        let player = host
            .players()
            .server_players()
            .into_iter()
            .find(|p| p.entity().id() == killer_id);
        let Some(player) = player else {
            return;
        };

        let mut has_deep_learner = false;
        let mut model_slots = Vec::new();
        if let Some(slots) = player.inventory_slots(host) {
            for (slot, st) in slots {
                let item_id = st.item().id(host);
                if item_id == ITEM_DEEP_LEARNER {
                    has_deep_learner = true;
                } else if mob_index_by_model_item(&item_id) == Some(mob_idx) {
                    model_slots.push((slot, st));
                }
            }
        }

        if model_slots.is_empty() {
            return;
        }

        let gain = if has_deep_learner { 2 } else { 1 };
        let cfg = TierConfig::default();
        let mob = &MOBS[mob_idx];
        for (slot, mut st) in model_slots {
            let old_kills = read_model_data(&st);
            let old_tier = ModelTier::from_data(old_kills, cfg);
            let new_kills = old_kills.saturating_add(gain);
            let new_tier = ModelTier::from_data(new_kills, cfg);
            write_model_data(&mut st, new_kills);
            let _ = player.set_inventory_slot(host, slot, Some(st));
            if new_tier > old_tier {
                let _ = player.tell(
                    host,
                    Text::literal(format!(
                        "§b[HNN] §a{} Data Model §fupgraded to {}{}§f!",
                        mob.name,
                        new_tier.format_code(),
                        new_tier.name()
                    )),
                );
            }
        }
    }

    fn item_tooltip(&self, host: &dyn mod_api::ClientHost, event: &mut ItemTooltipEvent<'_>) {
        let id = event.stack.item().id(host);
        if id == ITEM_BLANK_DATA_MODEL {
            event.lines.push((
                Text::literal("Right-click a supported mob to attune"),
                0xFF94_A3B8,
            ));
            event.lines.push((
                Text::literal("or craft with a signature mob drop."),
                0xFF94_A3B8,
            ));
        } else if id == ITEM_DEEP_LEARNER {
            event.lines.push((
                Text::literal("Carry to double mob model data gain"),
                0xFF38_BDF8,
            ));
            event.lines.push((
                Text::literal("Right-click to view model status."),
                0xFF94_A3B8,
            ));
        } else if let Some(idx) = mob_index_by_model_item(&id) {
            let mob = &MOBS[idx];
            let kills = read_model_data(event.stack);
            let cfg = TierConfig::default();
            let tier = ModelTier::from_data(kills, cfg);
            event.lines.push((
                Text::literal(format!("Tier: {} ({:.1}%)", tier.name(), tier.accuracy_percent())),
                tier.color_argb(),
            ));
            let progress = match tier.next_threshold(cfg) {
                Some(n) => format!("Data: {kills} / {n}"),
                None => format!("Data: {kills} (MAX)"),
            };
            event.lines.push((Text::literal(progress), 0xFFCB_D5E1));
            event.lines.push((
                Text::literal(format!("Sim Cost: {} FE/t ({})", mob.sim_cost_fe_per_tick, mob.dimension_label())),
                0xFF64_748B,
            ));
        } else if let Some(idx) = mob_index_by_prediction_item(&id) {
            let mob = &MOBS[idx];
            event.lines.push((
                Text::literal(format!("{} Loot Fabricator input", mob.name)),
                0xFFC8_3CF0,
            ));
        }
    }

    fn register_commands(&self, _host: &mut dyn ServerHost, event: &mut RegisterCommandsEvent<'_>) {
        event.commands.push(Command::new("hnn list"));
    }

    fn run_mod_command(&self, host: &mut dyn ServerHost, event: &mut RunModCommandEvent<'_>) -> Flow {
        let literals = &event.command.literals;
        if literals.first().map(String::as_str) != Some("hnn") {
            return Flow::Continue;
        }
        let Some(player) = event.command.player() else {
            return Flow::Cancel;
        };
        if literals.get(1).map(String::as_str) == Some("list") {
            let _ = player.tell(host, Text::literal(format!("§b[{MOD_ID}] §f14 Supported Data Models:")));
            for mob in MOBS {
                let _ = player.tell(
                    host,
                    Text::literal(format!(
                        "§7- §f{} §8({} FE/t, {})",
                        mob.name,
                        mob.sim_cost_fe_per_tick,
                        mob.dimension_label()
                    )),
                );
            }
        } else {
            let _ = player.tell(host, Text::literal("Usage: /hnn list"));
        }
        Flow::Cancel
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use models::{consume_energy, mob_by_index, roll_prediction_success};

    #[test]
    fn all_14_mobs_present_with_valid_tables_and_loot() {
        assert_eq!(MOBS.len(), 14);
        let expected = [
            "zombie",
            "skeleton",
            "creeper",
            "spider",
            "slime",
            "witch",
            "enderman",
            "blaze",
            "ghast",
            "wither_skeleton",
            "guardian",
            "shulker",
            "wither",
            "ender_dragon",
        ];
        for (i, id) in expected.iter().enumerate() {
            let mob = mob_by_index(i).expect("mob exists");
            assert_eq!(mob.id, *id);
            assert!(mob.sim_cost_fe_per_tick >= 256 && mob.sim_cost_fe_per_tick <= 2560);
            assert!((3..=4).contains(&mob.loot.len()));
            assert_eq!(mob_index_by_model_item(&mob.model_item_id()), Some(i));
            assert_eq!(mob_index_by_prediction_item(&mob.prediction_item_id()), Some(i));
            assert_eq!(mob_index_by_entity_id(mob.entity_id), Some(i));
            // Ender dragon must never yield dragon_egg.
            if mob.id == "ender_dragon" {
                assert!(mob.loot.iter().all(|l| l.item_id != "minecraft:dragon_egg"));
            }
        }
        assert_eq!(MOBS[12].loot[0].item_id, "minecraft:nether_star");
    }

    #[test]
    fn tier_progression_and_accuracy_math() {
        let cfg = TierConfig::default();
        assert_eq!(ModelTier::from_data(0, cfg), ModelTier::Faulty);
        assert_eq!(ModelTier::from_data(5, cfg), ModelTier::Faulty);
        assert_eq!(ModelTier::from_data(6, cfg), ModelTier::Basic);
        assert_eq!(ModelTier::from_data(53, cfg), ModelTier::Basic);
        assert_eq!(ModelTier::from_data(54, cfg), ModelTier::Advanced);
        assert_eq!(ModelTier::from_data(353, cfg), ModelTier::Advanced);
        assert_eq!(ModelTier::from_data(354, cfg), ModelTier::Superior);
        assert_eq!(ModelTier::from_data(1253, cfg), ModelTier::Superior);
        assert_eq!(ModelTier::from_data(1254, cfg), ModelTier::SelfAware);
        assert_eq!(ModelTier::from_data(99_999, cfg), ModelTier::SelfAware);

        assert_eq!(ModelTier::Faulty.accuracy_percent(), 0.0);
        assert_eq!(ModelTier::Basic.accuracy_percent(), 5.0);
        assert_eq!(ModelTier::Advanced.accuracy_percent(), 22.0);
        assert_eq!(ModelTier::Superior.accuracy_percent(), 65.0);
        assert_eq!(ModelTier::SelfAware.accuracy_percent(), 99.5);
    }

    #[test]
    fn prediction_rolls_follow_tier_accuracy() {
        let mut seed = 12345u64;
        for _ in 0..500 {
            assert!(!roll_prediction_success(ModelTier::Faulty, &mut seed));
        }
        let mut hits = 0u32;
        for _ in 0..10_000 {
            if roll_prediction_success(ModelTier::SelfAware, &mut seed) {
                hits += 1;
            }
        }
        assert!(hits > 9_850 && hits <= 10_000, "unexpected self-aware hits: {hits}");
    }

    #[test]
    fn energy_consumption_respects_buffer() {
        assert_eq!(consume_energy(1000, 256), Some(744));
        assert_eq!(consume_energy(256, 256), Some(0));
        assert_eq!(consume_energy(255, 256), None);
        assert_eq!(consume_energy(0, 2560), None);
    }
}
