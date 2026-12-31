//! FE-powered Simulation Chamber and Loot Fabricator block entities and dark-tech GUIs.

use mod_api::{
    AnalogOutputEvent, BlockEntityPart, BlockEntityTickEvent, BlockEntityTickPostEvent,
    BlockEntityTicksEvent, BlockPart, ClientHost, Compound, Direction, ENERGY, Flow, Host,
    HostTransaction, ITEMS, Identifier, InteractionResult, ItemStack, LevelHost, MenuButtonEvent,
    MenuQuickMoveEvent, Screen, ScreenClickEvent, ScreenDrawEvent, ScreenEvent, ScreenTooltipEvent,
    ServerHost, Tag, UseItemOnEvent, UseWithoutItemEvent, move_resources,
};

use crate::models::{
    FABRICATION_TICKS, FABRICATOR_FE_PER_TICK, ITEM_PREDICTION_MATRIX, MACHINE_ENERGY_CAPACITY,
    MOBS, ModelTier, SIMULATION_TICKS, TierConfig, mob_by_index, mob_index_by_model_item,
    mob_index_by_prediction_item, read_model_data, roll_prediction_success, write_model_data,
};

// ===========================================================================
// Palette (Sleek dark cybernetic navy / cyan / magenta HNN aesthetic)
// ===========================================================================
const COL_BG: u32 = 0xFF0E_1320;
const COL_BG_INNER: u32 = 0xFF14_1B2D;
const COL_BORDER_CYAN: u32 = 0xFF00_D4FF;
const COL_BORDER_MUTED: u32 = 0xFF28_3552;
const COL_ACCENT_MAGENTA: u32 = 0xFFC8_3CF0;
const COL_SLOT_BG: u32 = 0xFF09_0D17;
const COL_SLOT_BORDER: u32 = 0xFF2E_4466;
const COL_TEXT_PRIMARY: u32 = 0xFFE2_E8F0;
const COL_TEXT_MUTED: u32 = 0xFF8B_9BB4;
const COL_TEXT_CYAN: u32 = 0xFF38_BDF8;
const COL_ENERGY_LOW: u32 = 0xFFEF_4444;
const COL_ENERGY_MID: u32 = 0xFF06_B6D4;
const COL_ENERGY_HIGH: u32 = 0xFFC8_3CF0;
const COL_BTN_NORMAL: u32 = 0xFF1A_2438;
const COL_BTN_SELECTED: u32 = 0xFF24_3658;

// ===========================================================================
// Shared NBT / energy / item helpers
// ===========================================================================
const NBT_PROGRESS: &str = "hnn_progress";
const NBT_RNG: &str = "hnn_rng";
const NBT_SELECTED: &str = "hnn_sel";

fn nbt_u32(nbt: &Compound, key: &str) -> u32 {
    match nbt.get(&key.into()) {
        Some(Tag::Int(v)) => (*v).max(0) as u32,
        Some(Tag::Long(v)) => (*v).max(0) as u32,
        _ => 0,
    }
}

fn nbt_u64(nbt: &Compound, key: &str) -> u64 {
    match nbt.get(&key.into()) {
        Some(Tag::Long(v)) => *v as u64,
        Some(Tag::Int(v)) => (*v).max(0) as u64,
        _ => 0,
    }
}

fn write_open_waila_nbt(
    nbt: &mut Compound,
    label: &str,
    progress: u32,
    max_progress: u32,
    color: &str,
    lines: Vec<String>,
) {
    let mut ow = Compound::new();
    if !lines.is_empty() {
        ow.insert(
            "lines".into(),
            Tag::List(lines.into_iter().map(|s| Tag::String(s.as_str().into())).collect()),
        );
    }
    let mut bar = Compound::new();
    bar.insert("label".into(), Tag::String(label.into()));
    bar.insert("value".into(), Tag::Int(progress.min(max_progress) as i32));
    bar.insert("max".into(), Tag::Int(max_progress.max(1) as i32));
    bar.insert("color".into(), Tag::String(color.into()));
    ow.insert("bar".into(), Tag::Compound(bar));
    nbt.insert("open_waila".into(), Tag::Compound(ow));
}

fn pull_neighbor_energy(host: &mut dyn ServerHost, entity: mod_api::BlockEntityRef, max_energy: u32) -> u32 {
    let Some(pos) = entity.position(host) else {
        return 0;
    };
    let Some(level) = entity.level(host) else {
        return 0;
    };
    let self_cap = level.capability(host, &ENERGY, pos, None);
    let mut cur = self_cap
        .as_ref()
        .map(|cap| cap.amount(host).min(max_energy))
        .unwrap_or(0);

    if cur < max_energy {
        let offsets = [
            ([0, -1, 0], Direction::Up),
            ([0, 1, 0], Direction::Down),
            ([0, 0, -1], Direction::South),
            ([0, 0, 1], Direction::North),
            ([-1, 0, 0], Direction::East),
            ([1, 0, 0], Direction::West),
        ];
        for (off, src_face) in offsets {
            let room = max_energy.saturating_sub(cur);
            if room == 0 {
                break;
            }
            let npos = [pos[0] + off[0], pos[1] + off[1], pos[2] + off[2]];
            if let Some(src) = level.capability(host, &ENERGY, npos, Some(src_face)) {
                let want = room.min(8_000);
                let pulled = host
                    .transaction(|host, tx| Ok::<u32, ()>(src.extract(host, tx, want)))
                    .unwrap_or(0);
                if pulled > 0 {
                    if let Some(dst) = self_cap.as_ref() {
                        let stored = host
                            .transaction(|host, tx| Ok::<u32, ()>(dst.insert(host, tx, pulled)))
                            .unwrap_or(0);
                        cur = cur.saturating_add(stored).min(max_energy);
                    } else {
                        cur = cur.saturating_add(pulled).min(max_energy);
                    }
                }
            }
        }
    }
    cur
}

fn try_extract_energy(host: &mut dyn ServerHost, entity: mod_api::BlockEntityRef, amount: u32) -> bool {
    let Some(pos) = entity.position(host) else {
        return false;
    };
    let Some(level) = entity.level(host) else {
        return false;
    };
    let Some(cap) = level.capability(host, &ENERGY, pos, None) else {
        return false;
    };
    if cap.amount(host) < amount {
        return false;
    }
    let extracted = host
        .transaction(|host, tx| Ok::<u32, ()>(cap.extract(host, tx, amount)))
        .unwrap_or(0);
    extracted >= amount
}

fn read_energy_from_entity(host: &mut dyn ServerHost, entity: mod_api::BlockEntityRef) -> u32 {
    let Some(pos) = entity.position(host) else {
        return 0;
    };
    let Some(level) = entity.level(host) else {
        return 0;
    };
    level
        .capability(host, &ENERGY, pos, None)
        .map(|cap| cap.amount(host))
        .unwrap_or(0)
}

fn can_add_item(host: &dyn Host, slot: &Option<ItemStack>, item_id: &str, count: u32) -> bool {
    match slot {
        None => count <= 64,
        Some(existing) => existing.item().id(host) == item_id && existing.count() + count <= 64,
    }
}

fn add_item_to_slot(host: &dyn Host, slot: &mut Option<ItemStack>, item_id: &str, count: u32) -> bool {
    if count == 0 {
        return true;
    }
    let Ok(ident) = Identifier::parse(item_id) else {
        return false;
    };
    let Some(key) = host.item_key(&ident) else {
        return false;
    };
    match slot {
        None => {
            *slot = ItemStack::new(key, count.min(64));
            slot.is_some()
        }
        Some(existing) => {
            if existing.item().id(host) == item_id && existing.count() + count <= 64 {
                let _ = existing.set_count(existing.count() + count);
                true
            } else {
                false
            }
        }
    }
}

fn insert_into_output_range(
    host: &dyn Host,
    items: &mut [Option<ItemStack>],
    start: usize,
    item_id: &str,
    mut count: u32,
) -> bool {
    // Check if there is enough room first (transactional feel).
    let mut room = 0u32;
    for slot in items.iter().skip(start) {
        match slot {
            None => room += 64,
            Some(st) if st.item().id(host) == item_id => room += 64u32.saturating_sub(st.count()),
            _ => {}
        }
    }
    if room < count {
        return false;
    }
    for slot in items.iter_mut().skip(start) {
        if count == 0 {
            break;
        }
        if let Some(st) = slot.as_mut()
            && st.item().id(host) == item_id
            && st.count() < 64
        {
            let add = (64 - st.count()).min(count);
            let _ = st.set_count(st.count() + add);
            count -= add;
        }
    }
    for slot in items.iter_mut().skip(start) {
        if count == 0 {
            break;
        }
        if slot.is_none() {
            let add = count.min(64);
            let _ = add_item_to_slot(host, slot, item_id, add);
            count -= add;
        }
    }
    count == 0
}

fn pack_energy_permille(energy: u32) -> i32 {
    if MACHINE_ENERGY_CAPACITY == 0 {
        return 0;
    }
    ((energy as u64 * 1000) / MACHINE_ENERGY_CAPACITY as u64).min(1000) as i32
}

fn unpack_energy_permille(permille: i32) -> u32 {
    let p = permille.clamp(0, 1000) as u64;
    ((p * MACHINE_ENERGY_CAPACITY as u64) / 1000) as u32
}

fn draw_panel(event: &mut ScreenDrawEvent<'_>, w: f32, h: f32, title: &str) {
    let [ox, oy] = event.origin;
    event.draw.fill([ox, oy, w, h], COL_BORDER_CYAN);
    event.draw.fill([ox + 1.0, oy + 1.0, w - 2.0, h - 2.0], COL_BG);
    event.draw.fill([ox + 4.0, oy + 18.0, w - 8.0, 1.0], COL_BORDER_MUTED);
    event.draw.text(title, [ox + 8.0, oy + 6.0], COL_TEXT_CYAN, true);
}

fn draw_slot_box(event: &mut ScreenDrawEvent<'_>, x: f32, y: f32) {
    let [ox, oy] = event.origin;
    // Crisp recessed cybernetic slot frame (outer border + top/left shadow + bottom/right highlight).
    event.draw.fill([ox + x - 1.0, oy + y - 1.0, 18.0, 18.0], 0xFF06_0911);
    event.draw.fill([ox + x, oy + y + 16.0, 17.0, 1.0], COL_SLOT_BORDER);
    event.draw.fill([ox + x + 16.0, oy + y, 1.0, 17.0], COL_SLOT_BORDER);
    event.draw.fill([ox + x, oy + y, 16.0, 16.0], COL_SLOT_BG);
}

fn draw_player_inventory(event: &mut ScreenDrawEvent<'_>, inv_x: f32, inv_y: f32) {
    let [ox, oy] = event.origin;
    // Main 3x9 inventory tray + slots
    event.draw.fill([ox + inv_x - 3.0, oy + inv_y - 3.0, 166.0, 80.0], COL_BG_INNER);
    event.draw.fill([ox + inv_x - 3.0, oy + inv_y - 3.0, 166.0, 1.0], COL_BORDER_MUTED);
    for row in 0..3 {
        for col in 0..9 {
            let sx = inv_x + col as f32 * 18.0;
            let sy = inv_y + row as f32 * 18.0;
            draw_slot_box(event, sx, sy);
        }
    }
    // Hotbar 1x9 row (4px separator matching vanilla container layout)
    let hotbar_y = inv_y + 58.0;
    for col in 0..9 {
        let sx = inv_x + col as f32 * 18.0;
        draw_slot_box(event, sx, hotbar_y);
    }
}

fn draw_energy_bar(event: &mut ScreenDrawEvent<'_>, x: f32, y: f32, w: f32, h: f32, cur: u32, max: u32) {
    let [ox, oy] = event.origin;
    let frac = if max == 0 { 0.0 } else { (cur as f32 / max as f32).clamp(0.0, 1.0) };
    event.draw.fill([ox + x, oy + y, w, h], COL_SLOT_BORDER);
    event.draw.fill([ox + x + 1.0, oy + y + 1.0, w - 2.0, h - 2.0], COL_SLOT_BG);
    let inner_h = h - 2.0;
    let fill_h = (inner_h * frac).round();
    if fill_h > 0.0 {
        let color = if frac < 0.2 {
            COL_ENERGY_LOW
        } else if frac < 0.65 {
            COL_ENERGY_MID
        } else {
            COL_ENERGY_HIGH
        };
        event
            .draw
            .fill([ox + x + 1.0, oy + y + 1.0 + (inner_h - fill_h), w - 2.0, fill_h], color);
    }
}

fn point_in_rect(pt: [f32; 2], rect: [f32; 4]) -> bool {
    pt[0] >= rect[0] && pt[0] <= rect[0] + rect[2] && pt[1] >= rect[1] && pt[1] <= rect[1] + rect[3]
}

// ===========================================================================
// Simulation Chamber
// ===========================================================================
// Slots: 0 = Data Model, 1 = Prediction Matrix, 2 = Generalized Output, 3 = Mob Prediction Output
const SIM_DATA_ENERGY: usize = 0;
const SIM_DATA_PROGRESS: usize = 1;
const SIM_DATA_MODEL_IDX: usize = 2; // -1 if none
const SIM_DATA_TIER_IDX: usize = 3;
const SIM_DATA_MODEL_KILLS: usize = 4;
const SIM_DATA_LEN: usize = 5;

const SIM_SLOTS: usize = 4;
const SIM_W: f32 = 176.0;
const SIM_H: f32 = 176.0;
const SIM_ENERGY_RECT: [f32; 4] = [10.0, 24.0, 12.0, 56.0];
const SIM_PROGRESS_RECT: [f32; 4] = [30.0, 62.0, 114.0, 8.0];

pub struct SimulationChamberPart;

#[mod_api::horizon_part]
impl BlockPart for SimulationChamberPart {
    fn analog_output(&self, level: &dyn LevelHost, event: &mut AnalogOutputEvent) {
        let pos = [event.pos.x, event.pos.y, event.pos.z];
        if let Some(nbt) = level.block_entity_data_at(pos) {
            let p = nbt_u32(&nbt, NBT_PROGRESS);
            event.output = ((p * 15) / SIMULATION_TICKS).clamp(0, 15) as i32;
        }
    }

    fn use_without_item(
        &self,
        host: &mut dyn ServerHost,
        event: &mut UseWithoutItemEvent<'_>,
    ) -> Option<InteractionResult> {
        let player = host.player(event.click.player)?;
        let level = player.level(host)?;
        let be = host.block_entity(level, event.click.pos)?;
        let _ = player.open_menu(host, be);
        Some(InteractionResult::Consume)
    }

    fn use_item_on(
        &self,
        host: &mut dyn ServerHost,
        event: &mut UseItemOnEvent<'_>,
    ) -> Option<InteractionResult> {
        let player = host.player(event.click.player)?;
        let level = player.level(host)?;
        let be = host.block_entity(level, event.click.pos)?;
        let _ = player.open_menu(host, be);
        Some(InteractionResult::Consume)
    }
}

#[mod_api::horizon_part]
impl BlockEntityPart for SimulationChamberPart {
    fn block_entity_ticks(&self, _host: &dyn Host, event: &mut BlockEntityTicksEvent<'_>) {
        event.ticks = true;
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, event: &mut BlockEntityTickEvent<'_>) {
        if event.entity.data.len() < SIM_DATA_LEN {
            event.entity.data.resize(SIM_DATA_LEN, 0);
        }
        if event.entity.items.len() < SIM_SLOTS {
            event.entity.items.resize(SIM_SLOTS, None);
        }

        let pos = event.pos;
        let dim = host.dimension();
        let energy_now = if let Some(level) = host.level(dim)
            && let Some(be) = host.block_entity(level, pos)
        {
            pull_neighbor_energy(host, be, MACHINE_ENERGY_CAPACITY)
        } else {
            0
        };

        let energy_now = energy_now.max(nbt_u32(&event.entity.nbt, "energy"));
        let mut progress = nbt_u32(&event.entity.nbt, NBT_PROGRESS);
        let model_info = event.entity.items[0]
            .as_ref()
            .and_then(|st| {
                let id = st.item().id(host);
                mob_index_by_model_item(&id).map(|idx| (idx, read_model_data(st)))
            });

        let (model_idx_i32, tier_idx_i32, kills_i32) = if let Some((idx, kills)) = model_info {
            let tier = ModelTier::from_data(kills, TierConfig::default());
            let mob = &MOBS[idx];

            let has_matrix = event.entity.items[1]
                .as_ref()
                .is_some_and(|s| s.item().id(host) == ITEM_PREDICTION_MATRIX && s.count() > 0);
            let gen_room = can_add_item(host, &event.entity.items[2], mob.generalized_prediction, 1);
            let pred_id = mob.prediction_item_id();
            let pred_room = can_add_item(host, &event.entity.items[3], &pred_id, 1);

            if has_matrix && gen_room && pred_room {
                let spent = if let Some(level) = host.level(dim)
                    && let Some(be) = host.block_entity(level, pos)
                {
                    try_extract_energy(host, be, mob.sim_cost_fe_per_tick)
                } else {
                    false
                };

                if spent {
                    progress = progress.saturating_add(1);
                    if progress >= SIMULATION_TICKS {
                        progress = 0;

                        // Consume 1 Prediction Matrix.
                        if let Some(matrix) = event.entity.items[1].as_mut() {
                            let c = matrix.count();
                            if c <= 1 {
                                event.entity.items[1] = None;
                            } else {
                                let _ = matrix.set_count(c - 1);
                            }
                        }

                        // Output 1 Generalized Prediction.
                        let _ = add_item_to_slot(
                            host,
                            &mut event.entity.items[2],
                            mob.generalized_prediction,
                            1,
                        );

                        // Roll accuracy for 1 Mob Prediction.
                        let mut seed = nbt_u64(&event.entity.nbt, NBT_RNG);
                        if seed == 0 {
                            seed = (pos[0] as u64).wrapping_mul(31)
                                ^ (pos[1] as u64).wrapping_mul(17)
                                ^ (pos[2] as u64).wrapping_mul(13)
                                ^ (kills as u64).wrapping_add(0x9E37_79B9_7F4A_7C15);
                        }
                        if roll_prediction_success(tier, &mut seed) {
                            let _ = add_item_to_slot(host, &mut event.entity.items[3], &pred_id, 1);
                        }
                        event.entity.nbt.insert(NBT_RNG.into(), Tag::Long(seed as i64));

                        // Automatically increment Data Model's hnn_data by 1.
                        if let Some(model_stack) = event.entity.items[0].as_mut() {
                            let next_kills = kills.saturating_add(1);
                            write_model_data(model_stack, next_kills);
                        }
                    }
                }
            } else {
                progress = 0;
            }
            (idx as i32, tier as i32, kills as i32)
        } else {
            progress = 0;
            (-1, 0, 0)
        };

        let final_energy = if let Some(level) = host.level(dim)
            && let Some(be) = host.block_entity(level, pos)
        {
            read_energy_from_entity(host, be)
        } else {
            energy_now
        };

        let prev_progress = nbt_u32(&event.entity.nbt, NBT_PROGRESS);
        let prev_model = event.entity.data[SIM_DATA_MODEL_IDX];
        event.entity.nbt.insert(NBT_PROGRESS.into(), Tag::Int(progress as i32));
        if prev_progress != progress
            || prev_model != model_idx_i32
            || !event.entity.nbt.contains_key(&"open_waila".into())
        {
            let mut lines = Vec::new();
            if model_idx_i32 >= 0
                && let Some(mob) = mob_by_index(model_idx_i32 as usize)
            {
                let tier = ModelTier::from_index(tier_idx_i32);
                lines.push(format!("Model: {} [{}]", mob.name, tier.name()));
            } else {
                lines.push("Model: None".to_owned());
            }
            write_open_waila_nbt(
                &mut event.entity.nbt,
                "Simulation",
                progress,
                SIMULATION_TICKS,
                "#00D4FF",
                lines,
            );
        }
        event.entity.data[SIM_DATA_ENERGY] = pack_energy_permille(final_energy);
        event.entity.data[SIM_DATA_PROGRESS] = progress as i32;
        event.entity.data[SIM_DATA_MODEL_IDX] = model_idx_i32;
        event.entity.data[SIM_DATA_TIER_IDX] = tier_idx_i32;
        event.entity.data[SIM_DATA_MODEL_KILLS] = kills_i32;
    }

    fn screen(&self, _host: &dyn Host, _event: &mut ScreenEvent<'_>) -> Option<Screen> {
        Some(Screen {
            width: SIM_W,
            height: SIM_H,
            slots: vec![
                Some([32.0, 26.0]),  // 0: Data Model
                Some([58.0, 26.0]),  // 1: Prediction Matrix
                Some([114.0, 26.0]), // 2: Generalized Prediction out
                Some([138.0, 26.0]), // 3: Mob Prediction out
            ],
            inventory_x: 8.0,
            inventory_y: 94.0,
            own_labels: true,
            own_background: true,
            recipe_book: None,
            recipe_book_toggle: None,
        })
    }

    fn screen_draw(&self, _host: &dyn ClientHost, event: &mut ScreenDrawEvent<'_>) {
        let [ox, oy] = event.origin;
        draw_panel(event, SIM_W, SIM_H, "Simulation Chamber");

        // Slot frames
        draw_slot_box(event, 32.0, 26.0);
        draw_slot_box(event, 58.0, 26.0);
        draw_slot_box(event, 114.0, 26.0);
        draw_slot_box(event, 138.0, 26.0);

        // Arrow indicator
        event.draw.text("=>", [ox + 86.0, oy + 30.0], COL_ACCENT_MAGENTA, true);

        // Inventory label & crisp 3x9 + hotbar slot frames
        event.draw.text("Inventory", [ox + 8.0, oy + 83.0], COL_TEXT_MUTED, false);
        draw_player_inventory(event, 8.0, 94.0);

        let energy = unpack_energy_permille(event.data.get(SIM_DATA_ENERGY).copied().unwrap_or(0));
        let progress = event.data.get(SIM_DATA_PROGRESS).copied().unwrap_or(0).max(0) as u32;
        let model_idx = event.data.get(SIM_DATA_MODEL_IDX).copied().unwrap_or(-1);
        let tier_idx = event.data.get(SIM_DATA_TIER_IDX).copied().unwrap_or(0);
        let kills = event.data.get(SIM_DATA_MODEL_KILLS).copied().unwrap_or(0).max(0) as u32;

        draw_energy_bar(
            event,
            SIM_ENERGY_RECT[0],
            SIM_ENERGY_RECT[1],
            SIM_ENERGY_RECT[2],
            SIM_ENERGY_RECT[3],
            energy,
            MACHINE_ENERGY_CAPACITY,
        );

        // Simulation progress bar
        let frac = (progress as f32 / SIMULATION_TICKS as f32).clamp(0.0, 1.0);
        event.draw.fill(
            [ox + SIM_PROGRESS_RECT[0], oy + SIM_PROGRESS_RECT[1], SIM_PROGRESS_RECT[2], SIM_PROGRESS_RECT[3]],
            COL_SLOT_BORDER,
        );
        event.draw.fill(
            [ox + SIM_PROGRESS_RECT[0] + 1.0, oy + SIM_PROGRESS_RECT[1] + 1.0, SIM_PROGRESS_RECT[2] - 2.0, SIM_PROGRESS_RECT[3] - 2.0],
            COL_SLOT_BG,
        );
        let pw = ((SIM_PROGRESS_RECT[2] - 2.0) * frac).round();
        if pw > 0.0 {
            event.draw.fill(
                [ox + SIM_PROGRESS_RECT[0] + 1.0, oy + SIM_PROGRESS_RECT[1] + 1.0, pw, SIM_PROGRESS_RECT[3] - 2.0],
                COL_BORDER_CYAN,
            );
        }

        // Model / Tier / Accuracy readout
        if let Some(mob) = (model_idx >= 0).then(|| mob_by_index(model_idx as usize)).flatten() {
            let tier = ModelTier::from_index(tier_idx);
            let line = format!("{} [{}]", mob.name, tier.name());
            event.draw.text(&line, [ox + 30.0, oy + 48.0], tier.color_argb(), true);
            let acc_line = format!("Acc {:.1}% | {} data", tier.accuracy_percent(), kills);
            event.draw.text(&acc_line, [ox + 30.0, oy + 72.0], COL_TEXT_PRIMARY, false);
        } else {
            event.draw.text("Insert Data Model", [ox + 30.0, oy + 48.0], COL_TEXT_MUTED, false);
            event.draw.text("Idle", [ox + 30.0, oy + 72.0], COL_TEXT_MUTED, false);
        }
    }

    fn screen_tooltip(&self, _host: &dyn ClientHost, event: &mut ScreenTooltipEvent<'_>) {
        if point_in_rect(event.at, SIM_ENERGY_RECT) {
            let energy = unpack_energy_permille(event.data.get(SIM_DATA_ENERGY).copied().unwrap_or(0));
            event.lines.push(format!("{energy} / {MACHINE_ENERGY_CAPACITY} FE"));
            let model_idx = event.data.get(SIM_DATA_MODEL_IDX).copied().unwrap_or(-1);
            if let Some(mob) = (model_idx >= 0).then(|| mob_by_index(model_idx as usize)).flatten() {
                event.lines.push(format!("Cost: {} FE/t", mob.sim_cost_fe_per_tick));
            }
        } else if point_in_rect(event.at, SIM_PROGRESS_RECT) {
            let progress = event.data.get(SIM_DATA_PROGRESS).copied().unwrap_or(0).max(0);
            let pct = (progress as f32 / SIMULATION_TICKS as f32) * 100.0;
            event.lines.push(format!("Simulation: {pct:.0}% ({progress}/{SIMULATION_TICKS}t)"));
        }
    }

    fn menu_quick_move(&self, _host: &mut dyn ServerHost, _event: &mut MenuQuickMoveEvent<'_>) -> Flow {
        Flow::Continue
    }
}

// ===========================================================================
// Loot Fabricator
// ===========================================================================
// Slots: 0 = Mob Prediction input, 1..=4 = output slots
const FAB_DATA_ENERGY: usize = 0;
const FAB_DATA_PROGRESS: usize = 1;
const FAB_DATA_MOB_IDX: usize = 2; // -1 if none
const FAB_DATA_SELECTED: usize = 3;
const FAB_DATA_LEN: usize = 4;

const FAB_SLOTS: usize = 5;
const FAB_W: f32 = 176.0;
const FAB_H: f32 = 176.0;
const FAB_ENERGY_RECT: [f32; 4] = [10.0, 24.0, 12.0, 56.0];
const FAB_PROGRESS_RECT: [f32; 4] = [56.0, 32.0, 44.0, 8.0];
const FAB_BTN_START_X: f32 = 30.0;
const FAB_BTN_Y: f32 = 54.0;
const FAB_BTN_SIZE: f32 = 22.0;
const FAB_BTN_GAP: f32 = 5.0;

pub struct LootFabricatorPart;

#[mod_api::horizon_part]
impl BlockPart for LootFabricatorPart {
    fn analog_output(&self, level: &dyn LevelHost, event: &mut AnalogOutputEvent) {
        let pos = [event.pos.x, event.pos.y, event.pos.z];
        if let Some(nbt) = level.block_entity_data_at(pos) {
            let p = nbt_u32(&nbt, NBT_PROGRESS);
            event.output = ((p * 15) / FABRICATION_TICKS).clamp(0, 15) as i32;
        }
    }

    fn use_without_item(
        &self,
        host: &mut dyn ServerHost,
        event: &mut UseWithoutItemEvent<'_>,
    ) -> Option<InteractionResult> {
        let player = host.player(event.click.player)?;
        let level = player.level(host)?;
        let be = host.block_entity(level, event.click.pos)?;
        let _ = player.open_menu(host, be);
        Some(InteractionResult::Consume)
    }

    fn use_item_on(
        &self,
        host: &mut dyn ServerHost,
        event: &mut UseItemOnEvent<'_>,
    ) -> Option<InteractionResult> {
        let player = host.player(event.click.player)?;
        let level = player.level(host)?;
        let be = host.block_entity(level, event.click.pos)?;
        let _ = player.open_menu(host, be);
        Some(InteractionResult::Consume)
    }
}

#[mod_api::horizon_part]
impl BlockEntityPart for LootFabricatorPart {
    fn block_entity_ticks(&self, _host: &dyn Host, event: &mut BlockEntityTicksEvent<'_>) {
        event.ticks = true;
    }

    fn block_entity_tick(&self, host: &mut dyn ServerHost, event: &mut BlockEntityTickEvent<'_>) {
        if event.entity.data.len() < FAB_DATA_LEN {
            event.entity.data.resize(FAB_DATA_LEN, 0);
        }
        if event.entity.items.len() < FAB_SLOTS {
            event.entity.items.resize(FAB_SLOTS, None);
        }

        let pos = event.pos;
        let dim = host.dimension();
        let energy_now = if let Some(level) = host.level(dim)
            && let Some(be) = host.block_entity(level, pos)
        {
            pull_neighbor_energy(host, be, MACHINE_ENERGY_CAPACITY)
        } else {
            0
        };

        let energy_now = energy_now.max(nbt_u32(&event.entity.nbt, "energy"));
        let mut progress = nbt_u32(&event.entity.nbt, NBT_PROGRESS);
        let selected = nbt_u32(&event.entity.nbt, NBT_SELECTED) as usize;

        let mob_idx_opt = event.entity.items[0].as_ref().and_then(|st| {
            let id = st.item().id(host);
            mob_index_by_prediction_item(&id)
        });

        let (mob_idx_i32, clamped_sel) = if let Some(mob_idx) = mob_idx_opt {
            let mob = &MOBS[mob_idx];
            let sel = selected.min(mob.loot.len().saturating_sub(1));
            let opt = mob.loot[sel];

            let mut probe = event.entity.items.clone();
            let has_room = insert_into_output_range(host, &mut probe, 1, opt.item_id, opt.count);

            if has_room {
                let spent = if let Some(level) = host.level(dim)
                    && let Some(be) = host.block_entity(level, pos)
                {
                    try_extract_energy(host, be, FABRICATOR_FE_PER_TICK)
                } else {
                    false
                };

                if spent {
                    progress = progress.saturating_add(1);
                    if progress >= FABRICATION_TICKS {
                        progress = 0;
                        // Consume 1 prediction.
                        if let Some(pred) = event.entity.items[0].as_mut() {
                            let c = pred.count();
                            if c <= 1 {
                                event.entity.items[0] = None;
                            } else {
                                let _ = pred.set_count(c - 1);
                            }
                        }
                        let _ = insert_into_output_range(
                            host,
                            &mut event.entity.items,
                            1,
                            opt.item_id,
                            opt.count,
                        );
                    }
                }
            } else {
                progress = 0;
            }
            (mob_idx as i32, sel as i32)
        } else {
            progress = 0;
            (-1, selected as i32)
        };

        let final_energy = if let Some(level) = host.level(dim)
            && let Some(be) = host.block_entity(level, pos)
        {
            read_energy_from_entity(host, be)
        } else {
            energy_now
        };

        let prev_progress = nbt_u32(&event.entity.nbt, NBT_PROGRESS);
        let prev_mob = event.entity.data[FAB_DATA_MOB_IDX];
        let prev_sel = event.entity.data[FAB_DATA_SELECTED];
        event.entity.nbt.insert(NBT_PROGRESS.into(), Tag::Int(progress as i32));
        if prev_progress != progress
            || prev_mob != mob_idx_i32
            || prev_sel != clamped_sel
            || !event.entity.nbt.contains_key(&"open_waila".into())
        {
            let mut lines = Vec::new();
            if mob_idx_i32 >= 0
                && let Some(mob) = mob_by_index(mob_idx_i32 as usize)
            {
                let sel_idx = (clamped_sel.max(0) as usize).min(mob.loot.len().saturating_sub(1));
                let opt = mob.loot[sel_idx];
                lines.push(format!("Output: {}x {}", opt.count, opt.item_id));
            } else {
                lines.push("Output: None".to_owned());
            }
            write_open_waila_nbt(
                &mut event.entity.nbt,
                "Fabricating",
                progress,
                FABRICATION_TICKS,
                "#C83CF0",
                lines,
            );
        }
        event.entity.data[FAB_DATA_ENERGY] = pack_energy_permille(final_energy);
        event.entity.data[FAB_DATA_PROGRESS] = progress as i32;
        event.entity.data[FAB_DATA_MOB_IDX] = mob_idx_i32;
        event.entity.data[FAB_DATA_SELECTED] = clamped_sel;
    }

    fn block_entity_tick_post(
        &self,
        host: &mut dyn ServerHost,
        event: &mut BlockEntityTickPostEvent<'_>,
    ) {
        let Some(pos) = event.entity.position(host) else {
            return;
        };
        let Some(level) = event.entity.level(host) else {
            return;
        };
        // Auto-export outputs downward first, then adjacent horizontal neighbors.
        let targets = [
            ([0, -1, 0], Direction::Down, Direction::Up),
            ([0, 0, -1], Direction::North, Direction::South),
            ([0, 0, 1], Direction::South, Direction::North),
            ([-1, 0, 0], Direction::West, Direction::East),
            ([1, 0, 0], Direction::East, Direction::West),
        ];
        for (off, src_face, dst_face) in targets {
            let npos = [pos[0] + off[0], pos[1] + off[1], pos[2] + off[2]];
            let from = level.capability(host, &ITEMS, pos, Some(src_face));
            let to = level.capability(host, &ITEMS, npos, Some(dst_face));
            if let (Some(from_cap), Some(to_cap)) = (from, to) {
                let _ = host.transaction(|host, tx| {
                    move_resources(host, &from_cap, &to_cap, |_| true, 64, tx)
                });
            }
        }
    }

    fn screen(&self, _host: &dyn Host, _event: &mut ScreenEvent<'_>) -> Option<Screen> {
        Some(Screen {
            width: FAB_W,
            height: FAB_H,
            slots: vec![
                Some([32.0, 28.0]),  // 0: Mob Prediction input
                Some([108.0, 28.0]), // 1: Output 0
                Some([128.0, 28.0]), // 2: Output 1
                Some([148.0, 28.0]), // 3: Output 2
                Some([148.0, 56.0]), // 4: Output 3
            ],
            inventory_x: 8.0,
            inventory_y: 94.0,
            own_labels: true,
            own_background: true,
            recipe_book: None,
            recipe_book_toggle: None,
        })
    }

    fn screen_draw(&self, host: &dyn ClientHost, event: &mut ScreenDrawEvent<'_>) {
        let [ox, oy] = event.origin;
        draw_panel(event, FAB_W, FAB_H, "Loot Fabricator");

        // Slot frames
        draw_slot_box(event, 32.0, 28.0);
        draw_slot_box(event, 108.0, 28.0);
        draw_slot_box(event, 128.0, 28.0);
        draw_slot_box(event, 148.0, 28.0);
        draw_slot_box(event, 148.0, 56.0);

        // Inventory label & crisp 3x9 + hotbar slot frames
        event.draw.text("Inventory", [ox + 8.0, oy + 83.0], COL_TEXT_MUTED, false);
        draw_player_inventory(event, 8.0, 94.0);

        let energy = unpack_energy_permille(event.data.get(FAB_DATA_ENERGY).copied().unwrap_or(0));
        let progress = event.data.get(FAB_DATA_PROGRESS).copied().unwrap_or(0).max(0) as u32;
        let mob_idx = event.data.get(FAB_DATA_MOB_IDX).copied().unwrap_or(-1);
        let selected = event.data.get(FAB_DATA_SELECTED).copied().unwrap_or(0).max(0) as usize;

        draw_energy_bar(
            event,
            FAB_ENERGY_RECT[0],
            FAB_ENERGY_RECT[1],
            FAB_ENERGY_RECT[2],
            FAB_ENERGY_RECT[3],
            energy,
            MACHINE_ENERGY_CAPACITY,
        );

        // Progress bar
        let frac = (progress as f32 / FABRICATION_TICKS as f32).clamp(0.0, 1.0);
        event.draw.fill(
            [ox + FAB_PROGRESS_RECT[0], oy + FAB_PROGRESS_RECT[1], FAB_PROGRESS_RECT[2], FAB_PROGRESS_RECT[3]],
            COL_SLOT_BORDER,
        );
        event.draw.fill(
            [ox + FAB_PROGRESS_RECT[0] + 1.0, oy + FAB_PROGRESS_RECT[1] + 1.0, FAB_PROGRESS_RECT[2] - 2.0, FAB_PROGRESS_RECT[3] - 2.0],
            COL_SLOT_BG,
        );
        let pw = ((FAB_PROGRESS_RECT[2] - 2.0) * frac).round();
        if pw > 0.0 {
            event.draw.fill(
                [ox + FAB_PROGRESS_RECT[0] + 1.0, oy + FAB_PROGRESS_RECT[1] + 1.0, pw, FAB_PROGRESS_RECT[3] - 2.0],
                COL_ACCENT_MAGENTA,
            );
        }

        // Clickable Output Selector buttons
        if let Some(mob) = (mob_idx >= 0).then(|| mob_by_index(mob_idx as usize)).flatten() {
            let active_sel = selected.min(mob.loot.len().saturating_sub(1));
            for (i, opt) in mob.loot.iter().enumerate() {
                let bx = FAB_BTN_START_X + i as f32 * (FAB_BTN_SIZE + FAB_BTN_GAP);
                let is_sel = i == active_sel;
                let border = if is_sel { COL_ACCENT_MAGENTA } else { COL_BORDER_MUTED };
                let bg = if is_sel { COL_BTN_SELECTED } else { COL_BTN_NORMAL };
                event.draw.fill([ox + bx, oy + FAB_BTN_Y, FAB_BTN_SIZE, FAB_BTN_SIZE], border);
                event.draw.fill([ox + bx + 1.0, oy + FAB_BTN_Y + 1.0, FAB_BTN_SIZE - 2.0, FAB_BTN_SIZE - 2.0], bg);
                if let Ok(ident) = Identifier::parse(opt.item_id)
                    && let Some(key) = host.item_key(&ident)
                {
                    event.draw.item(key, [ox + bx + 3.0, oy + FAB_BTN_Y + 3.0], 16.0);
                }
            }
        } else {
            event.draw.text("Insert Prediction", [ox + 30.0, oy + 58.0], COL_TEXT_MUTED, false);
        }
    }

    fn screen_click(&self, _host: &dyn ClientHost, event: &mut ScreenClickEvent<'_>) -> Option<i32> {
        let mob_idx = event.data.get(FAB_DATA_MOB_IDX).copied().unwrap_or(-1);
        let mob = (mob_idx >= 0).then(|| mob_by_index(mob_idx as usize)).flatten()?;
        for i in 0..mob.loot.len() {
            let bx = FAB_BTN_START_X + i as f32 * (FAB_BTN_SIZE + FAB_BTN_GAP);
            if point_in_rect(event.at, [bx, FAB_BTN_Y, FAB_BTN_SIZE, FAB_BTN_SIZE]) {
                return Some(i as i32);
            }
        }
        None
    }

    fn menu_button(&self, _host: &mut dyn ServerHost, event: &mut MenuButtonEvent<'_>) {
        let id = event.context.id;
        if (0..4).contains(&id) {
            event.entity.nbt.insert(NBT_SELECTED.into(), Tag::Int(id));
            event.entity.nbt.insert(NBT_PROGRESS.into(), Tag::Int(0));
            if event.entity.data.len() < FAB_DATA_LEN {
                event.entity.data.resize(FAB_DATA_LEN, 0);
            }
            event.entity.data[FAB_DATA_SELECTED] = id;
            event.entity.data[FAB_DATA_PROGRESS] = 0;
        }
    }

    fn screen_tooltip(&self, _host: &dyn ClientHost, event: &mut ScreenTooltipEvent<'_>) {
        if point_in_rect(event.at, FAB_ENERGY_RECT) {
            let energy = unpack_energy_permille(event.data.get(FAB_DATA_ENERGY).copied().unwrap_or(0));
            event.lines.push(format!("{energy} / {MACHINE_ENERGY_CAPACITY} FE"));
            event.lines.push(format!("Cost: {FABRICATOR_FE_PER_TICK} FE/t"));
            return;
        }
        if point_in_rect(event.at, FAB_PROGRESS_RECT) {
            let progress = event.data.get(FAB_DATA_PROGRESS).copied().unwrap_or(0).max(0);
            let pct = (progress as f32 / FABRICATION_TICKS as f32) * 100.0;
            event.lines.push(format!("Fabricating: {pct:.0}% ({progress}/{FABRICATION_TICKS}t)"));
            return;
        }
        let mob_idx = event.data.get(FAB_DATA_MOB_IDX).copied().unwrap_or(-1);
        if let Some(mob) = (mob_idx >= 0).then(|| mob_by_index(mob_idx as usize)).flatten() {
            let selected = event.data.get(FAB_DATA_SELECTED).copied().unwrap_or(0).max(0) as usize;
            for (i, opt) in mob.loot.iter().enumerate() {
                let bx = FAB_BTN_START_X + i as f32 * (FAB_BTN_SIZE + FAB_BTN_GAP);
                if point_in_rect(event.at, [bx, FAB_BTN_Y, FAB_BTN_SIZE, FAB_BTN_SIZE]) {
                    event.lines.push(opt.label.to_owned());
                    if i == selected.min(mob.loot.len().saturating_sub(1)) {
                        event.lines.push("Selected".to_owned());
                    } else {
                        event.lines.push("Click to select".to_owned());
                    }
                    return;
                }
            }
        }
    }

    fn menu_quick_move(&self, _host: &mut dyn ServerHost, _event: &mut MenuQuickMoveEvent<'_>) -> Flow {
        Flow::Continue
    }
}
