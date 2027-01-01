# Changelog

All notable changes to Dota 2 Build Tracker (DBT) are documented in this file.

## [0.7.0] - 2027-01-01

### Added
- **3-Section `Kit | Custom` Dual-Mode Midway Panel**: Consolidated Midway of Madness into three independent `Kit | Custom` sections (`Builds`, `Augments`, `Ability Build`) with a dedicated top selected-items icon strip (showing owned checkmarks plus 10-language `Import Kit` / `Clear` actions) in Custom Equipment mode, while preserving souvenir host prefixes (e.g. `Voodoo Staff · Damage Per Attack`) in the Augment list.
- **Unified Full Step 0–4 Shop Engine for Custom Equipment**: Removed the stripped-down Custom early-exit path so `items_mode == Custom` now runs the complete timing-aware (`p50_round`), shared-component, 6-slot main-bar, craft-closure, pin/unpin, reroll-gating, and LTO shop engine without silently falling back to Kit #1 when empty.
- **3×3 Augment Upgrade, Cleanse, and Adjacent-Amplifier Single-Socket Picker**: Extended 3×3 modal vision (`scan_socket_picker_detailed`) with calibrated 4-tier rarity rim colors (`Green=T1, Blue=T2, Purple=T3, Orange=T4`), exact per-socket indexing `k`, Eldritch curse calibration, and exact single circular socket framing (`socket_picker_gear_rect`) for Upgrade, Cleanse, and `support_adjacent`.
- **Periodic Check-Only Updater with Explicit User Consent**: Replaced silent background downloads with an hourly check-only notifier that surfaces an in-place clickable update pill in the footer and starts downloading only after explicit user confirmation.

### Changed
- **Baseline-Centered Excess Augment EV & Real `affixes.json` Tier Scaling**: Baked per-archetype equal-wealth (`diff x net_worth`) Mantel-Haenszel + Hierarchical EB `aug_win_deltas`, subtracted the per-archetype median survivorship baseline (`arch_aug_baseline`), scaled `direct_gold` by each affix's true `affixes.json` tier multiplier (`affix_tier_rel_scale`), added official `500g` permanent-socket opportunity cost (`SOCKET_EXTRACT_COST`) to standalone scroll purchases, and guaranteed archetype signature skills (e.g. `mars_gods_rebuke_dc`) stay in `CoreSkill`.
- **Unified Attached-Part Overpriced Warning (`OverpricedPartWarn`)**: Removed the `CoreSkill` and `delta > 0` exemptions so any left-column component carrying an overpriced mediocre or negative-excess affix (`actual_premium + slot_occ - total_gold >= 500g` before R13) emits a distinct amber warning badge instead of a green primary buy and keeps Shop Reroll available.
- **Physical Multiplier Valuation for `support_all` & `support_adjacent`**: Replaced the heuristic `filled * 100 + empty * 2` carrier score and static `+9.02%` shop valuation with a unified physical multiplier over actual socketed augments' excess WR lift plus remaining-round expected fills across both shop/reward evaluation and 3×3 Apply socket selection.
- **Data-Driven LTO Socket Tools & Pure `item_extra_charge` EV**: Priced `upgrade` / `cleanse` / `extract` / `duplicate` LTO socket tools directly via marginal tier gains and host survival weights, and removed the artificial `item_synergy_bonus` from `item_extra_charge` while strictly separating the 4 passive-cooldown synergy items from ordinary active items.
- **Pure-Data Visitor Scoring**: Removed hand-coded score clamps across all 17 Midway visitors, trusting empirical `visitor_stats` and live runtime precondition gates directly.

## [0.6.6] - 2027-01-01

### Fixed
- **Strict Kit-Only Shop Targeting (Zero Out-of-Kit Sunk-Cost Hijacking)**: Disabled out-of-kit sunk-cost item promotion whenever an active build kit or starred target is present, preventing shared components claimed by starred kit targets (such as Blade of Alacrity reserved for Aghanim's Scepter) from triggering false highlights on unrelated shelf items like Dragon Lance.
- **Aligned Shop Reserve (`keep_gold`), Reroll Gating, and Live `shop.factor` Economy**: Scoped `keep_gold` strictly to unfinished targets actually present or pinned on the current shop shelf, recomputed post-purchase remaining gold from live `bag_counts` scaled by `shop.factor` and conservative difficulty-aware round income (`mom.held(diff, r, 1)`), and removed the blanket `keep_gold > 0` reroll block so surplus free gold `g_free = (sim_gold - keep_gold).max(0)` properly triggers Shop Reroll instead of falsely displaying Save Gold.
- **Hero-Specialized Neutral Souvenir Builds (`by_hero` for All 31 Heroes × 5 Neutrals)**: Added per-hero overrides (`HeroNeutralOverride`) inside all 5 neutral souvenir archetypes, combining direct clustering on sample-sufficient `(hero, neutral)` runs with Empirical Bayes hero-prior fusion and cross-role support-item filtering so carry/caster heroes (such as Mirana and Lina on Keen Turrets or Arcane Bolt) always receive authentic hero-legal builds with zero support-item pollution.

## [0.6.5] - 2027-01-01

### Fixed
- **D3D11 Compiled Shaders & Startup Reliability**: Fixed the `v0.6.4` regression where `gpui_renderer_d3d11` embedded empty 0-byte shader placeholders, causing window creation to fail silently on launch. Added a native Win32 `MessageBoxW` error dialog with log location and GitHub Releases recovery guidance whenever desktop window initialization fails.
- **Windowless `--self-test` D3D11 Pipeline Verification**: Added a headless `--self-test` CLI flag that verifies embedded static databases, icon atlases, PE64 integrity, absence of the empty-shader sentinel, and real DirectX 11 (`ID3D11Device` Hardware with WARP fallback) `CreateVertexShader` / `CreatePixelShader` loading for every embedded DXBC shader blob without creating any desktop window.
- **Hardened Release PE Gate & Dual-Channel Isolation (`xtask`)**: Added pure-Rust `verify_windows_release_pe` (`cargo xtask verify-pe`) enforced before `package`, `sign-github-manifest`, and `publish-cos` to validate PE64 headers, `>= 14` valid DXBC shaders, zero empty-shader sentinel strings, strict GitHub vs custom-channel isolation, and consistent primary + legacy mirror URL alignment.

## [0.6.4] - 2027-01-01

### Changed
- **Ability Icons & Official Names Everywhere (Zero Skill Hotkey Labels)**: Removed all user-facing `Q/W/E/R` hotkey letters and keycaps across the Midway `Ability Build` header, Levels 1-3 opening strip, ability priority rows, and in-game level-up HUD pills across all 10 locales, displaying circular official ability icons and localized Valve ability names directly; updated the English section title to `Ability Build`.
- **Clean Souvenirs List (Smart Shop Highlighting Preserved)**: Removed `Upgrade` / `Base Only` micro-badges and per-row inline augment drawers from the `Souvenirs` panel section while preserving automatic kit-driven smart shop and visitor highlighting for worthwhile held-souvenir augments.

## [0.6.3] - 2027-01-01

### Changed
- **Set-Driven Midway Recommendation Engine**: Kit selection (archetype + 6-item build row) now drives unified item ordering, column pinning, off-kit high-value augment picks, dynamic held-souvenir augment scoring, anti-synergy filtering, and best-in-slot stat + passive socket placement. Manual off-kit pins operate as orthogonal mechanical highlights without skewing recommendation math; removed false-positive Eldritch curse avoidance.
- **Midway Visitors & 4K Socket-Dot Vision**: Direct screen-card highlight boxing (`leave` card) across all 17 visitor events and 4K bottom-bar 6-slot socket-dot detection.
- **74 Hero Archetypes & 1-of-5 Optional Item Pool**: Recovered 12 missing D5-D8+ hero archetypes (74 hero archetypes / 110 total across 10 locales), ranked optional items via 95% Wilson LCB + Empirical Bayes, partitioned all 125 optional items into 5 strictly mutually exclusive equipment tabs (Physical 37 / Magic 39 / Frontline 15 / Support 14 / Utility 20), and standardized formal Dota 2 terminology across all 10 locales.
- **Souvenir Upgrade Drawers & GPUI Layout Polish**: Added 10-locale Souvenir `Upgrade` / `Base Only` badges with expandable 238-affix inline drawers (badge-free for non-augmentable souvenirs), clean 2-line wrapping for long localized item names and Ranked BP synergy chips, collapsed/expanded header summary deduplication, and pixel-locked `Draft` / `Midway` top-bar mode switcher.

## [0.6.0] - 2027-01-01

### Changed
- **Authentic Dual-Skin Panorama HUD (`PanoramaSkin::MidwayTheater` & `DraftSlate`)**: Rebuilt the side panel with mode-native visual materials — warm backstage plum-walnut woodgrain, dark crimson velvet washes, and antique tarnished-brass plaques for Midway of Madness, and cold obsidian slate with brushed steel-slate trim for Ranked Draft.
- **4-Section Midway Hierarchy & Dual-Slot Equipment Drawer**: Simplified Midway of Madness into four clean collapsible top-level plaques (`Build Recommendations`, `Augment Recommendations`, `Skill Order`, `Souvenir Recommendations`). Nested `All Items` directly inside `Build Recommendations` alongside `More Builds` in a single-row dual-slot bottom rail (`24 DIP`), with 5 category tabs, single-item starring, and inline orthogonal craft trees.
- **Untruncated Legal Augment Pool & Official VPK Icons**: Removed the hard 6/18 augment display cap, exposed 100% of legal hero-skill, souvenir, and generic item-affix augments with official Valve localization and circular medallions, added `★ selected / total` ratio badges, upgraded `Skill Order` with official circular ability icons + `[▲][▼]` reorder + reset, and kept `Souvenir Recommendations` read-only with automatic premise-souvenir filtering on neutral archetypes.
- **99 Polished 10-Language Playstyle Guides & Native UI Copy**: Rewrote all 99 Midway archetype guides and refreshed 10-language UI strings with concise, natural native phrasing.
- **Silent Background Pre-Download & One-Click Restart Update**: Updates now download and verify their Ed25519 signature silently in the background (`UpdateState::ReadyToRestart`), letting you restart into the new version directly from the top-bar gold pill with zero blocking modal prompts.
- **Mode-Isolated Settings & Four-Quadrant About Dialog**: Settings now display only controls relevant to the active mode (`Draft BP` vs `Midway`), and the About dialog features a clean four-quadrant layout with upstream community acknowledgments (`Midway of Madness Plus`, `DC Build Brain`, `Midway of Madness Wiki`, `OpenDota`).

### Fixed
- **In-Game Shop & Overlay Accuracy**: Fixed Keen Beacon augment vs souvenir evaluation, restored life-buy offer recommendations, unified neutral/cursed augment starring sorted by real cleared-run data, and consolidated Midway transient UI state (`MidwayViewTransientState`) with atomic resets on hero/archetype switch.

## [0.5.3] - 2026-12-31

### Changed
- **Ecological difficulty plateau & post-12/17 live data rebake**: Replaced the legacy difficulty weighting and `diff >= 9` hard cutoff with a three-stage ecological plateau (`D5=5`, `D6=60`, `D7–13=220`, `D14–17=120`, `D18+=50`) and single-source streaming rebake over post-12/17 balance patch data (11 shards, 28,786 D5+ matches, 55,808 cleared runs, 60,940 counterfactual formed runs across 31 heroes, 63 visible archetypes, 31 Aghanim hidden archetypes, 5 neutral souvenir archetypes, and 489 6-slot kits).
- **Supply-calibrated item reachability**: Introduced a three-stage acyclic DAG with recipe-tree-aware `OffersPool::true_reach_r8` reachability (`SUPPLY_GAMMA = 0.55`, clamped `[0.35, 1.0]`) while preserving unweighted `sample_n` clear counts and pure Mantel-Haenszel `miss_drop` values, exempting boots, zero-scroll auto-combines, and non-native items.

### Fixed
- **Endgame 6-slot kit purity & antique-axis medoid clustering**: Unified `CORE_STEPPING_STONES` to exclude all 34 stepping-stone components and unupgraded brown boots from finished kits, enforced per-kit deduplication and `<= 1` boots, and implemented `can_merge_kit` + dynamic mature medoid selection so common kits no longer swallow Ballista/antique kits.
- **UI ranking consistency & Top-8 kit ordering**: Removed raw `sample_n / denom` overwriting in `finalize_cleared_kits` and aligned `core_cands`, `util_cands`, `cmp_by_clear_share`, and `recommend_hero_picks_with_ids` sort keys strictly to displayed `pick_rate` / `clear_share` percentages, eliminating visual order inversions.
- **Small-sample noise filtering**: Restored raw minimum sample gating on `item_timings` under `x100` ecological weights and filtered small-sample `>= 25.0` transition spikes.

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
