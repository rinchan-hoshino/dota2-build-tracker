# Fulcrum Architecture

Fulcrum is a zero-login, single-file native Windows desktop assistant for Dota 2 written in 100% pure Rust (0 `.py` files across the entire repository). It operates strictly via official Valve Game State Integration (GSI) and passive GDI screen-region capture—zero memory reading, zero DLL injection, zero `SetWindowsHookEx`.

## 1. Dual-Mode Architecture

Fulcrum runs two tightly integrated modes inside one executable (`fulcrum.exe`):

| Mode | Purpose | Activation | Windows Used |
| :--- | :--- | :--- | :--- |
| **Mode 1 (`DraftBp`)** | Ranked All Pick & Captain's Mode real-time BP draft assistant | Default; auto-activates on standard Dota 2 matches (`customgamename == None`) | Single unified 460×600 Forged-Iron HUD (`324×40` collapsed capsule) |
| **Mode 2 (`Midway`)** | Midway of Madness (*Dark Carnival Act II*) build & shop assistant | Auto-activates when GSI reports `map.customgamename` containing `dark_carnival`; also switchable anytime via top-bar `[BP \| 迷乱]` capsule or tray menu | **Window 1**: Full-screen 100% click-through transparent overlay locked to Dota 2's client area (`midway_overlay.rs`)<br>**Window 2**: Same 460×600 Forged-Iron side panel (`midway_ui.rs`) |

Manual mode switches from the top bar or tray are respected for the duration of the current match and automatically reset when `map.matchid` changes.

## 2. Layered Module Boundaries

```text
src/
├── core/                      # 100% cross-platform pure Rust logic (tested natively on macOS/Linux/Win)
│   ├── atlas.rs               # FPA1 binary image atlas codec (hero portraits & 199 item icons)
│   ├── model.rs               # AppMode, DraftState, UserPrefs, SurfaceAlphaProfile
│   ├── gsi.rs                 # Valve GSI JSON parser (draft/hero/player/map/items/abilities)
│   ├── engine.rs              # Mode 1 3D log-odds Empirical Bayes BP engine
│   ├── search.rs              # Mode 1 hero search (ZH/EN/pinyin/slang)
│   ├── vision.rs              # Mode 1 top-bar 10-pick + 10-ban NCC matcher
│   ├── ui_nav.rs              # Pixel-identical Mode 1/2 TopBarLayout, ClickThroughPressMachine, WindowShellState, TrayCommand
│   ├── updater.rs             # RFC 8032 Ed25519 signed self-update verifier
│   └── midway/                # Mode 2 pure engine
│       ├── mod.rs             # MidwaySession runtime coordinator
│       ├── data.rs            # Embedded midway_data.json indexed database
│       ├── archetype.rs       # Opening build archetype recommendation & isolated Star buckets
│       ├── recommend.rs       # Single-metric (in_native_pool && display >= +2.0% win_points) Core/Utility dual-column engine & 5-category `其他` pool
│       ├── recipe.rs          # Multi-recipe optimal craft tree & antique ready-to-roll state
│       ├── augment.rs         # Attached-part & standalone augment legality, socket & ROI scoring
│       ├── shop.rs            # 2-frame anti-jitter ShopStabilizer & OverlayScene builder
│       └── vision.rs          # ShopGeometry, 6×4 icon matcher, SHOP sign detector, OCR matchers
└── platform/                  # Windows-native Win32 + Direct2D/DirectComposition/WinRT layer
    ├── d2d.rs                 # D3D11/DXGI/DComp/D2D/DWrite/WIC engine + portrait & item bitmap caches
    ├── ui_chrome.rs           # Shared theme tokens, window shell, pixel-identical top bar, collapsed capsule, segmented bar, chips, footer, scrollbar
    ├── ui.rs                  # Mode 1 Forged-Iron HUD renderer (relocated [AP | CM] in subheader)
    ├── midway_ui.rs           # Mode 2 460×600 dual-column panel, 31-hero picker popover, honest idle pricing, 5-category `其他` grid
    ├── midway_overlay.rs      # Mode 2 Window 1 full-screen transparent click-through overlay
    ├── capture.rs             # Mode 1 header scanner + Mode 2 local-ROI scanner & WinRT OCR
    ├── app.rs                 # Unified Win32 message loop, hotkeys, DPI/drag/scroll, prefs persistence
    ├── tray.rs                # Lock-free TPM_RETURNCMD system tray menu
    ├── gsi_server.rs          # Local 127.0.0.1:43895 HTTP GSI receiver
    ├── steam.rs               # Read-only Steam library & GSI cfg discovery
    ├── winhttp.rs             # Keyless WinHTTP incremental OpenDota fetcher & update downloader
    ├── updater.rs             # Atomic .old/.new self-swap & relaunch
    └── single_instance.rs     # Named mutex single-instance guard
```

## 3. GSI vs Passive Vision Boundaries

- **Authoritative from Valve GSI (`127.0.0.1:43895`)**:
  - Game phase (`HeroSelection`, `StrategyTime`, `InGame`, `PostGame`), `map.customgamename`, `map.matchid`.
  - Player hero (`hero.name`, `hero.id`), total gold (`player.gold`), Aghanim's Shard/Scepter ownership, and complete 6+3+6 owned inventory (`items.slot0..5`, `backpack0..2`, `stash0..5`).
  - Spectator/tournament full `draft` block for Mode 1.
- **Passive Window-Only `Windows.Graphics.Capture` (WGC) Vision (`capture.rs`)**:
  - Uses pure single-path `Windows.Graphics.Capture` (`IGraphicsCaptureItemInterop::CreateForWindow` + `Direct3D11CaptureFramePool::CreateFreeThreaded` + `D3D11_USAGE_STAGING` readback with strict `RowPitch` row copying, subscribing to `item.Closed` to rebuild invalidated sessions). Sets `IsCursorCaptureEnabled(false)` and `IsBorderRequired(false)`, aligns client coordinates via `DwmGetWindowAttribute(DWMWA_EXTENDED_FRAME_BOUNDS)` + `ClientToScreen(0, 0)`, slices all ROIs in-memory from the latest frame (reusing the cached frame when stationary). Mode 1 and Mode 2 scanner threads are strictly mutually exclusive via shared `midway_active` (at most 1 WGC session on `dota_hwnd` at any moment), and both threads immediately close their WGC session & frame pool whenever Dota 2 leaves foreground, minimizes, closes, exits Mode 2, or (in Mode 1 with GSI online) leaves Hero Selection/Strategy Time. Never sets `WDA_EXCLUDEFROMCAPTURE`, so Fulcrum remains normally capturable by QQ/OBS/screenshot tools.
  - **Mode 2 sleep discipline**: Scanner idles at low-duty `300–350ms` sleep whenever `AppMode != Midway`, Dota 2 is minimized, or neither Dota 2 nor Fulcrum is foreground; polls at `180ms` during combat and `55ms` while the shop is open.
  - **Shop Sign & Steady-State Hash**: Slices only the vertical 3/4-column `SHOP`/`商店` sign strips (`<0.3ms`). Only when open does it inspect `shop_core_roi` (plus a one-shot silent top-bar `stage_roi` OCR to auto-track the current round internally for R11 early-filler exit and R13+ thresholds—never exposed in UI). A 16×10 quantized luminance FNV-1a hash (`roi_sample_hash_rgb24`) skips all icon matching and OCR once 2 consecutive identical frames lock.
  - **Fast Icon Templates + Targeted WinRT OCR**: Item headers and parts match against `assets/midway_items.bin` 6×4 RGB fingerprints (`<0.1ms`, strict dual threshold `L1 <= 0.120` & `margin >= 0.023`). Local WinRT `Windows.Media.Ocr` (`zh-Hans-CN` + `en-US`) runs strictly on:
    1. Tiny part augment strips and right-side `AUGMENTS` offers **only after** the `<0.2ms` color-variance pre-filter (`detect_augment_strip_tier`) fires;
    2. Individual shop column title ROIs **only when** icon template matching fails (e.g., occluded by the mouse cursor);
    3. The tiny top-center stage sign ROI (`stage_roi`) on shop open to track the round number (`STAGE 1-2`, `Round 5`, `第5关`, `5/15`).
  - **Teammates & Team Auras**: Periodically scans top-left 3 teammate portraits (reusing `FPA1` hero templates) and bottom 6+3 inventory slots — guarded by non-empty GSI `bag`, `>=1.5s` cooldown after any GSI `bag/gold` change, at least 2 recognized non-player items, and 2-frame consecutive confirmation — before annotating duplicate team auras (manually unchecked auras are excluded for the rest of the match).
  - **Socket Availability Boundary**: Valve GSI does not report per-item already-socketed augment counts; `augment.rs` therefore checks each owned item's `sockets` capacity minus session-tracked `estimated_used_sockets` (defaulting to full socket capacity when untracked).

## 4. Key State-Machine Invariants

1. **Strict 2-Frame Anti-Jitter Shop Stabilizer (`ShopStabilizer`)**:
   - States: `Idle` → `Scanning` → `Unstable` → `Locked`.
   - Signature covers every column header `item_id`, every part `item_id` + attached augment `(affix_id, tier, has_penalty)`, and every standalone augment.
   - If any expected shop column (3 or 4) is unreadable (`None`), or any color-prefiltered augment strip has pending OCR (`augment_strip_detected && augment.is_none()` / `pending_standalone_ocr`), state is strictly `Unstable`.
   - When already `Locked`, a 2-frame hover grace preserves existing column highlights if a single column is momentarily occluded while immediately suppressing `show_reroll_hint`.
   - A layout must produce identical full signatures across **2 consecutive frames** with zero unread columns and zero pending augment OCR to reach `Locked`.
   - **Hard Invariant**: `OverlayScene.show_reroll_hint` is mathematically impossible to emit unless `state == StabilityState::Locked` and zero target finished items, zero missing parts, and zero high-value augments matched.
2. **Strict Star Lock-In Highlighting (`derive_active_targets`)**:
   - Core bucket: `0` starred → highlight top auto-recommended Core items (including promoted antiques); `>=1` starred → highlight **only** starred Core items.
   - Utility bucket: `0` starred → **zero** utility items highlighted on screen; `>=1` starred → highlight **only** starred Utility items.
   - Stars are persisted per `(hero_npc, archetype)` key in `UserPrefs.midway_stars`. Switching archetypes preserves isolated Star buckets while continuing to remind the player about any uncompleted item for which components are already in the bag.
3. **True-DPI Creation & Dual-HWND Single-Button Click-Through Discipline**:
   - **Unified Brand Icon**: Both Mode 1 and Mode 2 top bars and collapsed capsules render `assets/icon.png` directly via WIC -> cached `ID2D1Bitmap1`.
   - **True-DPI Pre-Creation Sizing**: Before `CreateWindowExW`, `app.rs` queries `MonitorFromPoint` + `GetDpiForMonitor(..., MDT_EFFECTIVE_DPI)` and creates the main HWND directly at physical pixel size (`(dip * scale).round()`), preventing Win11 4K 150% DWM hit-test truncation.
   - **Window 1 (`midway_overlay.rs`)**: Permanently `WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOPMOST` (zero `WDA_EXCLUDEFROMCAPTURE`), returning `HTTRANSPARENT` and `MA_NOACTIVATE` unconditionally; completely cleared and hidden during combat (`!shop_open && hero_pick_recs.is_empty()`) or Mode 1.
   - **Window 2 (`app.rs` + `ui.rs` / `midway_ui.rs`)**:
     - **Interactive mode (`click_through == false`)**: Pure `WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE` (+ `WS_EX_TOPMOST` when pinned), strictly WITHOUT `WS_EX_LAYERED` or `WS_EX_TRANSPARENT`. 100% of the physical window is solid and clickable.
     - **Click-through mode (`click_through == true`)**: Main HWND adds `WS_EX_LAYERED | WS_EX_TRANSPARENT` so all clicks pass through to Dota 2, while an owned `FulcrumClickThroughBtnClass` popup HWND (pure `WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE`, rendered via `ClickThroughBtnRenderer`) floats at the exact physical coordinates of `btn_click_through` (`x=290, y=7.5, w=32, h=21` DIP in both modes) so the `穿透` button itself is ALWAYS clickable. Zero `Alt+T`, zero Alt-hold polling, zero automatic click-through switching. Anti-lockout invariants couple collapse and click-through cleanly.

## 5. Pure-Rust Offline Asset & Release Pipeline (`xtask`)

All offline data baking, icon packing, verification sheet rendering, and signed release publishing live under `xtask/` with zero Python scripts:

- `assets/meta_matrix.json` & `assets/hero_portraits.bin` (`FPA1`, 127 heroes) — baked via `xtask fetch-meta` & `xtask build-portraits`.
- `assets/midway_data.json` (31 heroes, 199 items with 100% plain-language Chinese one-liners, 830 affixes with 100% Chinese display names, 186 souvenirs) & `assets/midway_items.bin` (`FPA1`, 199 real item icons) — baked via `xtask build-midway` and embedded directly into `fulcrum.exe` via `include_bytes!`.
- `xtask render-midway-verify` — renders a `<= 1800px` 3-panel Mode 2 visual verification sheet using the real baked binary atlases and CJK TrueType font (`fontdue`).
- Cross-compilation from macOS targets `x86_64-pc-windows-msvc` via `cargo xwin build --release` producing a single portable `fulcrum.exe` with static CRT (`opt-level = "s"`, `lto = true`, `strip = true`).
