# Dota 2 Build Tracker (DBT)

English | [简体中文](README.zh-CN.md)

A free, open-source, native Windows overlay for Dota 2 supporting **Ranked Draft (AP / CM)** and **Midway of Madness**. Written in Rust with GPUI (GPU-accelerated Forged Bronze side panel) and DirectComposition (click-through in-game HUD).

- **No login, no Steam ID required**: extract and run.
- **Strictly read-only**: relies only on Valve's official local Game State Integration (GSI) and passive window capture. Never reads game memory, never injects DLLs, never simulates mouse or keyboard input.
- **Open-source and auditable**: full source code under the MIT License, with Ed25519-signed updates distributed through GitHub Releases.
- **10 Official Dota 2 Languages**: automatically detects your OS language on first launch (falling back to English), or switch anytime in the `[⚙]` settings menu (`Follow System`, `English`, `Deutsch`, `Español`, `Français`, `Português (Brasil)`, `Русский`, `简体中文`, `繁體中文`, `日本語`, `한국어`).

## Features

### Mode 1: Ranked Draft (All Pick & Captain's Mode)
- **Live Pick & Smart Ban Recommendations**: combines high-MMR matchup win rates (Empirical Bayes shrinkage), ally synergy, and 6-dimension team composition balance (Initiation, Frontline, Push, Teamfight, DPS/Roshan, Laning) into a single real-time win-rate delta.
- **Automatic Sync**:
  - Auto-detects your Steam library and writes Valve's local GSI config (`127.0.0.1:43895/gsi`) to track game phase, team side, and Captain's Mode 24-step draft state.
  - Passive top-bar portrait matching during Hero Selection fills picks and bans automatically without manual entry.
- **Click-to-Override**: click any pick or ban slot to search and override manually (supports English names, Chinese names, and common abbreviations), or right-click to clear.

### Mode 2: Midway of Madness
- **Counterfactual Miss-Drop 6-Slot Kits**: built from Diff 5–8 runs across all 31 Midway heroes. Each archetype provides trap-filtered complete 6-slot kits (with flex swaps, inline recursive craft trees, counterfactual `T0..T3` & missing-item win-rate drop `缺-XX%`, and craftable tier-2 core antique bait pre-staging).
- **Equal 5-Dimension Cross-Match Favorites**: star items, augments (`skill:<id>` or `affix_id`), custom skill-up order, archetype/global souvenirs (`*`/`#` with anti-blind-pick circuit breaker), and preferred heroes/default archetypes — persisted across matches with automatic lossless migration from legacy `%LOCALAPPDATA%\Fulcrum`.
- **Stage 1 Rubick Aghanim Route (31 Heroes)**: when Stage 1 Rubick appears (or Tome of Aghanim is in your bag), an optional `Aghanim` archetype capsule appears in the top bar with its own 6-slot kits, skill order, visitor/LTO deltas, and isolated Star list. It never auto-switches so you stay in full control.
- **Two-Window Architecture**:
  - **Side Panel (GPUI Forged Bronze Theater)**: compact `28px` archetype switcher, single-line 3-in-1 `[Augments · Skill Order · Souvenirs]` micro-bar with on-demand drawers, `56px` 6-slot kit cards showing `28×28` icons + localized names + `T0..T3`/`缺-XX%`, and collapsible Other item pool.
  - **Transparent In-Game Overlay (DirectComposition)**: highlights starred targets, budget-prioritized purchases, core antique bait intermediates (`◆`), and missing recipe components directly on the shop screen, scores right-column augments/souvenirs/life-buy offers (with starred badges & dual data-comparison alerts), recommends the best slot in the 3×3 Augment Socket-Picker modal, and shows direct skill-up hints on the bottom HUD when you have unspent skill points.
- **Pre-Game Assistance**: overlays hero recommendations directly on the 31-hero pick grid (skipping locked and already-picked heroes, with same-tier starred priority) and step-by-step upgrade order on the 8×8 Strange Exchange perk tree.
- **Offline OCR**: runs `PP-OCRv6` locally via `rten` with zero cloud uploads and zero external API keys.

### Overlay Controls & Ergonomics
- **Non-Intrusive Window**: uses `WS_EX_NOACTIVATE` so clicking the HUD will not steal focus from Dota 2 (except when typing in a hero search box).
- **Click-Through & Auto-Collapse**: toggle click-through (`Pass`) or collapse into a compact top-right strip. Optional combat auto-collapse shrinks the panel automatically once a round starts (showing the active archetype's quick combat guide) and expands it back between rounds.
- **Manual, Signed Updates**: checks GitHub Releases quietly in the background. When a new version is available, a subtle `↑ vX.Y.Z` indicator appears in the top bar. Click it to read the release notes in the About dialog and manually trigger an Ed25519-verified update.

## Quick Start

1. Download `DBT-v0.5.1-win64-portable.zip` from [GitHub Releases](https://github.com/rinchan-hoshino/dota2-build-tracker/releases).
2. Extract the folder anywhere and run `dbt.exe`.
3. Add `-gamestateintegration` to your Dota 2 Steam launch options (Steam → Library → right-click Dota 2 → Properties → Launch Options) so Valve's local GSI can send live match state to DBT.
4. Press `Alt+B` at any time to hide or show the overlay.

## Building from Source

Dota 2 Build Tracker (DBT) uses a pure-Rust toolchain (`xtask`) for asset generation, cross-compilation, and packaging:

```bash
# Run core library unit tests
cargo test --lib

# Refresh OpenDota high-MMR matchup matrix and Valve 16:9 hero portraits
cargo run -p xtask -- fetch-meta
cargo run -p xtask -- build-portraits

# Native Windows x64 release build (uses Windows SDK fxc.exe for GPUI D3D11 HLSL shaders)
cargo build --release --target x86_64-pc-windows-msvc

# Cross-check from macOS/Linux via cargo-xwin (or pass precompiled Windows .cso shaders via GPUI_SHADERS_DIR for release)
cargo xwin check --target x86_64-pc-windows-msvc
GPUI_SHADERS_DIR=/path/to/gpui_d3d11_cso cargo xwin build --release --target x86_64-pc-windows-msvc

# Package portable ZIP (expects PP-OCRv6 models in ./models or DBT_MODELS_DIR)
cargo run -p xtask -- package
```

## License & Acknowledgments

Released under the [MIT License](LICENSE). See [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md) for data and library attributions (GPUI, OpenDota, Valve, rten, PP-OCRv6, and the Midway of Madness community).
