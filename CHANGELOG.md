# Changelog

All notable changes to Dota 2 Build Tracker (DBT) are documented in this file.

## [0.5.2] - 2026-12-31

### Changed
- **Midway PVE pure cleared-run sample ranking**: Replaced all Midway PVE win rates, Empirical Bayes shrinkage, and signed `+/-%` deltas with high-difficulty (`d>=5 && w==1`) cleared-run sample counts (`clear_count`) and cleared-run shares (`clear_share%`) across heroes, archetypes, 6-slot kits, Core/Utility/Other items, augments, souvenirs, and skill orders.
- **Zero red/green statistical coloring**: Removed `radiant_green`, `dire_red`, and `TEXT_CRIMSON` from all Midway statistical displays and in-game overlays; kept warm gold/ivory/muted/dim hierarchy, `<0.1%`/`<1%` low-share formatting (never `0.0%`), and `--` bottom-sinking for zero-sample `Other` items.
- **6-slot kit card layout**: Upgraded the 44px left column inside the locked 56px kit row to show `[★ #N]`, cleared share `% ▾`, and compact cleared count `n=` (dimmed when `n < 15`); removed per-slot missing-delta `±%` badges while preserving the underlying `item_miss_drop` R4~R6 antique engine and bounded monotone utility projections.
- **Midway favorites simplification**: Removed starring for Midway heroes, archetypes, and souvenirs (souvenir drawer chips are now static read-only references) while preserving Midway items, augments, skill priority, and Draft BP comfort heroes, with silent compatibility for legacy 5-dimension `prefs.json`.
- **Click-through interception shell**: Replaced Window 3 D2D redrawing with a pure USER32/GDI `LWA_ALPHA=1` mouse interception shell aligned via `GetClientRect + ClientToScreen` + GPUI prepaint bounds, keeping the collapsed strip's expand button 100% click-through.

## [0.5.1] - 2026-12-31

### Fixed
- **Click-through crash & UI freeze**: Broke the synchronous `WM_WINDOWPOSCHANGED` -> `BridgeEvent::MainWindowMovedOrResized` -> `SetWindowPos(SWP_FRAMECHANGED)` feedback loop across four layers (subclass geometry filter + coalescing token, Win2 style delta guards, dual-key idempotent `CtWindowSyncTracker` with `SWP_NOOWNERZORDER`, and bounded micro-batching with `YieldOnce`).
- **Cross-process mouse pass-through**: Applied paired `WS_EX_LAYERED | WS_EX_TRANSPARENT` while preserving `WS_EX_NOREDIRECTIONBITMAP` when click-through is enabled, and restored GPUI's native window styles cleanly on disable.
- **Win32 `AppCell` re-entrancy**: Routed all Win32 window geometry, visibility, topmost, IME focus, and click-through updates through a single-flight asynchronous shell sync outside GPUI's `AppCell` borrow.
- **Cold-launch safety & crash diagnostics**: Click-through is now transient (always starts `false` on launch and is never serialized as `true` in `prefs.json`), guarded by a Window 3 survival fallback, and backed by a bounded `crash.log` panic hook with backtraces.

### Changed
- **Unified click-through button styling**: Replaced the mismatched neon-purple chamfered octagon text overlay with a single-source Forged Gold visual spec (`CtButtonVisualSpec`) shared 1:1 between GPUI Window 2 and Direct2D Window 3 (circular 24x24 cursor vector when expanded, 38x20 `r=2` `Segoe UI 9px` pill when collapsed, with Windows 11 DWM border/rounding stripped).

## [0.5.0] - 2026-12-30

### Changed
- Renamed project to **Dota 2 Build Tracker (DBT)** with lossless settings/data migration from legacy installs and dual-channel updater compatibility.
- Added counterfactual missing-item priority for 6-slot Midway kits, 5-dimension cross-match favorites, and a compact 56px kit layout.
