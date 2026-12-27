# Fulcrum Architecture

Fulcrum is a zero-login, single-file native Windows desktop assistant for Dota 2 written in 100% pure Rust (0 `.py` files across the entire repository). It operates strictly via official Valve Game State Integration (GSI) and passive window-only `Windows.Graphics.Capture` (WGC)—zero memory reading, zero DLL injection, zero `SetWindowsHookEx`, zero display-affinity capture exclusion.

## 1. Dual-Mode Architecture

Fulcrum runs two tightly integrated modes inside one single-binary executable (`fulcrum.exe`, `< 64 MB`):

| Mode | Purpose | Activation | Windows Used |
| :--- | :--- | :--- | :--- |
| **Mode 1 (`DraftBp`)** | Ranked All Pick & Captain's Mode real-time BP draft assistant | Default; auto-activates on standard Dota 2 matches (`customgamename == None`) | Single unified `460×600` Forged-Iron HUD (`184×32` ultra-minimal collapsed strip) |
| **Mode 2 (`Midway`)** | Midway of Madness (*Dark Carnival Act II*) build, shop, reward & skill-up assistant | Auto-activates when GSI reports `map.customgamename` containing `dark_carnival`; also switchable anytime via top-bar `[BP \| 迷乱]` capsule | **Window 1**: Full-screen 100% click-through transparent overlay locked to Dota 2's client area (`midway_overlay.rs`)<br>**Window 2**: Same `460×600` Forged-Iron side panel (`midway_ui.rs`) |

Manual mode switches from the top bar are respected for the duration of the current match and automatically reset when `map.matchid` changes.

## 2. Layered Module Boundaries

```text
src/
├── core/                      # 100% cross-platform pure Rust logic (tested natively on macOS/Linux/Win)
│   ├── atlas.rs               # FPA1 binary image atlas codec (128 Valve hero portraits & 199 item icons)
│   ├── model.rs               # AppMode, DraftState, UserPrefs (incl. combat_auto_collapse), SurfaceAlphaProfile
│   ├── gsi.rs                 # Valve GSI JSON parser (draft/hero/player/map/items/abilities + mom::game::Game + is_game_in_progress)
│   ├── engine.rs              # Mode 1 3D log-odds Empirical Bayes BP engine
│   ├── search.rs              # Mode 1 hero search (ZH/EN/pinyin/slang)
│   ├── vision.rs              # Mode 1 top-bar 10-pick + 10-ban NCC matcher
│   ├── ui_nav.rs              # Pixel-identical TopBarLayout, CollapsedStripLayout (`184×32` Mode 1 / `280 DIP` Mode 2 combat guide strip), SettingsPopoverLayout, ScrollbarGeometry/DragState, CombatCollapseController, ClickThroughPressMachine, WindowShellState
│   ├── updater.rs             # RFC 8032 Ed25519 signed self-update verifier
│   └── midway/                # Mode 2 pure engine (source-level parity port of midway-of-madness-cn)
│       ├── mod.rs             # MidwaySession runtime coordinator (GSI + MomFrameAnalysis + OverlayScene)
│       ├── data.rs            # Embedded midway_data.json (31 heroes, 199 items with per-archetype core/utility sets, 830 affixes, 186 souvenirs)
│       ├── archetype.rs       # Opening build archetype recommendation & isolated Star buckets
│       ├── recommend.rs       # v0.2.8 Core (win-rate delta) | Utility (Plan 1 pick-rate `出场 XX%`) dual-column recommender (0/31 empty cols), 5-category `其他`, HeroPickRec
│       ├── recipe.rs          # Multi-recipe optimal craft tree (unioning `missing_any_ids` & `intermediate_ids` across all tied-minimum-cost variants while pruning non-optimal variants once an exclusive part is owned) & antique ready-to-roll state
│       ├── augment.rs         # Attached-part & standalone augment legality, socket (incl. `item_extra_charge` 4-item passive synergy) & ROI scoring
│       ├── shop.rs            # OverlayScene (w/ `is_final_shop`, `no_starred_targets`, `hud_plus_buttons`), HighlightKind, strict Star-only ActiveTargets, shared `should_prompt_reroll` (`!no_starred_targets` + next-round free-refresh opportunity cost: normal `>=2000g/留1200g/<=10%`, Boss R5/10/13+ `>=1200g/留600g/<=16%(32%)`, R14-15 final shop `mom::plan`), unified `match_shop_item_target` + `bag_satisfies_any_recipe` shared across all shop zones
│       ├── ocr_nn.rs          # Cross-platform `rten 0.28` + `PP-OCRv6` offline Chinese/English OCR engine (`width=1920, DETECT_HIGH=608.0`)
│       ├── pregame.rs         # Pre-game 31-Hero Pick Grid detector, 8×8 Strange Exchange (64-node/146pt) lit-matrix & deterministic solver, `<0.3ms` gold `+` button anchor (`scan_hud_plus_buttons`), multi-stride pixel-inferred 4/5/6-skill bottom HUD icon geometry (`resolve_hud_skill_rects`, refusing to draw on live frames without visible `+`), and 3×3 Augment Socket-Picker modal (`选择槽孔应用这个强化至`) single-slot recommender reusing `evaluate_placement`
│       ├── models_sync.rs     # COS allowlist + SHA-256 verification & atomic extraction for `midway-models-v1.zip`
│       ├── mom_place.rs       # 16:9 / 16:10 / ultrawide `Place` coordinate mapping (`shop_norm_to_screen` / `mid_norm_to_screen`) & `ShopSignWatch`
│       ├── mom_icons.rs       # Shop icon backup, bottom-right souvenir row, teammates, lives & 6+3 inventory scanner
│       ├── mom_engine.rs      # `MomVisionEngine`: unified frame analysis (LTO dimmed sold-out check, owned-part augment/pin guard, souvenir-before-reward ordering, 4/5/6-skill `SkillUpHint` (`ability_points > 0` only), pre-game hero-pick & 8×8 perk scans, `CombatDebounce`, `OverlayScene` w/ 1:1 snapped 3/4-col & narrow/wide geometry, `intermediate_finished` whole-column buy + unaffordable header `SuggestPin`, `<= 1` life / R14-15 life-buy gating, zero ordinary-part `SuggestPin`, R14/R15 0-Pin liquidation, `craft_at`, 4-way offers)
│       └── mom/               # Ported `mom-core` (`read` w/ HUD gold fallback & dynamic `Part.end`, `tongue` w/ EN+ZH R14/R15 & `LEVELS` labels, `plan` w/ `<= 1` life / R14-15 life-buy gating & R14/R15 all-in liquidation, `advise` w/ `ability_points`, `augs`, `build`, `data`, `engine`, `game`) + embedded JSON tables
└── platform/                  # Windows-native Win32 + Direct2D/DirectComposition layer
    ├── d2d.rs                 # D3D11/DXGI/DComp/D2D/DWrite/WIC engine + 128 hero / 199 item caches + 1/2-button `ClickThroughBtnRenderer`
    ├── ui_chrome.rs           # Shared theme tokens, window shell, pixel-identical top bar (with `[⚙]`), `184×32` Mode 1 & `280 DIP` Mode 2 combat guide collapsed strips, `[⚙]` Settings Popover, interactive scrollbar, footer
    ├── ui.rs                  # Mode 1 Forged-Iron HUD renderer (relocated `[AP | CM]` + `[重置]` in subheader)
    ├── midway_ui.rs           # Mode 2 `460×600` panel (`<流派短名> <XX.X%>` 2-row wrapping capsules, mid-run positive-WR `可转` + `×` bar, `#13161C` archetype `guide_zh` box, 0-star empty-state guidance strip, `末关清仓` pill, `核心装` win-rate | `功能装` `出场 XX%` dual columns, `36×26` 11:8 item icons, `22×16` craft icons, 31-hero picker with official Bex portrait, Window 2 `推荐英雄`, collapsible `其他`)
    ├── midway_overlay.rs      # Mode 2 Window 1 overlay (`Place::shop_norm_to_screen` 1:1 snapped 3/4-col & narrow/wide geometry, pre-game Hero Pick Grid badges, 8×8 Strange Exchange gold rings + step numbers, 3×3 Augment Socket-Picker modal single-cell highlight (`BestItem` gold / `AnySocket` teal / `Unusable` title-bar hint), `末关清仓` pill, 0-star centered bright-gold top banner `☆ 先在侧栏点星收藏目标装`, 0 `SuggestPin` on ordinary parts & in R14/R15, `craft_at` / exact `(cx, 0.738, 0.142, 0.100)` life-buy / 4-way right offers, in-box bottom-right `sub_label_zh`, independent top-center `reward.skip` banner, direct bottom-HUD Q/W/E/R skill icon gold frame + `↑ 加点` (`ability_points > 0` & `!shop_open` ONLY, zero occlusion over shop gold/`刷新商店`))
    ├── capture.rs             # Single-path WGC scanner: Mode 1 draft header + Mode 2 40Hz fast `detect_shop_sign` exit shutter (`< 33ms`) & wake-on-open + `MomVisionEngine` (`rten` + `PP-OCRv6`) + background `models_sync` auto-downloader
    ├── app.rs                 # Unified Win32 message loop (0 tray icons, `×` -> `PostQuitMessage(0)`, `CombatCollapseController`, `184×32` 2-button click-through, `[⚙]` popover, draggable scrollbar, `WM_APP_ACTIVATE` clamp)
    ├── gsi_server.rs          # Local 127.0.0.1:43895 HTTP GSI receiver
    ├── steam.rs               # Read-only Steam library & GSI cfg discovery
    ├── winhttp.rs             # Keyless WinHTTP incremental OpenDota fetcher, updater & models_sync downloader
    ├── updater.rs             # Atomic .old/.new self-swap & relaunch
    └── single_instance.rs     # Named mutex single-instance guard
```

## 3. Vision, Offline `PP-OCRv6` (`rten`) & `models_sync` Architecture

- **Authoritative from Valve GSI (`127.0.0.1:43895`)**:
  - Game phase (`HeroSelection`, `StrategyTime`, `InGame`, `PostGame`), `raw_state` (`is_game_in_progress()`), `map.customgamename`, `map.matchid`. `live_match_active` is strictly `true` ONLY in `GamePhase::InGame` (preventing default `600g` from leaking into `HeroSelection`/`StrategyTime`), and Window 2 `推荐英雄` collapses immediately once GSI reports `my_hero_npc.is_some()`.
  - Player hero (`hero.name`, `hero.id`), total gold (`player.gold`), Aghanim's Shard/Scepter ownership, complete 6+3+6 owned inventory, and `mom::game::Game` abilities for pure-GSI `SkillUpHint` (tolerating Valve Dota 2 GSI omitting `hero.ability_points` by deriving `free = (level - spent - attr + gift).max(0)` while still honoring explicit `Some(0)`, active in both `PRE_GAME` intro and `GAME_IN_PROGRESS`, filtering out sub/innate abilities to the hero's 4 genuine Q/W/E/R skills: `↑ 加点` in gold ONLY when `free > 0` and live gold `+` buttons are visible, returning `None` when `free == 0`).
  - Live `MidwayCaptureCtx` forwards real `hero`, `gold`, `gsi_gold_active`, `round`, `diff`, `bag`, `scepter`, `shard`, `souvs`, `augs`, `team`, `mate_items`, and `factor` between `app.rs` and `capture.rs` so visitor evaluations (e.g. Rubick) and shop planning never see hardcoded defaults. When `gsi_gold_active == true` (`live_match_active`), authoritative Valve GSI gold strictly takes precedence over OCR `shop.gold` (never overwritten by truncated OCR values); when OCR gold is used, `mom::read` falls back to the unobstructed bottom-right HUD gold box if the shop coin icon clips a leading digit.
  - `HeroDb::load_with_embedded_baseline` & `MetaMatrix::merge_missing_heroes_from` always preserve embedded Valve/Midway-only heroes (`id=150 贝克斯`) even over stale local caches or OpenDota refreshes.
- **Single-Path WGC + Offline `rten 0.28` + `PP-OCRv6` (`capture.rs` & `mom_engine.rs`)**:
  - Legacy WinRT `Windows.Media.Ocr` is completely removed from Mode 2. Mode 2 runs ONE unified cross-platform offline OCR engine (`PP-OCRv6_det_small.onnx` + `PP-OCRv6_rec_small.onnx` + `letters.txt` via `rten 0.28`) feeding the ported `mom-core` pipeline (`read.rs`, `tongue.rs`, `advise.rs`, `mom_place.rs`, `mom_icons.rs`).
  - **Exact 4K/Ultrawide Overlay Geometry & Vision Accuracy**:
    - `midway_overlay.rs` maps normalized shop rectangles directly via `Place::shop_norm_to_screen` (zero secondary compression), and embeds optional `sub_label_zh` inside the box's bottom-right corner so adjacent shop cards never collide.
    - `is_lto_card_dimmed` samples luminance on Limited-Time Offer cards and filters out already-purchased greyed-out offers (e.g. bought Bracer).
    - `MomVisionEngine::analyze_shot` runs `read_souvenir_row` *before* `advise::reward` and merges owned souvenirs into `effective_ctx.souvs`, ensuring Crumpy's Souvenir Augment cards evaluate against real owned souvenirs.
    - Mandatory 3-pick popups (`Crumpy`, `Door Prize`, etc.) never trigger `reward.skip = true`; when an optional visitor genuinely favors walking away, `midway_overlay.rs` renders an independent dark-iron & gold banner cleanly centered above all three cards rather than covering the middle card.
  - **Zero-Break Model Auto-Sync (`models_sync.rs`)**: `fulcrum.exe` stays single-binary (`< 64 MB`) for Ed25519-signed in-place COS updates. Portable ZIPs bundle `models/` (4 files). When auto-updating from an older release where `models/` is absent locally, `capture.rs` spawns a single background WinHTTP thread to fetch `MIDWAY_MODELS_URL` (strictly under `COS_BASE_URL`), verifies exact `SHA-256` (`MIDWAY_MODELS_SHA256`), atomically extracts into `<exe_dir>/models/` (falling back to `%LOCALAPPDATA%\Fulcrum\models\`), and hot-initializes `MomVisionEngine` (showing `• 同步模型` in the top bar during sync).
  - **Zero False Occlusion**: `unread == 0` never triggers any occlusion warning. Partial `unread > 0` still renders all clearly readable columns and only suppresses `刷新商店`; the subtle top-right pill `部分栏目未识别，移开遮挡` appears only after `unread > 0` persists `>= 1500ms`.
  - **0-CPU Sleep Discipline**: Mode 1 and Mode 2 WGC sessions are mutually exclusive (`midway_active`). Capture stops immediately whenever Dota 2 is unfocused, minimized, closed, or inactive; static frames are skipped via `shot_sample_hash_bgra`.

## 4. Combat-Only Auto-Collapse, `184×32` Two-Button Click-Through & Zero-Tray UX

1. **Combat-Only Auto-Collapse (`CombatCollapseController` in `src/core/ui_nav.rs`)**:
   - **Never** modeled as "only show when shop is open". Auto-collapses strictly on entering genuine combat and auto-expands on leaving combat (unless manually collapsed via `[—]`). Clicking `[展开]` during combat sets `combat_override_expanded = true` so the panel stays expanded for the rest of that fight without fighting the user.
   - **Mode 1 (`DraftBp`)**: Combat = `GsiSnapshot::is_game_in_progress()` (`DOTA_GAMERULES_STATE_GAME_IN_PROGRESS`); non-combat = Menu / Hero Selection / Strategy Time / Pre-Game / Post-Game.
   - **Mode 2 (`Midway`)**: Combat = `classify_combat_signal(screen, round, shop_open, reward_present)` + `CombatDebounce` in `mom_engine.rs`:
     - Classifies each frame into `ExplicitSafe` (`shop_open`, `reward_present`, `up_next == true`, or top-center banner safe-room cues `后台`/`介绍`/`接下来`/`站到按钮`/`完成`/`准备`/`UP NEXT`/`BACKSTAGE`/`INTRO`/`COMPLETED`), `ActiveCombat` (active stage `1..=15` with `up_next == false` and no safe-room cues), or `Ambiguous` (occluded/blank banner).
     - **Anti-jitter debouncing (`CombatDebounce`)**: Entering combat requires `>= 2` consecutive `ActiveCombat` frames (zero single-frame false collapse); `ExplicitSafe` or GSI `!is_game_in_progress()` exits combat immediately with 0 delay; `Ambiguous` frames during combat hold `in_combat == true` until `>= 3` consecutive ambiguous frames or `>= 2500ms` elapsed so mid-fight VFX occlusions never flash the 460px panel or clear `combat_override_expanded`.
     - Verified on both real 4K Chinese screenshots (Intro/Crumpy and Backstage/Shop both evaluate `in_combat == false`).
2. **Ultra-Minimal `184×32` Collapsed Strip & Two-Button Click-Through Following**:
   - Anchored right-aligned to the expanded window's top-right corner (`apply_window_size_anchored`). Contains ONLY brand icon + `FULCRUM` (left drag handle) and TWO buttons (`[穿透]` at `x=98, w=36` + `[展开]` at `x=138, w=38`), zero `×` and zero extra controls.
   - When `click_through == true`, the main HWND keeps `WS_EX_LAYERED | WS_EX_TRANSPARENT` in BOTH expanded and collapsed states. The dedicated owned floating `ct_btn_hwnd` (`ClickThroughBtnRenderer` + `ClickThroughPressMachine`) dynamically aligns over:
     - Expanded mode: single `[穿透]` button (`x=304..336`).
     - Collapsed mode: BOTH adjacent `[穿透]` + `[展开]` buttons (`x=98..176`), so both click-through toggle and manual expand remain 100% clickable with zero bounce-back.
3. **Zero System Tray + Unified `[⚙]` Settings Popover + Draggable Scrollbar**:
   - System tray (`tray.rs`) is completely removed (`0` tray icons). Top-bar `×` executes `PostQuitMessage(0)` for clean exit; `Alt+B` toggles visibility; re-launching sends `WM_APP_ACTIVATE` which restores, clamps to the active monitor work area, and brings to `HWND_TOP`.
   - Shared `[⚙]` `SettingsPopover` (`228×192`, anchored `x=220, y=40`) works identically in Mode 1 & Mode 2 (closes on outside click / `Esc` / `[⚙]`, blocks underlying clicks & wheel): window opacity 3-segment bar, `战斗自动收起` toggle, `重置当前面板`, `刷新排位高分局数据`, `检查更新` + `v0.2.6`, and `Alt+B`.
   - Mode 1 & Mode 2 share `ScrollbarGeometry` + `ScrollbarDragState` (`14 DIP` right-edge hit zone, `4 DIP` idle → `6 DIP` `#B89758` hover/drag). `SetCapture(hwnd)` and `ReleaseCapture()` are strictly invoked outside `RefCell::borrow_mut()` scopes to prevent re-entrant borrow panics.

## 5. Pure-Rust Offline Asset, 4K Gate & Release Pipeline (`xtask`)

- `assets/meta_matrix.json` & `assets/hero_portraits.bin` (`FPA1`, **128 Valve heroes** including `id=150` `贝克斯` / Bex & Bogg official portrait).
- `assets/midway_data.json` & `assets/midway_items.bin` (`FPA1`, 199 item icons, 31 heroes with data-mined `build_archetypes` + R0 double-gated `opening_souvenirs`/`opening_souvenir_wr`, 5 cross-hero `neutral_archetypes` (`side_gunner`, `deploy_turrets`, `tag_team`, `death_ward`, `arcane_bolt`) with unbiased R0 `r0_win_rate` & per-hero R0 `hero_win_rates`, natural single-list scores `EB(κ=80) × min(rate/15%, 1.0)` with zero silent fallback).
- Runtime archetype transition gates (`src/core/midway/mod.rs`): R0 one-time auto-switch explicitly enforces dual gates (`cand_wr >= def_wr + 2.0`, neutral `hero_adj_lift >= 3.0`, hero-specific `b_base_wr >= def_wr - 3.0`); mid-run `R1+` `switch_hint` explicitly enforces positive unbiased WR gain (`cand_wr > cur_wr`).
- `xtask build-models-pack`: builds deterministic `dist/midway-models-v1.zip` (4 files) and prints exact SHA-256.
- `xtask verify-real-4k`: runs `MomVisionEngine` + `PP-OCRv6` end-to-end against 11 real 4K Chinese Dota 2 screenshots (v0.2.5 Shop & Crumpy, v0.2.6 Shop/Rubick/Crumpy, v0.2.9 Timbersaw Owned-Part & 7g Eul's->Wind Waker, v0.2.10 5-skill Windranger Craftable Dragon Lance 550g, v0.2.11 3×3 Augment Socket-Picker Modal `物品额外充能` -> `slot5` Ballista & Snapfire Craftable `护腕 合→艾莫克之鞋 · 216g` icon match, v0.2.12 Oracle Lv1 Intro 5-slot `[0,1,2,4]` skill-up with omitted GSI `ability_points` & `PRE_GAME`) + 2 pregame real captures (`pregame-heropick-ref.png` & `pregame-perk-ref.png`), asserting 13/13 hard gates and `in_combat == false`.
- `xtask render-v0212-verify`: renders `/Users/rin/.rin/work/fulcrum/v0212-verify/verify-v0212-oracle-skill.png` (real 4K Oracle Lv1 Intro end-to-end overlay aligning `R 虚妄之诺` and its live gold `+` button across the 5-slot innate-gap HUD).
- `xtask render-v0211-verify`: renders `/Users/rin/.rin/work/fulcrum/v0211-verify/verify-v0211-socket-picker.png` (4-panel high-res verification sheet covering real 4K end-to-end `BestItem` `slot5` Ballista, `AnySocket` Teal highlight, `Unusable` title-bar hint, and non-modal zero-draw check).
- `xtask package` & `xtask publish-cos`: bundles `Fulcrum-v0.2.12-win64-portable.zip` (`fulcrum.exe < 64 MB` + `models/` 4 files) and publishes `fulcrum.exe`, portable zip, `midway-models-v1.zip` (SHA-256 verified), and Ed25519-signed `latest.json` to personal COS.
