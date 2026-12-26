# Fulcrum Mode 2: Dark Carnival Act II (Midway of Madness) Architecture

## Overview

Fulcrum Mode 2 (`AppMode::RpgGuide`) coexists cleanly alongside Mode 1 (`AppMode::DraftBp`) with zero regression to ranked PvP drafting. Mode routing is automatic via Valve GSI `map.customgamename` (matching `dark_carnival`, `midway`, or `carnival`) with a manual `BP | 狂欢` toggle in the top header bar.

## Read-Only Compliance Boundary

- **Zero process memory reading**, **zero DLL injection**, **zero input simulation** (enforced by automated static compliance test `g_p1_1_zero_ban_compliance_and_zero_python_audit`).
- Live telemetry uses Valve's official local HTTP GSI (`127.0.0.1:43895/gsi`), extending `gamestate_integration_fulcrum.cfg` with standard `"items"` and `"abilities"` blocks, plus passive GDI screen capture, local NCC icon matching, and Windows native offline `Windows.Media.Ocr`.

## Portable Pure-Logic Core (`src/core/rpg/`)

1. **`mod.rs`**: `detect_rpg_mode`, `ModeRouter` (automatic mode switching with per-session manual override lock), and zero-tab 4-state `RpgPhaseView` (`HeroPick` / `TrioDecision` / `ShopDecision` / `CombatCompact`) + `RpgPopover` (`RouteSwitch` / `SlotRecipe` / `ToolDrawer`) with 2-frame exit debounce.
2. **`catalog.rs`**: Schema v2 `RpgCatalog` / `RpgCatalogDb` indexing all 31 Dark Carnival heroes, 199 items/antiques (130 with component recipes, including 28/28 antiques), 186 souvenirs, 240 affixes, and 62 curated archetypes with full 6-slot build chassis (`Boot` / `Tempo` / `Core1` / `Core2` / `Antique` / `Survival`), non-slot `ConsumablePriority`, per-hero/archetype `ability_icon_ids: [u16; 4]`, cycle-safe recursive recipe tree expansion, and stage-aware progress calculation (`compute_build_slots_progress`).
3. **`tracker.rs`**: Deterministic 3-state route lock & hysteresis anti-jitter state machine (`Candidate` / `Locked` / `PivotSuggested`), plus run-state tracking (`lives`/`max_lives`, `has_eldritch_curse`, `paid_rerolls_this_round`, `seen_items`, `has_shopkeepers_favor()`, `ascension_level()`):
   - `Candidate` -> `Locked` (on core souvenir, key item, or manual selection).
   - `Locked` -> `PivotSuggested` only when `!manual_pin`, sunk cost ratio `<= 40%`, alternative expected winrate delta `>= +6%`, and confirmed across `>= 2` consecutive evaluations.
   - `active_archetype_id()` strictly remains on `current_id` during `PivotSuggested` until explicit `accept_pivot()`.
4. **`shop_solver.rs`**: Valve `gm.vdata`-accurate column-first 4-column real-time shop solver (`solve_shop_v2`: `FinishNow`, `FlashDealBuy`, `BuyAugment`, `BuyComponent`, `BuyTempo`, `BuyExtraLife`, `PinColumn`, `FreeReroll`, `PaidReroll`, `SaveGold`, `AvoidTrap`, `Uncertain`):
   - **Protected-Column Invariant**: Pinned columns, core 6-slot columns, and affordable core components (subject to Valve's `0.05x` skip penalty) never emit `AvoidTrap`; socketed Eldritch curses carry lightweight penalty (`0.25x`) with calm `可净化` disclosure via `risk_note`.
   - **4-Gate Reroll Guardrails**: Blocks free/paid rerolls while pending page buys/pins remain, when post-buy gold `< 450g` (free) or `< cost + 600g` (paid), when all active targets exceed `m_nShopMaxItemCost(round)`, or during R1–R4 without `Shopkeeper's Favor` (preserving `per run` upgrade-tree charges). Paid reroll uses Valve's quadratic formula `base + 15n + 5n²`.
   - **LTO & Independent Scroll & Extra Life**: High-prioritizes unpinnable LTO souvenirs, Aghanim's Shard, hero-exclusive `m_mapLimitedTimeOfferUpgrades` (Blink / Force Staff / Aether Lens upgrades), and Augment Cleanser (only when `has_eldritch_curse`); models `2.0x` independent scroll premium with pinned protection; prices personal Extra Life at `min(800, 500 + 100 * asc)` (D5 = `800g`, non-escalating, full-lives suppressed, emergency 0–1 life near Boss prioritized, non-emergency life deferred to worthwhile rerolls).
   - Includes 3-pick-1 souvenir/affix recommender (`solve_trio`) with red-band curse penalty.
5. **`hero_pick.rs`**: Opening Top 5 recommender combining unlocked hero filtering, Empirical Bayes D5 winrate shrinkage (`κ = 80`), ally aura deduplication, and 4D role gap completion.
6. **`copy_lint.rs`**: Automated player-visible copy validator enforcing zero jargon, zero engineering terms, zero em-dashes/semicolons, short reasons `<= 8` Unicode characters, plus baked catalog v2 data-quality locks (62 archetypes × 6-slot completeness, `SURVIVAL_ITEM_POOL`, 100% antique & core item recipe coverage, souvenir short-tag diversity, affix `zh_name` uniqueness).
7. **`vision_layout.rs`**: Normalized 16:9 (`1920×1080`, `2560×1440`, `3840×2160`) and pillarboxed 21:9 (`3440×1440`) 4-column `ShopBoardLayout` (Purple-Wood Gap dynamic-height component segmenter, deterministic pixel-band detectors for green/blue/purple/gold/red-curse, `-20%` discount, and dark-green owned cards, column-4 augment/LTO/life ROIs, bottom-center visual gold & `刷新商店免费(N)` ROI), 3-pick-1 popup + bottom curse-band ROI mapper, scene discriminator (`Combat` / `Shop` / `TrioPopup`), `zh-Hans-CN` split-radical OCR repair (`repair_zh_ocr_text`), cross-platform OCR price parser (`parse_price_text`), and safe OCR title fallback matchers.

## Windows Native HUD, Vision & Click-Through Overlay (`src/platform/`)

- **`ui_rpg.rs`**: Zero-tab 4-state phase-driven forged-iron & bronze Direct2D HUD (`360×620` DIP expanded sidebar + `324×40` DIP collapsed combat capsule) automatically switching between `HeroPick`, `TrioDecision`, `ShopDecision` (live action queue with icons, discount/curse pills & calm `risk_note`), and `CombatCompact`, anchored by a persistent 6-slot full-build chassis + consumables strip + progressive-disclosure popovers (`RouteSwitch`, `SlotRecipe`, `ToolDrawer`).
- **`ocr.rs`**: Wraps Windows 10/11 native offline `Windows.Media.Ocr` dual-engine (`zh-Hans-CN` + `en-US`) for dynamic component affixes, column-4 augment positive/curse lines, prices, visual gold, free reroll counts, trio curse bands, and safe title OCR fallback; any read failure or low confidence returns `None` (`?` / `Uncertain`).
- **`overlay.rs`**: Independent DirectComposition transparent click-through overlay (`WS_EX_TRANSPARENT | WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP` + `SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE)`) rendering DPI-scaled forged-iron `OverlayBadge`s only when Dota 2 is foreground and Shop/Trio is open; clears immediately in Combat.
- **`capture.rs` & `app.rs`**: Background passive RPG vision scanner throttled to `2 Hz` during Shop/Trio and `0.7 Hz` during Combat, waking immediately on `Alt+R` rescan.

## Pure Rust Offline Data Pipeline (`xtask/`)

- `cargo run -p xtask -- fetch-rpg-data [--from-cache <dir>]`: fetches Valve `GameTracking-Dota2` hero lists & VDF `ItemRequirements` recipes and MIT `umidsodikov/midway-of-madness-plus` datasets, runs mandatory `copy_lint`, and bakes offline `assets/rpg_catalog.json` (`schema_version = 2`, 31 heroes, 199 items with 130 recipes / 28/28 antiques, 186 souvenirs, 240 affixes, 62 archetypes × 6-slot chassis).
- `cargo run -p xtask -- build-rpg-icons [--offline]`: packs `assets/rpg_icons.bin` (`FPA1` format, 749 icons: 747 real icons from Valve CDN + MIT `highestop/dota2-midway-of-madness` [199/199 items, 28/28 antiques, 184/186 souvenirs, 240/240 affixes, 124/124 abilities] + 2 anti-aliased forged-iron emblems) embedded into the single-file release executable.
- `cargo run -p xtask -- verify-rpg-v2`: generates the 4-state UI verification grid (`rpg_v2_ui_verify_grid.png`) and 4K real-screenshot overlay alignment preview (`rpg_v2_overlay_verify.png`).
- `cargo run -p xtask -- package`: builds the portable Windows archive `dist/Fulcrum-v*-win64-portable.zip` containing `Fulcrum/fulcrum.exe`, `Fulcrum/README.md`, `Fulcrum/THIRD_PARTY_NOTICES.md`, and `Fulcrum/LICENSE`.
- Runtime silent refresh (`src/platform/winhttp.rs`) validates `schema_version` and `copy_lint` before atomically caching `%LOCALAPPDATA%\Fulcrum\rpg_catalog.json`, silently falling back to the embedded baseline on failure.
