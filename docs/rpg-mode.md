# Fulcrum Mode 2: Dark Carnival Act II (Midway of Madness) Architecture

## Overview

Fulcrum Mode 2 (`AppMode::RpgGuide`) coexists cleanly alongside Mode 1 (`AppMode::DraftBp`) with zero regression to ranked PvP drafting. Mode routing is automatic via Valve GSI `map.customgamename` (matching `dark_carnival`, `midway`, or `carnival`) with a manual `BP | 狂欢` toggle in the top header bar.

## Read-Only Compliance Boundary

- **Zero process memory reading**, **zero DLL injection**, **zero input simulation**.
- Live telemetry uses Valve's official local HTTP GSI (`127.0.0.1:43895/gsi`), extending `gamestate_integration_fulcrum.cfg` with standard `"items"` and `"abilities"` blocks.

## Portable Pure-Logic Core (`src/core/rpg/`)

1. **`mod.rs`**: `detect_rpg_mode` and `ModeRouter` (automatic mode switching with per-session manual override lock).
2. **`catalog.rs`**: `RpgCatalog` / `RpgCatalogDb` indexing all 31 Dark Carnival heroes, items/antiques, souvenirs, affixes, and curated archetypes, plus cycle-safe recursive recipe tree expansion and owned-item deficit calculation.
3. **`tracker.rs`**: Deterministic 3-state route lock & hysteresis anti-jitter state machine:
   - `Candidate` -> `Locked` (on core souvenir, key item, or manual selection).
   - `Locked` -> `PivotSuggested` only when `!manual_pin`, sunk cost ratio `<= 40%`, alternative expected winrate delta `>= +6%`, and confirmed across `>= 2` consecutive evaluations.
   - `active_archetype_id()` strictly remains on `current_id` during `PivotSuggested` until explicit `accept_pivot()`.
4. **`shop_solver.rs`**: Strict-budget purchase sequence solver (`合!`, `买 1..3`, `锁 -Xg`, `刷`, `?`) guaranteeing total spend `<= available_gold` and forcing any low-confidence (`< 0.72` icon / `< 0.75` price) or missing-price card to `ShopAction::Uncertain` (`?`). Includes 3-pick-1 souvenir/affix recommender (`主推` / `备选` / `避坑` / `?`).
5. **`hero_pick.rs`**: Opening Top 3 recommender combining unlocked hero filtering, Empirical Bayes D5 winrate shrinkage (`κ = 80`), ally aura deduplication, and 4D role gap completion.
6. **`copy_lint.rs`**: Automated player-visible copy validator enforcing zero jargon, zero engineering terms, zero em-dashes/semicolons, and short reasons `<= 8` Unicode characters.

## Windows Native HUD (`src/platform/ui_rpg.rs`)

Shares the exact forged-iron obsidian & weathered-bronze Direct2D palette with Mode 1 across 3 progressive-disclosure forms:
- **Combat Collapsed Capsule (`324×40` DIP)**: displays locked route, gold, and next target deficit (`齐件即合` when 0 deficit).
- **Shop Companion Strip (`252×156` DIP)**: compact sidebar showing gold, next target, top buy actions, and `Alt+R` rescan.
- **Expanded 3-Tab Panel (`460×600` DIP)**: `构筑路线` (antiques, recipe pills, skill order highlight), `手动补录` (souvenirs/affixes), and `选人推荐` (unlocked filter, grid toggle, Top 3 picks).

## Pure Rust Offline Data Pipeline (`xtask/`)

- `cargo run -p xtask -- fetch-rpg-data [--from-cache <dir>]`: fetches Valve `GameTracking-Dota2` hero lists and MIT `umidsodikov/midway-of-madness-plus` datasets, runs mandatory `copy_lint`, and bakes offline `assets/rpg_catalog.json`.
- `cargo run -p xtask -- build-rpg-icons [--offline]`: packs `assets/rpg_icons.bin` (`FPA1` format) embedded into the single-file release executable.
- Runtime silent refresh (`src/platform/winhttp.rs`) validates `schema_version` and `copy_lint` before atomically caching `%LOCALAPPDATA%\Fulcrum\rpg_catalog.json`, silently falling back to the embedded baseline on failure.
