# Fulcrum Feature Map

## Locked Decisions
- **Pure Rust Asset & Release Pipeline**: 0 `.py` files across the entire repository; all OpenDota matrix fetching, Valve 16:9 portrait atlas baking, multi-resolution ICO baking, and portable ZIP packaging live in `xtask/`.
- **Personal Tool Distribution Boundary**: Zero references to any studio domain; all binary releases ship via personal GitHub Releases (`Fulcrum-v*-win64-portable.zip`), with runtime incremental stats fetched directly from OpenDota public API.
- **Dota 2 Forged-Iron & Portrait-First HUD**: Obsidian iron (`#0B0D10`), brushed slate (`#13161C`/`#1B1F27`), weathered bronze chamfers (`#B89758`/`#6F5A35`), restrained Radiant emerald (`#3E8E63`) & Dire crimson (`#9E322D`) accents, and hardware-accelerated 16:9 hero portraits via WIC + `ID2D1Bitmap1`.

## Portable Core (`src/core/`)
- `atlas.rs`: Zero-dependency `FPA1` binary hero portrait atlas encoder/parser (`assets/hero_portraits.bin`, ~2.1 MB for all 127 active heroes).
- `model.rs`: `MetaMatrix`, `HeroData`, `HeroDb` (indexed by hero ID / NPC name / symmetric matchup lookup), `DraftMode` (`AllPick` / `CaptainsMode`), `DraftAction` (`Pick` / `Ban`), `SyncSource` (`GsiSpectator` / `GsiPlayer` / `VisionAuto` / `Waiting`), official Valve 7.34+ 24-step `CM_SEQUENCE_24`, `DraftState` (5v5 Radiant/Dire picks + 7v7 Radiant/Dire bans + AP bans with strict `unavailable_set()`), `ActiveTurn`, and `UserPrefs`.
- `engine.rs`: Unified 3D log-odds recommendation engine (`logit(p) = ln(p/(1-p))`) with Empirical Bayes shrinkage (`κ = 150`), complementary synergy, 6D concave composition potential, automatic Pick vs Smart Ban (`recommend_bans`) switching, and live Radiant vs Dire win-rate balance (`compute_draft_balance`).
- `search.rs`: Instant hero search supporting Chinese names, English names, pinyin initials & community slang (`df/am/敌法`, `sf/ym/影魔`, `kael/卡尔`, etc.), used inside the on-demand click-to-override slot popover.
- `gsi.rs`: Full Valve Dota 2 GSI JSON parser, `apply_gsi_snapshot` state machine, `gamestate_integration_fulcrum.cfg` generator (`127.0.0.1:43895`), Steam `libraryfolders.vdf` parser, and read-only `-gamestateintegration` detector.
- `vision.rs`: 16:9 (1080p / 2K / 4K) top-bar 10-slot pick + 10-slot ban-strip coordinate mappers, color + RGB histogram + luminance-gradient NCC portrait matcher, and read-only Valve VPK v1/v2 directory inspector.
- `hotkey.rs`: Cross-platform Win32 virtual-key hotkey specification parser & formatter (`Alt+B` default).

## Windows Native Platform (`src/platform/`)
- `d2d.rs`: Hardware D3D11 (WARP fallback) + DXGI + DirectComposition + Direct2D + DirectWrite + WIC (`IWICImagingFactory`) graphics engine, lazy `ID2D1Bitmap1` portrait texture cache (normal + desaturated darkened ban textures with crimson diagonal slash), chamfered/gradient primitives, and headless WIC PNG offscreen export.
- `ui.rs`: Portrait-first Dota 2 forged-iron & bronze tactical HUD (`460×600` DIP expanded + `324×40` DIP collapsed mini capsule):
  - Live auto-sync chamfered status indicator (`GSI 观战直连` / `实况视觉跟盘` / `等待选人`).
  - Captain's Mode 24-step timeline + live turn clock & Radiant vs Dire win-rate balance bar with bronze diamond indicator.
  - 5v5 Radiant/Dire 16:9 hero portrait strips (hover reveals Chinese nameplate) + 7v7 compact desaturated ban portrait strips with crisp crimson diagonal slashes.
  - Automatic Pick (`推荐选用`) vs Ban (`⊘ 推荐禁用 TOP 5`) portrait rows (`72×40` 16:9 portrait + metallic 1–5 position plate + win-rate delta horizontal bar + max 2 ultra-short 2–4 char tactical tags).
  - Collapsed mini capsule showing lead win-rate + Top 2 hero mini 16:9 portraits.
- `app.rs`: Win32 message loop, global `Alt+B` toggle, drag/pin/collapse/hide, IMM32 Chinese IME support inside override popover, and headless `--demo-capture` 3-state WIC PNG verification renderer.
- `steam.rs`, `gsi_server.rs`, `capture.rs`, `winhttp.rs`, `tray.rs`, `single_instance.rs`: Steam GSI auto-discovery, local HTTP listener, passive GDI vision scanner, keyless WinHTTP OpenDota incremental updater, system tray, and single-instance mutex.

## Pure Rust Asset & Release Pipeline (`xtask/`)
- `xtask/src/main.rs` + `xtask/src/meta_zh.rs`:
  - `fetch-meta`: Rate-limited (`<=53 req/min`) OpenDota `heroStats` + per-hero `matchups` fetcher writing `assets/meta_matrix.json`.
  - `build-portraits`: Valve/Steam CDN official 16:9 hero portrait downloader & JPEG-in-`FPA1` packer writing `assets/hero_portraits.bin` (127 heroes, ~2.1 MB).
  - `build-icon`: Deterministic Lanczos3 icon baker generating `assets/icon.png` (256px) and multi-resolution `assets/fulcrum.ico` (256/64/48/32/16px) from a 1024px transparent PNG.
  - `package`: Pure Rust portable Windows Release ZIP packager (`dist/Fulcrum-v*-win64-portable.zip`).
  - `stitch-verify`: Pure Rust 3-state HUD verification sheet stitcher (`<= 1800px`).
