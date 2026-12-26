# Fulcrum Feature Map

## Locked Decisions
定案见 `rin_memory({entity:"fulcrum"})`。

## Portable Core (`src/core/`)
- `atlas.rs`: Zero-dependency `FPA1` binary image atlas encoder/parser (`assets/hero_portraits.bin` for 127 heroes, `assets/rpg_icons.bin` for 625 RPG items/souvenirs/affixes: 349 Valve/Steam CDN + 276 unique forged emblems).
- `model.rs`: `AppMode` (`DraftBp` / `RpgGuide`), `MetaMatrix`, `HeroData`, `HeroDb` (indexed by hero ID / NPC name / symmetric matchup lookup), `DraftMode` (`AllPick` / `CaptainsMode`), `DraftAction` (`Pick` / `Ban`), `SyncSource` (`GsiSpectator` / `GsiPlayer` / `VisionAuto` / `Waiting`), official Valve 7.34+ 24-step `CM_SEQUENCE_24`, `DraftState`, `ActiveTurn`, and backward-compatible `UserPrefs` (with `#[serde(default)]` RPG fields).
- `engine.rs`: Unified 3D log-odds recommendation engine (`logit(p) = ln(p/(1-p))`) with Empirical Bayes shrinkage (`κ = 150`), complementary synergy, 6D concave composition potential, automatic Pick vs Smart Ban (`recommend_bans`) switching, and live Radiant vs Dire win-rate balance (`compute_draft_balance`).
- `search.rs`: Instant hero search supporting Chinese names, English names, pinyin initials & community slang (`df/am/敌法`, `sf/ym/影魔`, `kael/卡尔`, etc.), used inside the on-demand click-to-override slot popover.
- `gsi.rs`: Full Valve Dota 2 GSI JSON parser (Mode 1 `draft`/`hero`/`player`/`map` + Mode 2 `map.customgamename`, `player.gold`, `hero.level`, `items` `slot0..8`/`stash0..5`/`neutral0`, `abilities` `ability0..5`), `apply_gsi_snapshot` state machine, `gamestate_integration_fulcrum.cfg` generator (`127.0.0.1:43895`), Steam `libraryfolders.vdf` parser, and read-only `-gamestateintegration` detector.
- `rpg/` (Mode 2 Dark Carnival Act II / Midway of Madness pure logic engine):
  - `rpg/mod.rs`: `detect_rpg_mode` custom game matcher and `ModeRouter` (auto/manual dual-mode routing).
  - `rpg/catalog.rs`: `RpgCatalog` / `RpgCatalogDb` loader, multi-index lookup, cycle-safe recursive recipe tree expansion, and real-time owned-item deficit computation.
  - `rpg/tracker.rs`: `BuildTracker` 3-state route lock & hysteresis anti-jitter state machine (`Candidate` / `Locked` / `PivotSuggested`), manual pin/cycle/entry, and next-skill-slot guidance.
  - `rpg/shop_solver.rs`: Strict-budget gold + inventory + shop purchase sequence solver (`合!` / `买 1..3` / `锁 -Xg` / `刷` / `?`) and 3-pick-1 souvenir/affix recommender (`主推` / `备选` / `避坑` / `?`).
  - `rpg/hero_pick.rs`: Opening hero Top 3 recommender with unlocked-hero filter, Empirical Bayes D5 winrate shrinkage (`κ = 80`), ally aura deduplication, and 4D role gap completion.
  - `rpg/copy_lint.rs`: Automated player-visible copy redline validator (0 jargon, 0 engineering terms, 0 em-dash/semicolon, short reasons `<= 8` chars) and baked data-quality regression locks (recipe trees, souvenir tag diversity, affix name uniqueness).
  - `rpg/vision_layout.rs`: Normalized 16:9 (`1080p`/`1440p`/`4K`) & pillarboxed 21:9 (`3440×1440`) real Dark Carnival Act II 4-column shop (main 3 columns + `限时特惠` deals + top component row + `刷新商店` reroll ROI) and 3-pick-1 souvenir popup ROI mapper, color-structure + icon-NCC scene discriminator (`Shop`/`TrioPopup`/`Combat`), Windows `zh-Hans-CN` split-radical OCR repair (`repair_zh_ocr_text`), cross-platform OCR price parser (`parse_price_text`, handling `总计:` & `▼`/`▲` discount arrows), and safe OCR title fallback (`match_shop_item_by_title` / `match_trio_by_title` with official Dota 2 zh aliases + 1-char fuzzy matching).
- `vision.rs`: 16:9 (1080p / 2K / 4K) top-bar 10-slot pick + 10-slot ban-strip coordinate mappers, generalized `IconFeature` (`PortraitFeature` alias) color + RGB histogram + luminance-gradient NCC matcher, Mode 2 `RpgIconMatcher` (language-agnostic shop/trio icon matching from embedded `assets/rpg_icons.bin`), and read-only Valve VPK v1/v2 directory inspector.
- `hotkey.rs`: Cross-platform Win32 virtual-key hotkey specification parser & formatter (`Alt+B` toggle, `Alt+R` RPG rescan).

## Windows Native Platform (`src/platform/`)
- `d2d.rs`: Hardware D3D11 (WARP fallback) + DXGI + DirectComposition + Direct2D + DirectWrite + WIC (`IWICImagingFactory`) graphics engine, lazy `ID2D1Bitmap1` portrait & RPG icon texture caches, chamfered/gradient primitives, and headless WIC PNG offscreen export.
- `ui.rs`: Mode 1 portrait-first Dota 2 forged-iron & bronze tactical HUD (`460×600` DIP expanded + `324×40` DIP collapsed mini capsule) with top-bar `BP | 狂欢` dual-mode toggle.
- `ui_rpg.rs`: Mode 2 forged-iron & bronze RPG HUD supporting combat collapsed capsule (`324×40` DIP, `齐件即合` on 0 deficit), shop companion compact strip (`252×156` DIP), and expanded 3-tab panel (`460×600` DIP: `构筑路线` / `手动补录` / `选人推荐`) with live recognition double-insurance cards and 4:3 component icons on every recipe pill & shop recommendation chip (with forged-iron bronze rune fallback).
- `app.rs`: Win32 message loop, `ModeRouter` auto/manual switching, global `Alt+B` & `Alt+R` hotkeys, drag/pin/collapse/hide, IMM32 Chinese IME support, Mode 2 background vision/overlay integration (`2 Hz` shop/trio, `0.7 Hz` combat, instant `Alt+R` wake), and headless `--demo-capture` Mode 1 + Mode 2 (panel + overlay badges) WIC PNG verification renderer.
- `ocr.rs`: Windows 10/11 native offline `Windows.Media.Ocr` dual-engine wrapper (`zh-Hans-CN` for Chinese titles with `repair_zh_ocr_text` radical repair + `en-US` for clean digits/prices, safe user-profile fallback) with strict confidence gating (`None` -> `?`).
- `overlay.rs`: Independent DirectComposition click-through full-client-area overlay (`WS_EX_TRANSPARENT | WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP` + `SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE)` anti-self-occlusion) drawing DPI-scaled forged-iron `OverlayBadge`s (`合!`, `买 1..3`, `锁 -Xg`, `避坑`, `?`, `刷`) only when Dota 2 is foreground and Shop/Trio is active.
- `steam.rs`, `gsi_server.rs`, `capture.rs`, `winhttp.rs`, `tray.rs`, `single_instance.rs`: Steam GSI auto-discovery, local HTTP listener, passive GDI vision scanners (Mode 1 draft header + Mode 2 throttled RPG shop/trio), keyless WinHTTP OpenDota & `rpg_catalog.json` incremental updater (with `schema_version` + `copy_lint` verification & atomic cache write), system tray, and single-instance mutex.

## Pure Rust Asset & Release Pipeline (`xtask/`)
- `xtask/src/main.rs` + `xtask/src/meta_zh.rs` + `xtask/src/rpg_data.rs` + `xtask/src/rpg_zh.rs`:
  - `fetch-meta`: Rate-limited (`<=53 req/min`) OpenDota `heroStats` + per-hero `matchups` fetcher writing `assets/meta_matrix.json`.
  - `fetch-rpg-data`: Pure Rust Dark Carnival Act II catalog baker pulling official `SteamDatabase/GameTracking-Dota2` hero lists & VDF `ItemRequirements` recipes (182 parsed) and MIT `umidsodikov/midway-of-madness-plus` datasets with mandatory `copy_lint` gate, writing offline `assets/rpg_catalog.json` (31 heroes, 199 items with 130 recipe trees incl. all 28 antiques, 186 souvenirs, 240/240 unique affix names, 62 archetypes).
  - `build-portraits`: Valve/Steam CDN official 16:9 hero portrait downloader & JPEG-in-`FPA1` packer writing `assets/hero_portraits.bin` (127 heroes, ~2.1 MB).
  - `build-rpg-icons`: Pure Rust RPG item/souvenir/affix icon baker packing `assets/rpg_icons.bin` (`FPA1` format, 625 icons: 349 Steam CDN + 276 unique forged-iron runes).
  - `build-icon`: Deterministic Lanczos3 icon baker generating `assets/icon.png` (256px) and multi-resolution `assets/fulcrum.ico` (256/64/48/32/16px) from a 1024px transparent PNG.
  - `package`: Pure Rust portable Windows Release ZIP packager (`dist/Fulcrum-v*-win64-portable.zip`, bundling `Fulcrum/fulcrum.exe`, `Fulcrum/README.md`, `Fulcrum/THIRD_PARTY_NOTICES.md`, `Fulcrum/LICENSE`).
  - `stitch-verify`: Pure Rust 3-state HUD verification sheet stitcher (`<= 1800px`).
