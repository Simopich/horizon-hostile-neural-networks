# Hostile Neural Networks (Horizon)

An original, clean-room, MIT-licensed WebAssembly Rust/Horizon port of **Hostile Neural Networks** built purely against `horizon-mod-api` (`api = "0.2"`, `side = "both"`).

## Features

- **14 Mob Data Models**: `zombie`, `skeleton`, `creeper`, `spider`, `slime`, `witch`, `enderman`, `blaze`, `ghast`, `wither_skeleton`, `guardian`, `shulker`, `wither`, `ender_dragon`.
  - Craft from a **Blank Data Model** + the mob's signature drop, or **right-click a living mob** directly with a Blank Data Model to attune it.
  - Tracks kill/simulation count in `minecraft:custom_data` (`hnn_data`) across 5 tiers:
    - **Faulty** (0–5 kills, `0.0%` accuracy)
    - **Basic** (6–53 kills, `5.0%` accuracy)
    - **Advanced** (54–353 kills, `22.0%` accuracy)
    - **Superior** (354–1253 kills, `65.0%` accuracy)
    - **Self Aware** (1254+ kills, `99.5%` accuracy)
- **Deep Learner (`deep_learner`)**: Right-click to view a live status readout of your Data Models, tiers, and progress. Carrying a Deep Learner doubles kill-data gained when slaying matching mobs!
- **Prediction Matrix (`prediction_matrix`)**: Consumable fuel card crafted from glass panes, clay, iron nuggets, and gold nuggets.
- **Generalized Predictions**: `overworld_prediction`, `nether_prediction`, and `end_prediction`.
- **14 Mob Predictions (`prediction_<mob>`)**: Produced by the Simulation Chamber based on model tier accuracy.
- **Simulation Chamber (`simulation_chamber`)**:
  - `100,000` FE energy buffer (via `ENERGY` capability / `nbt["energy"]`), pulls FE from adjacent neighbors.
  - `256`–`2,560` FE/t depending on mob difficulty, `300`-tick simulation cycle.
  - Custom dark-tech GUI with live FE bar, simulation progress bar, tier & accuracy readout.
  - Automatically increments the Data Model's `hnn_data` by `+1` on every completed cycle.
- **Loot Fabricator (`loot_fabricator`)**:
  - `100,000` FE energy buffer, `256` FE/t, `60`-tick fabrication cycle.
  - Custom dark-tech GUI with clickable **Output Selector buttons** (3–4 authentic loot choices per mob, displaying real item icons).
  - Automatic downward and adjacent `ITEMS` export.
- **Command**: `/hnn list` lists all 14 mob models, simulation FE/t costs, and tier thresholds.

## Build & Verify

```bash
cargo test
cargo clippy --all-targets -- -D warnings
cargo horizon-mod build --wasm
cargo horizon-mod check target/horizon-mod/hostile_neural_networks.hmod
```

## License

MIT — see [LICENSE](LICENSE). All textures are original 16x16 hand-crafted pixel art.
