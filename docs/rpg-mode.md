# Fulcrum Mode 2: Dark Carnival Act II (Midway of Madness) Architecture

## Overview

Fulcrum Mode 2 (`AppMode::RpgGuide`) coexists cleanly alongside Mode 1 (`AppMode::DraftBp`) with zero regression to ranked PvP drafting. Mode routing is automatic via Valve GSI `map.customgamename` (matching `dark_carnival`, `midway`, or `carnival`) with a manual `BP | 狂欢` toggle in the top header bar.

## Read-Only Compliance Boundary

- **Zero process memory reading**, **zero DLL injection**, **zero input simulation** (enforced by automated static compliance test `g_p1_1_zero_ban_compliance_and_zero_python_audit`).
- Live telemetry uses Valve's official local HTTP GSI (`127.0.0.1:43895/gsi`), extending `gamestate_integration_fulcrum.cfg` with standard `"items"` and `"abilities"` blocks, plus passive GDI screen capture, local NCC icon matching, and Windows native offline `Windows.Media.Ocr`.

## Portable Pure-Logic Core (`src/core/rpg/`)

1. **`mod.rs`**: `detect_rpg_mode` and `ModeRouter` (automatic mode switching with per-session manual override lock).
2. **`catalog.rs`**: `RpgCatalog` / `RpgCatalogDb` indexing all 31 Dark Carnival heroes, 199 items/antiques (130 with component recipes, including 28/28 antiques), 186 souvenirs, 240 affixes, and 62 curated archetypes, plus cycle-safe recursive recipe tree expansion and owned-item deficit calculation (including recipe scroll fee when component sum is below item cost).
3. **`tracker.rs`**: Deterministic 3-state route lock & hysteresis anti-jitter state machine:
   - `Candidate` -> `Locked` (on core souvenir, key item, or manual selection).
   - `Locked` -> `PivotSuggested` only when `!manual_pin`, sunk cost ratio `<= 40%`, alternative expected winrate delta `>= +6%`, and confirmed across `>= 2` consecutive evaluations.
   - `active_archetype_id()` strictly remains on `current_id` during `PivotSuggested` until explicit `accept_pivot()`.
4. **`shop_solver.rs`**: Strict-budget purchase sequence solver (`合!`, `买 1..3`, `锁 -Xg`, `刷`, `?`) guaranteeing total spend `<= available_gold` and forcing any low-confidence (`< 0.72` icon / `< 0.75` price) or missing-price card to `ShopAction::Uncertain` (`?`). Includes 3-pick-1 souvenir/affix recommender (`主推` / `备选` / `避坑` / `?`).
5. **`hero_pick.rs`**: Opening Top 3 recommender combining unlocked hero filtering, Empirical Bayes D5 winrate shrinkage (`κ = 80`), ally aura deduplication, and 4D role gap completion.
6. **`copy_lint.rs`**: Automated player-visible copy validator enforcing zero jargon, zero engineering terms, zero em-dashes/semicolons, short reasons `<= 8` Unicode characters, plus baked catalog data-quality locks (100% antique & core item recipe coverage, souvenir short-tag diversity `>= 8` categories / `< 35%` max share, affix `zh_name` duplicate rate `< 5%`).
7. **`vision_layout.rs`**: Normalized 16:9 (`1920×1080`, `2560×1440`, `3840×2160`) and pillarboxed 21:9 (`3440×1440`) shop grid (3-col/4-col, card/icon/title/price ROIs + reroll button ROI) and 3-pick-1 popup ROI mapper, scene discriminator (`Combat` / `Shop` / `TrioPopup`), strict cross-platform OCR price parser (`parse_price_text`), and safe OCR title fallback matchers (`match_shop_item_by_title`, `match_trio_by_title`) when icon NCC is below threshold.

## Windows Native HUD, Vision & Click-Through Overlay (`src/platform/`)

- **`ui_rpg.rs`**: Shares the exact forged-iron obsidian & weathered-bronze Direct2D palette with Mode 1 across 3 progressive-disclosure forms:
  - **Combat Collapsed Capsule (`324×40` DIP)**: displays locked route, gold, and next target deficit (`齐件即合` when 0 deficit).
  - **Shop Companion Strip (`252×156` DIP)**: compact sidebar showing gold, next target, top buy actions, and `Alt+R` rescan.
  - **Expanded 3-Tab Panel (`460×600` DIP)**: `构筑路线` (antiques, recipe pills, skill order highlight), `手动补录` (souvenirs/affixes), and `选人推荐` (unlocked filter, grid toggle, Top 3 picks).
- **`ocr.rs`**: Wraps Windows 10/11 native offline `Windows.Media.Ocr` for shop card price ROIs and safe title OCR fallback (`match_shop_item_by_title` / `match_trio_by_title`) when icon NCC falls below threshold; any read failure, ambiguity, or low confidence returns `None` (`?` / `ShopAction::Uncertain`).
- **`overlay.rs`**: Independent DirectComposition transparent click-through overlay (`WS_EX_TRANSPARENT | WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP`) rendering all 5 forged-iron `OverlayBadge` styles (`合!`, `买 1..3`, `锁 -Xg`, `避坑`, `?`, plus `刷` reroll badge and 2px bronze chamfered primary frame). Strictly visible only when Dota 2 is foreground and Shop/Trio is open; clears immediately in Combat.
- **`capture.rs` & `app.rs`**: Background passive RPG vision scanner throttled to `2 Hz` during Shop/Trio and `0.7 Hz` during Combat, waking immediately on `Alt+R` rescan. `--demo-capture` exports both Mode 2 panel forms and `rpg_overlay_badges.png`.

## Pure Rust Offline Data Pipeline (`xtask/`)

- `cargo run -p xtask -- fetch-rpg-data [--from-cache <dir>]`: fetches Valve `GameTracking-Dota2` hero lists & VDF `ItemRequirements` recipes (182 parsed) and MIT `umidsodikov/midway-of-madness-plus` datasets, runs mandatory `copy_lint`, and bakes offline `assets/rpg_catalog.json` (31 heroes, 199 items with 130 recipes / 28/28 antiques, 186 souvenirs, 240 affixes, 62 archetypes).
- `cargo run -p xtask -- build-rpg-icons [--offline]`: packs `assets/rpg_icons.bin` (`FPA1` format, 625 icons: 349 Valve/Steam CDN real icons preserved across offline rebuilds + 276 4x-supersampled anti-aliased forged-iron bronze emblems classified by artifact motif) embedded into the single-file release executable.
- `cargo run -p xtask -- package`: builds the portable Windows archive `dist/Fulcrum-v*-win64-portable.zip` containing `Fulcrum/fulcrum.exe`, `Fulcrum/README.md`, `Fulcrum/THIRD_PARTY_NOTICES.md`, and `Fulcrum/LICENSE`.
- Runtime silent refresh (`src/platform/winhttp.rs`) validates `schema_version` and `copy_lint` before atomically caching `%LOCALAPPDATA%\Fulcrum\rpg_catalog.json`, silently falling back to the embedded baseline on failure.
