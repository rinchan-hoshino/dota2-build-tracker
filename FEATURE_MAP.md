# Fulcrum Feature Map

## Portable Core (`src/core/`)
- `model.rs`: `MetaMatrix`, `HeroData`, `HeroDb` (indexed by hero ID / NPC name / symmetric matchup lookup), `DraftMode` (`AllPick` / `CaptainsMode`), `DraftAction` (`Pick` / `Ban`), `SyncSource` (`GsiSpectator` / `GsiPlayer` / `VisionAuto` / `Waiting`), official Valve 7.34+ 24-step `CM_SEQUENCE_24` (`F-S-S-F-S-S-F` opening bans, 14 bans + 10 picks), `DraftState` (5v5 Radiant/Dire picks + 7v7 Radiant/Dire bans + AP bans with strict `unavailable_set()`), `ActiveTurn`, and `UserPrefs`.
- `engine.rs`: Unified 3D log-odds recommendation engine (`logit(p) = ln(p/(1-p))`):
  - Empirical Bayes shrinkage (`κ = 150`) orthogonal counter residual `S_cnt(h, e)` stripping base winrates.
  - Complementary tactical synergy residual `S_syn(h, a)` with role-overlap penalty.
  - 6-dimensional concave saturation composition potential `ΔΦ_comp = Σ λ_k ln(1 + C_k / τ_k)` (先手硬控、前排承伤、推进折塔、团战爆发、物理/肉山、线优抗压) + automatic `role_gaps` need badges (`缺先手硬控` / `缺前排承伤` / `缺推塔物理` / `缺救人辅助`).
  - Automatic **Pick vs Smart Ban (`recommend_bans`)** switching driven by active CM turn (`draft.active_action()`), scoring unpicked/unbanned enemy threats by ally counter + enemy synergy + enemy open-role fill + high-MMR pick/win threat, strictly excluding all picked and banned heroes.
  - Live **Radiant vs Dire Draft Win-Rate Balance (`compute_draft_balance`)** from 5v5 pairwise counter matrix + intra-team synergy + composition/role completeness.
- `search.rs`: Instant hero search supporting Chinese names, English names, pinyin initials & community slang (`df/am/敌法`, `sf/ym/影魔`, `kael/卡尔`, etc.), used solely inside the on-demand click-to-override slot popover.
- `gsi.rs`: Full Valve Dota 2 GSI JSON parser (`draft.activeteam`, `draft.pick`, `draft.activeteam_time_remaining`, `draft.team2`/`team3` `pick0..4` & `ban0..6` by ID or NPC class, spectator `hero.team2`/`team3` fallback, player `team_name`/`hero`), `apply_gsi_snapshot` state machine, `gamestate_integration_fulcrum.cfg` generator (`127.0.0.1:43895`, requesting `draft`/`hero`/`player`/`map`), Steam `libraryfolders.vdf` parser, and read-only `-gamestateintegration` detector.
- `vision.rs`: 16:9 (1080p / 2K / 4K) top-bar 10-slot pick + 10-slot ban-strip coordinate mappers, color + RGB histogram + luminance-gradient NCC portrait matcher (auto-shifting to gradient weight for dim grayscale red-slashed banned portraits), `scan_draft_header` full header scanner, and read-only Valve VPK v1/v2 directory inspector.
- `hotkey.rs`: Cross-platform Win32 virtual-key hotkey specification parser & formatter (`Alt+B` default).

## Windows Native Platform (`src/platform/`)
- `d2d.rs`: Hardware D3D11 (WARP fallback) + DXGI + DirectComposition + Direct2D + DirectWrite graphics engine & per-monitor DPI-aware `DCompTarget`.
- `ui.rs`: Zero-manual-input-bar esports tactical HUD (`440×556` DIP expanded + `276×36` DIP collapsed mini win-rate pill):
  - Live auto-sync status pill (`GSI 观战直连 · 自动跟盘` / `实况视觉跟盘 · 自动识图` / `等待选人阶段...`).
  - Captain's Mode 24-step timeline + live turn clock (`CM 第16手 · 夜魇禁用 · 0:24`) & Radiant vs Dire win-rate balance bar (`天辉 53.4% ━━━●━━ 46.6% 夜魇`).
  - 5v5 Radiant/Dire picks + compact 7v7 Radiant/Dire bans strip with crisp red diagonal ban slashes.
  - Automatic Pick (`推荐选用`) vs Ban (`⊘ 推荐禁用 Top 5`) cards, role-gap badges, role tabs, `★ 顺手池` toggle, and subtle inline click-to-override popover (only shown when explicitly clicking a slot; `Esc`/click-outside closes immediately).
  - Collapsed mini pill showing live lead win-rate + top-2 ban/pick recommendations (`天辉 53% · 推荐禁用: ...`).
- `app.rs`: Win32 message loop, global `Alt+B` toggle, drag/pin/collapse/hide, IMM32 Chinese IME support inside override popover, and `--demo-capture` 3-state Direct2D verification renderer.
- `steam.rs`: `HKCU\Software\Valve\Steam` + `libraryfolders.vdf` Dota 2 auto-discovery, automatic `gamestate_integration_fulcrum.cfg` installation (cleaning up legacy `gamestate_integration_dotabp.cfg` if present, never mutating `localconfig.vdf`), and local `pak01_dir.vpk` verification.
- `gsi_server.rs`: Zero-dependency `127.0.0.1:43895` HTTP POST listener thread.
- `capture.rs`: 100% passive GDI `BitBlt` top-header scanner (~2 Hz during Hero Selection, zero memory read, zero DLL injection) scanning both picks and ban strip, plus DWM window BMP capture helper.
- `winhttp.rs`: Keyless WinHTTP background incremental updater for OpenDota `/api/heroStats` into `%LOCALAPPDATA%\Fulcrum\meta_matrix.json`.
- `tray.rs` & `single_instance.rs`: System tray icon/menu and single-instance mutex activation.

## Data & Asset Pipeline (`tools/`)
- `fetch_opendota_matrix.py`: Rate-limited (`<=55 req/min`) OpenDota `heroStats` + per-hero `matchups` fetcher producing compact embedded `assets/meta_matrix.json`.
- `build_icon.py`: Deterministic rasterizer from Bauhaus geometric `assets/icon.svg` to `assets/icon.png` and multi-resolution `assets/fulcrum.ico`.
