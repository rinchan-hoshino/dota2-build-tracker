# Fulcrum Architecture

Fulcrum is a single-binary, zero-login Windows native Dota 2 Ranked BP (All Pick & Captain's Mode) tactical HUD written in pure Rust (`Direct2D` + `DirectWrite` + `DirectComposition` + `WIC`).

## 1. Module Boundaries

- **`src/core/` (Cross-platform pure logic, 100% unit-tested on macOS/Linux/Windows)**
  - `model.rs`: Hero database (`HeroDb`), 24-step Valve 7.34+ Captain's Mode sequence (`CM_SEQUENCE_24`), `DraftState`, layered premultiplied alpha profiles (`OpacityPreset` / `SurfaceAlphaProfile`), and backward-compatible `UserPrefs`.
  - `engine.rs`: 3D log-odds recommendation engine (`logit(p) = ln(p/(1-p))`) with Empirical Bayes shrinkage (`κ = 150`), ally synergy, 6D concave team-composition potential, Pick/Ban auto-switching, and live Radiant vs Dire balance.
  - `gsi.rs`: Valve Dota 2 GSI JSON parser (`draft`/`hero`/`player`/`map`), `gamestate_integration_fulcrum.cfg` generator, and read-only Steam `libraryfolders.vdf` / `localconfig.vdf` parsers.
  - `vision.rs`: 16:9 (1080p/2K/4K) top-bar 10-pick + 10-ban coordinate mapping, `PortraitFeature` RGB + histogram + luminance-gradient NCC matcher (with ban red-slash handling), and `FPA1` atlas template loader.
  - `ui_nav.rs`: Top-bar non-overlapping button geometry (`TopBarLayout`), `TrayCommand` / `TrayMenuSnapshot`, and deterministic `WindowShellState` state machine.
  - `updater.rs`: Strict SemVer ordering, personal COS URL prefix allowlist, RFC 8032 Ed25519 manifest signature verification, PE `MZ` + SHA-256 checks.
- **`src/platform/` (Windows Win32 / D2D1 / DComp / WinHTTP shell)**
  - `app.rs`: Win32 message loop, `WS_EX_NOACTIVATE` + `WM_MOUSEACTIVATE(MA_NOACTIVATE)` focus protection, `WDA_EXCLUDEFROMCAPTURE` anti-self-occlusion, `Alt+B` / `Alt+T` global hotkeys, and 50ms `Alt`-hold temporary takeover in click-through mode.
  - `tray.rs`: Re-entrancy-safe system tray icon and modal popup menu.
  - `ui.rs` & `d2d.rs`: Forged-iron & bronze Direct2D/DirectComposition renderer (`460×600` expanded, `324×40` manual-only collapsed capsule).
  - `capture.rs`, `gsi_server.rs`, `steam.rs`, `winhttp.rs`, `single_instance.rs`, `updater.rs`: Read-only passive capture, local HTTP GSI listener, Steam discovery, keyless WinHTTP client, single-instance guard, and atomic `MoveFileExW` in-place self-updater.
- **`xtask/` (Pure Rust asset & release pipeline, 0 `.py` files)**
  - `fetch-meta`, `build-portraits`, `build-icon`, `package`, `init-signing-key`, `publish-cos`, `stitch-verify`.

## 2. Desktop Shell Safety Invariants

1. **Zero `RefCell` Re-entrancy Panic on Tray Right-Click**:
   - `WM_APP_TRAY` (`WM_RBUTTONUP`) acquires a brief read-only borrow of `APP` solely to copy `(HWND, TrayMenuSnapshot)`, then **drops the borrow completely** before calling `show_tray_context_menu`.
   - `show_tray_context_menu` invokes `TrackPopupMenu(..., TPM_RETURNCMD | TPM_NONOTIFY, ...)` followed by `PostMessageW(hwnd, WM_NULL, 0, 0)`. Background `WM_TIMER` / `WM_APP_GSI_UPDATE` / `WM_APP_VISION_UPDATE` callbacks firing during the modal menu loop can safely `borrow_mut()` without panicking, and the chosen `TrayCommand` is dispatched synchronously after the menu closes.
2. **Click-Through & Focus Protection**:
   - The main window carries `WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP` and handles `WM_MOUSEACTIVATE` by returning `MA_NOACTIVATE` whenever inline hero search is closed, preventing accidental Dota 2 focus theft.
   - Click-through toggles `WS_EX_TRANSPARENT` + `WM_NCHITTEST(HTTRANSPARENT)` cleanly via `Alt+T`, top-bar `穿透`, or tray menu, and always releases any active drag capture before changing state.
   - Collapse into the `324×40` mini capsule is strictly manual (never triggered automatically by GSI or background timers).
